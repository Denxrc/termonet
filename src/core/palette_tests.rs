use super::*;
#[cfg(feature = "images")]
use image::{Rgb, RgbImage};

#[cfg(feature = "images")]
#[test]
fn test_gif_decode() {
    let mut gif_data = Vec::new();
    {
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut gif_data);
        let frame_img = image::RgbaImage::from_pixel(16, 16, image::Rgba([0x2a, 0x85, 0x55, 0xff]));
        let frame = image::Frame::new(frame_img);
        encoder.encode_frame(frame).expect("encode frame");
    }
    let temp_path = std::env::temp_dir().join("termonet_test_synthetic.gif");
    std::fs::write(&temp_path, &gif_data).expect("write temp gif");

    let p = GeneratedPalette::from_image_path(&temp_path).expect("gif decode failed");
    assert_eq!(p.seed_color.to_hex().len(), 7);
    let _ = std::fs::remove_file(&temp_path);
}

#[cfg(feature = "images")]
#[test]
fn test_vibrant_seed_extraction() {
    // High population of muted background, small cluster of vibrant accent
    let mut pixels = vec![MaterialRgb::new(50, 50, 50); 900];
    pixels.extend(vec![MaterialRgb::new(255, 30, 30); 100]);

    let seed = GeneratedPalette::extract_best_seed(&pixels);
    let hct: Hct = seed.into();
    assert!(hct.get_chroma() >= 25.0);
}

#[test]
fn test_palette_generation_from_seed() {
    let seed = MaterialRgb::new(0x2a, 0x85, 0x55);
    let palette = GeneratedPalette::from_seed_color(seed);

    assert_eq!(palette.seed_color.r, 0x2a);
    assert_eq!(palette.seed_color.g, 0x85);
    assert_eq!(palette.seed_color.b, 0x55);

    // Check HEX formats
    assert!(palette.seed_color.to_hex().starts_with('#'));
    assert_eq!(palette.seed_color.to_hex().len(), 7);

    // Verify dark scheme roles exist
    assert_ne!(palette.dark.primary.to_hex(), "");
    assert_ne!(palette.dark.background.to_hex(), "");

    // Verify terminal colors exist
    assert_ne!(palette.terminal.color0.to_hex(), "");
    assert_ne!(palette.terminal.color15.to_hex(), "");

    // Verify light terminal palette contrast and properties
    assert_ne!(palette.terminal_light.color0.to_hex(), "");
    assert_ne!(palette.terminal_light.background.to_hex(), "");
    assert_ne!(
        palette.terminal.background.to_hex(),
        palette.terminal_light.background.to_hex()
    );

    // Verify scheme_for and terminal_for
    assert_eq!(palette.scheme_for(true).primary, palette.dark.primary);
    assert_eq!(palette.scheme_for(false).primary, palette.light.primary);
    assert_eq!(
        palette.terminal_for(true).background,
        palette.terminal.background
    );
    assert_eq!(
        palette.terminal_for(false).background,
        palette.terminal_light.background
    );
}

#[cfg(feature = "images")]
#[test]
fn test_palette_generation_from_synthetic_image() {
    let mut img = RgbImage::new(128, 128);
    for pixel in img.pixels_mut() {
        *pixel = Rgb([0x1f, 0x4e, 0x79]);
    }

    let dynamic_img = image::DynamicImage::ImageRgb8(img);
    let pixels = to_material_pixels(&dynamic_img);
    let palette = GeneratedPalette::from_pixels(&pixels);

    assert_eq!(palette.seed_color.to_hex().len(), 7);
    assert_eq!(palette.terminal.foreground.to_hex().len(), 7);
}

#[cfg(feature = "images")]
#[test]
fn test_stress_directory_and_binary_garbage_as_wallpaper() {
    let temp_dir = std::env::temp_dir();

    // 1. Target is a directory instead of a regular file
    let dir_path = temp_dir.join(format!("termonet_dir_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir_path);
    let res = GeneratedPalette::from_image_path(&dir_path);
    assert!(res.is_err(), "Palette from directory must fail cleanly");
    let _ = std::fs::remove_dir(&dir_path);

    // 2. Target is a non-existent file
    let non_existent = temp_dir.join("non_existent_123456789.png");
    let res = GeneratedPalette::from_image_path(&non_existent);
    assert!(
        res.is_err(),
        "Palette from non-existent file must fail cleanly"
    );

    // 3. Target is a binary file filled with random non-image bytes
    let garbage_file = temp_dir.join(format!("termonet_garbage_{}.png", std::process::id()));
    std::fs::write(
        &garbage_file,
        [0xDE, 0xAD, 0xBE, 0xEF, 0x00, 0x11, 0x22, 0x33],
    )
    .unwrap();
    let res = GeneratedPalette::from_image_path(&garbage_file);
    assert!(res.is_err(), "Palette from garbage bytes must fail cleanly");
    let _ = std::fs::remove_file(&garbage_file);
}
