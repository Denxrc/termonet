//! Pure-Rust video container demuxing and first-frame decoding pipeline.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use image::{DynamicImage, RgbImage};
use rust_h264::decoder::{
    ChromaFormat as H264ChromaFormat, Decoder as H264Decoder, Frame as H264Frame,
};
use rust_h264::nal::{
    NalUnit, NalUnitType, parse_annex_b as parse_h264_annex_b, parse_avcc, parse_avcc_config,
    parse_sps_info,
};
use rusty_h265::{DEFAULT_MAX_LUMA_SAMPLES, Decoder as HevcDecoder, Frame as HevcFrame};
use rusty_vp9::{BitReader, Error as Vp9Error, Vp9Decoder, parse_uncompressed_header};

use crate::core::image::{MAX_IMAGE_ALLOC_BYTES, MAX_IMAGE_DIMENSION};
use crate::core::video::av1::Av1Decoder;
use crate::core::video::mkv::MkvDemuxer;
use crate::core::video::mp4::{Mp4Demuxer, VideoCodec};
use crate::core::video::yuv::{ChromaSubsampling, ColorMatrix, YuvFrameSpec, yuv_to_rgb_image};
use crate::error::{Result, TermonetError};

pub mod av1;
pub mod mkv;
pub mod mp4;
pub mod yuv;

/// Maximum compressed packet size read into memory (32 MiB).
pub const MAX_VIDEO_PACKET_BYTES: usize = 32 * 1024 * 1024;
/// Maximum number of packets scanned to obtain the first video frame.
pub const MAX_VIDEO_PACKETS_TO_FIRST_FRAME: usize = 128;

const ANNEXB_START_CODE: [u8; 4] = [0x00, 0x00, 0x00, 0x01];
const EBML_MAGIC: [u8; 4] = [0x1a, 0x45, 0xdf, 0xa3];

enum DemuxedStream {
    Mp4(Mp4Demuxer<BufReader<File>>),
    Mkv(Box<MkvDemuxer<File>>),
}

impl DemuxedStream {
    fn codec(&self) -> &VideoCodec {
        match self {
            Self::Mp4(d) => &d.track().codec,
            Self::Mkv(d) => &d.track().codec,
        }
    }

    fn dimensions(&self) -> (Option<u32>, Option<u32>) {
        match self {
            Self::Mp4(d) => (d.track().width, d.track().height),
            Self::Mkv(d) => (d.track().width, d.track().height),
        }
    }

    fn next_packet(&mut self) -> Result<Option<Vec<u8>>> {
        match self {
            Self::Mp4(d) => d.next_sample(MAX_VIDEO_PACKET_BYTES),
            Self::Mkv(d) => d.next_video_packet(MAX_VIDEO_PACKET_BYTES),
        }
    }
}

fn validate_track_dimensions(
    width: Option<u32>,
    height: Option<u32>,
    path_label: &str,
) -> Result<()> {
    if let (Some(w), Some(h)) = (width, height) {
        if w == 0 || h == 0 {
            return Err(TermonetError::Video(format!(
                "Invalid video track dimensions {w}x{h} in '{path_label}'"
            )));
        }
        if w > MAX_IMAGE_DIMENSION || h > MAX_IMAGE_DIMENSION {
            return Err(TermonetError::Video(format!(
                "Video track dimensions {w}x{h} exceed maximum allowed {MAX_IMAGE_DIMENSION}x{MAX_IMAGE_DIMENSION} in '{path_label}'"
            )));
        }
        let rgb_bytes = u64::from(w)
            .checked_mul(u64::from(h))
            .and_then(|px| px.checked_mul(3));
        if rgb_bytes.is_none_or(|b| b > MAX_IMAGE_ALLOC_BYTES) {
            return Err(TermonetError::Video(format!(
                "Video track dimensions {w}x{h} exceed memory allocation limit in '{path_label}'"
            )));
        }
    }
    Ok(())
}

