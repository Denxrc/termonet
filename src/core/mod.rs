//! Core graphics and color generation modules.

pub mod color;
pub mod holiday;
#[cfg(feature = "images")]
pub mod image;
pub mod palette;
pub mod presets;
#[cfg(feature = "video")]
pub mod video;

pub use color::{MaterialScheme, RgbColor, TerminalPalette, WcagLevel};
pub use holiday::{AtmosphereKind, CalendarDate, DateRange, HolidayId, HolidayMode, HolidaySpec};
#[cfg(feature = "images")]
pub use image::{load_and_preprocess_image, to_material_pixels};
pub use palette::{GeneratedPalette, PaletteOptions, SchemeVariant};
pub use presets::{PresetInfo, PresetOrigin, ResolvedPreset};
