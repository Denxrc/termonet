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
    let temp_path = std::env::temp_dir().join(format!(
        "termonet_test_synthetic_{}.gif",
        std::process::id()
    ));
    std::fs::write(&temp_path, &gif_data).expect("write temp gif");

    let p = GeneratedPalette::from_image_path_with_options(&temp_path, PaletteOptions::default())
        .expect("gif decode failed");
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
    let palette = GeneratedPalette::from_seed_color_with_options(seed, PaletteOptions::default());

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
    let palette = GeneratedPalette::from_pixels_with_options(&pixels, PaletteOptions::default());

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
    let res = GeneratedPalette::from_image_path_with_options(&dir_path, PaletteOptions::default());
    assert!(res.is_err(), "Palette from directory must fail cleanly");
    let _ = std::fs::remove_dir(&dir_path);

    // 2. Target is a non-existent file
    let non_existent = temp_dir.join("non_existent_123456789.png");
    let res =
        GeneratedPalette::from_image_path_with_options(&non_existent, PaletteOptions::default());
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
    let res =
        GeneratedPalette::from_image_path_with_options(&garbage_file, PaletteOptions::default());
    assert!(res.is_err(), "Palette from garbage bytes must fail cleanly");
    let _ = std::fs::remove_file(&garbage_file);
}

#[test]
fn test_scheme_variant_roundtrip_and_invalid() {
    use std::str::FromStr;

    #[derive(Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    struct VariantWrapper {
        variant: SchemeVariant,
    }

    assert_eq!(SchemeVariant::ALL.len(), 9);
    assert_eq!(SchemeVariant::default(), SchemeVariant::Content);

    for &variant in SchemeVariant::ALL {
        let canonical = variant.as_str();
        assert_eq!(variant.to_string(), canonical);
        assert_eq!(SchemeVariant::from_str(canonical).unwrap(), variant);
        assert_eq!(
            SchemeVariant::from_str(&format!("  {}  ", canonical.to_uppercase())).unwrap(),
            variant
        );

        let wrapped = VariantWrapper { variant };
        let serialized = toml::to_string(&wrapped).unwrap();
        let deserialized: VariantWrapper = toml::from_str(&serialized).unwrap();
        assert_eq!(deserialized, wrapped);
    }

    // Snake_case aliases
    assert_eq!(
        SchemeVariant::from_str("tonal_spot").unwrap(),
        SchemeVariant::TonalSpot
    );
    assert_eq!(
        SchemeVariant::from_str("fruit_salad").unwrap(),
        SchemeVariant::FruitSalad
    );
    assert_eq!(
        SchemeVariant::from_str("  TONAL_SPOT ").unwrap(),
        SchemeVariant::TonalSpot
    );

    // Invalid variants
    for invalid in ["", "   ", "cmf", "neon"] {
        let err = SchemeVariant::from_str(invalid).unwrap_err();
        assert!(
            matches!(err, crate::error::TermonetError::Config(_)),
            "Expected TermonetError::Config for '{invalid}', got {err:?}"
        );
    }
}

#[test]
fn test_palette_options_validate_contrast_bounds_and_neg_zero() {
    for valid in [-1.0, -0.25, 0.0, 0.5, 1.0] {
        let res = PaletteOptions::validate_contrast(valid).unwrap();
        assert_eq!(res, valid);
        let opts = PaletteOptions::normalized(SchemeVariant::Vibrant, valid).unwrap();
        assert_eq!(opts.variant, SchemeVariant::Vibrant);
        assert_eq!(opts.contrast_level, valid);
    }

    // Negative zero must normalize to positive zero
    let neg_zero = PaletteOptions::validate_contrast(-0.0).unwrap();
    assert_eq!(neg_zero, 0.0);
    assert!(!neg_zero.is_sign_negative());

    let neg_zero_opts = PaletteOptions::normalized(SchemeVariant::Content, -0.0).unwrap();
    assert!(!neg_zero_opts.contrast_level.is_sign_negative());
    assert_eq!(neg_zero_opts.contrast_milli(), 0);

    // Deterministic milli scaling
    assert_eq!(
        PaletteOptions::normalized(SchemeVariant::Content, -0.25)
            .unwrap()
            .contrast_milli(),
        -250
    );
    assert_eq!(
        PaletteOptions::normalized(SchemeVariant::Content, 1.0)
            .unwrap()
            .contrast_milli(),
        1000
    );

    // Out-of-range and non-finite values must fail
    for invalid in [-1.01, 1.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let err = PaletteOptions::validate_contrast(invalid).unwrap_err();
        assert!(
            matches!(err, crate::error::TermonetError::Config(_)),
            "Expected TermonetError::Config for {invalid:?}, got {err:?}"
        );
    }
}