/// Parses an HEVC `hvcC` configuration record into Annex-B parameter sets and NAL length size.
pub(crate) fn hvcc_to_annexb_param_sets(hvcc: &[u8]) -> Result<(Vec<u8>, u8)> {
    if hvcc.len() < 23 {
        return Err(TermonetError::Video(
            "Truncated hvcC header (expected at least 23 bytes)".into(),
        ));
    }
    let nal_length_size = (hvcc[21] & 0x03) + 1;
    if !matches!(nal_length_size, 1 | 2 | 4) {
        return Err(TermonetError::Video(format!(
            "Invalid hvcC NAL length prefix size: {nal_length_size}"
        )));
    }

    let num_arrays = usize::from(hvcc[22]);
    let mut off = 23usize;
    let mut out = Vec::new();

    for _ in 0..num_arrays {
        if off + 3 > hvcc.len() {
            return Err(TermonetError::Video(
                "Truncated hvcC NAL array header".into(),
            ));
        }
        let num_nalus = usize::from(u16::from_be_bytes([hvcc[off + 1], hvcc[off + 2]]));
        off += 3;

        for _ in 0..num_nalus {
            if off + 2 > hvcc.len() {
                return Err(TermonetError::Video(
                    "Truncated hvcC NAL unit length".into(),
                ));
            }
            let nalu_len = usize::from(u16::from_be_bytes([hvcc[off], hvcc[off + 1]]));
            off += 2;
            let end = off
                .checked_add(nalu_len)
                .ok_or_else(|| TermonetError::Video("hvcC NAL unit length overflow".into()))?;
            if end > hvcc.len() {
                return Err(TermonetError::Video(
                    "Truncated hvcC NAL unit payload".into(),
                ));
            }
            if out.len() + 4 + nalu_len > MAX_VIDEO_PACKET_BYTES {
                return Err(TermonetError::Video(
                    "hvcC parameter sets exceed packet size limit".into(),
                ));
            }
            out.extend_from_slice(&ANNEXB_START_CODE);
            out.extend_from_slice(&hvcc[off..end]);
            off = end;
        }
    }

    Ok((out, nal_length_size))
}

/// Converts a length-prefixed HEVC sample into Annex-B byte format.
pub(crate) fn hvcc_sample_to_annexb(sample: &[u8], nal_length_size: u8) -> Result<Vec<u8>> {
    let prefix_len = usize::from(nal_length_size);
    if !matches!(prefix_len, 1 | 2 | 4) {
        return Err(TermonetError::Video(format!(
            "Unsupported HEVC NAL length size: {nal_length_size}"
        )));
    }
    let mut off = 0usize;
    let mut out = Vec::with_capacity(sample.len().saturating_add(16));
    while off < sample.len() {
        let header_end = off
            .checked_add(prefix_len)
            .ok_or_else(|| TermonetError::Video("HEVC NAL prefix offset overflow".into()))?;
        if header_end > sample.len() {
            return Err(TermonetError::Video(
                "Truncated HEVC length-prefixed NAL header".into(),
            ));
        }
        let nal_len = match prefix_len {
            1 => usize::from(sample[off]),
            2 => usize::from(u16::from_be_bytes([sample[off], sample[off + 1]])),
            4 => usize::try_from(u32::from_be_bytes([
                sample[off],
                sample[off + 1],
                sample[off + 2],
                sample[off + 3],
            ]))
            .map_err(|_| TermonetError::Video("HEVC NAL length exceeds usize".into()))?,
            _ => unreachable!(),
        };
        off = header_end;
        let nal_end = off
            .checked_add(nal_len)
            .ok_or_else(|| TermonetError::Video("HEVC NAL payload length overflow".into()))?;
        if nal_end > sample.len() {
            return Err(TermonetError::Video("Truncated HEVC NAL payload".into()));
        }
        if nal_len > 0 {
            let next_out_len = out
                .len()
                .checked_add(4 + nal_len)
                .ok_or_else(|| TermonetError::Video("HEVC Annex-B output overflow".into()))?;
            if next_out_len > MAX_VIDEO_PACKET_BYTES {
                return Err(TermonetError::Video(format!(
                    "HEVC Annex-B sample exceeds {MAX_VIDEO_PACKET_BYTES}-byte limit"
                )));
            }
            out.extend_from_slice(&ANNEXB_START_CODE);
            out.extend_from_slice(&sample[off..nal_end]);
        }
        off = nal_end;
    }
    Ok(out)
}

