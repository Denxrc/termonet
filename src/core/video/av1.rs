//! Isolated RAII wrapper around upstream `rav1d` (`rlib`) for AV1 first-frame decoding.

use std::io::{Error as IoError, ErrorKind};
use std::mem::MaybeUninit;
use std::ptr::NonNull;

use image::RgbImage;
use rav1d::include::dav1d::data::Dav1dData;
use rav1d::include::dav1d::dav1d::{Dav1dContext, Dav1dLogger, Dav1dSettings};
use rav1d::include::dav1d::headers::{
    DAV1D_PIXEL_LAYOUT_I400, DAV1D_PIXEL_LAYOUT_I420, DAV1D_PIXEL_LAYOUT_I422,
    DAV1D_PIXEL_LAYOUT_I444,
};
use rav1d::include::dav1d::picture::Dav1dPicture;
use rav1d::src::lib::{
    dav1d_close, dav1d_data_create, dav1d_data_unref, dav1d_default_settings, dav1d_get_picture,
    dav1d_open, dav1d_picture_unref, dav1d_send_data,
};

use crate::core::image::MAX_IMAGE_ALLOC_BYTES;
use crate::core::video::MAX_VIDEO_PACKET_BYTES;
use crate::core::video::yuv::{
    ChromaSubsampling, ColorMatrix, YuvFrameSpec, yuv_to_rgb_downsampled, yuv_to_rgb_image,
};
use crate::error::{Result, TermonetError};

const _: () = assert!(MAX_IMAGE_ALLOC_BYTES / 3 <= u32::MAX as u64);
/// Maximum AV1 luma pixel count allowed by `rav1d`, aligned with `MAX_IMAGE_ALLOC_BYTES / 3`.
pub(crate) const MAX_AV1_FRAME_PIXELS: u32 = (MAX_IMAGE_ALLOC_BYTES / 3) as u32;

fn is_again_code(code: i32) -> bool {
    code.checked_neg()
        .is_some_and(|errno| IoError::from_raw_os_error(errno).kind() == ErrorKind::WouldBlock)
}

/// Safe RAII owner for a `Dav1dData` input buffer.
struct Av1Packet {
    data: Dav1dData,
}

impl Av1Packet {
    fn from_slice(bytes: &[u8]) -> Result<Self> {
        let mut pkt = Self {
            data: Dav1dData::default(),
        };
        // SAFETY: `pkt.data` is valid initialized stack storage matching `Dav1dData`.
        let ptr = unsafe { dav1d_data_create(NonNull::new(&mut pkt.data), bytes.len()) };
        if ptr.is_null() {
            return Err(TermonetError::Video(format!(
                "Failed to allocate rav1d packet buffer ({} bytes)",
                bytes.len()
            )));
        }
        // SAFETY: `dav1d_data_create` returned non-null writable allocation of `bytes.len()` bytes.
        unsafe { std::slice::from_raw_parts_mut(ptr, bytes.len()) }.copy_from_slice(bytes);
        Ok(pkt)
    }

    fn is_consumed(&self) -> bool {
        self.data.sz == 0 || self.data.data.is_none()
    }
}

impl Drop for Av1Packet {
    fn drop(&mut self) {
        if self.data.data.is_some() {
            // SAFETY: `self.data` was allocated by `dav1d_data_create` and has not been freed.
            unsafe { dav1d_data_unref(NonNull::new(&mut self.data)) };
        }
    }
}

/// Safe RAII owner for a decoded `Dav1dPicture`.
#[derive(Default)]
struct Av1Picture {
    pic: Dav1dPicture,
}

