//! Streaming `Read + Seek` ISO-BMFF (MP4 / M4V / MOV) container demuxer.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::error::{Result, TermonetError};

const MAX_BOX_DEPTH: usize = 16;
const MAX_STBL_SAMPLES: usize = 128;
const MAX_METADATA_BOX_BYTES: usize = 32 * 1024 * 1024;
const MAX_TABLE_ENTRIES: usize = 65_536;

/// Codec configuration extracted from an ISO-BMFF video track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VideoCodec {
    H264 { avcc: Vec<u8> },
    Hevc { hvcc: Vec<u8> },
    Vp9,
    Av1 { config_obus: Vec<u8> },
}

/// Extracts raw `configOBUs` bytes from an ISO-BMFF / Matroska `av1C` codec record.
pub(crate) fn extract_av1_config_obus(av1c: &[u8]) -> Vec<u8> {
    if av1c.len() >= 4 && (av1c[0] & 0x80) != 0 {
        av1c[4..].to_vec()
    } else {
        av1c.to_vec()
    }
}

/// Demuxed metadata and initial sample locator for an ISO-BMFF video track.
#[derive(Debug, Clone)]
pub struct Mp4VideoTrack {
    pub track_id: u32,
    pub codec: VideoCodec,
    pub width: Option<u32>,
    pub height: Option<u32>,
    samples: Vec<(u64, u32)>,
}

/// Streaming ISO-BMFF demuxer reading only headers and requested compressed samples.
#[derive(Debug)]
pub struct Mp4Demuxer<R: Read + Seek> {
    reader: R,
    track: Mp4VideoTrack,
    sample_idx: usize,
    path_label: String,
}

#[derive(Debug, Clone, Copy)]
struct BoxHeader {
    fourcc: [u8; 4],
    start: u64,
    payload_start: u64,
    end: u64,
}

#[derive(Debug, Clone, Copy)]
struct StscEntry {
    first_chunk: u32,
    samples_per_chunk: u32,
}

#[derive(Debug, Default)]
struct ParsedTrak {
    track_id: u32,
    handler: Option<[u8; 4]>,
    width: Option<u32>,
    height: Option<u32>,
    codec: Option<VideoCodec>,
    unsupported_fourcc: Option<[u8; 4]>,
    stsc: Vec<StscEntry>,
    chunk_offsets: Vec<u64>,
    sample_sizes: Vec<u32>,
    default_stsz_size: u32,
    total_stsz_count: u32,
}

impl<R: Read + Seek> Mp4Demuxer<R> {
    /// Opens an ISO-BMFF stream, locates the first video track, and indexes initial samples.
    pub fn open(mut reader: R, file_len: u64, path: &Path) -> Result<Self> {
        let path_label = path.display().to_string();
        reader.seek(SeekFrom::Start(0))?;

        let mut parsed_tracks: Vec<ParsedTrak> = Vec::new();
        let mut trex_defaults: Vec<(u32, u32)> = Vec::new();
        let mut moof_positions: Vec<u64> = Vec::new();

        let mut pos = 0u64;
        while let Some(hdr) = read_box_header(&mut reader, pos, file_len, 0)? {
            match &hdr.fourcc {
                b"moov" => {
                    parse_moov(
                        &mut reader,
                        hdr.payload_start,
                        hdr.end,
                        1,
                        &mut parsed_tracks,
                        &mut trex_defaults,
                    )?;
                }
                b"moof" if moof_positions.len() < 16 => {
                    moof_positions.push(hdr.start);
                }
                _ => {}
            }
            pos = hdr.end;
        }

        let mut selected = parsed_tracks
            .into_iter()
            .find(|t| t.handler == Some(*b"vide"))
            .ok_or_else(|| {
                TermonetError::Video(format!("No video track found in MP4 '{path_label}'"))
            })?;

        if let Some(bad) = selected.unsupported_fourcc
            && selected.codec.is_none()
        {
            return Err(TermonetError::Video(format!(
                "Unsupported MP4 video codec '{}' in {}",
                format_fourcc(bad),
                path_label
            )));
        }

        let codec = selected.codec.take().ok_or_else(|| {
            TermonetError::Video(format!(
                "Missing video codec metadata in MP4 '{path_label}'"
            ))
        })?;

        let mut samples = resolve_stbl_samples(&selected)?;
        if samples.is_empty() && !moof_positions.is_empty() {
            let trex_default_size = trex_defaults
                .iter()
                .find(|(tid, _)| *tid == selected.track_id)
                .map(|(_, sz)| *sz)
                .unwrap_or(0);
            samples = resolve_moof_samples(
                &mut reader,
                file_len,
                &moof_positions,
                selected.track_id,
                trex_default_size,
            )?;
        }

        Ok(Self {
            reader,
            track: Mp4VideoTrack {
                track_id: selected.track_id,
                codec,
                width: selected.width,
                height: selected.height,
                samples,
            },
            sample_idx: 0,
            path_label,
        })
    }

    /// Returns parsed metadata for the selected video track.
    #[must_use]
    pub fn track(&self) -> &Mp4VideoTrack {
        &self.track
    }

