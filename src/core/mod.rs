//! Core graphics and color generation modules.

pub mod color;
#[cfg(feature = "images")]
pub mod image;
pub mod palette;
pub mod presets;

pub use color::{MaterialScheme, RgbColor, TerminalPalette, WcagLevel};
#[cfg(feature = "images")]
pub use image::{load_and_preprocess_image, to_material_pixels};
pub use palette::{GeneratedPalette, PaletteOptions, SchemeVariant};
pub use presets::{PresetInfo, PresetOrigin, ResolvedPreset};
