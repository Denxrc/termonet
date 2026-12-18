//! Pure-Rust video container demuxing and first-frame decoding pipeline.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use image::{DynamicImage, RgbImage};
use rust_h264::decoder::{
    ChromaFormat as H264ChromaFormat, Decoder as H264Decoder, Frame as H264Frame,
};
use rust_h264::nal::{parse_annex_b as parse_h264_annex_b, parse_avcc, parse_avcc_config};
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

fn h264_frame_to_rgb(frame: &H264Frame) -> Result<RgbImage> {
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
            if let Ok(Some(frame)) = decoder.decode_nal(nal) {
                return h264_frame_to_rgb(&frame);
            }
        }
    }

    if let Some(frame) = decoder.flush() {
        return h264_frame_to_rgb(&frame);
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
    let bit_depth = frame.bit_depth().max(frame.picture.bit_depth_chroma);
    let wide = bit_depth > 8;
    let bps = if wide { 2usize } else { 1usize };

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
        bit_depth,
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
mod tests {
    use super::*;
    use crate::core::image::{EXTRACTION_SIZE, load_and_preprocess_image};
    use crate::core::palette::{GeneratedPalette, PaletteOptions};
    use rusty_vp9::{Vp9Encoder, Vp9EncoderConfig};

    // Valid 16x16 H.264 Annex-B (SPS + PPS + IDR slice) and HEVC Annex-B (VPS + SPS + PPS + IDR).
    const H264_16X16_ANNEXB: &[u8] = &[
        0x00, 0x00, 0x00, 0x01, 0x67, 0x64, 0x00, 0x0a, 0xac, 0xd9, 0x5e, 0x84, 0x00, 0x00, 0x03,
        0x00, 0x04, 0x00, 0x00, 0x03, 0x00, 0xc8, 0x3c, 0x48, 0x96, 0x58, 0x00, 0x00, 0x00, 0x01,
        0x68, 0xeb, 0xe3, 0xcb, 0x22, 0xc0, 0x00, 0x00, 0x01, 0x65, 0x88, 0x84, 0x00, 0x2b, 0xff,
        0xfe, 0xd8, 0xe7, 0xf3, 0x2c, 0x93, 0x97, 0x7a, 0xb7, 0xe8, 0x34, 0xda, 0x44, 0xbd,
    ];
    const HEVC_16X16_ANNEXB: &[u8] = &[
        0x00, 0x00, 0x00, 0x01, 0x40, 0x01, 0x0c, 0x01, 0xff, 0xff, 0x01, 0x60, 0x00, 0x00, 0x03,
        0x00, 0x90, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x1e, 0x95, 0x98, 0x09, 0x00, 0x00,
        0x00, 0x01, 0x42, 0x01, 0x01, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00, 0x90, 0x00, 0x00, 0x03,
        0x00, 0x00, 0x03, 0x00, 0x1e, 0xa0, 0x88, 0x45, 0x96, 0x56, 0x6a, 0xbc, 0xae, 0x68, 0x08,
        0x00, 0x00, 0x03, 0x00, 0x08, 0x00, 0x00, 0x03, 0x00, 0xc8, 0x40, 0x00, 0x00, 0x00, 0x01,
        0x44, 0x01, 0xc1, 0x73, 0xd0, 0x89, 0x00, 0x00, 0x01, 0x28, 0x01, 0xaf, 0x1d, 0x80, 0xf0,
        0x0e, 0x08, 0xff, 0x89, 0x79, 0xf7, 0xea, 0x16, 0x58, 0x78,
    ];

    fn ebml_vint(len: usize) -> Vec<u8> {
        if len < 0x7f {
            vec![0x80 | (len as u8)]
        } else if len < 0x3fff {
            vec![0x40 | ((len >> 8) as u8), (len & 0xff) as u8]
        } else {
            let v = len as u32;
            vec![
                0x10,
                ((v >> 24) & 0xff) as u8,
                ((v >> 16) & 0xff) as u8,
                ((v >> 8) & 0xff) as u8,
                (v & 0xff) as u8,
            ]
        }
    }

    fn ebml_elem(id: &[u8], payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::from(id);
        out.extend_from_slice(&ebml_vint(payload.len()));
        out.extend_from_slice(payload);
        out
    }

    fn ebml_uint(id: &[u8], val: u64) -> Vec<u8> {
        let bytes = val.to_be_bytes();
        let start = bytes.iter().position(|&b| b != 0).unwrap_or(7);
        ebml_elem(id, &bytes[start..])
    }

    fn wrap_mkv(doc_type: &str, codec_id: &str, packet: &[u8], width: u64, height: u64) -> Vec<u8> {
        let mut ebml_body = Vec::new();
        ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0x86], 1));
        ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0xF7], 1));
        ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0xF2], 4));
        ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0xF3], 8));
        ebml_body.extend_from_slice(&ebml_elem(&[0x42, 0x82], doc_type.as_bytes()));
        ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0x87], 4));
        ebml_body.extend_from_slice(&ebml_uint(&[0x42, 0x85], 2));

        let mut info_body = Vec::new();
        info_body.extend_from_slice(&ebml_elem(&[0x4D, 0x80], b"termonet"));
        info_body.extend_from_slice(&ebml_elem(&[0x57, 0x41], b"termonet"));

        let mut video_settings = Vec::new();
        video_settings.extend_from_slice(&ebml_uint(&[0xB0], width));
        video_settings.extend_from_slice(&ebml_uint(&[0xBA], height));
        let mut track_entry = Vec::new();
        track_entry.extend_from_slice(&ebml_uint(&[0xD7], 1));
        track_entry.extend_from_slice(&ebml_uint(&[0x73, 0xC5], 1));
        track_entry.extend_from_slice(&ebml_uint(&[0x83], 1));
        track_entry.extend_from_slice(&ebml_elem(&[0x86], codec_id.as_bytes()));
        track_entry.extend_from_slice(&ebml_elem(&[0xE0], &video_settings));

        let mut cluster_body = Vec::new();
        cluster_body.extend_from_slice(&ebml_uint(&[0xE7], 0));
        let mut blk = vec![0x81, 0x00, 0x00, 0x80];
        blk.extend_from_slice(packet);
        cluster_body.extend_from_slice(&ebml_elem(&[0xA3], &blk));

        let mut segment_body = Vec::new();
        segment_body.extend_from_slice(&ebml_elem(&[0x15, 0x49, 0xA9, 0x66], &info_body));
        segment_body.extend_from_slice(&ebml_elem(
            &[0x16, 0x54, 0xAE, 0x6B],
            &ebml_elem(&[0xAE], &track_entry),
        ));
        segment_body.extend_from_slice(&ebml_elem(&[0x1F, 0x43, 0xB6, 0x75], &cluster_body));

        let mut out = ebml_elem(&[0x1A, 0x45, 0xDF, 0xA3], &ebml_body);
        out.extend_from_slice(&ebml_elem(&[0x18, 0x53, 0x80, 0x67], &segment_body));
        out
    }

    fn temp_test_dir(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("termonet_video_test_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    fn encode_vp9_keyframe(width: u32, height: u32) -> Vec<u8> {
        let mut enc = Vp9Encoder::default();
        enc.configure(&Vp9EncoderConfig {
            crf: Some(20),
            speed: Some(6),
            ..Default::default()
        })
        .expect("configure Vp9Encoder");
        let y = vec![140u8; (width * height) as usize];
        let cw = width.div_ceil(2) as usize;
        let ch = height.div_ceil(2) as usize;
        let u = vec![90u8; cw * ch];
        let v = vec![210u8; cw * ch];
        enc.push_frame([&y, &u, &v], [width as usize, cw, cw], width, height)
            .expect("push VP9 frame");
        enc.flush();
        enc.next_packet().expect("encoded VP9 keyframe").data
    }

    #[test]
    fn test_video_end_to_end_pipeline_generates_palette() {
        let dir = temp_test_dir("e2e");
        let webm_path = dir.join("wallpaper.webm");
        let vp9_pkt = encode_vp9_keyframe(160, 96);
        let webm = wrap_mkv("webm", "V_VP9", &vp9_pkt, 160, 96);
        std::fs::write(&webm_path, webm).expect("write webm");

        let img = load_and_preprocess_image(&webm_path).expect("video -> DynamicImage");
        assert!(img.width() <= EXTRACTION_SIZE && img.height() <= EXTRACTION_SIZE);
        assert!(img.width() > 0 && img.height() > 0);

        let (_palette, candidates) = GeneratedPalette::from_image_path_with_candidates(
            &webm_path,
            PaletteOptions::default(),
        )
        .expect("video -> GeneratedPalette");
        assert!(!candidates.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_video_decodes_h264_and_hevc_mkv_first_frames() {
        let dir = temp_test_dir("h264_hevc");

        let h264_mkv = dir.join("clip_h264.mkv");
        std::fs::write(
            &h264_mkv,
            wrap_mkv("matroska", "V_MPEG4/ISO/AVC", H264_16X16_ANNEXB, 16, 16),
        )
        .unwrap();
        let h264_img = decode_first_video_frame(&h264_mkv).expect("decode H.264 MKV frame");
        assert_eq!((h264_img.width(), h264_img.height()), (16, 16));

        let hevc_mkv = dir.join("clip_hevc.mkv");
        std::fs::write(
            &hevc_mkv,
            wrap_mkv("matroska", "V_MPEGH/ISO/HEVC", HEVC_16X16_ANNEXB, 16, 16),
        )
        .unwrap();
        let hevc_img = decode_first_video_frame(&hevc_mkv).expect("decode HEVC MKV frame");
        assert_eq!((hevc_img.width(), hevc_img.height()), (16, 16));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_video_rejects_empty_truncated_and_disguised_mp4() {
        let dir = temp_test_dir("neg");

        let empty = dir.join("empty.mp4");
        std::fs::write(&empty, []).unwrap();
        assert!(decode_first_video_frame(&empty).is_err());

        let truncated = dir.join("truncated.mp4");
        std::fs::write(&truncated, b"\x00\x00\x00\x18ftypisom\x00\x00").unwrap();
        assert!(decode_first_video_frame(&truncated).is_err());

        // Valid PNG disguised with `.mp4` extension must fail MP4/MKV parsing without panic.
        let disguised = dir.join("disguised.mp4");
        std::fs::write(&disguised, b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR").unwrap();
        assert!(decode_first_video_frame(&disguised).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_video_rejects_oversized_track_dimensions_before_decode() {
        let dir = temp_test_dir("bomb");
        let path = dir.join("bomb.webm");
        let webm = wrap_mkv(
            "webm",
            "V_VP9",
            &encode_vp9_keyframe(16, 16),
            30_000,
            30_000,
        );
        std::fs::write(&path, webm).unwrap();
        let err = decode_first_video_frame(&path).unwrap_err();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            err.to_string().contains("dimension") || err.to_string().contains("exceed"),
            "Expected dimension guard error, got: {err}"
        );
    }

    #[test]
    fn test_vp9_rejects_oversized_packet_before_decoder() {
        let dir = temp_test_dir("oversized");
        let path = dir.join("oversized.webm");
        let webm = wrap_mkv("webm", "V_VP9", &[0u8; 64], 32, 32);
        std::fs::write(&path, webm).unwrap();

        let err = validate_vp9_packet_bounds(
            &vec![0u8; MAX_VIDEO_PACKET_BYTES + 16],
            &path.display().to_string(),
        )
        .unwrap_err();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            err.to_string().contains("exceeds") || err.to_string().contains("packet"),
            "Expected packet size guard error, got: {err}"
        );
    }

    #[test]
    fn test_hvcc_to_annexb_bounds_checked() {
        // Short buffer (< 23 bytes)
        assert!(hvcc_to_annexb_param_sets(&[1; 10]).is_err());
        // Truncated array count claiming 1 array with no remaining bytes
        let mut truncated_arrays = vec![0u8; 23];
        truncated_arrays[21] = 0xff; // nal_length_size = 4
        truncated_arrays[22] = 1; // numOfArrays = 1
        assert!(hvcc_to_annexb_param_sets(&truncated_arrays).is_err());
        // Truncated NAL sample length
        assert!(hvcc_sample_to_annexb(&[0, 0, 0, 10, 1, 2], 4).is_err());
    }

    #[test]
    fn test_hevc_odd_dimension_crop_uses_div_ceil_chroma() {
        use rusty_h265::frame::{Picture, Plane};

        let mut pic = Picture {
            planes: [Plane::new(8, 8), Plane::new(4, 4), Plane::new(4, 4)],
            bit_depth_luma: 8,
            bit_depth_chroma: 8,
            chroma_format_idc: 1,
            crop: (0, 0, 3, 3),
            poc: 0,
            motion16: Vec::new(),
            motion16_w: 0,
        };
        pic.planes[0].data.fill(180);
        pic.planes[1].data.fill(128);
        pic.planes[2].data.fill(128);
        let frame = HevcFrame {
            picture: std::sync::Arc::new(pic),
            poc: 0,
            pts: None,
            width: 3,
            height: 3,
        };
        let img = hevc_frame_to_rgb(&frame).expect("odd 3x3 HEVC frame should convert");
        assert_eq!(img.dimensions(), (3, 3));
    }
}
