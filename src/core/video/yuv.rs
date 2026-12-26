//! Unified planar YUV to RGB8 conversion with strict upfront bounds checks,
//! loop-specialized full-resolution and direct-downsampled paths, and zero-copy `u16` plane support.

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

/// Borrowed planar byte-slice YUV frame specification passed to `yuv_to_rgb_image`.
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

/// Borrowed planar `u16` sample slice specification (used for zero-copy HEVC conversion).
#[derive(Debug)]
pub struct YuvU16FrameSpec<'a> {
    pub width: u32,
    pub height: u32,
    pub bit_depth: u8,
    pub chroma_bit_depth: u8,
    pub subsampling: ChromaSubsampling,
    pub full_range: bool,
    pub matrix: ColorMatrix,
    pub y: &'a [u16],
    pub y_width: usize,
    pub y_height: usize,
    pub y_stride: usize,
    pub y_crop_x: usize,
    pub y_crop_y: usize,
    pub u: &'a [u16],
    pub u_width: usize,
    pub u_height: usize,
    pub u_stride: usize,
    pub u_crop_x: usize,
    pub u_crop_y: usize,
    pub v: &'a [u16],
    pub v_width: usize,
    pub v_height: usize,
    pub v_stride: usize,
    pub v_crop_x: usize,
    pub v_crop_y: usize,
}

struct ValidatedYuvLayout {
    width: usize,
    height: usize,
    rgb_bytes: usize,
    has_chroma: bool,
    chroma_shift_x: usize,
    chroma_shift_y: usize,
    luma_shift: u8,
    chroma_shift: u8,
    y_row_bytes: usize,
    uv_row_bytes: usize,
}

struct ValidatedDims {
    width: usize,
    height: usize,
    rgb_bytes: usize,
    has_chroma: bool,
    chroma_shift_x: usize,
    chroma_shift_y: usize,
    luma_shift: u8,
    chroma_shift: u8,
}

fn validate_dimensions_and_depth(
    width: u32,
    height: u32,
    bit_depth: u8,
    chroma_bit_depth: u8,
    subsampling: ChromaSubsampling,
) -> Result<ValidatedDims> {
    if width == 0 || height == 0 {
        return Err(TermonetError::Video(format!(
            "Invalid video frame dimensions: {width}x{height}"
        )));
    }
    if width > MAX_IMAGE_DIMENSION || height > MAX_IMAGE_DIMENSION {
        return Err(TermonetError::Video(format!(
            "Video frame dimensions {width}x{height} exceed maximum allowed {MAX_IMAGE_DIMENSION}x{MAX_IMAGE_DIMENSION}"
        )));
    }
    if !matches!(bit_depth, 8 | 10 | 12) {
        return Err(TermonetError::Video(format!(
            "Unsupported video bit depth: {bit_depth}"
        )));
    }
    let has_chroma = subsampling != ChromaSubsampling::Mono;
    if has_chroma && !matches!(chroma_bit_depth, 8 | 10 | 12) {
        return Err(TermonetError::Video(format!(
            "Unsupported video chroma bit depth: {chroma_bit_depth}"
        )));
    }

    let rgb_bytes = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|px| px.checked_mul(3))
        .ok_or_else(|| TermonetError::Video("Video RGB buffer size overflow".into()))?;
    if rgb_bytes > MAX_IMAGE_ALLOC_BYTES {
        return Err(TermonetError::Video(format!(
            "Video frame RGB allocation ({rgb_bytes} bytes) exceeds {MAX_IMAGE_ALLOC_BYTES}-byte limit"
        )));
    }

    let (chroma_shift_x, chroma_shift_y) = match subsampling {
        ChromaSubsampling::Yuv420 => (1usize, 1usize),
        ChromaSubsampling::Yuv422 => (1usize, 0usize),
        ChromaSubsampling::Yuv444 | ChromaSubsampling::Mono => (0usize, 0usize),
    };

    Ok(ValidatedDims {
        width: width as usize,
        height: height as usize,
        rgb_bytes: rgb_bytes as usize,
        has_chroma,
        chroma_shift_x,
        chroma_shift_y,
        luma_shift: bit_depth.saturating_sub(8),
        chroma_shift: chroma_bit_depth.saturating_sub(8),
    })
}