fn validate_h264_sps_nal(nal: &NalUnit<'_>, path_label: &str) -> Result<()> {
    if nal.nal_unit_type != NalUnitType::Sps {
        return Ok(());
    }
    let info = parse_sps_info(nal).map_err(|err| {
        TermonetError::Video(format!("Invalid H.264 SPS in '{path_label}': {err}"))
    })?;
    validate_track_dimensions(Some(info.width), Some(info.height), path_label)?;
    validate_track_dimensions(Some(info.coded_width), Some(info.coded_height), path_label)?;
    Ok(())
}

fn h264_frame_to_rgb(frame: &H264Frame, path_label: &str) -> Result<RgbImage> {
    validate_track_dimensions(Some(frame.width), Some(frame.height), path_label)?;
    let bps = frame.bytes_per_sample();
    let y_stride = (frame.width as usize)
        .checked_mul(bps)
        .ok_or_else(|| TermonetError::Video("H.264 luma stride overflow".into()))?;
    let uv_stride = (frame.chroma_width() as usize)
        .checked_mul(bps)
        .ok_or_else(|| TermonetError::Video("H.264 chroma stride overflow".into()))?;
    let subsampling = match frame.chroma_format {
        H264ChromaFormat::Yuv420 => ChromaSubsampling::Yuv420,
        H264ChromaFormat::Yuv422 => ChromaSubsampling::Yuv422,
    };
    yuv_to_rgb_image(&YuvFrameSpec {
        width: frame.width,
        height: frame.height,
        bit_depth: frame.bit_depth,
        chroma_bit_depth: frame.bit_depth,
        subsampling,
        full_range: false,
        matrix: ColorMatrix::Bt709,
        y: &frame.y,
        u: &frame.u,
        v: &frame.v,
        y_stride,
        u_stride: uv_stride,
        v_stride: uv_stride,
        is_u16_le: bps == 2,
    })
}

fn decode_first_h264(
    stream: &mut DemuxedStream,
    avcc: &[u8],
    path_label: &str,
) -> Result<RgbImage> {
    let mut decoder = H264Decoder::new();
    let length_size = if avcc.is_empty() {
        None
    } else {
        let cfg = parse_avcc_config(avcc).map_err(|err| {
            TermonetError::Video(format!(
                "Invalid H.264 avcC config in '{path_label}': {err}"
            ))
        })?;
        for nal in &cfg.sps_nals {
            validate_h264_sps_nal(nal, path_label)?;
        }
        for nal in cfg.sps_nals.iter().chain(cfg.pps_nals.iter()) {
            let _ = decoder.decode_nal(nal);
        }
        Some(cfg.length_size)
    };

    for _ in 0..MAX_VIDEO_PACKETS_TO_FIRST_FRAME {
        let Some(pkt) = stream.next_packet()? else {
            break;
        };
        let nals = if let Some(len_sz) = length_size {
            parse_avcc(&pkt, len_sz)
        } else {
            parse_h264_annex_b(&pkt)
        };
        for nal in &nals {
            if nal.nal_unit_type == NalUnitType::Sps {
                match parse_sps_info(nal) {
                    Ok(info) => {
                        validate_track_dimensions(Some(info.width), Some(info.height), path_label)?;
                        validate_track_dimensions(
                            Some(info.coded_width),
                            Some(info.coded_height),
                            path_label,
                        )?;
                    }
                    Err(_) => continue,
                }
            }
            if let Ok(Some(frame)) = decoder.decode_nal(nal) {
                return h264_frame_to_rgb(&frame, path_label);
            }
        }
    }

    if let Some(frame) = decoder.flush() {
        return h264_frame_to_rgb(&frame, path_label);
    }

    Err(TermonetError::Video(format!(
        "Failed to decode first H.264 video frame in '{path_label}'"
    )))
}