    /// Reads the next compressed video sample into memory, bounded by `max_bytes`.
    pub fn next_sample(&mut self, max_bytes: usize) -> Result<Option<Vec<u8>>> {
        let Some(&(offset, size)) = self.track.samples.get(self.sample_idx) else {
            return Ok(None);
        };
        let size_usize = usize::try_from(size)
            .map_err(|_| TermonetError::Video("MP4 sample size overflow".into()))?;
        if size_usize > max_bytes {
            return Err(TermonetError::Video(format!(
                "MP4 sample size ({size_usize} bytes) exceeds {max_bytes}-byte limit in {}",
                self.path_label
            )));
        }
        self.sample_idx += 1;
        self.reader.seek(SeekFrom::Start(offset))?;
        let mut buf = vec![0u8; size_usize];
        self.reader.read_exact(&mut buf)?;
        Ok(Some(buf))
    }
}

fn format_fourcc(code: [u8; 4]) -> String {
    code.iter()
        .map(|&b| {
            if b.is_ascii_graphic() || b == b' ' {
                char::from(b)
            } else {
                '?'
            }
        })
        .collect()
}

fn read_box_header<R: Read + Seek>(
    reader: &mut R,
    pos: u64,
    container_end: u64,
    depth: usize,
) -> Result<Option<BoxHeader>> {
    if depth > MAX_BOX_DEPTH {
        return Err(TermonetError::Video(
            "ISO-BMFF box nesting depth exceeds limit".into(),
        ));
    }
    if pos == container_end {
        return Ok(None);
    }
    if pos > container_end || container_end - pos < 8 {
        return Err(TermonetError::Video("Truncated ISO-BMFF box header".into()));
    }

    reader.seek(SeekFrom::Start(pos))?;
    let mut head = [0u8; 8];
    reader.read_exact(&mut head)?;
    let size32 = u32::from_be_bytes([head[0], head[1], head[2], head[3]]);
    let fourcc = [head[4], head[5], head[6], head[7]];

    let (header_len, total_size) = if size32 == 0 {
        (8u64, container_end - pos)
    } else if size32 == 1 {
        if container_end - pos < 16 {
            return Err(TermonetError::Video(
                "Truncated 64-bit ISO-BMFF largesize header".into(),
            ));
        }
        let mut ext = [0u8; 8];
        reader.read_exact(&mut ext)?;
        let largesize = u64::from_be_bytes(ext);
        if largesize < 16 {
            return Err(TermonetError::Video(
                "Invalid 64-bit ISO-BMFF box size (< 16)".into(),
            ));
        }
        (16u64, largesize)
    } else {
        if size32 < 8 {
            return Err(TermonetError::Video(format!(
                "Invalid ISO-BMFF box size ({size32} < 8)"
            )));
        }
        (8u64, u64::from(size32))
    };

    let end = pos
        .checked_add(total_size)
        .ok_or_else(|| TermonetError::Video("ISO-BMFF box offset overflow".into()))?;
    if end > container_end {
        return Err(TermonetError::Video(
            "ISO-BMFF box extends past parent container".into(),
        ));
    }

    Ok(Some(BoxHeader {
        fourcc,
        start: pos,
        payload_start: pos + header_len,
        end,
    }))
}

fn read_bounded_payload<R: Read + Seek>(reader: &mut R, hdr: BoxHeader) -> Result<Vec<u8>> {
    let len = hdr.end.saturating_sub(hdr.payload_start);
    let len_usize = usize::try_from(len)
        .ok()
        .filter(|&n| n <= MAX_METADATA_BOX_BYTES)
        .ok_or_else(|| {
            TermonetError::Video(format!(
                "ISO-BMFF metadata box '{}' ({len} bytes) exceeds size limit",
                format_fourcc(hdr.fourcc)
            ))
        })?;
    reader.seek(SeekFrom::Start(hdr.payload_start))?;
    let mut buf = vec![0u8; len_usize];
    reader.read_exact(&mut buf)?;
    Ok(buf)
}

fn parse_moov<R: Read + Seek>(
    reader: &mut R,
    start: u64,
    end: u64,
    depth: usize,
    tracks: &mut Vec<ParsedTrak>,
    trex_defaults: &mut Vec<(u32, u32)>,
) -> Result<()> {
    let mut pos = start;
    while let Some(hdr) = read_box_header(reader, pos, end, depth)? {
        match &hdr.fourcc {
            b"trak" if tracks.len() < 64 => {
                let mut trak = ParsedTrak::default();
                parse_trak(reader, hdr.payload_start, hdr.end, depth + 1, &mut trak)?;
                tracks.push(trak);
            }
            b"mvex" => {
                parse_mvex(reader, hdr.payload_start, hdr.end, depth + 1, trex_defaults)?;
            }
            _ => {}
        }
        pos = hdr.end;
    }
    Ok(())
}

fn parse_mvex<R: Read + Seek>(
    reader: &mut R,
    start: u64,
    end: u64,
    depth: usize,
    trex_defaults: &mut Vec<(u32, u32)>,
) -> Result<()> {
    let mut pos = start;
    while let Some(hdr) = read_box_header(reader, pos, end, depth)? {
        if &hdr.fourcc == b"trex" {
            let payload = read_bounded_payload(reader, hdr)?;
            if payload.len() >= 20 {
                let track_id = u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]);
                let default_sample_size =
                    u32::from_be_bytes([payload[16], payload[17], payload[18], payload[19]]);
                trex_defaults.push((track_id, default_sample_size));
            }
        }
        pos = hdr.end;
    }
    Ok(())
}