fn check_plane_bounds(
    plane_len: usize,
    stride: usize,
    row_bytes: usize,
    rows: usize,
    label: &str,
) -> Result<()> {
    if stride < row_bytes {
        return Err(TermonetError::Video(format!(
            "YUV {label} stride ({stride}) smaller than row width ({row_bytes})"
        )));
    }
    let required = rows
        .saturating_sub(1)
        .checked_mul(stride)
        .and_then(|n| n.checked_add(row_bytes))
        .ok_or_else(|| TermonetError::Video(format!("YUV {label} plane size overflow")))?;
    if plane_len < required {
        return Err(TermonetError::Video(format!(
            "YUV {label} plane buffer ({plane_len} bytes) shorter than required ({required} bytes)"
        )));
    }
    Ok(())
}

fn validate_yuv_spec(spec: &YuvFrameSpec<'_>) -> Result<ValidatedYuvLayout> {
    let ValidatedDims {
        width,
        height,
        rgb_bytes,
        has_chroma,
        chroma_shift_x,
        chroma_shift_y,
        luma_shift,
        chroma_shift,
    } = validate_dimensions_and_depth(
        spec.width,
        spec.height,
        spec.bit_depth,
        spec.chroma_bit_depth,
        spec.subsampling,
    )?;

    if !spec.is_u16_le && (spec.bit_depth > 8 || (has_chroma && spec.chroma_bit_depth > 8)) {
        return Err(TermonetError::Video(
            "YUV bit depth > 8 requires 16-bit little-endian sample packing".into(),
        ));
    }

    let bps = if spec.is_u16_le { 2usize } else { 1usize };
    let y_row_bytes = width
        .checked_mul(bps)
        .ok_or_else(|| TermonetError::Video("YUV luma row width overflow".into()))?;
    check_plane_bounds(spec.y.len(), spec.y_stride, y_row_bytes, height, "luma")?;

    let uv_row_bytes = if has_chroma {
        let cw = match spec.subsampling {
            ChromaSubsampling::Yuv420 | ChromaSubsampling::Yuv422 => width.div_ceil(2),
            ChromaSubsampling::Yuv444 => width,
            ChromaSubsampling::Mono => 0,
        };
        let ch = match spec.subsampling {
            ChromaSubsampling::Yuv420 => height.div_ceil(2),
            ChromaSubsampling::Yuv422 | ChromaSubsampling::Yuv444 => height,
            ChromaSubsampling::Mono => 0,
        };
        let row_bytes = cw
            .checked_mul(bps)
            .ok_or_else(|| TermonetError::Video("YUV chroma row width overflow".into()))?;
        check_plane_bounds(spec.u.len(), spec.u_stride, row_bytes, ch, "Cb")?;
        check_plane_bounds(spec.v.len(), spec.v_stride, row_bytes, ch, "Cr")?;
        row_bytes
    } else {
        0
    };

    Ok(ValidatedYuvLayout {
        width,
        height,
        rgb_bytes,
        has_chroma,
        chroma_shift_x,
        chroma_shift_y,
        luma_shift,
        chroma_shift,
        y_row_bytes,
        uv_row_bytes,
    })
}

fn validate_u16_plane(
    len: usize,
    width: usize,
    height: usize,
    stride: usize,
    label: &str,
) -> Result<()> {
    if width == 0 || height == 0 {
        return Err(TermonetError::Video(format!(
            "HEVC decoded picture contains an empty {label} plane"
        )));
    }
    check_plane_bounds(len, stride, width, height, label)
}

fn scaled_dimensions(width: u32, height: u32, max_dim: u32) -> (u32, u32) {
    if max_dim == 0 || (width <= max_dim && height <= max_dim) {
        return (width, height);
    }
    if width >= height {
        let out_h = ((u64::from(height) * u64::from(max_dim) + u64::from(width) / 2)
            / u64::from(width))
        .clamp(1, u64::from(max_dim)) as u32;
        (max_dim, out_h)
    } else {
        let out_w = ((u64::from(width) * u64::from(max_dim) + u64::from(height) / 2)
            / u64::from(height))
        .clamp(1, u64::from(max_dim)) as u32;
        (out_w, max_dim)
    }
}

#[inline(always)]
fn sample_byte_plane<const U16_LE: bool>(row: &[u8], col: usize, shift: u8) -> i32 {
    if U16_LE {
        let off = col * 2;
        let raw = u16::from_le_bytes([row[off], row[off + 1]]);
        i32::from(raw >> shift)
    } else {
        i32::from(row[col])
    }
}

