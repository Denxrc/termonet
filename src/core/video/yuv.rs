//! Unified planar YUV to RGB8 conversion with strict bounds checks.

use image::RgbImage;

use crate::core::image::{MAX_IMAGE_ALLOC_BYTES, MAX_IMAGE_DIMENSION};
use crate::error::{Result, TermonetError};

/// Chroma subsampling layout of decoded video planes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChromaSubsampling {
    Yuv420,
    Yuv422,
    Yuv444,
    Mono,
}

/// YUV-to-RGB color matrix coefficients.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMatrix {
    Bt601,
    Bt709,
}

/// Borrowed planar YUV frame specification passed to `yuv_to_rgb_image`.
#[derive(Debug)]
pub struct YuvFrameSpec<'a> {
    pub width: u32,
    pub height: u32,
    pub bit_depth: u8,
    pub chroma_bit_depth: u8,
    pub subsampling: ChromaSubsampling,
    pub full_range: bool,
    pub matrix: ColorMatrix,
    pub y: &'a [u8],
    pub u: &'a [u8],
    pub v: &'a [u8],
    pub y_stride: usize,
    pub u_stride: usize,
    pub v_stride: usize,
    pub is_u16_le: bool,
}

fn read_sample(
    plane: &[u8],
    row: usize,
    col: usize,
    stride: usize,
    is_u16_le: bool,
    shift: u8,
) -> Result<i32> {
    if is_u16_le {
        let byte_idx = row
            .checked_mul(stride)
            .and_then(|r| col.checked_mul(2).and_then(|c| r.checked_add(c)))
            .ok_or_else(|| TermonetError::Video("YUV plane index overflow".into()))?;
        let pair = plane.get(byte_idx..byte_idx + 2).ok_or_else(|| {
            TermonetError::Video("YUV 16-bit plane buffer shorter than expected".into())
        })?;
        let raw = u16::from_le_bytes([pair[0], pair[1]]);
        Ok(i32::from(raw >> shift))
    } else {
        let byte_idx = row
            .checked_mul(stride)
            .and_then(|r| r.checked_add(col))
            .ok_or_else(|| TermonetError::Video("YUV plane index overflow".into()))?;
        let val = *plane.get(byte_idx).ok_or_else(|| {
            TermonetError::Video("YUV 8-bit plane buffer shorter than expected".into())
        })?;
        Ok(i32::from(val))
    }
}

