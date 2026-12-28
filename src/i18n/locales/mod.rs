//! Modular localization catalog organized by application domain.

pub mod cli;
pub mod errors;
#[cfg(feature = "tui")]
pub mod tui;
#[cfg(feature = "tui")]
pub mod wizard;

pub use cli::CliStrings;
#[cfg(any(feature = "registry", feature = "tui"))]
pub use errors::RegistryErrorStrings;
#[cfg(feature = "wallpaper")]
pub use errors::WallpaperErrorStrings;
pub use errors::{
    CliErrorStrings, CoreErrorStrings, ErrorStrings, FilterErrorStrings, TemplateErrorStrings,
};
#[cfg(feature = "tui")]
pub use tui::TuiStrings;
#[cfg(feature = "tui")]
pub use wizard::WizardStrings;

/// Root translation catalog combining domain-specific sub-catalogs.
pub struct Translations {
    #[cfg(feature = "tui")]
    pub tui: TuiStrings,
    #[cfg(feature = "tui")]
    pub wizard: WizardStrings,
    pub cli: CliStrings,
    pub err: ErrorStrings,
}

impl Translations {
    /// Returns the localized display name for a built-in holiday.
    #[cfg(feature = "tui")]
    #[must_use]
    pub const fn holiday_name(&self, id: crate::core::HolidayId) -> &'static str {
        self.tui.holiday_name(id)
    }
}

/// Complete English translation catalog.
pub const EN_TRANSLATIONS: Translations = Translations {
    #[cfg(feature = "tui")]
    tui: tui::TUI_EN,
    #[cfg(feature = "tui")]
    wizard: wizard::WIZARD_EN,
    cli: cli::CLI_EN,
    err: errors::ERROR_EN,
};

/// Complete Russian translation catalog.
pub const RU_TRANSLATIONS: Translations = Translations {
    #[cfg(feature = "tui")]
    tui: tui::TUI_RU,
    #[cfg(feature = "tui")]
    wizard: wizard::WIZARD_RU,
    cli: cli::CLI_RU,
    err: errors::ERROR_RU,
};
