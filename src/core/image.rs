//! Image loading, animation frame extraction, and in-memory downscaling.

use crate::error::Result;
use image::{DynamicImage, ImageReader, Limits};
use std::path::Path;

/// Target dimension for palette extraction downscaling (128x128).
pub const EXTRACTION_SIZE: u32 = 128;
/// Maximum allowed decoded image width/height in pixels.
const MAX_IMAGE_DIMENSION: u32 = 16_384;
/// Maximum allowed memory allocation while decoding an image (256 MiB).
const MAX_IMAGE_ALLOC_BYTES: u64 = 256 * 1024 * 1024;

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
#[must_use]
pub fn to_material_pixels(image: &DynamicImage) -> Vec<material_colors::color::Rgb> {
    let rgb_image = image.to_rgb8();
    rgb_image
        .as_raw()
        .as_chunks::<3>()
        .0
        .iter()
        .map(|c| material_colors::color::Rgb::new(c[0], c[1], c[2]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &b in data {
            crc ^= u32::from(b);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            }
        }
        !crc
    }

    #[test]
    fn test_image_limits_reject_oversized_dimensions() {
        let temp_path = std::env::temp_dir().join(format!(
            "termonet_test_bomb_{}.png",
            std::process::id()
        ));
        let mut png = Vec::from(&b"\x89PNG\r\n\x1a\n"[..]);
        let mut ihdr = Vec::from(&b"IHDR"[..]);
        ihdr.extend_from_slice(&30_000u32.to_be_bytes());
        ihdr.extend_from_slice(&30_000u32.to_be_bytes());
        ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
        let c = crc32(&ihdr);
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(&ihdr);
        png.extend_from_slice(&c.to_be_bytes());
        std::fs::write(&temp_path, &png).unwrap();

        let err = load_and_preprocess_image(&temp_path).unwrap_err();
        let msg = err.to_string().to_lowercase();
        let _ = std::fs::remove_file(&temp_path);
        assert!(
            msg.contains("limit") || msg.contains("dimension") || msg.contains("memory"),
            "Expected image limit error for 30000x30000 header, got: {msg}"
        );
    }
}