#[inline(always)]
fn yuv_pixel_to_rgb_const<const FULL_RANGE: bool, const BT709: bool>(
    y: i32,
    u: i32,
    v: i32,
) -> (u8, u8, u8) {
    let cb = u - 128;
    let cr = v - 128;

    let (r, g, b) = if FULL_RANGE {
        if BT709 {
            (
                y + ((1613 * cr) >> 10),
                y - ((192 * cb + 479 * cr) >> 10),
                y + ((1900 * cb) >> 10),
            )
        } else {
            (
                y + ((1436 * cr) >> 10),
                y - ((352 * cb + 731 * cr) >> 10),
                y + ((1815 * cb) >> 10),
            )
        }
    } else {
        let c = (y - 16).max(0) * 1192;
        if BT709 {
            (
                (c + 1836 * cr) >> 10,
                (c - 218 * cb - 546 * cr) >> 10,
                (c + 2163 * cb) >> 10,
            )
        } else {
            (
                (c + 1634 * cr) >> 10,
                (c - 401 * cb - 832 * cr) >> 10,
                (c + 2066 * cb) >> 10,
            )
        }
    };

    (
        r.clamp(0, 255) as u8,
        g.clamp(0, 255) as u8,
        b.clamp(0, 255) as u8,
    )
}

fn convert_full_rows<
    const FULL_RANGE: bool,
    const BT709: bool,
    const U16_LE: bool,
    const MONO: bool,
    const CHROMA_SHIFT_X: usize,
>(
    spec: &YuvFrameSpec<'_>,
    layout: &ValidatedYuvLayout,
    out: &mut [u8],
) {
    let row_out_len = layout.width * 3;
    for (row, dst_row) in out.chunks_exact_mut(row_out_len).enumerate() {
        let y_start = row * spec.y_stride;
        let y_row = &spec.y[y_start..y_start + layout.y_row_bytes];
        if MONO {
            for (col, px) in dst_row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                let y_val = sample_byte_plane::<U16_LE>(y_row, col, layout.luma_shift);
                let (r, g, b) = yuv_pixel_to_rgb_const::<FULL_RANGE, BT709>(y_val, 128, 128);
                *px = [r, g, b];
            }
        } else {
            let crow = row >> layout.chroma_shift_y;
            let u_start = crow * spec.u_stride;
            let v_start = crow * spec.v_stride;
            let u_row = &spec.u[u_start..u_start + layout.uv_row_bytes];
            let v_row = &spec.v[v_start..v_start + layout.uv_row_bytes];
            for (col, px) in dst_row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                let y_val = sample_byte_plane::<U16_LE>(y_row, col, layout.luma_shift);
                let ccol = col >> CHROMA_SHIFT_X;
                let u_val = sample_byte_plane::<U16_LE>(u_row, ccol, layout.chroma_shift);
                let v_val = sample_byte_plane::<U16_LE>(v_row, ccol, layout.chroma_shift);
                let (r, g, b) = yuv_pixel_to_rgb_const::<FULL_RANGE, BT709>(y_val, u_val, v_val);
                *px = [r, g, b];
            }
        }
    }
}

