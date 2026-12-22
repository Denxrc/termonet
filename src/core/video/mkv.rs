//! Streaming Matroska / WebM (`matroska-demuxer`) container demuxer.

use std::io::{BufReader, Read, Seek};
use std::path::Path;

use matroska_demuxer::{Frame, MatroskaFile, TrackType};

use crate::core::image::{MAX_IMAGE_ALLOC_BYTES, MAX_IMAGE_DIMENSION};
use crate::core::video::mp4::{VideoCodec, extract_av1_config_obus};
use crate::error::{Result, TermonetError};

const MAX_SKIPPED_NON_VIDEO_FRAMES: usize = 4096;

/// Demuxed metadata for the selected Matroska / WebM video track.
#[derive(Debug, Clone)]
pub(crate) struct MkvVideoTrack {
    pub codec: VideoCodec,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// Streaming Matroska / WebM demuxer skipping non-video tracks.
pub(crate) struct MkvDemuxer<R: Read + Seek> {
    file: MatroskaFile<BufReader<R>>,
    track_number: u64,
    track: MkvVideoTrack,
    path_label: String,
    frame_buf: Frame,
}

impl<R: Read + Seek> MkvDemuxer<R> {
    /// Opens a Matroska / WebM stream, validates the first video track, and enforces dimension limits.
    pub fn open(reader: R, path: &Path) -> Result<Self> {
        let path_label = path.display().to_string();
        let file = MatroskaFile::open(BufReader::new(reader)).map_err(|err| {
            TermonetError::Video(format!(
                "Failed to parse Matroska/WebM container '{path_label}': {err}"
            ))
        })?;

        let video_entry = file
            .tracks()
            .iter()
            .find(|t| t.track_type() == TrackType::Video)
            .ok_or_else(|| {
                TermonetError::Video(format!(
                    "No video track found in Matroska/WebM file '{path_label}'"
                ))
            })?;

        let track_number = video_entry.track_number().get();
        let (width, height) = if let Some(video) = video_entry.video() {
            let w = u32::try_from(video.pixel_width().get()).map_err(|_| {
                TermonetError::Video(format!(
                    "Video width exceeds 32-bit range in '{path_label}'"
                ))
            })?;
            let h = u32::try_from(video.pixel_height().get()).map_err(|_| {
                TermonetError::Video(format!(
                    "Video height exceeds 32-bit range in '{path_label}'"
                ))
            })?;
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
            (Some(w), Some(h))
        } else {
            (None, None)
        };

        let codec_id = video_entry.codec_id();
        let priv_bytes = video_entry.codec_private().unwrap_or(&[]);
        let codec = match codec_id {
            "V_MPEG4/ISO/AVC" => VideoCodec::H264 {
                avcc: priv_bytes.to_vec(),
            },
            "V_MPEGH/ISO/HEVC" => VideoCodec::Hevc {
                hvcc: priv_bytes.to_vec(),
            },
            "V_VP9" => VideoCodec::Vp9,
            "V_AV1" => VideoCodec::Av1 {
                config_obus: extract_av1_config_obus(priv_bytes),
            },
            other => {
                return Err(TermonetError::Video(format!(
                    "Unsupported Matroska/WebM video codec '{other}' in '{path_label}'"
                )));
            }
        };

        Ok(Self {
            file,
            track_number,
            track: MkvVideoTrack {
                codec,
                width,
                height,
            },
            path_label,
            frame_buf: Frame::default(),
        })
    }

    /// Returns metadata for the selected video track.
    pub fn track(&self) -> &MkvVideoTrack {
        &self.track
    }

    /// Reads the next compressed packet for the selected video track, up to `max_packet_bytes`.
    pub fn next_video_packet(&mut self, max_packet_bytes: usize) -> Result<Option<Vec<u8>>> {
        let mut skipped = 0usize;
        loop {
            let has_frame = self.file.next_frame(&mut self.frame_buf).map_err(|err| {
                TermonetError::Video(format!(
                    "Failed reading Matroska/WebM packet in '{}': {err}",
                    self.path_label
                ))
            })?;
            if !has_frame {
                return Ok(None);
            }
            if self.frame_buf.track != self.track_number {
                skipped += 1;
                if skipped > MAX_SKIPPED_NON_VIDEO_FRAMES {
                    return Err(TermonetError::Video(format!(
                        "Exceeded non-video packet scan limit ({MAX_SKIPPED_NON_VIDEO_FRAMES}) in '{}'",
                        self.path_label
                    )));
                }
                continue;
            }
            if self.frame_buf.data.len() > max_packet_bytes {
                return Err(TermonetError::Video(format!(
                    "Video packet size ({} bytes) exceeds {max_packet_bytes}-byte limit in '{}'",
                    self.frame_buf.data.len(),
                    self.path_label
                )));
            }
            return Ok(Some(std::mem::take(&mut self.frame_buf.data)));
        }
    }
}

#[cfg(test)]
#[path = "mkv_test.rs"]
mod tests;
