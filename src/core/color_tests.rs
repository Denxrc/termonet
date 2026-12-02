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
