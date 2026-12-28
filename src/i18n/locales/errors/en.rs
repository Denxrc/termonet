//! English localization strings for `errors`.

use super::ErrorStrings;

pub const ERROR_EN: ErrorStrings = ErrorStrings {
    prefix_io: "I/O error",
    prefix_image: "Image processing error",
    prefix_video: "Video decoding error",
    prefix_toml_de: "TOML deserialization error",
    prefix_toml_ser: "TOML serialization error",
    prefix_template: "Template engine error",
    prefix_wallpaper: "Wallpaper detection error",
    prefix_config: "Configuration error",
    prefix_registry: "Registry error",
    filters: super::filters::EN,
    cli: super::cli::EN,
    template: super::template::EN,
    core: super::core::EN,
    #[cfg(feature = "wallpaper")]
    wallpaper: super::wallpaper::EN,
    #[cfg(any(feature = "registry", feature = "tui"))]
    registry: super::registry::EN,
};
