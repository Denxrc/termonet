//! Configuration management, paths, and settings.

pub mod paths;
pub mod settings;
pub mod state;

pub use crate::core::{HolidayId, HolidayMode, PaletteOptions, SchemeVariant};
pub use paths::AppPaths;
pub use settings::{
    AppConfig, DisplayServer, FontMode, Language, TuiStyle, TuiTheme, WallpaperBackend,
};
pub use state::{AppStateCache, CacheSource};
