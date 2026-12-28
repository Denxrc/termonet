//! ERRORS localization strings.

pub mod cli;
pub mod core;
mod en;
pub mod filters;
#[cfg(any(feature = "registry", feature = "tui"))]
pub mod registry;
mod ru;
pub mod template;
#[cfg(feature = "wallpaper")]
pub mod wallpaper;

pub use cli::CliErrorStrings;
pub use core::CoreErrorStrings;
pub use filters::FilterErrorStrings;
#[cfg(any(feature = "registry", feature = "tui"))]
pub use registry::RegistryErrorStrings;
pub use template::TemplateErrorStrings;
#[cfg(feature = "wallpaper")]
pub use wallpaper::WallpaperErrorStrings;

pub use en::ERROR_EN;
pub use ru::ERROR_RU;

/// Localized string catalog for the `errors` domain.
pub struct ErrorStrings {
    pub prefix_io: &'static str,
    pub prefix_image: &'static str,
    pub prefix_video: &'static str,
    pub prefix_toml_de: &'static str,
    pub prefix_toml_ser: &'static str,
    pub prefix_template: &'static str,
    pub prefix_wallpaper: &'static str,
    pub prefix_config: &'static str,
    pub prefix_registry: &'static str,
    pub filters: FilterErrorStrings,
    pub cli: CliErrorStrings,
    pub template: TemplateErrorStrings,
    pub core: CoreErrorStrings,
    #[cfg(feature = "wallpaper")]
    pub wallpaper: WallpaperErrorStrings,
    #[cfg(any(feature = "registry", feature = "tui"))]
    pub registry: RegistryErrorStrings,
}

impl ErrorStrings {
    /// Returns all `(key, value)` pairs in this catalog for automated parity checks.
    #[cfg(test)]
    #[must_use]
    pub fn entries(&self) -> Vec<(&'static str, &'static str)> {
        let mut out = vec![
            ("prefix_io", self.prefix_io),
            ("prefix_image", self.prefix_image),
            ("prefix_video", self.prefix_video),
            ("prefix_toml_de", self.prefix_toml_de),
            ("prefix_toml_ser", self.prefix_toml_ser),
            ("prefix_template", self.prefix_template),
            ("prefix_wallpaper", self.prefix_wallpaper),
            ("prefix_config", self.prefix_config),
            ("prefix_registry", self.prefix_registry),
        ];
        out.extend(self.filters.entries());
        out.extend(self.cli.entries());
        out.extend(self.template.entries());
        out.extend(self.core.entries());
        #[cfg(feature = "wallpaper")]
        out.extend(self.wallpaper.entries());
        #[cfg(any(feature = "registry", feature = "tui"))]
        out.extend(self.registry.entries());
        out
    }
}
