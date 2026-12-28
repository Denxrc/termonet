//! Lazy MiniJinja `Object` views for color schemes and terminal palettes.
//!
//! Avoids eagerly allocating 231 hex/strip/rgb strings for colors a template never references.

use std::sync::Arc;

use minijinja::Value;
use minijinja::value::{Enumerator, Object};

use crate::core::{GeneratedPalette, MaterialScheme, RgbColor, TerminalPalette};

const RGB_KEYS: &[&str] = &["r", "g", "b", "hex", "strip", "rgb"];

const SCHEME_KEYS: &[&str] = &[
    "primary",
    "on_primary",
    "primary_container",
    "on_primary_container",
    "secondary",
    "on_secondary",
    "secondary_container",
    "on_secondary_container",
    "tertiary",
    "on_tertiary",
    "error",
    "on_error",
    "surface",
    "on_surface",
    "surface_variant",
    "on_surface_variant",
    "background",
    "on_background",
    "outline",
];

const TERMINAL_KEYS: &[&str] = &[
    "color0",
    "color1",
    "color2",
    "color3",
    "color4",
    "color5",
    "color6",
    "color7",
    "color8",
    "color9",
    "color10",
    "color11",
    "color12",
    "color13",
    "color14",
    "color15",
    "background",
    "foreground",
    "cursor",
];

const CONTEXT_KEYS: &[&str] = &[
    "seed_color",
    "light",
    "dark",
    "active",
    "theme",
    "terminal",
    "terminal_dark",
    "terminal_light",
    "is_dark",
    "mode",
];

#[derive(Debug)]
pub(super) struct RgbColorObject(RgbColor);

impl RgbColorObject {
    pub(super) const fn new(color: RgbColor) -> Self {
        Self(color)
    }

    pub(super) const fn color(&self) -> RgbColor {
        self.0
    }

    pub(super) fn into_value(color: RgbColor) -> Value {
        Value::from_object(Self::new(color))
    }
}

impl Object for RgbColorObject {
    fn render(self: &Arc<Self>, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.0.r, self.0.g, self.0.b)
    }

    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        match key.as_str()? {
            "r" => Some(Value::from(self.0.r)),
            "g" => Some(Value::from(self.0.g)),
            "b" => Some(Value::from(self.0.b)),
            "hex" => Some(Value::from(self.0.to_hex())),
            "strip" => Some(Value::from(self.0.to_hex_stripped())),
            "rgb" => Some(Value::from(format!(
                "{}, {}, {}",
                self.0.r, self.0.g, self.0.b
            ))),
            _ => None,
        }
    }

    fn enumerate(self: &Arc<Self>) -> Enumerator {
        Enumerator::Str(RGB_KEYS)
    }
}

#[derive(Debug)]
struct MaterialSchemeObject(MaterialScheme);

impl Object for MaterialSchemeObject {
    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        let color = match key.as_str()? {
            "primary" => self.0.primary,
            "on_primary" => self.0.on_primary,
            "primary_container" => self.0.primary_container,
            "on_primary_container" => self.0.on_primary_container,
            "secondary" => self.0.secondary,
            "on_secondary" => self.0.on_secondary,
            "secondary_container" => self.0.secondary_container,
            "on_secondary_container" => self.0.on_secondary_container,
            "tertiary" => self.0.tertiary,
            "on_tertiary" => self.0.on_tertiary,
            "error" => self.0.error,
            "on_error" => self.0.on_error,
            "surface" => self.0.surface,
            "on_surface" => self.0.on_surface,
            "surface_variant" => self.0.surface_variant,
            "on_surface_variant" => self.0.on_surface_variant,
            "background" => self.0.background,
            "on_background" => self.0.on_background,
            "outline" => self.0.outline,
            _ => return None,
        };
        Some(Value::from_object(RgbColorObject(color)))
    }

    fn enumerate(self: &Arc<Self>) -> Enumerator {
        Enumerator::Str(SCHEME_KEYS)
    }
}

#[derive(Debug)]
struct TerminalPaletteObject(TerminalPalette);

impl Object for TerminalPaletteObject {
    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        let color = match key.as_str()? {
            "color0" => self.0.color0,
            "color1" => self.0.color1,
            "color2" => self.0.color2,
            "color3" => self.0.color3,
            "color4" => self.0.color4,
            "color5" => self.0.color5,
            "color6" => self.0.color6,
            "color7" => self.0.color7,
            "color8" => self.0.color8,
            "color9" => self.0.color9,
            "color10" => self.0.color10,
            "color11" => self.0.color11,
            "color12" => self.0.color12,
            "color13" => self.0.color13,
            "color14" => self.0.color14,
            "color15" => self.0.color15,
            "background" => self.0.background,
            "foreground" => self.0.foreground,
            "cursor" => self.0.cursor,
            _ => return None,
        };
        Some(Value::from_object(RgbColorObject(color)))
    }

    fn enumerate(self: &Arc<Self>) -> Enumerator {
        Enumerator::Str(TERMINAL_KEYS)
    }
}

#[derive(Debug)]
pub(super) struct PaletteContextObject {
    seed_color: Value,
    light: Value,
    dark: Value,
    terminal_dark: Value,
    terminal_light: Value,
    is_dark: bool,
}

impl PaletteContextObject {
    pub(super) fn from_palette(palette: &GeneratedPalette, is_dark: bool) -> Value {
        Value::from_object(Self {
            seed_color: Value::from_object(RgbColorObject(palette.seed_color)),
            light: Value::from_object(MaterialSchemeObject(palette.light.clone())),
            dark: Value::from_object(MaterialSchemeObject(palette.dark.clone())),
            terminal_dark: Value::from_object(TerminalPaletteObject(palette.terminal.clone())),
            terminal_light: Value::from_object(TerminalPaletteObject(
                palette.terminal_light.clone(),
            )),
            is_dark,
        })
    }
}

impl Object for PaletteContextObject {
    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        match key.as_str()? {
            "seed_color" => Some(self.seed_color.clone()),
            "light" => Some(self.light.clone()),
            "dark" => Some(self.dark.clone()),
            "active" | "theme" => Some(if self.is_dark {
                self.dark.clone()
            } else {
                self.light.clone()
            }),
            "terminal" => Some(if self.is_dark {
                self.terminal_dark.clone()
            } else {
                self.terminal_light.clone()
            }),
            "terminal_dark" => Some(self.terminal_dark.clone()),
            "terminal_light" => Some(self.terminal_light.clone()),
            "is_dark" => Some(Value::from(self.is_dark)),
            "mode" => Some(Value::from(if self.is_dark { "dark" } else { "light" })),
            _ => None,
        }
    }

    fn enumerate(self: &Arc<Self>) -> Enumerator {
        Enumerator::Str(CONTEXT_KEYS)
    }
}