fn extract_hevc_plane_bytes(
    plane: &rusty_h265::Plane,
    x0: usize,
    y0: usize,
    w: usize,
    h: usize,
    wide: bool,
) -> Result<Vec<u8>> {
    if plane.width == 0 || plane.height == 0 {
        return Err(TermonetError::Video(
            "HEVC decoded picture contains an empty plane".into(),
        ));
    }
    let bps = if wide { 2usize } else { 1usize };
    let cap = w
        .checked_mul(h)
        .and_then(|n| n.checked_mul(bps))
        .ok_or_else(|| TermonetError::Video("HEVC plane buffer size overflow".into()))?;
    let mut out = Vec::with_capacity(cap);
    for dy in 0..h {
        let y = (y0 + dy).min(plane.height - 1);
        let row_start = y
            .checked_mul(plane.stride)
            .ok_or_else(|| TermonetError::Video("HEVC plane stride overflow".into()))?;
        for dx in 0..w {
            let x = (x0 + dx).min(plane.width - 1);
            let val = *plane.data.get(row_start + x).ok_or_else(|| {
                TermonetError::Video("HEVC decoded plane buffer shorter than stride".into())
            })?;
            if wide {
                out.extend_from_slice(&val.to_le_bytes());
            } else {
                out.push(val as u8);
            }
        }
    }
    Ok(out)
}

fn hevc_frame_to_rgb(frame: &HevcFrame) -> Result<RgbImage> {
    let width = u32::try_from(frame.width)
        .map_err(|_| TermonetError::Video("HEVC width overflow".into()))?;
    let height = u32::try_from(frame.height)
        .map_err(|_| TermonetError::Video("HEVC height overflow".into()))?;
    if width == 0 || height == 0 {
        return Err(TermonetError::Video(format!(
            "Invalid HEVC frame dimensions: {width}x{height}"
        )));
    }
    let subsampling = match frame.picture.chroma_format_idc {
        0 => ChromaSubsampling::Mono,
        1 => ChromaSubsampling::Yuv420,
        2 => ChromaSubsampling::Yuv422,
        3 => ChromaSubsampling::Yuv444,
        other => {
            return Err(TermonetError::Video(format!(
                "Unsupported HEVC chroma_format_idc: {other}"
            )));
        }
    };
    let luma_bit_depth = frame.bit_depth();
    let chroma_bit_depth = if subsampling == ChromaSubsampling::Mono {
        luma_bit_depth
    } else {
        frame.picture.bit_depth_chroma
    };
    let wide = luma_bit_depth > 8 || chroma_bit_depth > 8;
    let bps = if wide { 2usize } else { 1usize };

    let (cx, cy, _, _) = frame.picture.crop;
    let y_bytes = extract_hevc_plane_bytes(
        &frame.picture.planes[0],
        cx,
        cy,
        frame.width,
        frame.height,
        wide,
    )?;
    let y_stride = frame.width * bps;

    let (u_bytes, v_bytes, uv_stride) = if subsampling == ChromaSubsampling::Mono {
        (Vec::new(), Vec::new(), 0usize)
    } else {
        let (sx, sy) = match subsampling {
            ChromaSubsampling::Yuv420 => (1usize, 1usize),
            ChromaSubsampling::Yuv422 => (1usize, 0usize),
            ChromaSubsampling::Yuv444 => (0usize, 0usize),
            ChromaSubsampling::Mono => (0, 0),
        };
        let cw = match subsampling {
            ChromaSubsampling::Yuv420 | ChromaSubsampling::Yuv422 => frame.width.div_ceil(2),
            ChromaSubsampling::Yuv444 => frame.width,
            ChromaSubsampling::Mono => 0,
        };
        let ch = match subsampling {
            ChromaSubsampling::Yuv420 => frame.height.div_ceil(2),
            ChromaSubsampling::Yuv422 | ChromaSubsampling::Yuv444 => frame.height,
            ChromaSubsampling::Mono => 0,
        };
        let u_plane =
            extract_hevc_plane_bytes(&frame.picture.planes[1], cx >> sx, cy >> sy, cw, ch, wide)?;
        let v_plane =
            extract_hevc_plane_bytes(&frame.picture.planes[2], cx >> sx, cy >> sy, cw, ch, wide)?;
        (u_plane, v_plane, cw * bps)
    };

    yuv_to_rgb_image(&YuvFrameSpec {
        width,
        height,
        bit_depth: luma_bit_depth,
        chroma_bit_depth,
        subsampling,
        full_range: false,
        matrix: ColorMatrix::Bt709,
        y: &y_bytes,
        u: &u_bytes,
        v: &v_bytes,
        y_stride,
        u_stride: uv_stride,
        v_stride: uv_stride,
        is_u16_le: wide,
    })
}

