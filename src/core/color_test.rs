use super::*;

#[test]
fn test_rgb_color_formatting_and_lut() {
    let color = RgbColor::new(0x1a, 0x2b, 0x3c);
    assert_eq!(color.to_hex(), "#1a2b3c");

    let black = RgbColor::new(0, 0, 0);
    assert_eq!(black.to_hex(), "#000000");

    let white = RgbColor::new(255, 255, 255);
    assert_eq!(white.to_hex(), "#ffffff");
}

#[test]
fn test_rgb_color_serialization_roundtrip() {
    let color = RgbColor::new(0x21, 0x96, 0xf3);
    let serialized = toml::to_string(&color).expect("serialize color");
    assert!(
        !serialized.contains("hex ="),
        "RgbColor TOML must stay minimal: {serialized}"
    );
    assert!(serialized.contains("r = 33"));
    assert!(serialized.contains("g = 150"));
    assert!(serialized.contains("b = 243"));
    let decoded: RgbColor = toml::from_str(&serialized).expect("deserialize color");
    assert_eq!(decoded, color);
}

#[test]
fn test_rgb_color_from_hex_valid() {
    assert_eq!(
        RgbColor::from_hex("#ffffff").unwrap(),
        RgbColor::new(255, 255, 255)
    );
    assert_eq!(
        RgbColor::from_hex("000000").unwrap(),
        RgbColor::new(0, 0, 0)
    );
    assert_eq!(
        RgbColor::from_hex("#385E72").unwrap(),
        RgbColor::new(0x38, 0x5e, 0x72)
    );
    assert_eq!(
        RgbColor::from_hex("#abc").unwrap(),
        RgbColor::new(0xaa, 0xbb, 0xcc)
    );
    assert_eq!(
        RgbColor::from_hex("f0a").unwrap(),
        RgbColor::new(0xff, 0x00, 0xaa)
    );
    assert_eq!(
        RgbColor::from_hex("0x123456").unwrap(),
        RgbColor::new(0x12, 0x34, 0x56)
    );

    let mat_rgb: material_colors::color::Rgb = RgbColor::new(10, 20, 30).into();
    assert_eq!(mat_rgb.red, 10);
    assert_eq!(mat_rgb.green, 20);
    assert_eq!(mat_rgb.blue, 30);
}

#[test]
fn test_rgb_color_from_hex_invalid() {
    assert!(RgbColor::from_hex("").is_err());
    assert!(RgbColor::from_hex("#").is_err());
    assert!(RgbColor::from_hex("#12").is_err());
    assert!(RgbColor::from_hex("#1234").is_err());
    assert!(RgbColor::from_hex("#1234567").is_err());
    assert!(RgbColor::from_hex("#12g456").is_err());
    assert!(RgbColor::from_hex("€€").is_err());
    assert!(RgbColor::from_hex("#😀a").is_err());
    assert!(RgbColor::from_hex("красный").is_err());
}

#[test]
fn test_wcag_luminance_contrast_ratio_and_levels() {
    let black = RgbColor::new(0, 0, 0);
    let white = RgbColor::new(255, 255, 255);

    assert!((black.relative_luminance() - 0.0).abs() < 1e-12);
    assert!((white.relative_luminance() - 1.0).abs() < 1e-12);

    // Maximum contrast: black vs white == 21.0 (AAA)
    let bw = black.contrast_ratio(&white);
    let wb = white.contrast_ratio(&black);
    assert!((bw - 21.0).abs() < 1e-9, "Expected 21.0, got {bw}");
    assert!((bw - wb).abs() < 1e-12, "Contrast ratio must be symmetric");
    assert_eq!(black.wcag_level(&white), WcagLevel::Aaa);
    assert_eq!(WcagLevel::Aaa.as_badge(), "AAA");

    // Minimum contrast: identical colors == 1.0 (Fail / LOW)
    let sample = RgbColor::new(0x1a, 0x2b, 0x3c);
    let same = sample.contrast_ratio(&sample);
    assert!((same - 1.0).abs() < 1e-12, "Expected 1.0, got {same}");
    assert_eq!(sample.wcag_level(&sample), WcagLevel::Fail);
    assert_eq!(WcagLevel::Fail.as_badge(), "LOW");

    // Symmetry on arbitrary pair
    let accent = RgbColor::new(0xe0, 0xd0, 0xc0);
    assert!(
        (sample.contrast_ratio(&accent) - accent.contrast_ratio(&sample)).abs() < 1e-12,
        "Contrast ratio must be symmetric for arbitrary colors"
    );

    // WCAG AA threshold (>= 4.5, < 7.0): #767676 on #ffffff is ~4.54:1
    let aa_gray = RgbColor::new(0x76, 0x76, 0x76);
    let aa_ratio = aa_gray.contrast_ratio(&white);
    assert!(
        (4.5..7.0).contains(&aa_ratio),
        "Expected AA ratio in 4.5..7.0, got {aa_ratio}"
    );
    assert_eq!(aa_gray.wcag_level(&white), WcagLevel::Aa);
    assert_eq!(WcagLevel::Aa.as_badge(), "AA");

    // WCAG AA-Large threshold (>= 3.0, < 4.5): #949494 on #ffffff is ~3.03:1
    let aa_large_gray = RgbColor::new(0x94, 0x94, 0x94);
    let aa_large_ratio = aa_large_gray.contrast_ratio(&white);
    assert!(
        (3.0..4.5).contains(&aa_large_ratio),
        "Expected AA-Large ratio in 3.0..4.5, got {aa_large_ratio}"
    );
    assert_eq!(aa_large_gray.wcag_level(&white), WcagLevel::AaLarge);
    assert_eq!(WcagLevel::AaLarge.as_badge(), "AA-L");

    // WCAG Fail (< 3.0): #b0b0b0 on #ffffff is ~2.18:1
    let low_gray = RgbColor::new(0xb0, 0xb0, 0xb0);
    let low_ratio = low_gray.contrast_ratio(&white);
    assert!(
        low_ratio < 3.0,
        "Expected Fail ratio < 3.0, got {low_ratio}"
    );
    assert_eq!(low_gray.wcag_level(&white), WcagLevel::Fail);
}

#[test]
fn test_wcag_lut_matches_reference_formula_and_from_ratio() {
    fn ref_lum(c: RgbColor) -> f64 {
        fn lin(ch: u8) -> f64 {
            let v = f64::from(ch) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
    }

    for v in 0..=255u8 {
        let c = RgbColor::new(v, 255 - v, v.wrapping_mul(3));
        assert!(
            (c.relative_luminance() - ref_lum(c)).abs() < 1e-12,
            "LUT mismatch for {c:?}"
        );
    }

    assert_eq!(WcagLevel::from_ratio(7.0), WcagLevel::Aaa);
    assert_eq!(WcagLevel::from_ratio(6.99), WcagLevel::Aa);
    assert_eq!(WcagLevel::from_ratio(4.5), WcagLevel::Aa);
    assert_eq!(WcagLevel::from_ratio(4.49), WcagLevel::AaLarge);
    assert_eq!(WcagLevel::from_ratio(3.0), WcagLevel::AaLarge);
    assert_eq!(WcagLevel::from_ratio(2.99), WcagLevel::Fail);
}
