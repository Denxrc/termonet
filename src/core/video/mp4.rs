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
        let mut moov_seen = false;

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
                    moov_seen = true;
                    // Stop scanning trailing mdat/free boxes once a video track has stbl samples.
                    if parsed_tracks.iter().any(|t| {
                        t.handler == Some(*b"vide")
                            && t.total_stsz_count > 0
                            && !t.chunk_offsets.is_empty()
                    }) {
                        break;
                    }
                }
                b"moof" if moof_positions.len() < 16 => {
                    moof_positions.push(hdr.start);
                    if moov_seen && moof_positions.len() >= 16 {
                        break;
                    }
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
            b"stsc" => parse_stsc_stream(reader, hdr, trak)?,
            b"stsz" => parse_stsz_stream(reader, hdr, trak)?,
            b"stz2" => parse_stz2_stream(reader, hdr, trak)?,
            b"stco" => parse_stco_stream(reader, hdr, trak)?,
            b"co64" => parse_co64_stream(reader, hdr, trak)?,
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

fn read_exact_bounded<R: Read + Seek>(reader: &mut R, offset: u64, len: usize) -> Result<Vec<u8>> {
    reader.seek(SeekFrom::Start(offset))?;
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    Ok(buf)
}

fn parse_stsc_stream<R: Read + Seek>(
    reader: &mut R,
    hdr: BoxHeader,
    trak: &mut ParsedTrak,
) -> Result<()> {
    let payload_len = hdr.end.saturating_sub(hdr.payload_start);
    if payload_len < 8 {
        return Ok(());
    }
    let head = read_exact_bounded(reader, hdr.payload_start, 8)?;
    let Some(count) = read_u32_at(&head, 4) else {
        return Ok(());
    };
    let max_by_len = ((payload_len - 8) / 12) as usize;
    let capped = (count as usize).min(MAX_TABLE_ENTRIES).min(max_by_len);
    if capped == 0 {
        return Ok(());
    }
    let table = read_exact_bounded(reader, hdr.payload_start + 8, capped * 12)?;
    trak.stsc.reserve(capped);
    for idx in 0..capped {
        let off = idx * 12;
        if let (Some(first_chunk), Some(samples_per_chunk)) =
            (read_u32_at(&table, off), read_u32_at(&table, off + 4))
        {
            trak.stsc.push(StscEntry {
                first_chunk,
                samples_per_chunk,
            });
        }
    }
    Ok(())
}

fn parse_stsz_stream<R: Read + Seek>(
    reader: &mut R,
    hdr: BoxHeader,
    trak: &mut ParsedTrak,
) -> Result<()> {
    let payload_len = hdr.end.saturating_sub(hdr.payload_start);
    if payload_len < 12 {
        return Ok(());
    }
    let head = read_exact_bounded(reader, hdr.payload_start, 12)?;
    let (Some(sample_size), Some(sample_count)) = (read_u32_at(&head, 4), read_u32_at(&head, 8))
    else {
        return Ok(());
    };
    trak.default_stsz_size = sample_size;
    trak.total_stsz_count = sample_count;
    if sample_size == 0 {
        let max_by_len = ((payload_len - 12) / 4) as usize;
        let capped = (sample_count as usize)
            .min(MAX_STBL_SAMPLES)
            .min(max_by_len);
        if capped == 0 {
            return Ok(());
        }
        let table = read_exact_bounded(reader, hdr.payload_start + 12, capped * 4)?;
        trak.sample_sizes.reserve(capped);
        for idx in 0..capped {
            if let Some(sz) = read_u32_at(&table, idx * 4) {
                trak.sample_sizes.push(sz);
            }
        }
    }
    Ok(())
}

fn parse_stz2_stream<R: Read + Seek>(
    reader: &mut R,
    hdr: BoxHeader,
    trak: &mut ParsedTrak,
) -> Result<()> {
    let payload_len = hdr.end.saturating_sub(hdr.payload_start);
    if payload_len < 12 {
        return Ok(());
    }
    let head = read_exact_bounded(reader, hdr.payload_start, 12)?;
    let (Some(field_size), Some(sample_count)) = (read_u32_at(&head, 4), read_u32_at(&head, 8))
    else {
        return Ok(());
    };
    let field_bits = field_size & 0xff;
    trak.default_stsz_size = 0;
    trak.total_stsz_count = sample_count;
    let capped = (sample_count as usize).min(MAX_STBL_SAMPLES);
    let remaining = (payload_len - 12) as usize;
    let needed_bytes = match field_bits {
        4 => capped.div_ceil(2),
        8 => capped,
        16 => capped * 2,
        _ => return Ok(()),
    }
    .min(remaining);
    if needed_bytes == 0 {
        return Ok(());
    }
    let table = read_exact_bounded(reader, hdr.payload_start + 12, needed_bytes)?;
    trak.sample_sizes.reserve(capped);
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
    Ok(())
}

fn parse_stco_stream<R: Read + Seek>(
    reader: &mut R,
    hdr: BoxHeader,
    trak: &mut ParsedTrak,
) -> Result<()> {
    let payload_len = hdr.end.saturating_sub(hdr.payload_start);
    if payload_len < 8 {
        return Ok(());
    }
    let head = read_exact_bounded(reader, hdr.payload_start, 8)?;
    let Some(count) = read_u32_at(&head, 4) else {
        return Ok(());
    };
    let max_by_len = ((payload_len - 8) / 4) as usize;
    let capped = (count as usize).min(MAX_STBL_SAMPLES).min(max_by_len);
    if capped == 0 {
        return Ok(());
    }
    let table = read_exact_bounded(reader, hdr.payload_start + 8, capped * 4)?;
    trak.chunk_offsets.reserve(capped);
    for idx in 0..capped {
        if let Some(off) = read_u32_at(&table, idx * 4) {
            trak.chunk_offsets.push(u64::from(off));
        }
    }
    Ok(())
}

fn parse_co64_stream<R: Read + Seek>(
    reader: &mut R,
    hdr: BoxHeader,
    trak: &mut ParsedTrak,
) -> Result<()> {
    let payload_len = hdr.end.saturating_sub(hdr.payload_start);
    if payload_len < 8 {
        return Ok(());
    }
    let head = read_exact_bounded(reader, hdr.payload_start, 8)?;
    let Some(count) = read_u32_at(&head, 4) else {
        return Ok(());
    };
    let max_by_len = ((payload_len - 8) / 8) as usize;
    let capped = (count as usize).min(MAX_STBL_SAMPLES).min(max_by_len);
    if capped == 0 {
        return Ok(());
    }
    let table = read_exact_bounded(reader, hdr.payload_start + 8, capped * 8)?;
    trak.chunk_offsets.reserve(capped);
    for idx in 0..capped {
        if let Some(off) = read_u64_at(&table, idx * 8) {
            trak.chunk_offsets.push(off);
        }
    }
    Ok(())
}

fn resolve_stbl_samples(trak: &ParsedTrak) -> Result<Vec<(u64, u32)>> {
    if trak.chunk_offsets.is_empty() || trak.total_stsz_count == 0 {
        return Ok(Vec::new());
    }
    let mut out = Vec::with_capacity((trak.total_stsz_count as usize).min(MAX_STBL_SAMPLES));
    let mut sample_idx = 0usize;
    let total_needed = (trak.total_stsz_count as usize).min(MAX_STBL_SAMPLES);
    let stsc_sorted = trak
        .stsc
        .windows(2)
        .all(|w| w[0].first_chunk <= w[1].first_chunk);

    for (chunk_zero_idx, &chunk_offset) in trak.chunk_offsets.iter().enumerate() {
        if sample_idx >= total_needed {
            break;
        }
        let chunk_one_based = (chunk_zero_idx + 1) as u32;
        let samples_in_chunk = if stsc_sorted {
            let idx = trak
                .stsc
                .partition_point(|e| e.first_chunk <= chunk_one_based);
            if idx > 0 {
                trak.stsc[idx - 1].samples_per_chunk
            } else {
                1
            }
        } else {
            trak.stsc
                .iter()
                .rev()
                .find(|e| e.first_chunk <= chunk_one_based)
                .map(|e| e.samples_per_chunk)
                .unwrap_or(1)
        };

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
#[path = "mp4_test.rs"]
mod tests;
