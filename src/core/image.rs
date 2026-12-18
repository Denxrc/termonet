//! Image loading, animation frame extraction, and in-memory downscaling.

use crate::error::Result;
use image::{DynamicImage, ImageReader, Limits};
use std::path::Path;

/// Target dimension for palette extraction downscaling (128x128).
pub const EXTRACTION_SIZE: u32 = 128;
/// Supported static/animated raster image file extensions.
pub const SUPPORTED_RASTER_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];
/// Supported video wallpaper container file extensions.
pub const SUPPORTED_VIDEO_EXTENSIONS: &[&str] = &["mp4", "m4v", "mov", "mkv", "webm"];
/// Maximum allowed decoded image width/height in pixels.
pub(crate) const MAX_IMAGE_DIMENSION: u32 = 16_384;
/// Maximum allowed memory allocation while decoding an image (256 MiB).
pub(crate) const MAX_IMAGE_ALLOC_BYTES: u64 = 256 * 1024 * 1024;

/// Loads an image file, extracts the first frame if animated (GIF, WebP),
/// enforces decoding memory/dimension limits, and resizes it proportionally to fit 128x128.
///
/// # Arguments
/// * `path` - Filesystem path to the wallpaper image.
///
/// # Errors
/// Returns `TermonetError::Image` or `TermonetError::Io` on reading or decoding failure.
pub fn load_and_preprocess_image<P: AsRef<Path>>(path: P) -> Result<DynamicImage> {
    let path_ref = path.as_ref();
    let mut reader = ImageReader::open(path_ref)?.with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIMENSION);
    limits.max_image_height = Some(MAX_IMAGE_DIMENSION);
    limits.max_alloc = Some(MAX_IMAGE_ALLOC_BYTES);
    reader.limits(limits);

    // Decoding via ImageReader extracts the first frame for GIF / WebP animations
    let image = reader.decode()?;

    // Resize image preserving aspect ratio for accurate pixel weighting during MCU quantization.
    let resized = image.thumbnail(EXTRACTION_SIZE, EXTRACTION_SIZE);
    Ok(resized)
}

/// Converts a `DynamicImage` into a collection of `material_colors::color::Rgb` pixels.
/// Avoids intermediate `RgbImage` copies for the common `Rgb8` and `Rgba8` decoded formats.
#[must_use]
pub fn to_material_pixels(image: &DynamicImage) -> Vec<material_colors::color::Rgb> {
    match image {
        DynamicImage::ImageRgb8(rgb) => rgb
            .as_raw()
            .as_chunks::<3>()
            .0
            .iter()
            .map(|c| material_colors::color::Rgb::new(c[0], c[1], c[2]))
            .collect(),
        DynamicImage::ImageRgba8(rgba) => {
            let raw = rgba.as_raw().as_chunks::<4>().0;
            let opaque: Vec<material_colors::color::Rgb> = raw
                .iter()
                .filter(|c| c[3] >= 128)
                .map(|c| material_colors::color::Rgb::new(c[0], c[1], c[2]))
                .collect();
            if opaque.is_empty() {
                raw.iter()
                    .map(|c| material_colors::color::Rgb::new(c[0], c[1], c[2]))
                    .collect()
            } else {
                opaque
            }
        }
        _ => {
            let rgb_image = image.to_rgb8();
            rgb_image
                .as_raw()
                .as_chunks::<3>()
                .0
                .iter()
                .map(|c| material_colors::color::Rgb::new(c[0], c[1], c[2]))
                .collect()
        }
    }
}

#[cfg(test)]
#[path = "image_tests.rs"]
mod tests;