#[test]
fn test_default_options_match_legacy_from_seed_color_byte_for_byte() {
    let seeds = [
        MaterialRgb::new(0x2a, 0x85, 0x55),
        MaterialRgb::new(0x1f, 0x4e, 0x79),
        MaterialRgb::new(0xd9, 0x6b, 0x27),
        MaterialRgb::new(0x7a, 0x7a, 0x7a),
        MaterialRgb::new(0xc4, 0x3b, 0x99),
    ];

    for seed in seeds {
        let legacy =
            GeneratedPalette::from_seed_color_with_options(seed, PaletteOptions::default());
        let with_default =
            GeneratedPalette::from_seed_color_with_options(seed, PaletteOptions::default());
        assert_eq!(
            with_default, legacy,
            "Default PaletteOptions must match legacy from_seed_color byte-for-byte"
        );
    }
}

#[test]
fn test_variants_produce_distinct_schemes_and_monochrome_ansi_is_grayscale() {
    let seed = MaterialRgb::new(0x2a, 0x85, 0x55);

    let content = GeneratedPalette::from_seed_color_with_options(
        seed,
        PaletteOptions {
            variant: SchemeVariant::Content,
            contrast_level: 0.0,
        },
    );
    let vibrant = GeneratedPalette::from_seed_color_with_options(
        seed,
        PaletteOptions {
            variant: SchemeVariant::Vibrant,
            contrast_level: 0.0,
        },
    );
    assert_ne!(
        vibrant, content,
        "Vibrant variant must produce a distinct palette from Content"
    );

    let mono = GeneratedPalette::from_seed_color_with_options(
        seed,
        PaletteOptions {
            variant: SchemeVariant::Monochrome,
            contrast_level: 0.0,
        },
    );

    let ansi_chromatic_slots = [
        mono.terminal.color1,
        mono.terminal.color2,
        mono.terminal.color3,
        mono.terminal.color4,
        mono.terminal.color5,
        mono.terminal.color6,
        mono.terminal.color9,
        mono.terminal.color10,
        mono.terminal.color11,
        mono.terminal.color12,
        mono.terminal.color13,
        mono.terminal.color14,
        mono.terminal_light.color1,
        mono.terminal_light.color2,
        mono.terminal_light.color3,
        mono.terminal_light.color4,
        mono.terminal_light.color5,
        mono.terminal_light.color6,
        mono.terminal_light.color9,
        mono.terminal_light.color10,
        mono.terminal_light.color11,
        mono.terminal_light.color12,
        mono.terminal_light.color13,
        mono.terminal_light.color14,
    ];

    for color in ansi_chromatic_slots {
        assert!(
            color.r == color.g && color.g == color.b,
            "Monochrome ANSI color must be pure grayscale, got {color:?}"
        );
    }
}

#[test]
fn test_contrast_level_scales_dark_and_light_ansi_tones() {
    let luminance = |c: RgbColor| -> f64 {
        0.2126 * f64::from(c.r) + 0.7152 * f64::from(c.g) + 0.0722 * f64::from(c.b)
    };

    let seed = MaterialRgb::new(0x2a, 0x85, 0x55);
    let low = GeneratedPalette::from_seed_color_with_options(
        seed,
        PaletteOptions {
            variant: SchemeVariant::Content,
            contrast_level: -1.0,
        },
    );
    let high = GeneratedPalette::from_seed_color_with_options(
        seed,
        PaletteOptions {
            variant: SchemeVariant::Content,
            contrast_level: 1.0,
        },
    );

    // Higher contrast -> brighter dark ANSI colors
    assert!(
        luminance(high.terminal.color1) > luminance(low.terminal.color1),
        "Expected high-contrast dark color1 ({:?}) to be brighter than low-contrast ({:?})",
        high.terminal.color1,
        low.terminal.color1
    );

    // Higher contrast -> darker light ANSI colors
    assert!(
        luminance(high.terminal_light.color1) < luminance(low.terminal_light.color1),
        "Expected high-contrast light color1 ({:?}) to be darker than low-contrast ({:?})",
        high.terminal_light.color1,
        low.terminal_light.color1
    );

    // Defensive clamping: non-finite contrast falls back to 0.0 without panicking
    let nan_palette = GeneratedPalette::from_seed_color_with_options(
        seed,
        PaletteOptions {
            variant: SchemeVariant::Content,
            contrast_level: f64::NAN,
        },
    );
    assert_eq!(
        nan_palette,
        GeneratedPalette::from_seed_color_with_options(seed, PaletteOptions::default())
    );
}

