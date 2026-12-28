//! Error types and result definitions for Termonet.

use std::fmt;

/// Core error enumeration representing any failure in Termonet operations.
#[derive(Debug)]
pub enum TermonetError {
    /// Standard I/O operations failure (e.g. file read/write, permissions).
    Io(std::io::Error),

    /// Image processing or decoding error.
    #[cfg(feature = "images")]
    Image(image::ImageError),

    /// Video container demuxing or frame decoding error.
    #[cfg(feature = "video")]
    Video(String),

    /// Deserialization error when parsing TOML configurations or rules.
    TomlDe(toml::de::Error),

    /// Serialization error when generating TOML configurations.
    TomlSer(toml::ser::Error),

    /// Template parsing or rendering error.
    Template(String),

    /// Wallpaper detection failure across display servers or desktop environments.
    WallpaperNotFound(String),

    /// Configuration validation or parsing error.
    Config(String),

    /// External template repository or registry operation error.
    Registry(String),
}

/// Localized display wrapper for [`TermonetError`] using a specific [`crate::i18n::Translations`] catalog.
pub struct LocalizedTermonetError<'a> {
    err: &'a TermonetError,
    translations: &'a crate::i18n::Translations,
}

impl fmt::Display for LocalizedTermonetError<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.err.fmt_with_translations(self.translations, f)
    }
}

impl TermonetError {
    fn fmt_with_translations(
        &self,
        t: &crate::i18n::Translations,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "{}: {err}", t.err.prefix_io),
            #[cfg(feature = "images")]
            Self::Image(err) => write!(f, "{}: {err}", t.err.prefix_image),
            #[cfg(feature = "video")]
            Self::Video(msg) => write!(f, "{}: {msg}", t.err.prefix_video),
            Self::TomlDe(err) => write!(f, "{}: {err}", t.err.prefix_toml_de),
            Self::TomlSer(err) => write!(f, "{}: {err}", t.err.prefix_toml_ser),
            Self::Template(msg) => write!(f, "{}: {msg}", t.err.prefix_template),
            Self::WallpaperNotFound(msg) => write!(f, "{}: {msg}", t.err.prefix_wallpaper),
            Self::Config(msg) => write!(f, "{}: {msg}", t.err.prefix_config),
            Self::Registry(msg) => write!(f, "{}: {msg}", t.err.prefix_registry),
        }
    }

    /// Returns a zero-allocation display adapter formatted with `translations`.
    #[must_use]
    pub fn display_with<'a>(
        &'a self,
        translations: &'a crate::i18n::Translations,
    ) -> LocalizedTermonetError<'a> {
        LocalizedTermonetError {
            err: self,
            translations,
        }
    }

    /// Returns a zero-allocation display adapter formatted with the active process language.
    #[must_use]
    pub fn display_current(&self) -> LocalizedTermonetError<'_> {
        self.display_with(crate::i18n::current())
    }

    /// Formats this error with the category prefix localized for `lang`.
    #[must_use]
    pub fn localized(&self, lang: crate::config::Language) -> String {
        self.display_with(crate::i18n::get_translations(lang))
            .to_string()
    }
}

impl fmt::Display for TermonetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_with_translations(&crate::i18n::EN_TRANSLATIONS, f)
    }
}

impl std::error::Error for TermonetError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            #[cfg(feature = "images")]
            Self::Image(err) => Some(err),
            Self::TomlDe(err) => Some(err),
            Self::TomlSer(err) => Some(err),
            #[cfg(feature = "video")]
            Self::Video(_) => None,
            Self::Template(_)
            | Self::WallpaperNotFound(_)
            | Self::Config(_)
            | Self::Registry(_) => None,
        }
    }
}

impl From<std::io::Error> for TermonetError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

#[cfg(feature = "images")]
impl From<image::ImageError> for TermonetError {
    fn from(err: image::ImageError) -> Self {
        Self::Image(err)
    }
}

impl From<toml::de::Error> for TermonetError {
    fn from(err: toml::de::Error) -> Self {
        Self::TomlDe(err)
    }
}

impl From<toml::ser::Error> for TermonetError {
    fn from(err: toml::ser::Error) -> Self {
        Self::TomlSer(err)
    }
}

/// Global Result type alias using `TermonetError`.
pub type Result<T> = std::result::Result<T, TermonetError>;

#[cfg(test)]
#[path = "error_test.rs"]
mod tests;