fn dispatch_full_convert(spec: &YuvFrameSpec<'_>, layout: &ValidatedYuvLayout, out: &mut [u8]) {
    match (
        spec.full_range,
        spec.matrix == ColorMatrix::Bt709,
        spec.is_u16_le,
        !layout.has_chroma,
        layout.chroma_shift_x != 0,
    ) {
        (false, true, false, false, true) => {
            convert_full_rows::<false, true, false, false, 1>(spec, layout, out)
        }
        (false, true, false, false, false) => {
            convert_full_rows::<false, true, false, false, 0>(spec, layout, out)
        }
        (false, true, true, false, true) => {
            convert_full_rows::<false, true, true, false, 1>(spec, layout, out)
        }
        (false, true, true, false, false) => {
            convert_full_rows::<false, true, true, false, 0>(spec, layout, out)
        }
        (false, false, false, false, true) => {
            convert_full_rows::<false, false, false, false, 1>(spec, layout, out)
        }
        (false, false, false, false, false) => {
            convert_full_rows::<false, false, false, false, 0>(spec, layout, out)
        }
        (false, false, true, false, true) => {
            convert_full_rows::<false, false, true, false, 1>(spec, layout, out)
        }
        (false, false, true, false, false) => {
            convert_full_rows::<false, false, true, false, 0>(spec, layout, out)
        }
        (true, true, false, false, true) => {
            convert_full_rows::<true, true, false, false, 1>(spec, layout, out)
        }
        (true, true, false, false, false) => {
            convert_full_rows::<true, true, false, false, 0>(spec, layout, out)
        }
        (true, true, true, false, true) => {
            convert_full_rows::<true, true, true, false, 1>(spec, layout, out)
        }
        (true, true, true, false, false) => {
            convert_full_rows::<true, true, true, false, 0>(spec, layout, out)
        }
        (true, false, false, false, true) => {
            convert_full_rows::<true, false, false, false, 1>(spec, layout, out)
        }
        (true, false, false, false, false) => {
            convert_full_rows::<true, false, false, false, 0>(spec, layout, out)
        }
        (true, false, true, false, true) => {
            convert_full_rows::<true, false, true, false, 1>(spec, layout, out)
        }
        (true, false, true, false, false) => {
            convert_full_rows::<true, false, true, false, 0>(spec, layout, out)
        }
        (false, true, false, true, _) => {
            convert_full_rows::<false, true, false, true, 0>(spec, layout, out)
        }
        (false, true, true, true, _) => {
            convert_full_rows::<false, true, true, true, 0>(spec, layout, out)
        }
        (false, false, false, true, _) => {
            convert_full_rows::<false, false, false, true, 0>(spec, layout, out)
        }
        (false, false, true, true, _) => {
            convert_full_rows::<false, false, true, true, 0>(spec, layout, out)
        }
        (true, true, false, true, _) => {
            convert_full_rows::<true, true, false, true, 0>(spec, layout, out)
        }
        (true, true, true, true, _) => {
            convert_full_rows::<true, true, true, true, 0>(spec, layout, out)
        }
        (true, false, false, true, _) => {
            convert_full_rows::<true, false, false, true, 0>(spec, layout, out)
        }
        (true, false, true, true, _) => {
            convert_full_rows::<true, false, true, true, 0>(spec, layout, out)
        }
    }
}

fn convert_downsampled_rows<
    const FULL_RANGE: bool,
    const BT709: bool,
    const U16_LE: bool,
    const MONO: bool,
>(
    spec: &YuvFrameSpec<'_>,
    layout: &ValidatedYuvLayout,
    out_w: usize,
    out_h: usize,
    src_x_map: &[usize],
    out: &mut [u8],
) {
    let row_out_len = out_w * 3;
    for (oy, dst_row) in out.chunks_exact_mut(row_out_len).enumerate() {
        let sy = ((oy as u64 * layout.height as u64 + layout.height as u64 / 2) / out_h as u64)
            .min(layout.height as u64 - 1) as usize;
        let y_start = sy * spec.y_stride;
        let y_row = &spec.y[y_start..y_start + layout.y_row_bytes];
        if MONO {
            for (&sx, px) in src_x_map
                .iter()
                .zip(dst_row.as_chunks_mut::<3>().0.iter_mut())
            {
                let y_val = sample_byte_plane::<U16_LE>(y_row, sx, layout.luma_shift);
                let (r, g, b) = yuv_pixel_to_rgb_const::<FULL_RANGE, BT709>(y_val, 128, 128);
                *px = [r, g, b];
            }
        } else {
            let crow = sy >> layout.chroma_shift_y;
            let u_start = crow * spec.u_stride;
            let v_start = crow * spec.v_stride;
            let u_row = &spec.u[u_start..u_start + layout.uv_row_bytes];
            let v_row = &spec.v[v_start..v_start + layout.uv_row_bytes];
            for (&sx, px) in src_x_map
                .iter()
                .zip(dst_row.as_chunks_mut::<3>().0.iter_mut())
            {
                let y_val = sample_byte_plane::<U16_LE>(y_row, sx, layout.luma_shift);
                let ccol = sx >> layout.chroma_shift_x;
                let u_val = sample_byte_plane::<U16_LE>(u_row, ccol, layout.chroma_shift);
                let v_val = sample_byte_plane::<U16_LE>(v_row, ccol, layout.chroma_shift);
                let (r, g, b) = yuv_pixel_to_rgb_const::<FULL_RANGE, BT709>(y_val, u_val, v_val);
                *px = [r, g, b];
            }
        }
    }
}

