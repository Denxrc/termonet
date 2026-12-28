use super::*;
use std::error::Error;
use std::io;

#[test]
fn test_display_and_source_for_string_variants() {
    let cases = [
        (
            TermonetError::Template("bad syntax".into()),
            "Template engine error: bad syntax",
        ),
        (
            TermonetError::WallpaperNotFound("no daemon".into()),
            "Wallpaper detection error: no daemon",
        ),
        (
            TermonetError::Config("invalid key".into()),
            "Configuration error: invalid key",
        ),
        (
            TermonetError::Registry("bad sha256".into()),
            "Registry error: bad sha256",
        ),
        #[cfg(feature = "video")]
        (
            TermonetError::Video("truncated packet".into()),
            "Video decoding error: truncated packet",
        ),
    ];

    for (err, expected) in cases {
        assert_eq!(err.to_string(), expected);
        assert!(err.source().is_none());
    }
}

#[test]
fn test_from_io_error_preserves_display_and_source() {
    let io_err = io::Error::new(io::ErrorKind::NotFound, "missing file");
    let err: TermonetError = io_err.into();

    assert!(matches!(err, TermonetError::Io(_)));
    assert_eq!(err.to_string(), "I/O error: missing file");
    let source = err.source().expect("Io error must expose source");
    assert_eq!(source.to_string(), "missing file");
}

#[test]
fn test_from_toml_de_error_preserves_display_and_source() {
    let de_err = toml::from_str::<toml::Value>("= invalid").unwrap_err();
    let inner_msg = de_err.to_string();
    let err: TermonetError = de_err.into();

    assert!(matches!(err, TermonetError::TomlDe(_)));
    assert_eq!(
        err.to_string(),
        format!("TOML deserialization error: {inner_msg}")
    );
    let source = err.source().expect("TomlDe error must expose source");
    assert_eq!(source.to_string(), inner_msg);
}

#[test]
fn test_from_toml_ser_error_preserves_display_and_source() {
    struct FailingSerialize;

    impl serde::Serialize for FailingSerialize {
        fn serialize<S>(&self, _serializer: S) -> std::result::Result<S::Ok, S::Error>
        where
            S: serde::Serializer,
        {
            Err(serde::ser::Error::custom("cannot serialize"))
        }
    }

    let ser_err = toml::to_string(&FailingSerialize).unwrap_err();
    let inner_msg = ser_err.to_string();
    let err: TermonetError = ser_err.into();

    assert!(matches!(err, TermonetError::TomlSer(_)));
    assert_eq!(
        err.to_string(),
        format!("TOML serialization error: {inner_msg}")
    );
    let source = err.source().expect("TomlSer error must expose source");
    assert_eq!(source.to_string(), inner_msg);
}

#[cfg(feature = "images")]
#[test]
fn test_from_image_error_preserves_display_and_source() {
    let img_err = image::ImageError::IoError(io::Error::new(io::ErrorKind::InvalidData, "bad png"));
    let inner_msg = img_err.to_string();
    let err: TermonetError = img_err.into();

    assert!(matches!(err, TermonetError::Image(_)));
    assert_eq!(
        err.to_string(),
        format!("Image processing error: {inner_msg}")
    );
    let source = err.source().expect("Image error must expose source");
    assert_eq!(source.to_string(), inner_msg);
}
