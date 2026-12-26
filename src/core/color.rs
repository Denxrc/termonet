//! Color structures and conversions for Material You and terminal palettes.

use serde::{Deserialize, Serialize};

const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

/// WCAG 2.1 contrast compliance level for foreground/background color pairs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WcagLevel {
    /// Enhanced contrast (>= 7.0:1).
    Aaa,
    /// Standard normal-text contrast (>= 4.5:1).
    Aa,
    /// Large-text / UI component contrast (>= 3.0:1).
    AaLarge,
    /// Below minimum WCAG 2.1 threshold (< 3.0:1).
    Fail,
}

impl WcagLevel {
    /// Classifies a precomputed WCAG 2.1 contrast ratio without recomputing luminance.
    #[must_use]
    pub const fn from_ratio(ratio: f64) -> Self {
        if ratio >= 7.0 {
            Self::Aaa
        } else if ratio >= 4.5 {
            Self::Aa
        } else if ratio >= 3.0 {
            Self::AaLarge
        } else {
            Self::Fail
        }
    }

    /// Returns a compact uppercase badge label suitable for TUI indicators.
    #[must_use]
    pub const fn as_badge(self) -> &'static str {
        match self {
            Self::Aaa => "AAA",
            Self::Aa => "AA",
            Self::AaLarge => "AA-L",
            Self::Fail => "LOW",
        }
    }
}

/// Represents an sRGB color with 8-bit channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RgbColor {
    /// Creates a new RGB color.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Formats the color as a standard lowercase HEX string with a leading hash (e.g. "#1a2b3c").
    #[must_use]
    pub fn to_hex(&self) -> String {
        let bytes = [
            b'#',
            HEX_DIGITS[(self.r >> 4) as usize],
            HEX_DIGITS[(self.r & 0xf) as usize],
            HEX_DIGITS[(self.g >> 4) as usize],
            HEX_DIGITS[(self.g & 0xf) as usize],
            HEX_DIGITS[(self.b >> 4) as usize],
            HEX_DIGITS[(self.b & 0xf) as usize],
        ];
        std::str::from_utf8(&bytes).unwrap_or("#000000").to_string()
    }

    /// Formats the color as a 6-character lowercase HEX string without a leading hash (e.g. "1a2b3c").
    #[must_use]
    pub fn to_hex_stripped(&self) -> String {
        let bytes = [
            HEX_DIGITS[(self.r >> 4) as usize],
            HEX_DIGITS[(self.r & 0xf) as usize],
            HEX_DIGITS[(self.g >> 4) as usize],
            HEX_DIGITS[(self.g & 0xf) as usize],
            HEX_DIGITS[(self.b >> 4) as usize],
            HEX_DIGITS[(self.b & 0xf) as usize],
        ];
        std::str::from_utf8(&bytes).unwrap_or("000000").to_string()
    }

    /// Parses an sRGB color from a HEX string (e.g. "#1a2b3c", "1a2b3c", "#abc", "abc", "0x1a2b3c").
    pub fn from_hex(s: &str) -> crate::error::Result<Self> {
        let trimmed = s.trim();
        let hex = if let Some(stripped) = trimmed.strip_prefix('#') {
            stripped
        } else if let Some(stripped) = trimmed
            .strip_prefix("0x")
            .or_else(|| trimmed.strip_prefix("0X"))
        {
            stripped
        } else {
            trimmed
        };

        if !hex.is_ascii() {
            return Err(crate::error::TermonetError::Config(format!(
                "Invalid hex color '{s}': expected #RRGGBB or #RGB"
            )));
        }

        let parse_nibble = |b: u8| -> std::result::Result<u8, ()> {
            match b {
                b'0'..=b'9' => Ok(b - b'0'),
                b'a'..=b'f' => Ok(b - b'a' + 10),
                b'A'..=b'F' => Ok(b - b'A' + 10),
                _ => Err(()),
            }
        };

        let bytes = hex.as_bytes();
        if hex.len() == 6 {
            let n0 = parse_nibble(bytes[0]).map_err(|()| {
                crate::error::TermonetError::Config(format!("Invalid hex color '{s}'"))
            })?;
            let n1 = parse_nibble(bytes[1]).map_err(|()| {
                crate::error::TermonetError::Config(format!("Invalid hex color '{s}'"))
            })?;
            let n2 = parse_nibble(bytes[2]).map_err(|()| {
                crate::error::TermonetError::Config(format!("Invalid hex color '{s}'"))
            })?;
            let n3 = parse_nibble(bytes[3]).map_err(|()| {
                crate::error::TermonetError::Config(format!("Invalid hex color '{s}'"))
            })?;
            let n4 = parse_nibble(bytes[4]).map_err(|()| {
                crate::error::TermonetError::Config(format!("Invalid hex color '{s}'"))
            })?;
            let n5 = parse_nibble(bytes[5]).map_err(|()| {
                crate::error::TermonetError::Config(format!("Invalid hex color '{s}'"))
            })?;
            let r = (n0 << 4) | n1;
            let g = (n2 << 4) | n3;
            let b = (n4 << 4) | n5;
            Ok(Self::new(r, g, b))
        } else if hex.len() == 3 {
            let n0 = parse_nibble(bytes[0]).map_err(|()| {
                crate::error::TermonetError::Config(format!("Invalid hex color '{s}'"))
            })?;
            let n1 = parse_nibble(bytes[1]).map_err(|()| {
                crate::error::TermonetError::Config(format!("Invalid hex color '{s}'"))
            })?;
            let n2 = parse_nibble(bytes[2]).map_err(|()| {
                crate::error::TermonetError::Config(format!("Invalid hex color '{s}'"))
            })?;
            let r = (n0 << 4) | n0;
            let g = (n1 << 4) | n1;
            let b = (n2 << 4) | n2;
            Ok(Self::new(r, g, b))
        } else {
            Err(crate::error::TermonetError::Config(format!(
                "Invalid hex color '{s}': expected #RRGGBB or #RGB"
            )))
        }
    }

    /// Computes W3C WCAG 2.1 relative luminance in `[0.0, 1.0]`.
    #[must_use]
    pub fn relative_luminance(&self) -> f64 {
        static SRGB_LINEAR_LUT: std::sync::LazyLock<[f64; 256]> = std::sync::LazyLock::new(|| {
            std::array::from_fn(|i| {
                let c = (i as f64) / 255.0;
                if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            })
        });
        let lut = &*SRGB_LINEAR_LUT;
        0.2126 * lut[self.r as usize]
            + 0.7152 * lut[self.g as usize]
            + 0.0722 * lut[self.b as usize]
    }

    /// Computes the symmetric W3C WCAG 2.1 contrast ratio against `other` in `[1.0, 21.0]`.
    #[must_use]
    pub fn contrast_ratio(&self, other: &Self) -> f64 {
        let l1 = self.relative_luminance();
        let l2 = other.relative_luminance();
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    /// Classifies the WCAG 2.1 contrast level between `self` and `other`.
    #[must_use]
    pub fn wcag_level(&self, other: &Self) -> WcagLevel {
        WcagLevel::from_ratio(self.contrast_ratio(other))
    }
}