fn parse_trak<R: Read + Seek>(
    reader: &mut R,
    start: u64,
    end: u64,
    depth: usize,
    trak: &mut ParsedTrak,
) -> Result<()> {
    let mut pos = start;
    while let Some(hdr) = read_box_header(reader, pos, end, depth)? {
        match &hdr.fourcc {
            b"tkhd" => parse_tkhd(&read_bounded_payload(reader, hdr)?, trak),
            b"mdia" => parse_mdia(reader, hdr.payload_start, hdr.end, depth + 1, trak)?,
            _ => {}
        }
        pos = hdr.end;
    }
    Ok(())
}

fn parse_tkhd(data: &[u8], trak: &mut ParsedTrak) {
    let Some(&version) = data.first() else {
        return;
    };
    let (id_off, dim_off) = if version == 1 {
        (20usize, 88usize)
    } else {
        (12usize, 76usize)
    };
    if let Some(id_bytes) = data.get(id_off..id_off + 4) {
        trak.track_id = u32::from_be_bytes([id_bytes[0], id_bytes[1], id_bytes[2], id_bytes[3]]);
    }
    if let Some(dim_bytes) = data.get(dim_off..dim_off + 8) {
        let w = u16::from_be_bytes([dim_bytes[0], dim_bytes[1]]);
        let h = u16::from_be_bytes([dim_bytes[4], dim_bytes[5]]);
        if w > 0 && h > 0 {
            trak.width = Some(u32::from(w));
            trak.height = Some(u32::from(h));
        }
    }
}

fn parse_mdia<R: Read + Seek>(
    reader: &mut R,
    start: u64,
    end: u64,
    depth: usize,
    trak: &mut ParsedTrak,
) -> Result<()> {
    let mut pos = start;
    while let Some(hdr) = read_box_header(reader, pos, end, depth)? {
        match &hdr.fourcc {
            b"hdlr" => {
                let payload = read_bounded_payload(reader, hdr)?;
                if let Some(h) = payload.get(8..12) {
                    trak.handler = Some([h[0], h[1], h[2], h[3]]);
                }
            }
            b"minf" => parse_minf(reader, hdr.payload_start, hdr.end, depth + 1, trak)?,
            _ => {}
        }
        pos = hdr.end;
    }
    Ok(())
}

fn parse_minf<R: Read + Seek>(
    reader: &mut R,
    start: u64,
    end: u64,
    depth: usize,
    trak: &mut ParsedTrak,
) -> Result<()> {
    let mut pos = start;
    while let Some(hdr) = read_box_header(reader, pos, end, depth)? {
        if &hdr.fourcc == b"stbl" {
            parse_stbl(reader, hdr.payload_start, hdr.end, depth + 1, trak)?;
        }
        pos = hdr.end;
    }
    Ok(())
}

fn parse_stbl<R: Read + Seek>(
    reader: &mut R,
    start: u64,
    end: u64,
    depth: usize,
    trak: &mut ParsedTrak,
) -> Result<()> {
    let mut pos = start;
    while let Some(hdr) = read_box_header(reader, pos, end, depth)? {
        match &hdr.fourcc {
            b"stsd" => parse_stsd(&read_bounded_payload(reader, hdr)?, trak),
            b"stsc" => parse_stsc(&read_bounded_payload(reader, hdr)?, trak),
            b"stsz" => parse_stsz(&read_bounded_payload(reader, hdr)?, trak),
            b"stz2" => parse_stz2(&read_bounded_payload(reader, hdr)?, trak),
            b"stco" => parse_stco(&read_bounded_payload(reader, hdr)?, trak),
            b"co64" => parse_co64(&read_bounded_payload(reader, hdr)?, trak),
            _ => {}
        }
        pos = hdr.end;
    }
    Ok(())
}