/// Validates decoded frame dimensions and converts planar YUV into a full-resolution `RgbImage`.
pub fn yuv_to_rgb_image(spec: &YuvFrameSpec<'_>) -> Result<RgbImage> {
    let layout = validate_yuv_spec(spec)?;
    let mut out = vec![0u8; layout.rgb_bytes];
    dispatch_full_convert(spec, &layout, &mut out);

    RgbImage::from_raw(spec.width, spec.height, out)
        .ok_or_else(|| TermonetError::Video("Failed to construct RgbImage from YUV planes".into()))
}

/// Converts planar YUV directly into an aspect-preserving RGB8 thumbnail fitting within
/// `max_dim x max_dim`, avoiding a full-resolution intermediate RGB allocation on 4K+ frames.
pub fn yuv_to_rgb_downsampled(spec: &YuvFrameSpec<'_>, max_dim: u32) -> Result<RgbImage> {
    let layout = validate_yuv_spec(spec)?;
    let (out_w_u32, out_h_u32) = scaled_dimensions(spec.width, spec.height, max_dim);
    if out_w_u32 == spec.width && out_h_u32 == spec.height {
        let mut out = vec![0u8; layout.rgb_bytes];
        dispatch_full_convert(spec, &layout, &mut out);
        return RgbImage::from_raw(spec.width, spec.height, out).ok_or_else(|| {
            TermonetError::Video("Failed to construct RgbImage from YUV planes".into())
        });
    }

    let out_w = out_w_u32 as usize;
    let out_h = out_h_u32 as usize;
    let src_x_map: Vec<usize> = (0..out_w)
        .map(|ox| {
            ((ox as u64 * layout.width as u64 + layout.width as u64 / 2) / out_w as u64)
                .min(layout.width as u64 - 1) as usize
        })
        .collect();
    let mut out = vec![0u8; out_w * out_h * 3];

    match (
        spec.full_range,
        spec.matrix == ColorMatrix::Bt709,
        spec.is_u16_le,
        !layout.has_chroma,
    ) {
        (false, true, false, false) => convert_downsampled_rows::<false, true, false, false>(
            spec, &layout, out_w, out_h, &src_x_map, &mut out,
        ),
        (false, true, true, false) => convert_downsampled_rows::<false, true, true, false>(
            spec, &layout, out_w, out_h, &src_x_map, &mut out,
        ),
        (false, false, false, false) => convert_downsampled_rows::<false, false, false, false>(
            spec, &layout, out_w, out_h, &src_x_map, &mut out,
        ),
        (false, false, true, false) => convert_downsampled_rows::<false, false, true, false>(
            spec, &layout, out_w, out_h, &src_x_map, &mut out,
        ),
        (true, true, false, false) => convert_downsampled_rows::<true, true, false, false>(
            spec, &layout, out_w, out_h, &src_x_map, &mut out,
        ),
        (true, true, true, false) => convert_downsampled_rows::<true, true, true, false>(
            spec, &layout, out_w, out_h, &src_x_map, &mut out,
        ),
        (true, false, false, false) => convert_downsampled_rows::<true, false, false, false>(
            spec, &layout, out_w, out_h, &src_x_map, &mut out,
        ),
        (true, false, true, false) => convert_downsampled_rows::<true, false, true, false>(
            spec, &layout, out_w, out_h, &src_x_map, &mut out,
        ),
        (false, true, false, true) => convert_downsampled_rows::<false, true, false, true>(
            spec, &layout, out_w, out_h, &src_x_map, &mut out,
        ),
        (false, true, true, true) => convert_downsampled_rows::<false, true, true, true>(
            spec, &layout, out_w, out_h, &src_x_map, &mut out,
        ),
        (false, false, false, true) => convert_downsampled_rows::<false, false, false, true>(
            spec, &layout, out_w, out_h, &src_x_map, &mut out,
        ),
        (false, false, true, true) => convert_downsampled_rows::<false, false, true, true>(
            spec, &layout, out_w, out_h, &src_x_map, &mut out,
        ),
        (true, true, false, true) => convert_downsampled_rows::<true, true, false, true>(
            spec, &layout, out_w, out_h, &src_x_map, &mut out,
        ),
        (true, true, true, true) => convert_downsampled_rows::<true, true, true, true>(
            spec, &layout, out_w, out_h, &src_x_map, &mut out,
        ),
        (true, false, false, true) => convert_downsampled_rows::<true, false, false, true>(
            spec, &layout, out_w, out_h, &src_x_map, &mut out,
        ),
        (true, false, true, true) => convert_downsampled_rows::<true, false, true, true>(
            spec, &layout, out_w, out_h, &src_x_map, &mut out,
        ),
    }

    RgbImage::from_raw(out_w_u32, out_h_u32, out).ok_or_else(|| {
        TermonetError::Video("Failed to construct downsampled RgbImage from YUV planes".into())
    })
}