impl Av1Picture {
    fn to_rgb_image(&self, max_dim: Option<u32>) -> Result<RgbImage> {
        let width = u32::try_from(self.pic.p.w)
            .ok()
            .filter(|&w| w > 0)
            .ok_or_else(|| {
                TermonetError::Video(format!("Invalid AV1 picture width: {}", self.pic.p.w))
            })?;
        let height = u32::try_from(self.pic.p.h)
            .ok()
            .filter(|&h| h > 0)
            .ok_or_else(|| {
                TermonetError::Video(format!("Invalid AV1 picture height: {}", self.pic.p.h))
            })?;
        let bit_depth = u8::try_from(self.pic.p.bpc).map_err(|_| {
            TermonetError::Video(format!("Invalid AV1 bit depth: {}", self.pic.p.bpc))
        })?;
        let subsampling = match self.pic.p.layout {
            DAV1D_PIXEL_LAYOUT_I400 => ChromaSubsampling::Mono,
            DAV1D_PIXEL_LAYOUT_I420 => ChromaSubsampling::Yuv420,
            DAV1D_PIXEL_LAYOUT_I422 => ChromaSubsampling::Yuv422,
            DAV1D_PIXEL_LAYOUT_I444 => ChromaSubsampling::Yuv444,
            other => {
                return Err(TermonetError::Video(format!(
                    "Unsupported AV1 pixel layout: {other}"
                )));
            }
        };

        let bytes_per_sample = if bit_depth > 8 { 2usize } else { 1usize };
        let y_stride = usize::try_from(self.pic.stride[0]).map_err(|_| {
            TermonetError::Video(format!(
                "Invalid negative AV1 luma stride: {}",
                self.pic.stride[0]
            ))
        })?;
        let y_row_bytes = (width as usize) * bytes_per_sample;
        if y_stride < y_row_bytes {
            return Err(TermonetError::Video(
                "AV1 luma stride smaller than row width".into(),
            ));
        }
        let y_ptr = self.pic.data[0]
            .ok_or_else(|| TermonetError::Video("Missing AV1 luma plane pointer".into()))?;
        let y_slice_len = (height as usize - 1)
            .checked_mul(y_stride)
            .and_then(|n| n.checked_add(y_row_bytes))
            .ok_or_else(|| TermonetError::Video("AV1 luma plane length overflow".into()))?;
        // SAFETY: `dav1d_get_picture` guarantees `data[0]` stays valid for `y_slice_len` bytes until unref.
        let y_plane =
            unsafe { std::slice::from_raw_parts(y_ptr.as_ptr().cast::<u8>(), y_slice_len) };

        let (u_plane, v_plane, uv_stride) = if subsampling == ChromaSubsampling::Mono {
            (&[][..], &[][..], 0usize)
        } else {
            let (cw, ch) = match subsampling {
                ChromaSubsampling::Yuv420 => {
                    ((width as usize).div_ceil(2), (height as usize).div_ceil(2))
                }
                ChromaSubsampling::Yuv422 => ((width as usize).div_ceil(2), height as usize),
                ChromaSubsampling::Yuv444 => (width as usize, height as usize),
                ChromaSubsampling::Mono => (0, 0),
            };
            let uv_stride = usize::try_from(self.pic.stride[1]).map_err(|_| {
                TermonetError::Video(format!(
                    "Invalid negative AV1 chroma stride: {}",
                    self.pic.stride[1]
                ))
            })?;
            let uv_row_bytes = cw * bytes_per_sample;
            if uv_stride < uv_row_bytes {
                return Err(TermonetError::Video(
                    "AV1 chroma stride smaller than chroma width".into(),
                ));
            }
            let uv_slice_len = (ch - 1)
                .checked_mul(uv_stride)
                .and_then(|n| n.checked_add(uv_row_bytes))
                .ok_or_else(|| TermonetError::Video("AV1 chroma plane length overflow".into()))?;
            let u_ptr = self.pic.data[1]
                .ok_or_else(|| TermonetError::Video("Missing AV1 Cb plane pointer".into()))?;
            let v_ptr = self.pic.data[2]
                .ok_or_else(|| TermonetError::Video("Missing AV1 Cr plane pointer".into()))?;
            // SAFETY: `dav1d_get_picture` guarantees chroma planes remain valid for `uv_slice_len` bytes until unref.
            let u =
                unsafe { std::slice::from_raw_parts(u_ptr.as_ptr().cast::<u8>(), uv_slice_len) };
            // SAFETY: Same lifetime guarantee for Cr plane.
            let v =
                unsafe { std::slice::from_raw_parts(v_ptr.as_ptr().cast::<u8>(), uv_slice_len) };
            (u, v, uv_stride)
        };

        let (full_range, matrix) = if let Some(seq_ptr) = self.pic.seq_hdr {
            // SAFETY: `seq_hdr` is valid and immutable while `self.pic` is alive.
            let seq = unsafe { seq_ptr.as_ref() };
            let matrix = if seq.mtrx == 1 {
                ColorMatrix::Bt709
            } else {
                ColorMatrix::Bt601
            };
            (seq.color_range != 0, matrix)
        } else {
            (false, ColorMatrix::Bt709)
        };

        let spec = YuvFrameSpec {
            width,
            height,
            bit_depth,
            chroma_bit_depth: bit_depth,
            subsampling,
            full_range,
            matrix,
            y: y_plane,
            u: u_plane,
            v: v_plane,
            y_stride,
            u_stride: uv_stride,
            v_stride: uv_stride,
            is_u16_le: bit_depth > 8,
        };
        match max_dim {
            Some(limit) => yuv_to_rgb_downsampled(&spec, limit),
            None => yuv_to_rgb_image(&spec),
        }
    }
}

impl Drop for Av1Picture {
    fn drop(&mut self) {
        if self.pic.data[0].is_some() {
            // SAFETY: `self.pic` holds an active `rav1d` picture reference from `dav1d_get_picture`.
            unsafe { dav1d_picture_unref(NonNull::new(&mut self.pic)) };
        }
    }
}

