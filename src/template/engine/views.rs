//! Serializable MiniJinja context views for color schemes and terminal palettes.

use minijinja::Value;
use serde::Serialize;

use crate::core::{MaterialScheme, RgbColor, TerminalPalette};

#[derive(Serialize)]
pub(super) struct RgbColorView {
    r: u8,
    g: u8,
    b: u8,
    hex: String,
    strip: String,
    rgb: String,
}

impl From<RgbColor> for RgbColorView {
    fn from(c: RgbColor) -> Self {
        let hex = c.to_hex();
        let strip = hex[1..].to_string();
        let rgb = format!("{}, {}, {}", c.r, c.g, c.b);
        Self {
            r: c.r,
            g: c.g,
            b: c.b,
            hex,
            strip,
            rgb,
        }
    }
}

#[derive(Serialize)]
pub(super) struct MaterialSchemeView {
    primary: RgbColorView,
    on_primary: RgbColorView,
    primary_container: RgbColorView,
    on_primary_container: RgbColorView,
    secondary: RgbColorView,
    on_secondary: RgbColorView,
    secondary_container: RgbColorView,
    on_secondary_container: RgbColorView,
    tertiary: RgbColorView,
    on_tertiary: RgbColorView,
    error: RgbColorView,
    on_error: RgbColorView,
    surface: RgbColorView,
    on_surface: RgbColorView,
    surface_variant: RgbColorView,
    on_surface_variant: RgbColorView,
    background: RgbColorView,
    on_background: RgbColorView,
    outline: RgbColorView,
}

impl From<&MaterialScheme> for MaterialSchemeView {
    fn from(s: &MaterialScheme) -> Self {
        Self {
            primary: s.primary.into(),
            on_primary: s.on_primary.into(),
            primary_container: s.primary_container.into(),
            on_primary_container: s.on_primary_container.into(),
            secondary: s.secondary.into(),
            on_secondary: s.on_secondary.into(),
            secondary_container: s.secondary_container.into(),
            on_secondary_container: s.on_secondary_container.into(),
            tertiary: s.tertiary.into(),
            on_tertiary: s.on_tertiary.into(),
            error: s.error.into(),
            on_error: s.on_error.into(),
            surface: s.surface.into(),
            on_surface: s.on_surface.into(),
            surface_variant: s.surface_variant.into(),
            on_surface_variant: s.on_surface_variant.into(),
            background: s.background.into(),
            on_background: s.on_background.into(),
            outline: s.outline.into(),
        }
    }
}

#[derive(Serialize)]
pub(super) struct TerminalPaletteView {
    color0: RgbColorView,
    color1: RgbColorView,
    color2: RgbColorView,
    color3: RgbColorView,
    color4: RgbColorView,
    color5: RgbColorView,
    color6: RgbColorView,
    color7: RgbColorView,
    color8: RgbColorView,
    color9: RgbColorView,
    color10: RgbColorView,
    color11: RgbColorView,
    color12: RgbColorView,
    color13: RgbColorView,
    color14: RgbColorView,
    color15: RgbColorView,
    background: RgbColorView,
    foreground: RgbColorView,
    cursor: RgbColorView,
}

impl From<&TerminalPalette> for TerminalPaletteView {
    fn from(t: &TerminalPalette) -> Self {
        Self {
            color0: t.color0.into(),
            color1: t.color1.into(),
            color2: t.color2.into(),
            color3: t.color3.into(),
            color4: t.color4.into(),
            color5: t.color5.into(),
            color6: t.color6.into(),
            color7: t.color7.into(),
            color8: t.color8.into(),
            color9: t.color9.into(),
            color10: t.color10.into(),
            color11: t.color11.into(),
            color12: t.color12.into(),
            color13: t.color13.into(),
            color14: t.color14.into(),
            color15: t.color15.into(),
            background: t.background.into(),
            foreground: t.foreground.into(),
            cursor: t.cursor.into(),
        }
    }
}

#[derive(Serialize)]
pub(super) struct TemplateContext {
    pub(super) seed_color: Value,
    pub(super) light: Value,
    pub(super) dark: Value,
    pub(super) active: Value,
    pub(super) theme: Value,
    pub(super) terminal: Value,
    pub(super) terminal_dark: Value,
    pub(super) terminal_light: Value,
}