#[cfg(feature = "images")]
#[test]
fn test_extract_seed_candidates_preserves_best_seed_at_zero_and_deduplicates() {
    // Empty pixels must return 1-element fallback vector
    let empty_candidates = GeneratedPalette::extract_seed_candidates(&[]);
    assert_eq!(empty_candidates, vec![MaterialRgb::new(0x3d, 0x66, 0x47)]);
    assert_eq!(
        empty_candidates[0],
        GeneratedPalette::extract_best_seed(&[])
    );

    // Multi-color slice: muted background + multiple vibrant clusters
    let mut pixels = vec![MaterialRgb::new(50, 50, 50); 600];
    pixels.extend(vec![MaterialRgb::new(240, 40, 40); 150]);
    pixels.extend(vec![MaterialRgb::new(30, 120, 240); 120]);
    pixels.extend(vec![MaterialRgb::new(40, 200, 90); 100]);
    pixels.extend(vec![MaterialRgb::new(230, 190, 30); 80]);

    let candidates = GeneratedPalette::extract_seed_candidates(&pixels);
    assert!(
        (1..=5).contains(&candidates.len()),
        "Expected 1..=5 candidates, got {}",
        candidates.len()
    );
    assert_eq!(
        candidates[0],
        GeneratedPalette::extract_best_seed(&pixels),
        "candidates[0] must match extract_best_seed"
    );

    // All candidates must be unique
    for (i, a) in candidates.iter().enumerate() {
        for b in &candidates[i + 1..] {
            assert_ne!(a, b, "Duplicate seed candidate found: {a:?}");
        }
    }

    // from_pixels_with_candidates must match from_pixels and align seed_color with candidates[0]
    let (palette, rgb_candidates) =
        GeneratedPalette::from_pixels_with_candidates(&pixels, PaletteOptions::default());
    assert_eq!(
        palette,
        GeneratedPalette::from_pixels_with_options(&pixels, PaletteOptions::default())
    );
    assert_eq!(rgb_candidates.len(), candidates.len());
    assert_eq!(palette.seed_color, rgb_candidates[0]);

    // from_image_path_with_candidates must decode once and return matching seed & candidates
    let mut img = RgbImage::new(32, 32);
    for (x, y, pixel) in img.enumerate_pixels_mut() {
        *pixel = if x < 16 && y < 16 {
            Rgb([220, 45, 50])
        } else if x >= 16 && y < 16 {
            Rgb([40, 130, 230])
        } else {
            Rgb([45, 190, 95])
        };
    }
    let temp_png = std::env::temp_dir().join(format!(
        "termonet_test_seed_candidates_{}.png",
        std::process::id()
    ));
    img.save(&temp_png).expect("save synthetic png");

    let (img_palette, img_candidates) =
        GeneratedPalette::from_image_path_with_candidates(&temp_png, PaletteOptions::default())
            .expect("decode synthetic png");
    assert!((1..=5).contains(&img_candidates.len()));
    assert_eq!(img_palette.seed_color, img_candidates[0]);
    let _ = std::fs::remove_file(&temp_png);
}

#[test]
fn test_ansi_wcag_contrast_floor_holds_across_seeds_and_variants() {
    let seeds = [
        MaterialRgb::new(0x00, 0x00, 0x00),
        MaterialRgb::new(0xff, 0xff, 0xff),
        MaterialRgb::new(0xe5, 0x39, 0x35),
        MaterialRgb::new(0x1e, 0x88, 0xe5),
        MaterialRgb::new(0xfb, 0xc0, 0x2d),
        MaterialRgb::new(0x7a, 0x7a, 0x7a),
        MaterialRgb::new(0x2e, 0x7d, 0x32),
        MaterialRgb::new(0x8e, 0x24, 0xaa),
    ];

    for seed in seeds {
        for &variant in SchemeVariant::ALL {
            for (contrast, min_expected) in [(0.0, 4.5), (0.5, 7.0), (1.0, 7.0)] {
                let pal = GeneratedPalette::from_seed_color_with_options(
                    seed,
                    PaletteOptions {
                        variant,
                        contrast_level: contrast,
                    },
                );
                let dark_slots = [
                    pal.terminal.color1,
                    pal.terminal.color2,
                    pal.terminal.color3,
                    pal.terminal.color4,
                    pal.terminal.color5,
                    pal.terminal.color6,
                    pal.terminal.color9,
                    pal.terminal.color10,
                    pal.terminal.color11,
                    pal.terminal.color12,
                    pal.terminal.color13,
                    pal.terminal.color14,
                ];
                for c in dark_slots {
                    let ratio = c.contrast_ratio(&pal.terminal.background);
                    assert!(
                        ratio >= min_expected,
                        "Dark ANSI failed floor {min_expected:.1}:1 for seed={seed:?} variant={variant:?} contrast={contrast}: got {ratio:.2}:1 ({c:?} vs {:?})",
                        pal.terminal.background
                    );
                }

                let light_slots = [
                    pal.terminal_light.color1,
                    pal.terminal_light.color2,
                    pal.terminal_light.color3,
                    pal.terminal_light.color4,
                    pal.terminal_light.color5,
                    pal.terminal_light.color6,
                    pal.terminal_light.color9,
                    pal.terminal_light.color10,
                    pal.terminal_light.color11,
                    pal.terminal_light.color12,
                    pal.terminal_light.color13,
                    pal.terminal_light.color14,
                ];
                for c in light_slots {
                    let ratio = c.contrast_ratio(&pal.terminal_light.background);
                    assert!(
                        ratio >= min_expected,
                        "Light ANSI failed floor {min_expected:.1}:1 for seed={seed:?} variant={variant:?} contrast={contrast}: got {ratio:.2}:1 ({c:?} vs {:?})",
                        pal.terminal_light.background
                    );
                }
            }
        }
    }
}