fn decode_first_hevc(
    stream: &mut DemuxedStream,
    hvcc: &[u8],
    path_label: &str,
) -> Result<RgbImage> {
    let mut decoder = HevcDecoder::new();
    let max_luma = (MAX_IMAGE_ALLOC_BYTES / 3).min(DEFAULT_MAX_LUMA_SAMPLES);
    decoder.max_luma_samples = max_luma;

    let nal_length_size = if hvcc.is_empty() {
        None
    } else {
        let (param_sets, nal_len_sz) = hvcc_to_annexb_param_sets(hvcc)?;
        if !param_sets.is_empty() {
            decoder.push_annexb(&param_sets, None).map_err(|err| {
                TermonetError::Video(format!(
                    "HEVC parameter set decode error in '{path_label}': {err}"
                ))
            })?;
        }
        Some(nal_len_sz)
    };

    for _ in 0..MAX_VIDEO_PACKETS_TO_FIRST_FRAME {
        let Some(pkt) = stream.next_packet()? else {
            break;
        };
        let annexb = if let Some(len_sz) = nal_length_size {
            hvcc_sample_to_annexb(&pkt, len_sz)?
        } else {
            pkt
        };
        let _ = decoder.push_annexb(&annexb, None);
        if let Ok(frame) = decoder.next_frame() {
            return hevc_frame_to_rgb(&frame);
        }
    }

    decoder.flush();
    if let Ok(frame) = decoder.next_frame() {
        return hevc_frame_to_rgb(&frame);
    }

    Err(TermonetError::Video(format!(
        "Failed to decode first HEVC video frame in '{path_label}'"
    )))
}

fn validate_vp9_packet_bounds(packet: &[u8], path_label: &str) -> Result<()> {
    if packet.is_empty() {
        return Err(TermonetError::Video(format!(
            "Empty VP9 packet in '{path_label}'"
        )));
    }
    if packet.len() > MAX_VIDEO_PACKET_BYTES {
        return Err(TermonetError::Video(format!(
            "VP9 packet ({} bytes) exceeds {MAX_VIDEO_PACKET_BYTES}-byte limit in '{path_label}'",
            packet.len()
        )));
    }
    let mut reader = BitReader::new(packet);
    if let Ok(hdr) = parse_uncompressed_header(&mut reader, &[(0, 0); 8])
        && hdr.sized
    {
        validate_track_dimensions(Some(hdr.width), Some(hdr.height), path_label)?;
    }
    Ok(())
}

fn vp9_frame_to_rgb(df: &rusty_vp9::DecodedFrame) -> Result<RgbImage> {
    if df.planes.len() < 3 || df.strides.len() < 3 {
        return Err(TermonetError::Video(
            "VP9 decoded frame returned fewer than 3 YUV planes".into(),
        ));
    }
    let bit_depth = u8::try_from(df.bit_depth)
        .map_err(|_| TermonetError::Video(format!("Invalid VP9 bit depth: {}", df.bit_depth)))?;
    let subsampling = match (df.subsampling_x, df.subsampling_y) {
        (1, 1) => ChromaSubsampling::Yuv420,
        (1, 0) => ChromaSubsampling::Yuv422,
        (0, 0) => ChromaSubsampling::Yuv444,
        other => {
            return Err(TermonetError::Video(format!(
                "Unsupported VP9 subsampling: {other:?}"
            )));
        }
    };
    yuv_to_rgb_image(&YuvFrameSpec {
        width: df.width,
        height: df.height,
        bit_depth,
        chroma_bit_depth: bit_depth,
        subsampling,
        full_range: false,
        matrix: ColorMatrix::Bt709,
        y: &df.planes[0],
        u: &df.planes[1],
        v: &df.planes[2],
        y_stride: df.strides[0],
        u_stride: df.strides[1],
        v_stride: df.strides[2],
        is_u16_le: bit_depth > 8,
    })
}