fn read_u32_at(buf: &[u8], off: usize) -> Option<u32> {
    let s = buf.get(off..off + 4)?;
    Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_u64_at(buf: &[u8], off: usize) -> Option<u64> {
    let s = buf.get(off..off + 8)?;
    Some(u64::from_be_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

fn parse_stsd(data: &[u8], trak: &mut ParsedTrak) {
    let Some(entry_count) = read_u32_at(data, 4) else {
        return;
    };
    if entry_count == 0 {
        return;
    }
    let Some(entry_slice) = data.get(8..) else {
        return;
    };
    let Some(entry_size) = read_u32_at(entry_slice, 0).map(|s| s as usize) else {
        return;
    };
    if entry_size < 86 || entry_size > entry_slice.len() {
        return;
    }
    let fourcc = [
        entry_slice[4],
        entry_slice[5],
        entry_slice[6],
        entry_slice[7],
    ];
    let body = &entry_slice[8..entry_size];
    if body.len() >= 28 {
        let w = u16::from_be_bytes([body[24], body[25]]);
        let h = u16::from_be_bytes([body[26], body[27]]);
        if w > 0 && h > 0 {
            trak.width.get_or_insert(u32::from(w));
            trak.height.get_or_insert(u32::from(h));
        }
    }

    let mut avcc = None;
    let mut hvcc = None;
    let mut av1c = None;
    let mut pos = 78usize;
    while pos + 8 <= body.len() {
        let child_len =
            u32::from_be_bytes([body[pos], body[pos + 1], body[pos + 2], body[pos + 3]]) as usize;
        if child_len < 8
            || pos
                .checked_add(child_len)
                .is_none_or(|end| end > body.len())
        {
            break;
        }
        let child_cc = [body[pos + 4], body[pos + 5], body[pos + 6], body[pos + 7]];
        let child_payload = &body[pos + 8..pos + child_len];
        match &child_cc {
            b"avcC" => avcc = Some(child_payload.to_vec()),
            b"hvcC" => hvcc = Some(child_payload.to_vec()),
            b"av1C" => av1c = Some(extract_av1_config_obus(child_payload)),
            _ => {}
        }
        pos += child_len;
    }

    trak.codec = match &fourcc {
        b"avc1" | b"avc3" => avcc.map(|avcc| VideoCodec::H264 { avcc }),
        b"hvc1" | b"hev1" => hvcc.map(|hvcc| VideoCodec::Hevc { hvcc }),
        b"vp09" => Some(VideoCodec::Vp9),
        b"av01" => Some(VideoCodec::Av1 {
            config_obus: av1c.unwrap_or_default(),
        }),
        _ => {
            trak.unsupported_fourcc = Some(fourcc);
            None
        }
    };
}

fn parse_stsc(data: &[u8], trak: &mut ParsedTrak) {
    let Some(count) = read_u32_at(data, 4) else {
        return;
    };
    let capped = (count as usize).min(MAX_TABLE_ENTRIES);
    for idx in 0..capped {
        let off = 8 + idx * 12;
        let (Some(first_chunk), Some(samples_per_chunk)) =
            (read_u32_at(data, off), read_u32_at(data, off + 4))
        else {
            break;
        };
        trak.stsc.push(StscEntry {
            first_chunk,
            samples_per_chunk,
        });
    }
}

fn parse_stsz(data: &[u8], trak: &mut ParsedTrak) {
    let (Some(sample_size), Some(sample_count)) = (read_u32_at(data, 4), read_u32_at(data, 8))
    else {
        return;
    };
    trak.default_stsz_size = sample_size;
    trak.total_stsz_count = sample_count;
    if sample_size == 0 {
        let capped = (sample_count as usize).min(MAX_STBL_SAMPLES);
        for idx in 0..capped {
            let Some(sz) = read_u32_at(data, 12 + idx * 4) else {
                break;
            };
            trak.sample_sizes.push(sz);
        }
    }
}

fn parse_stz2(data: &[u8], trak: &mut ParsedTrak) {
    let (Some(field_size), Some(sample_count)) = (read_u32_at(data, 4), read_u32_at(data, 8))
    else {
        return;
    };
    let field_bits = field_size & 0xff;
    trak.default_stsz_size = 0;
    trak.total_stsz_count = sample_count;
    let capped = (sample_count as usize).min(MAX_STBL_SAMPLES);
    let table = data.get(12..).unwrap_or(&[]);
    for idx in 0..capped {
        let val = match field_bits {
            4 => table.get(idx / 2).map(|&b| {
                if idx % 2 == 0 {
                    u32::from(b >> 4)
                } else {
                    u32::from(b & 0x0f)
                }
            }),
            8 => table.get(idx).map(|&b| u32::from(b)),
            16 => table
                .get(idx * 2..idx * 2 + 2)
                .map(|s| u32::from(u16::from_be_bytes([s[0], s[1]]))),
            _ => None,
        };
        let Some(sz) = val else { break };
        trak.sample_sizes.push(sz);
    }
}

fn parse_stco(data: &[u8], trak: &mut ParsedTrak) {
    let Some(count) = read_u32_at(data, 4) else {
        return;
    };
    let capped = (count as usize).min(MAX_TABLE_ENTRIES);
    for idx in 0..capped {
        let Some(off) = read_u32_at(data, 8 + idx * 4) else {
            break;
        };
        trak.chunk_offsets.push(u64::from(off));
    }
}

fn parse_co64(data: &[u8], trak: &mut ParsedTrak) {
    let Some(count) = read_u32_at(data, 4) else {
        return;
    };
    let capped = (count as usize).min(MAX_TABLE_ENTRIES);
    for idx in 0..capped {
        let Some(off) = read_u64_at(data, 8 + idx * 8) else {
            break;
        };
        trak.chunk_offsets.push(off);
    }
}

fn resolve_stbl_samples(trak: &ParsedTrak) -> Result<Vec<(u64, u32)>> {
    if trak.chunk_offsets.is_empty() || trak.total_stsz_count == 0 {
        return Ok(Vec::new());
    }
    let mut out = Vec::with_capacity((trak.total_stsz_count as usize).min(MAX_STBL_SAMPLES));
    let mut sample_idx = 0usize;
    let total_needed = (trak.total_stsz_count as usize).min(MAX_STBL_SAMPLES);

    for (chunk_zero_idx, &chunk_offset) in trak.chunk_offsets.iter().enumerate() {
        if sample_idx >= total_needed {
            break;
        }
        let chunk_one_based = (chunk_zero_idx + 1) as u32;
        let samples_in_chunk = trak
            .stsc
            .iter()
            .rev()
            .find(|e| e.first_chunk <= chunk_one_based)
            .map(|e| e.samples_per_chunk)
            .unwrap_or(1);

        let mut cursor = chunk_offset;
        for _ in 0..samples_in_chunk {
            if sample_idx >= total_needed {
                break;
            }
            let sz = if trak.default_stsz_size > 0 {
                trak.default_stsz_size
            } else {
                *trak.sample_sizes.get(sample_idx).ok_or_else(|| {
                    TermonetError::Video("Truncated stsz sample table in MP4".into())
                })?
            };
            out.push((cursor, sz));
            cursor = cursor
                .checked_add(u64::from(sz))
                .ok_or_else(|| TermonetError::Video("MP4 sample offset overflow".into()))?;
            sample_idx += 1;
        }
    }

    Ok(out)
}

fn resolve_moof_samples<R: Read + Seek>(
    reader: &mut R,
    file_len: u64,
    moof_positions: &[u64],
    target_track_id: u32,
    trex_default_size: u32,
) -> Result<Vec<(u64, u32)>> {
    let mut out = Vec::new();
    for &moof_pos in moof_positions {
        if out.len() >= MAX_STBL_SAMPLES {
            break;
        }
        let Some(moof_hdr) = read_box_header(reader, moof_pos, file_len, 0)? else {
            continue;
        };
        let mut pos = moof_hdr.payload_start;
        while let Some(hdr) = read_box_header(reader, pos, moof_hdr.end, 1)? {
            if &hdr.fourcc == b"traf" {
                parse_traf(
                    reader,
                    moof_hdr.start,
                    hdr.payload_start,
                    hdr.end,
                    target_track_id,
                    trex_default_size,
                    &mut out,
                )?;
                if out.len() >= MAX_STBL_SAMPLES {
                    break;
                }
            }
            pos = hdr.end;
        }
    }
    Ok(out)
}

fn parse_traf<R: Read + Seek>(
    reader: &mut R,
    moof_start: u64,
    start: u64,
    end: u64,
    target_track_id: u32,
    trex_default_size: u32,
    out: &mut Vec<(u64, u32)>,
) -> Result<()> {
    let mut matched_track = false;
    let mut base_data_offset = moof_start;
    let mut tfhd_default_size: Option<u32> = None;
    let mut truns: Vec<Vec<u8>> = Vec::new();

    let mut pos = start;
    while let Some(hdr) = read_box_header(reader, pos, end, 2)? {
        match &hdr.fourcc {
            b"tfhd" => {
                let data = read_bounded_payload(reader, hdr)?;
                if data.len() < 8 {
                    return Ok(());
                }
                let flags = u32::from_be_bytes([0, data[1], data[2], data[3]]);
                let track_id = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
                if track_id != target_track_id {
                    return Ok(());
                }
                matched_track = true;
                let mut cur = 8usize;
                if flags & 0x00_0001 != 0 {
                    if let Some(bdo) = read_u64_at(&data, cur) {
                        base_data_offset = bdo;
                    }
                    cur += 8;
                } else if flags & 0x02_0000 != 0 {
                    base_data_offset = moof_start;
                }
                if flags & 0x00_0002 != 0 {
                    cur += 4;
                }
                if flags & 0x00_0008 != 0 {
                    cur += 4;
                }
                if flags & 0x00_0010 != 0 {
                    tfhd_default_size = read_u32_at(&data, cur);
                }
            }
            b"trun" => {
                truns.push(read_bounded_payload(reader, hdr)?);
            }
            _ => {}
        }
        pos = hdr.end;
    }

    if !matched_track {
        return Ok(());
    }

    let fallback_size = tfhd_default_size.unwrap_or(trex_default_size);
    let mut running_offset = base_data_offset;

    for data in truns {
        if data.len() < 8 {
            continue;
        }
        let flags = u32::from_be_bytes([0, data[1], data[2], data[3]]);
        let sample_count = read_u32_at(&data, 4).unwrap_or(0);
        let mut cur = 8usize;

        if flags & 0x00_0001 != 0 {
            let Some(off_bytes) = data.get(cur..cur + 4) else {
                break;
            };
            let rel = i32::from_be_bytes([off_bytes[0], off_bytes[1], off_bytes[2], off_bytes[3]]);
            let abs = i128::from(base_data_offset) + i128::from(rel);
            running_offset = u64::try_from(abs).map_err(|_| {
                TermonetError::Video("Fragmented MP4 trun data_offset underflow/overflow".into())
            })?;
            cur += 4;
        }
        if flags & 0x00_0004 != 0 {
            cur += 4;
        }

        for _ in 0..sample_count {
            if out.len() >= MAX_STBL_SAMPLES {
                break;
            }
            if flags & 0x00_0100 != 0 {
                cur += 4;
            }
            let sz = if flags & 0x00_0200 != 0 {
                let Some(s) = read_u32_at(&data, cur) else {
                    break;
                };
                cur += 4;
                s
            } else {
                fallback_size
            };
            if flags & 0x00_0400 != 0 {
                cur += 4;
            }
            if flags & 0x00_0800 != 0 {
                cur += 4;
            }
            out.push((running_offset, sz));
            running_offset = running_offset.checked_add(u64::from(sz)).ok_or_else(|| {
                TermonetError::Video("Fragmented MP4 sample offset overflow".into())
            })?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::path::Path;

    fn make_box(fourcc: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let len = (8 + payload.len()) as u32;
        let mut out = Vec::with_capacity(8 + payload.len());
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(fourcc);
        out.extend_from_slice(payload);
        out
    }

    fn make_full_box(fourcc: &[u8; 4], version: u8, flags: u32, payload: &[u8]) -> Vec<u8> {
        let mut body = Vec::with_capacity(4 + payload.len());
        body.push(version);
        body.extend_from_slice(&flags.to_be_bytes()[1..4]);
        body.extend_from_slice(payload);
        make_box(fourcc, &body)
    }

    fn make_visual_sample_entry(fourcc: &[u8; 4], w: u16, h: u16, child_box: &[u8]) -> Vec<u8> {
        let mut body = vec![0u8; 78];
        body[6..8].copy_from_slice(&1u16.to_be_bytes()); // data_reference_index = 1
        body[24..26].copy_from_slice(&w.to_be_bytes());
        body[26..28].copy_from_slice(&h.to_be_bytes());
        body[74..76].copy_from_slice(&24u16.to_be_bytes()); // depth
        body[76..78].copy_from_slice(&(-1i16).to_be_bytes());
        body.extend_from_slice(child_box);
        make_box(fourcc, &body)
    }

    fn make_hdlr_vide() -> Vec<u8> {
        let mut body = vec![0u8; 24];
        body[4..8].copy_from_slice(b"vide");
        make_full_box(b"hdlr", 0, 0, &body)
    }

    fn make_tkhd(w: u16, h: u16) -> Vec<u8> {
        let mut body = vec![0u8; 80];
        body[8..12].copy_from_slice(&1u32.to_be_bytes()); // track_id = 1
        body[72..74].copy_from_slice(&w.to_be_bytes());
        body[76..78].copy_from_slice(&h.to_be_bytes());
        make_full_box(b"tkhd", 0, 3, &body)
    }

    fn build_classic_mp4(
        codec_fourcc: &[u8; 4],
        config_box: &[u8],
        sample_payload: &[u8],
        use_co64: bool,
        use_largesize_mdat: bool,
    ) -> Vec<u8> {
        let ftyp = make_box(b"ftyp", b"isom\x00\x00\x02\x00isom");
        let entry = make_visual_sample_entry(codec_fourcc, 128, 72, config_box);
        let mut stsd_body = Vec::new();
        stsd_body.extend_from_slice(&1u32.to_be_bytes());
        stsd_body.extend_from_slice(&entry);
        let stsd = make_full_box(b"stsd", 0, 0, &stsd_body);

        let mut stsc_body = Vec::new();
        stsc_body.extend_from_slice(&1u32.to_be_bytes());
        stsc_body.extend_from_slice(&1u32.to_be_bytes()); // first_chunk
        stsc_body.extend_from_slice(&1u32.to_be_bytes()); // samples_per_chunk
        stsc_body.extend_from_slice(&1u32.to_be_bytes()); // sdi
        let stsc = make_full_box(b"stsc", 0, 0, &stsc_body);

        let mut stsz_body = Vec::new();
        stsz_body.extend_from_slice(&(sample_payload.len() as u32).to_be_bytes());
        stsz_body.extend_from_slice(&1u32.to_be_bytes()); // sample_count = 1
        let stsz = make_full_box(b"stsz", 0, 0, &stsz_body);

        let make_moov_with_offset = |chunk_off: u64| {
            let chunk_box = if use_co64 {
                let mut b = Vec::new();
                b.extend_from_slice(&1u32.to_be_bytes());
                b.extend_from_slice(&chunk_off.to_be_bytes());
                make_full_box(b"co64", 0, 0, &b)
            } else {
                let mut b = Vec::new();
                b.extend_from_slice(&1u32.to_be_bytes());
                b.extend_from_slice(&(chunk_off as u32).to_be_bytes());
                make_full_box(b"stco", 0, 0, &b)
            };
            let mut stbl_body = Vec::new();
            stbl_body.extend_from_slice(&stsd);
            stbl_body.extend_from_slice(&stsc);
            stbl_body.extend_from_slice(&stsz);
            stbl_body.extend_from_slice(&chunk_box);
            let stbl = make_box(b"stbl", &stbl_body);
            let minf = make_box(b"minf", &stbl);
            let mut mdia_body = make_hdlr_vide();
            mdia_body.extend_from_slice(&minf);
            let mdia = make_box(b"mdia", &mdia_body);
            let mut trak_body = make_tkhd(128, 72);
            trak_body.extend_from_slice(&mdia);
            let trak = make_box(b"trak", &trak_body);
            make_box(b"moov", &trak)
        };

        let placeholder_moov = make_moov_with_offset(0);
        let mdat_header_len = if use_largesize_mdat { 16 } else { 8 };
        let sample_offset = (ftyp.len() + placeholder_moov.len() + mdat_header_len) as u64;
        let moov = make_moov_with_offset(sample_offset);

        let mut out = Vec::new();
        out.extend_from_slice(&ftyp);
        out.extend_from_slice(&moov);
        if use_largesize_mdat {
            out.extend_from_slice(&1u32.to_be_bytes());
            out.extend_from_slice(b"mdat");
            out.extend_from_slice(&((16 + sample_payload.len()) as u64).to_be_bytes());
            out.extend_from_slice(sample_payload);
        } else {
            out.extend_from_slice(&make_box(b"mdat", sample_payload));
        }
        out
    }

    #[test]
    fn test_mp4_parses_avc1_avc3_hvc1_hev1_vp09_av01_extradata_and_stco_samples() {
        let cases: [(&[u8; 4], Vec<u8>); 6] = [
            (b"avc1", make_box(b"avcC", b"\x01\x42\x00\x1e")),
            (b"avc3", make_box(b"avcC", b"\x01\x64\x00\x1f")),
            (b"hvc1", make_box(b"hvcC", b"\x01\x01\x60\x00")),
            (b"hev1", make_box(b"hvcC", b"\x01\x02\x60\x00")),
            (b"vp09", make_full_box(b"vpcC", 1, 0, b"\x00\x08\x00\x00")),
            (b"av01", make_box(b"av1C", b"\x81\x04\x0c\x00\x0a\x0b")),
        ];
        let payload = b"\x00\x00\x00\x04TEST";
        for (fourcc, cfg) in cases {
            let bytes = build_classic_mp4(fourcc, &cfg, payload, false, false);
            let len = bytes.len() as u64;
            let mut demuxer =
                Mp4Demuxer::open(Cursor::new(bytes), len, Path::new("test.mp4")).unwrap();
            assert_eq!(demuxer.track().width, Some(128));
            assert_eq!(demuxer.track().height, Some(72));
            match (fourcc, &demuxer.track().codec) {
                (b"avc1", VideoCodec::H264 { avcc }) => assert_eq!(avcc, b"\x01\x42\x00\x1e"),
                (b"avc3", VideoCodec::H264 { avcc }) => assert_eq!(avcc, b"\x01\x64\x00\x1f"),
                (b"hvc1", VideoCodec::Hevc { hvcc }) => assert_eq!(hvcc, b"\x01\x01\x60\x00"),
                (b"hev1", VideoCodec::Hevc { hvcc }) => assert_eq!(hvcc, b"\x01\x02\x60\x00"),
                (b"vp09", VideoCodec::Vp9) => {}
                (b"av01", VideoCodec::Av1 { config_obus }) => assert_eq!(config_obus, b"\x0a\x0b"),
                other => panic!("unexpected codec mapping: {other:?}"),
            }
            let s1 = demuxer.next_sample(1024).unwrap().unwrap();
            assert_eq!(s1, payload);
            assert!(demuxer.next_sample(1024).unwrap().is_none());
        }
    }

    #[test]
    fn test_mp4_parses_64bit_largesize_box_and_co64_chunk_offsets() {
        let cfg = make_box(b"avcC", b"\x01\x42\x00\x1e");
        let payload = b"CO64_SAMPLE_DATA";
        let bytes = build_classic_mp4(b"avc1", &cfg, payload, true, true);
        let len = bytes.len() as u64;
        let mut demuxer =
            Mp4Demuxer::open(Cursor::new(bytes), len, Path::new("large.mp4")).unwrap();
        let s1 = demuxer.next_sample(1024).unwrap().unwrap();
        assert_eq!(s1, payload);
    }

    #[test]
    fn test_mp4_parses_fragmented_moof_tfhd_trun_with_data_offset_and_defaults() {
        let ftyp = make_box(b"ftyp", b"iso5\x00\x00\x02\x00iso5");
        let cfg = make_box(b"avcC", b"\x01\x64\x00\x1f");
        let entry = make_visual_sample_entry(b"avc1", 64, 64, &cfg);
        let mut stsd_body = Vec::new();
        stsd_body.extend_from_slice(&1u32.to_be_bytes());
        stsd_body.extend_from_slice(&entry);
        let stsd = make_full_box(b"stsd", 0, 0, &stsd_body);
        let empty_tbl = make_full_box(b"stco", 0, 0, &0u32.to_be_bytes());
        let mut stbl_body = stsd;
        stbl_body.extend_from_slice(&empty_tbl);
        let stbl = make_box(b"stbl", &stbl_body);
        let minf = make_box(b"minf", &stbl);
        let mut mdia_body = make_hdlr_vide();
        mdia_body.extend_from_slice(&minf);
        let mdia = make_box(b"mdia", &mdia_body);
        let mut trak_body = make_tkhd(64, 64);
        trak_body.extend_from_slice(&mdia);
        let trak = make_box(b"trak", &trak_body);

        let mut trex_body = Vec::new();
        trex_body.extend_from_slice(&1u32.to_be_bytes());
        trex_body.extend_from_slice(&1u32.to_be_bytes());
        trex_body.extend_from_slice(&1000u32.to_be_bytes());
        trex_body.extend_from_slice(&6u32.to_be_bytes());
        trex_body.extend_from_slice(&0u32.to_be_bytes());
        let mvex = make_box(b"mvex", &make_full_box(b"trex", 0, 0, &trex_body));
        let mut moov_body = trak;
        moov_body.extend_from_slice(&mvex);
        let moov = make_box(b"moov", &moov_body);

        // Case A: default-base-is-moof (0x020000) + tfhd default-sample-size-present (0x10)
        // + trun data-offset-present (0x01) relative to moof start, no per-sample sizes!
        let sample_a = b"FRAG_A12";
        let mut tfhd_a_body = Vec::new();
        tfhd_a_body.extend_from_slice(&1u32.to_be_bytes());
        tfhd_a_body.extend_from_slice(&(sample_a.len() as u32).to_be_bytes());
        let tfhd_a = make_full_box(b"tfhd", 0, 0x02_0010, &tfhd_a_body);

        let build_moof_a = |data_off: i32| {
            let mut trun_body = Vec::new();
            trun_body.extend_from_slice(&1u32.to_be_bytes());
            trun_body.extend_from_slice(&data_off.to_be_bytes());
            let trun = make_full_box(b"trun", 0, 0x00_0001, &trun_body);
            let mut traf_body = tfhd_a.clone();
            traf_body.extend_from_slice(&trun);
            make_box(b"traf", &traf_body)
        };
        let placeholder_moof = make_box(b"moof", &build_moof_a(0));
        let data_offset_a = (placeholder_moof.len() + 8) as i32;
        let moof_a = make_box(b"moof", &build_moof_a(data_offset_a));
        let mdat_a = make_box(b"mdat", sample_a);

        let mut bytes_a = Vec::new();
        bytes_a.extend_from_slice(&ftyp);
        bytes_a.extend_from_slice(&moov);
        bytes_a.extend_from_slice(&moof_a);
        bytes_a.extend_from_slice(&mdat_a);

        let len_a = bytes_a.len() as u64;
        let mut dmx_a =
            Mp4Demuxer::open(Cursor::new(bytes_a), len_a, Path::new("frag_a.mp4")).unwrap();
        assert_eq!(dmx_a.next_sample(1024).unwrap().unwrap(), sample_a);

        // Case B: tfhd base-data-offset-present (0x000001) + trex default_sample_size (6 bytes)
        // + trun sample-size-present (0x000200) overriding trex.
        let sample_b = b"FRAG_B_99";
        let prefix_len = ftyp.len() + moov.len();
        let build_moof_b = |base_off: u64| {
            let mut tfhd_b_body = Vec::new();
            tfhd_b_body.extend_from_slice(&1u32.to_be_bytes());
            tfhd_b_body.extend_from_slice(&base_off.to_be_bytes());
            let tfhd_b = make_full_box(b"tfhd", 0, 0x00_0001, &tfhd_b_body);
            let mut trun_b_body = Vec::new();
            trun_b_body.extend_from_slice(&1u32.to_be_bytes());
            trun_b_body.extend_from_slice(&(sample_b.len() as u32).to_be_bytes());
            let trun_b = make_full_box(b"trun", 0, 0x00_0200, &trun_b_body);
            let mut traf_b = tfhd_b;
            traf_b.extend_from_slice(&trun_b);
            make_box(b"traf", &traf_b)
        };
        let placeholder_moof_b = make_box(b"moof", &build_moof_b(0));
        let mdat_b_payload_off = (prefix_len + placeholder_moof_b.len() + 8) as u64;
        let moof_b = make_box(b"moof", &build_moof_b(mdat_b_payload_off));
        let mdat_b = make_box(b"mdat", sample_b);

        let mut bytes_b = Vec::new();
        bytes_b.extend_from_slice(&ftyp);
        bytes_b.extend_from_slice(&moov);
        bytes_b.extend_from_slice(&moof_b);
        bytes_b.extend_from_slice(&mdat_b);

        let len_b = bytes_b.len() as u64;
        let mut dmx_b =
            Mp4Demuxer::open(Cursor::new(bytes_b), len_b, Path::new("frag_b.mp4")).unwrap();
        assert_eq!(dmx_b.next_sample(1024).unwrap().unwrap(), sample_b);
    }

    #[test]
    fn test_mp4_rejects_unsupported_codec_with_fourcc_name() {
        let bytes = build_classic_mp4(b"mp4v", &[], b"1234", false, false);
        let len = bytes.len() as u64;
        let err = Mp4Demuxer::open(Cursor::new(bytes), len, Path::new("legacy.mp4")).unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("mp4v"),
            "Expected unsupported codec FourCC in error, got: {msg}"
        );
    }

    #[test]
    fn test_mp4_rejects_malformed_box_sizes_zero_overflow_and_deep_nesting() {
        let bad_small = b"\x00\x00\x00\x04ftyp";
        assert!(
            Mp4Demuxer::open(
                Cursor::new(bad_small),
                bad_small.len() as u64,
                Path::new("bad.mp4")
            )
            .is_err()
        );

        let mut bad_large = Vec::new();
        bad_large.extend_from_slice(&1u32.to_be_bytes());
        bad_large.extend_from_slice(b"moov");
        bad_large.extend_from_slice(&u64::MAX.to_be_bytes());
        assert!(
            Mp4Demuxer::open(
                Cursor::new(&bad_large),
                bad_large.len() as u64,
                Path::new("bad_large.mp4")
            )
            .is_err()
        );

        let mut nested = make_box(b"free", b"");
        for _ in 0..20 {
            nested = make_box(b"moov", &nested);
        }
        assert!(
            Mp4Demuxer::open(
                Cursor::new(&nested),
                nested.len() as u64,
                Path::new("deep.mp4")
            )
            .is_err()
        );
    }
}