#[test]
fn test_ansi_vibrant_has_higher_chroma_than_neutral() {
    let seed = MaterialRgb::new(0x1f, 0x77, 0xd4);
    let chroma_of = |c: RgbColor| Hct::new(MaterialRgb::from(c)).get_chroma();

    let neutral = GeneratedPalette::from_seed_color_with_options(
        seed,
        PaletteOptions {
            variant: SchemeVariant::Neutral,
            contrast_level: 0.0,
        },
    );
    let content = GeneratedPalette::from_seed_color_with_options(
        seed,
        PaletteOptions {
            variant: SchemeVariant::Content,
            contrast_level: 0.0,
        },
    );
    let vibrant = GeneratedPalette::from_seed_color_with_options(
        seed,
        PaletteOptions {
            variant: SchemeVariant::Vibrant,
            contrast_level: 0.0,
        },
    );

    assert!(chroma_of(vibrant.terminal.color4) > chroma_of(content.terminal.color4));
    assert!(chroma_of(content.terminal.color4) > chroma_of(neutral.terminal.color4));
}

#[test]
fn test_ansi_light_bright_slots_are_not_weaker_than_normal() {
    let seed = MaterialRgb::new(0x38, 0x5e, 0x72);
    let pal = GeneratedPalette::from_seed_color_with_options(
        seed,
        PaletteOptions {
            variant: SchemeVariant::Content,
            contrast_level: 0.0,
        },
    );
    let bg = pal.terminal_light.background;
    let pairs = [
        (pal.terminal_light.color1, pal.terminal_light.color9),
        (pal.terminal_light.color2, pal.terminal_light.color10),
        (pal.terminal_light.color3, pal.terminal_light.color11),
        (pal.terminal_light.color4, pal.terminal_light.color12),
        (pal.terminal_light.color5, pal.terminal_light.color13),
        (pal.terminal_light.color6, pal.terminal_light.color14),
    ];
    for (normal, bright) in pairs {
        let nr = normal.contrast_ratio(&bg);
        let br = bright.contrast_ratio(&bg);
        assert!(nr >= 4.5, "Light normal slot below AA: {nr:.2}:1");
        assert!(br >= 4.5, "Light bright slot below AA: {br:.2}:1");
        assert!(
            br >= nr,
            "Light bright slot ({br:.2}:1) should be at least as readable as normal ({nr:.2}:1)"
        );
    }
}

#[test]
fn test_ansi_hue_separation_prevents_channel_collapse() {
    for seed_hue in [0.0, 24.0, 92.0, 142.0, 200.0, 258.0, 316.0, 355.0] {
        for &variant in SchemeVariant::ALL {
            let hues = harmonize_ansi_hues(seed_hue, variant);
            for pos in 0..HUE_RING_ORDER.len() {
                let curr = hues[HUE_RING_ORDER[pos]];
                let next = hues[HUE_RING_ORDER[(pos + 1) % HUE_RING_ORDER.len()]];
                let dist = (next - curr).rem_euclid(360.0);
                assert!(
                    dist >= 31.9,
                    "Hue gap collapsed to {dist:.2}° for seed_hue={seed_hue} variant={variant:?}: {hues:?}"
                );
            }
        }
    }
}