#[allow(clippy::too_many_arguments)]
fn convert_u16_rows<const FULL_RANGE: bool, const BT709: bool, const MONO: bool>(
    spec: &YuvU16FrameSpec<'_>,
    width: usize,
    height: usize,
    out_w: usize,
    out_h: usize,
    chroma_shift_x: usize,
    chroma_shift_y: usize,
    luma_shift: u8,
    chroma_shift: u8,
    src_x_map: Option<&[usize]>,
    out: &mut [u8],
) {
    let row_out_len = out_w * 3;
    let downsample = src_x_map.is_some();
    for (oy, dst_row) in out.chunks_exact_mut(row_out_len).enumerate() {
        let sy = if downsample {
            ((oy as u64 * height as u64 + height as u64 / 2) / out_h as u64).min(height as u64 - 1)
                as usize
        } else {
            oy
        };
        let py = (spec.y_crop_y + sy).min(spec.y_height - 1);
        let y_row = &spec.y[py * spec.y_stride..py * spec.y_stride + spec.y_width];

        if MONO {
            for (ox, px) in dst_row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                let sx = src_x_map.map_or(ox, |m| m[ox]);
                let pxx = (spec.y_crop_x + sx).min(spec.y_width - 1);
                let y_val = i32::from(y_row[pxx] >> luma_shift);
                let (r, g, b) = yuv_pixel_to_rgb_const::<FULL_RANGE, BT709>(y_val, 128, 128);
                *px = [r, g, b];
            }
        } else {
            let cy = sy >> chroma_shift_y;
            let puy = (spec.u_crop_y + cy).min(spec.u_height - 1);
            let pvy = (spec.v_crop_y + cy).min(spec.v_height - 1);
            let u_row = &spec.u[puy * spec.u_stride..puy * spec.u_stride + spec.u_width];
            let v_row = &spec.v[pvy * spec.v_stride..pvy * spec.v_stride + spec.v_width];
            for (ox, px) in dst_row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                let sx = src_x_map.map_or(ox, |m| m[ox]);
                let pxx = (spec.y_crop_x + sx).min(spec.y_width - 1);
                let cx = sx >> chroma_shift_x;
                let pux = (spec.u_crop_x + cx).min(spec.u_width - 1);
                let pvx = (spec.v_crop_x + cx).min(spec.v_width - 1);
                let y_val = i32::from(y_row[pxx] >> luma_shift);
                let u_val = i32::from(u_row[pux] >> chroma_shift);
                let v_val = i32::from(v_row[pvx] >> chroma_shift);
                let (r, g, b) = yuv_pixel_to_rgb_const::<FULL_RANGE, BT709>(y_val, u_val, v_val);
                *px = [r, g, b];
            }
        }
    }
    let _ = width;
}