/// Validates decoded frame dimensions and converts planar YUV into an `RgbImage`.
pub fn yuv_to_rgb_image(spec: &YuvFrameSpec<'_>) -> Result<RgbImage> {
    if spec.width == 0 || spec.height == 0 {
        return Err(TermonetError::Video(format!(
            "Invalid video frame dimensions: {}x{}",
            spec.width, spec.height
        )));
    }
    if spec.width > MAX_IMAGE_DIMENSION || spec.height > MAX_IMAGE_DIMENSION {
        return Err(TermonetError::Video(format!(
            "Video frame dimensions {}x{} exceed maximum allowed {}x{}",
            spec.width, spec.height, MAX_IMAGE_DIMENSION, MAX_IMAGE_DIMENSION
        )));
    }
    if !matches!(spec.bit_depth, 8 | 10 | 12) {
        return Err(TermonetError::Video(format!(
            "Unsupported video bit depth: {}",
            spec.bit_depth
        )));
    }
    let has_chroma = spec.subsampling != ChromaSubsampling::Mono;
    if has_chroma && !matches!(spec.chroma_bit_depth, 8 | 10 | 12) {
        return Err(TermonetError::Video(format!(
            "Unsupported video chroma bit depth: {}",
            spec.chroma_bit_depth
        )));
    }
    if !spec.is_u16_le && (spec.bit_depth > 8 || (has_chroma && spec.chroma_bit_depth > 8)) {
        return Err(TermonetError::Video(
            "YUV bit depth > 8 requires 16-bit little-endian sample packing".into(),
        ));
    }

    let luma_shift = spec.bit_depth.saturating_sub(8);
    let chroma_shift = spec.chroma_bit_depth.saturating_sub(8);

    let rgb_bytes = u64::from(spec.width)
        .checked_mul(u64::from(spec.height))
        .and_then(|px| px.checked_mul(3))
        .ok_or_else(|| TermonetError::Video("Video RGB buffer size overflow".into()))?;
    if rgb_bytes > MAX_IMAGE_ALLOC_BYTES {
        return Err(TermonetError::Video(format!(
            "Video frame RGB allocation ({rgb_bytes} bytes) exceeds {MAX_IMAGE_ALLOC_BYTES}-byte limit"
        )));
    }

    let width = spec.width as usize;
    let height = spec.height as usize;
    let mut out = vec![0u8; rgb_bytes as usize];

    let (chroma_shift_x, chroma_shift_y) = match spec.subsampling {
        ChromaSubsampling::Yuv420 => (1usize, 1usize),
        ChromaSubsampling::Yuv422 => (1usize, 0usize),
        ChromaSubsampling::Yuv444 | ChromaSubsampling::Mono => (0usize, 0usize),
    };

    for row in 0..height {
        let crow = row >> chroma_shift_y;
        for col in 0..width {
            let y_raw = read_sample(spec.y, row, col, spec.y_stride, spec.is_u16_le, luma_shift)?;
            let (u_raw, v_raw) = if !has_chroma {
                (128, 128)
            } else {
                let ccol = col >> chroma_shift_x;
                (
                    read_sample(
                        spec.u,
                        crow,
                        ccol,
                        spec.u_stride,
                        spec.is_u16_le,
                        chroma_shift,
                    )?,
                    read_sample(
                        spec.v,
                        crow,
                        ccol,
                        spec.v_stride,
                        spec.is_u16_le,
                        chroma_shift,
                    )?,
                )
            };

            let (r, g, b) = yuv_pixel_to_rgb(y_raw, u_raw, v_raw, spec.full_range, spec.matrix);
            let idx = (row * width + col) * 3;
            out[idx] = r;
            out[idx + 1] = g;
            out[idx + 2] = b;
        }
    }

    RgbImage::from_raw(spec.width, spec.height, out)
        .ok_or_else(|| TermonetError::Video("Failed to construct RgbImage from YUV planes".into()))
}

#[inline]
fn yuv_pixel_to_rgb(y: i32, u: i32, v: i32, full_range: bool, matrix: ColorMatrix) -> (u8, u8, u8) {
    let cb = u - 128;
    let cr = v - 128;

    let (r, g, b) = match (full_range, matrix) {
        (true, ColorMatrix::Bt601) => {
            let r = y + ((1436 * cr) >> 10);
            let g = y - ((352 * cb + 731 * cr) >> 10);
            let b = y + ((1815 * cb) >> 10);
            (r, g, b)
        }
        (true, ColorMatrix::Bt709) => {
            let r = y + ((1613 * cr) >> 10);
            let g = y - ((192 * cb + 479 * cr) >> 10);
            let b = y + ((1900 * cb) >> 10);
            (r, g, b)
        }
        (false, ColorMatrix::Bt601) => {
            let c = (y - 16).max(0) * 1192;
            let r = (c + 1634 * cr) >> 10;
            let g = (c - 401 * cb - 832 * cr) >> 10;
            let b = (c + 2066 * cb) >> 10;
            (r, g, b)
        }
        (false, ColorMatrix::Bt709) => {
            let c = (y - 16).max(0) * 1192;
            let r = (c + 1836 * cr) >> 10;
            let g = (c - 218 * cb - 546 * cr) >> 10;
            let b = (c + 2163 * cb) >> 10;
            (r, g, b)
        }
    };

    (
        r.clamp(0, 255) as u8,
        g.clamp(0, 255) as u8,
        b.clamp(0, 255) as u8,
    )
}

#[cfg(test)]
#[path = "yuv_test.rs"]
mod tests;
