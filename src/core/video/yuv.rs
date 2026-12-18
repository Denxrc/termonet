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
    spec: &YuvFrameSpec<'_>,
) -> Result<i32> {
    let shift = spec.bit_depth.saturating_sub(8);
    if spec.is_u16_le {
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
            let y_raw = read_sample(spec.y, row, col, spec.y_stride, spec)?;
            let (u_raw, v_raw) = if spec.subsampling == ChromaSubsampling::Mono {
                (128, 128)
            } else {
                let ccol = col >> chroma_shift_x;
                (
                    read_sample(spec.u, crow, ccol, spec.u_stride, spec)?,
                    read_sample(spec.v, crow, ccol, spec.v_stride, spec)?,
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
mod tests {
    use super::*;

    #[test]
    fn test_yuv420_8bit_bt601_and_bt709_conversion() {
        // 3x3 odd dimensions with stride > width to exercise clamping and chroma indexing.
        let y_stride = 4;
        let uv_stride = 3;
        let y = vec![
            235, 235, 235, 0, // row 0 + padding
            16, 16, 16, 0, // row 1 (black) + padding
            126, 126, 126, 0, // row 2 (mid gray) + padding
        ];
        let u = vec![128; uv_stride * 2];
        let v = vec![128; uv_stride * 2];

        for matrix in [ColorMatrix::Bt601, ColorMatrix::Bt709] {
            let spec = YuvFrameSpec {
                width: 3,
                height: 3,
                bit_depth: 8,
                subsampling: ChromaSubsampling::Yuv420,
                full_range: false,
                matrix,
                y: &y,
                u: &u,
                v: &v,
                y_stride,
                u_stride: uv_stride,
                v_stride: uv_stride,
                is_u16_le: false,
            };
            let img = yuv_to_rgb_image(&spec).expect("valid 3x3 YUV420 frame should convert");
            assert_eq!(img.dimensions(), (3, 3));
            let top = img.get_pixel(0, 0);
            assert!(top[0] >= 250 && top[1] >= 250 && top[2] >= 250);
            let mid = img.get_pixel(1, 1);
            assert!(mid[0] <= 5 && mid[1] <= 5 && mid[2] <= 5);
        }
    }

    #[test]
    fn test_yuv_10bit_422_444_and_mono_conversion() {
        // 2x2 10-bit little-endian full-range neutral gray (Y=512, U=512, V=512) -> ~128
        let mut y_le = Vec::new();
        for _ in 0..4 {
            y_le.extend_from_slice(&512u16.to_le_bytes());
        }
        let mut uv_le_422 = Vec::new();
        for _ in 0..2 {
            uv_le_422.extend_from_slice(&512u16.to_le_bytes());
        }
        let img_422 = yuv_to_rgb_image(&YuvFrameSpec {
            width: 2,
            height: 2,
            bit_depth: 10,
            subsampling: ChromaSubsampling::Yuv422,
            full_range: true,
            matrix: ColorMatrix::Bt709,
            y: &y_le,
            u: &uv_le_422,
            v: &uv_le_422,
            y_stride: 4,
            u_stride: 2,
            v_stride: 2,
            is_u16_le: true,
        })
        .expect("10-bit YUV422 should convert");
        assert!((124..=132).contains(&img_422.get_pixel(0, 0)[0]));

        let img_444 = yuv_to_rgb_image(&YuvFrameSpec {
            width: 2,
            height: 2,
            bit_depth: 10,
            subsampling: ChromaSubsampling::Yuv444,
            full_range: true,
            matrix: ColorMatrix::Bt601,
            y: &y_le,
            u: &y_le,
            v: &y_le,
            y_stride: 4,
            u_stride: 4,
            v_stride: 4,
            is_u16_le: true,
        })
        .expect("10-bit YUV444 should convert");
        assert!((124..=132).contains(&img_444.get_pixel(1, 1)[1]));

        let y_mono = [255u8; 4];
        let img_mono = yuv_to_rgb_image(&YuvFrameSpec {
            width: 2,
            height: 2,
            bit_depth: 8,
            subsampling: ChromaSubsampling::Mono,
            full_range: true,
            matrix: ColorMatrix::Bt601,
            y: &y_mono,
            u: &[],
            v: &[],
            y_stride: 2,
            u_stride: 0,
            v_stride: 0,
            is_u16_le: false,
        })
        .expect("8-bit Mono should convert");
        assert_eq!(img_mono.get_pixel(0, 0).0, [255, 255, 255]);
    }

    #[test]
    fn test_yuv_rejects_oversized_or_zero_dimensions() {
        let dummy = [0u8; 64];
        for (w, h) in [(0, 100), (100, 0), (16_385, 16), (16_384, 16_384)] {
            let err = yuv_to_rgb_image(&YuvFrameSpec {
                width: w,
                height: h,
                bit_depth: 8,
                subsampling: ChromaSubsampling::Mono,
                full_range: true,
                matrix: ColorMatrix::Bt601,
                y: &dummy,
                u: &[],
                v: &[],
                y_stride: w as usize,
                u_stride: 0,
                v_stride: 0,
                is_u16_le: false,
            })
            .unwrap_err();
            assert!(
                err.to_string().contains("Video")
                    || err.to_string().contains("dimension")
                    || err.to_string().contains("alloc"),
                "Unexpected error for {w}x{h}: {err}"
            );
        }
    }
}
