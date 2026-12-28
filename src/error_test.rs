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

#[test]
fn test_localized_en_matches_display_and_ru_uses_russian_prefixes() {
    use crate::config::Language;
    use crate::i18n::RU_TRANSLATIONS;

    let mut cases: Vec<(TermonetError, &str)> = vec![
        (
            TermonetError::Io(io::Error::new(io::ErrorKind::NotFound, "missing file")),
            "Ошибка ввода-вывода: missing file",
        ),
        (
            TermonetError::Template("bad syntax".into()),
            "Ошибка шаблонизатора: bad syntax",
        ),
        (
            TermonetError::WallpaperNotFound("no daemon".into()),
            "Ошибка определения обоев: no daemon",
        ),
        (
            TermonetError::Config("invalid key".into()),
            "Ошибка конфигурации: invalid key",
        ),
        (
            TermonetError::Registry("bad sha256".into()),
            "Ошибка реестра: bad sha256",
        ),
    ];

    let de_err = toml::from_str::<toml::Value>("= invalid").unwrap_err();
    let de_msg = de_err.to_string();
    let expected_de_ru = format!("Ошибка чтения TOML: {de_msg}");
    cases.push((TermonetError::TomlDe(de_err), &expected_de_ru));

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
    let ser_msg = ser_err.to_string();
    let expected_ser_ru = format!("Ошибка записи TOML: {ser_msg}");
    cases.push((TermonetError::TomlSer(ser_err), &expected_ser_ru));

    #[cfg(feature = "video")]
    cases.push((
        TermonetError::Video("truncated packet".into()),
        "Ошибка декодирования видео: truncated packet",
    ));

    #[cfg(feature = "images")]
    let expected_img_ru = {
        let img_err =
            image::ImageError::IoError(io::Error::new(io::ErrorKind::InvalidData, "bad png"));
        let msg = format!("Ошибка обработки изображения: {img_err}");
        (img_err, msg)
    };
    #[cfg(feature = "images")]
    cases.push((TermonetError::Image(expected_img_ru.0), &expected_img_ru.1));

    for (err, expected_ru) in cases {
        assert_eq!(err.localized(Language::En), err.to_string());
        assert_eq!(err.localized(Language::Ru), expected_ru);
        assert_eq!(err.display_with(&RU_TRANSLATIONS).to_string(), expected_ru);
    }
}

#[test]
fn test_display_current_follows_active_language() {
    use crate::config::Language;

    let err = TermonetError::Config("bad value".into());
    crate::i18n::with_language(Language::Ru, || {
        assert_eq!(
            err.display_current().to_string(),
            "Ошибка конфигурации: bad value"
        );
    });
    crate::i18n::with_language(Language::En, || {
        assert_eq!(
            err.display_current().to_string(),
            "Configuration error: bad value"
        );
    });
}
