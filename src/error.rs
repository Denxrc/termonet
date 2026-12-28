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

impl fmt::Display for TermonetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "I/O error: {err}"),
            #[cfg(feature = "images")]
            Self::Image(err) => write!(f, "Image processing error: {err}"),
            #[cfg(feature = "video")]
            Self::Video(msg) => write!(f, "Video decoding error: {msg}"),
            Self::TomlDe(err) => write!(f, "TOML deserialization error: {err}"),
            Self::TomlSer(err) => write!(f, "TOML serialization error: {err}"),
            Self::Template(msg) => write!(f, "Template engine error: {msg}"),
            Self::WallpaperNotFound(msg) => write!(f, "Wallpaper detection error: {msg}"),
            Self::Config(msg) => write!(f, "Configuration error: {msg}"),
            Self::Registry(msg) => write!(f, "Registry error: {msg}"),
        }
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
