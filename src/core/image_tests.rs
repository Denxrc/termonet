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
    let temp_path =
        std::env::temp_dir().join(format!("termonet_test_bomb_{}.png", std::process::id()));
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

#[test]
fn test_to_material_pixels_matches_across_rgb8_rgba8_and_luma8() {
    let rgb = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(2, 2, image::Rgb([12, 34, 56])));
    let rgba = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        2,
        2,
        image::Rgba([12, 34, 56, 200]),
    ));
    let luma = DynamicImage::ImageLuma8(image::GrayImage::from_pixel(2, 2, image::Luma([77])));

    let expected_color = vec![material_colors::color::Rgb::new(12, 34, 56); 4];
    assert_eq!(to_material_pixels(&rgb), expected_color);
    assert_eq!(to_material_pixels(&rgba), expected_color);
    assert_eq!(
        to_material_pixels(&luma),
        vec![material_colors::color::Rgb::new(77, 77, 77); 4]
    );
}

#[test]
fn test_to_material_pixels_filters_transparent_rgba_with_fallback() {
    let mut mixed = image::RgbaImage::from_pixel(2, 1, image::Rgba([0, 0, 0, 0]));
    mixed.put_pixel(1, 0, image::Rgba([220, 40, 20, 255]));
    let mixed_dyn = DynamicImage::ImageRgba8(mixed);
    assert_eq!(
        to_material_pixels(&mixed_dyn),
        vec![material_colors::color::Rgb::new(220, 40, 20)]
    );

    let fully_transparent = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        2,
        1,
        image::Rgba([10, 20, 30, 0]),
    ));
    assert_eq!(
        to_material_pixels(&fully_transparent),
        vec![material_colors::color::Rgb::new(10, 20, 30); 2]
    );
}