impl From<material_colors::color::Rgb> for RgbColor {
    fn from(c: material_colors::color::Rgb) -> Self {
        Self::new(c.red, c.green, c.blue)
    }
}

impl From<RgbColor> for material_colors::color::Rgb {
    fn from(c: RgbColor) -> Self {
        Self::new(c.r, c.g, c.b)
    }
}

#[cfg(feature = "tui")]
impl From<RgbColor> for ratatui::style::Color {
    fn from(c: RgbColor) -> Self {
        ratatui::style::Color::Rgb(c.r, c.g, c.b)
    }
}

/// Represents the standard 16 terminal ANSI colors (color0 through color15).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TerminalPalette {
    pub color0: RgbColor,
    pub color1: RgbColor,
    pub color2: RgbColor,
    pub color3: RgbColor,
    pub color4: RgbColor,
    pub color5: RgbColor,
    pub color6: RgbColor,
    pub color7: RgbColor,
    pub color8: RgbColor,
    pub color9: RgbColor,
    pub color10: RgbColor,
    pub color11: RgbColor,
    pub color12: RgbColor,
    pub color13: RgbColor,
    pub color14: RgbColor,
    pub color15: RgbColor,
    pub background: RgbColor,
    pub foreground: RgbColor,
    pub cursor: RgbColor,
}

/// Material You scheme role colors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterialScheme {
    pub primary: RgbColor,
    pub on_primary: RgbColor,
    pub primary_container: RgbColor,
    pub on_primary_container: RgbColor,
    pub secondary: RgbColor,
    pub on_secondary: RgbColor,
    pub secondary_container: RgbColor,
    pub on_secondary_container: RgbColor,
    pub tertiary: RgbColor,
    pub on_tertiary: RgbColor,
    pub error: RgbColor,
    pub on_error: RgbColor,
    pub surface: RgbColor,
    pub on_surface: RgbColor,
    pub surface_variant: RgbColor,
    pub on_surface_variant: RgbColor,
    pub background: RgbColor,
    pub on_background: RgbColor,
    pub outline: RgbColor,
}

impl From<material_colors::scheme::Scheme> for MaterialScheme {
    fn from(s: material_colors::scheme::Scheme) -> Self {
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

#[cfg(test)]
#[path = "color_test.rs"]
mod tests;