fn build_av1_settings() -> Dav1dSettings {
    let mut settings = MaybeUninit::<Dav1dSettings>::uninit();
    // SAFETY: `settings` points to valid writable stack memory for `Dav1dSettings`.
    let mut settings = unsafe {
        let ptr = NonNull::new_unchecked(settings.as_mut_ptr());
        dav1d_default_settings(ptr);
        settings.assume_init()
    };
    // Single-threaded decoding minimizes latency and thread-spawn overhead for 1 frame.
    settings.n_threads = 1;
    settings.max_frame_delay = 1;
    settings.apply_grain = 0;
    settings.frame_size_limit = MAX_AV1_FRAME_PIXELS;
    // SAFETY: Passing `(None, None)` disables rav1d's default stderr logger so malformed AV1
    // streams cannot corrupt the TUI alternate screen.
    settings.logger = unsafe { Dav1dLogger::new(None, None) };
    settings
}

/// Safe RAII owner for an opened `rav1d` decoder context.
pub struct Av1Decoder {
    ctx: Option<Dav1dContext>,
}

impl Av1Decoder {
    /// Initializes a single-threaded `rav1d` decoder context.
    pub fn new() -> Result<Self> {
        let mut settings = build_av1_settings();

        let mut ctx: Option<Dav1dContext> = None;
        // SAFETY: `ctx` and `settings` are valid stack pointers matching `dav1d_open` ABI.
        let rc = unsafe { dav1d_open(NonNull::new(&mut ctx), NonNull::new(&mut settings)) };
        if rc.0 != 0 || ctx.is_none() {
            return Err(TermonetError::Video(format!(
                "Failed to initialize rav1d AV1 decoder (code {})",
                rc.0
            )));
        }

        Ok(Self { ctx })
    }

    /// Feeds an AV1 OBU access unit and returns the first decoded RGB frame if ready.
    pub fn decode_obu(&mut self, bytes: &[u8]) -> Result<Option<RgbImage>> {
        self.decode_obu_with_max_dim(bytes, None)
    }

    /// Feeds an AV1 OBU access unit and optionally downsamples the first decoded RGB frame.
    pub fn decode_obu_with_max_dim(
        &mut self,
        bytes: &[u8],
        max_dim: Option<u32>,
    ) -> Result<Option<RgbImage>> {
        if bytes.is_empty() {
            return Err(TermonetError::Video("Empty AV1 OBU packet".into()));
        }
        if bytes.len() > MAX_VIDEO_PACKET_BYTES {
            return Err(TermonetError::Video(format!(
                "AV1 OBU packet ({} bytes) exceeds {MAX_VIDEO_PACKET_BYTES}-byte limit",
                bytes.len()
            )));
        }

        let mut pkt = Av1Packet::from_slice(bytes)?;
        for _ in 0..4 {
            // SAFETY: `self.ctx` and `pkt.data` are live valid structures for `dav1d_send_data`.
            let send_rc = unsafe { dav1d_send_data(self.ctx, NonNull::new(&mut pkt.data)) };
            if send_rc.0 == 0 {
                return self.drain_with_max_dim(max_dim);
            }
            if is_again_code(send_rc.0) {
                if let Some(frame) = self.drain_with_max_dim(max_dim)? {
                    return Ok(Some(frame));
                }
                if pkt.is_consumed() {
                    return Ok(None);
                }
                continue;
            }
            return Err(TermonetError::Video(format!(
                "rav1d failed to decode AV1 packet (code {})",
                send_rc.0
            )));
        }
        self.drain_with_max_dim(max_dim)
    }

    /// Drains any buffered frame from the AV1 decoder.
    pub fn drain(&mut self) -> Result<Option<RgbImage>> {
        self.drain_with_max_dim(None)
    }

    /// Drains any buffered frame from the AV1 decoder, optionally downsampling to `max_dim`.
    pub fn drain_with_max_dim(&mut self, max_dim: Option<u32>) -> Result<Option<RgbImage>> {
        let mut pic = Av1Picture::default();
        // SAFETY: `self.ctx` is live and `pic.pic` is writable stack storage.
        let rc = unsafe { dav1d_get_picture(self.ctx, NonNull::new(&mut pic.pic)) };
        if rc.0 == 0 {
            return pic.to_rgb_image(max_dim).map(Some);
        }
        if is_again_code(rc.0) {
            return Ok(None);
        }
        Err(TermonetError::Video(format!(
            "rav1d get_picture failed (code {})",
            rc.0
        )))
    }
}

impl Drop for Av1Decoder {
    fn drop(&mut self) {
        if self.ctx.is_some() {
            // SAFETY: `self.ctx` was created by `dav1d_open` and has not been closed yet.
            unsafe { dav1d_close(NonNull::new(&mut self.ctx)) };
        }
    }
}

#[cfg(test)]
#[path = "av1_test.rs"]
mod tests;