fn decode_first_vp9(stream: &mut DemuxedStream, path_label: &str) -> Result<RgbImage> {
    let mut dec = Vp9Decoder::new();
    for idx in 0..MAX_VIDEO_PACKETS_TO_FIRST_FRAME {
        let Some(pkt) = stream.next_packet()? else {
            break;
        };
        validate_vp9_packet_bounds(&pkt, path_label)?;
        let attempt = catch_unwind(AssertUnwindSafe(|| {
            dec.push(&pkt, Some(idx as i64))?;
            dec.next_frame()
        }));

        match attempt {
            Ok(Ok(df)) => return vp9_frame_to_rgb(&df),
            Ok(Err(Vp9Error::Again)) => continue,
            Ok(Err(err)) => {
                return Err(TermonetError::Video(format!(
                    "VP9 decoder error in '{path_label}': {err}"
                )));
            }
            Err(_) => {
                return Err(TermonetError::Video(format!(
                    "VP9 decoder panicked on malformed input in '{path_label}'"
                )));
            }
        }
    }

    let flush_attempt = catch_unwind(AssertUnwindSafe(|| {
        dec.flush();
        dec.next_frame()
    }));
    match flush_attempt {
        Ok(Ok(df)) => return vp9_frame_to_rgb(&df),
        Ok(Err(Vp9Error::Again | Vp9Error::Eof)) => {}
        Ok(Err(err)) => {
            return Err(TermonetError::Video(format!(
                "VP9 decoder flush error in '{path_label}': {err}"
            )));
        }
        Err(_) => {
            return Err(TermonetError::Video(format!(
                "VP9 decoder panicked while flushing '{path_label}'"
            )));
        }
    }

    Err(TermonetError::Video(format!(
        "Failed to decode first VP9 video frame in '{path_label}'"
    )))
}

fn decode_first_av1(
    stream: &mut DemuxedStream,
    config_obus: &[u8],
    path_label: &str,
) -> Result<RgbImage> {
    let mut decoder = Av1Decoder::new()?;
    if !config_obus.is_empty()
        && let Some(img) = decoder.decode_obu(config_obus)?
    {
        return Ok(img);
    }

    for _ in 0..MAX_VIDEO_PACKETS_TO_FIRST_FRAME {
        let Some(pkt) = stream.next_packet()? else {
            break;
        };
        if let Some(img) = decoder.decode_obu(&pkt)? {
            return Ok(img);
        }
    }

    if let Some(img) = decoder.drain()? {
        return Ok(img);
    }

    Err(TermonetError::Video(format!(
        "Failed to decode first AV1 video frame in '{path_label}'"
    )))
}

/// Demuxes a supported video file and decodes its first video frame.
pub fn decode_first_video_frame(path: &Path) -> Result<DynamicImage> {
    let path_label = path.display().to_string();
    let mut file = File::open(path)?;
    let file_len = file.metadata()?.len();
    let mut header = [0u8; 4];
    let read_bytes = file.read(&mut header)?;
    if read_bytes < 4 {
        return Err(TermonetError::Video(format!(
            "Video file '{path_label}' is empty or truncated"
        )));
    }
    file.seek(SeekFrom::Start(0))?;

    let mut stream = if header == EBML_MAGIC {
        DemuxedStream::Mkv(Box::new(MkvDemuxer::open(file, path)?))
    } else {
        DemuxedStream::Mp4(Mp4Demuxer::open(BufReader::new(file), file_len, path)?)
    };

    let (width, height) = stream.dimensions();
    validate_track_dimensions(width, height, &path_label)?;

    let codec = stream.codec().clone();
    let rgb = match codec {
        VideoCodec::H264 { ref avcc } => decode_first_h264(&mut stream, avcc, &path_label)?,
        VideoCodec::Hevc { ref hvcc } => decode_first_hevc(&mut stream, hvcc, &path_label)?,
        VideoCodec::Vp9 => decode_first_vp9(&mut stream, &path_label)?,
        VideoCodec::Av1 { ref config_obus } => {
            decode_first_av1(&mut stream, config_obus, &path_label)?
        }
    };

    Ok(DynamicImage::ImageRgb8(rgb))
}

#[cfg(test)]
#[path = "mod_test.rs"]
mod tests;