fn convert_u16_inner(spec: &YuvU16FrameSpec<'_>, max_dim: Option<u32>) -> Result<RgbImage> {
    let ValidatedDims {
        width,
        height,
        rgb_bytes,
        has_chroma,
        chroma_shift_x,
        chroma_shift_y,
        luma_shift,
        chroma_shift,
    } = validate_dimensions_and_depth(
        spec.width,
        spec.height,
        spec.bit_depth,
        spec.chroma_bit_depth,
        spec.subsampling,
    )?;

    validate_u16_plane(
        spec.y.len(),
        spec.y_width,
        spec.y_height,
        spec.y_stride,
        "luma",
    )?;
    if has_chroma {
        validate_u16_plane(
            spec.u.len(),
            spec.u_width,
            spec.u_height,
            spec.u_stride,
            "Cb",
        )?;
        validate_u16_plane(
            spec.v.len(),
            spec.v_width,
            spec.v_height,
            spec.v_stride,
            "Cr",
        )?;
    }

    let (out_w_u32, out_h_u32) = match max_dim {
        Some(limit) => scaled_dimensions(spec.width, spec.height, limit),
        None => (spec.width, spec.height),
    };
    let out_w = out_w_u32 as usize;
    let out_h = out_h_u32 as usize;
    let (src_x_map, alloc_len) = if out_w == width && out_h == height {
        (None, rgb_bytes)
    } else {
        let map: Vec<usize> = (0..out_w)
            .map(|ox| {
                ((ox as u64 * width as u64 + width as u64 / 2) / out_w as u64).min(width as u64 - 1)
                    as usize
            })
            .collect();
        (Some(map), out_w * out_h * 3)
    };
    let mut out = vec![0u8; alloc_len];

    match (
        spec.full_range,
        spec.matrix == ColorMatrix::Bt709,
        !has_chroma,
    ) {
        (false, true, false) => convert_u16_rows::<false, true, false>(
            spec,
            width,
            height,
            out_w,
            out_h,
            chroma_shift_x,
            chroma_shift_y,
            luma_shift,
            chroma_shift,
            src_x_map.as_deref(),
            &mut out,
        ),
        (false, false, false) => convert_u16_rows::<false, false, false>(
            spec,
            width,
            height,
            out_w,
            out_h,
            chroma_shift_x,
            chroma_shift_y,
            luma_shift,
            chroma_shift,
            src_x_map.as_deref(),
            &mut out,
        ),
        (true, true, false) => convert_u16_rows::<true, true, false>(
            spec,
            width,
            height,
            out_w,
            out_h,
            chroma_shift_x,
            chroma_shift_y,
            luma_shift,
            chroma_shift,
            src_x_map.as_deref(),
            &mut out,
        ),
        (true, false, false) => convert_u16_rows::<true, false, false>(
            spec,
            width,
            height,
            out_w,
            out_h,
            chroma_shift_x,
            chroma_shift_y,
            luma_shift,
            chroma_shift,
            src_x_map.as_deref(),
            &mut out,
        ),
        (false, true, true) => convert_u16_rows::<false, true, true>(
            spec,
            width,
            height,
            out_w,
            out_h,
            chroma_shift_x,
            chroma_shift_y,
            luma_shift,
            chroma_shift,
            src_x_map.as_deref(),
            &mut out,
        ),
        (false, false, true) => convert_u16_rows::<false, false, true>(
            spec,
            width,
            height,
            out_w,
            out_h,
            chroma_shift_x,
            chroma_shift_y,
            luma_shift,
            chroma_shift,
            src_x_map.as_deref(),
            &mut out,
        ),
        (true, true, true) => convert_u16_rows::<true, true, true>(
            spec,
            width,
            height,
            out_w,
            out_h,
            chroma_shift_x,
            chroma_shift_y,
            luma_shift,
            chroma_shift,
            src_x_map.as_deref(),
            &mut out,
        ),
        (true, false, true) => convert_u16_rows::<true, false, true>(
            spec,
            width,
            height,
            out_w,
            out_h,
            chroma_shift_x,
            chroma_shift_y,
            luma_shift,
            chroma_shift,
            src_x_map.as_deref(),
            &mut out,
        ),
    }

    RgbImage::from_raw(out_w_u32, out_h_u32, out)
        .ok_or_else(|| TermonetError::Video("Failed to construct RgbImage from u16 planes".into()))
}

/// Converts planar `u16` YUV planes directly into a full-resolution `RgbImage` without intermediate copies.
pub fn yuv_u16_to_rgb_image(spec: &YuvU16FrameSpec<'_>) -> Result<RgbImage> {
    convert_u16_inner(spec, None)
}

/// Converts planar `u16` YUV planes directly into an aspect-preserving RGB8 thumbnail fitting
/// within `max_dim x max_dim` without intermediate plane or full-res RGB allocations.
pub fn yuv_u16_to_rgb_downsampled(spec: &YuvU16FrameSpec<'_>, max_dim: u32) -> Result<RgbImage> {
    convert_u16_inner(spec, Some(max_dim))
}

#[cfg(test)]
#[path = "yuv_test.rs"]
mod tests;
