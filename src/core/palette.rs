//! Palette extraction and Material You scheme generation.

use material_colors::{
    blend::harmonize, color::Rgb as MaterialRgb, dynamic_color::Variant, hct::Hct,
    theme::ThemeBuilder,
};
#[cfg(feature = "images")]
use material_colors::{
    quantize::{Quantizer, QuantizerCelebi},
    score::Score,
};
use serde::{Deserialize, Serialize};
use std::fmt;
#[cfg(feature = "images")]
use std::path::Path;
use std::str::FromStr;

use crate::core::color::{MaterialScheme, RgbColor, TerminalPalette};
#[cfg(feature = "images")]
use crate::core::image::{load_and_preprocess_image, to_material_pixels};
use crate::error::{Result, TermonetError};

/// Supported single-source Material 3 dynamic color scheme variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum SchemeVariant {
    #[default]
    Content,
    TonalSpot,
    Vibrant,
    Expressive,
    Fidelity,
    Monochrome,
    Neutral,
    Rainbow,
    FruitSalad,
}

impl SchemeVariant {
    /// All supported single-source Material 3 scheme variants in canonical order.
    pub const ALL: &'static [Self] = &[
        Self::Content,
        Self::TonalSpot,
        Self::Vibrant,
        Self::Expressive,
        Self::Fidelity,
        Self::Monochrome,
        Self::Neutral,
        Self::Rainbow,
        Self::FruitSalad,
    ];

    /// Returns the canonical kebab-case identifier for this variant.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Content => "content",
            Self::TonalSpot => "tonal-spot",
            Self::Vibrant => "vibrant",
            Self::Expressive => "expressive",
            Self::Fidelity => "fidelity",
            Self::Monochrome => "monochrome",
            Self::Neutral => "neutral",
            Self::Rainbow => "rainbow",
            Self::FruitSalad => "fruit-salad",
        }
    }

    /// Converts this variant to the corresponding `material-colors` dynamic scheme variant.
    #[must_use]
    pub const fn to_material_variant(self) -> Variant {
        match self {
            Self::Content => Variant::Content,
            Self::TonalSpot => Variant::TonalSpot,
            Self::Vibrant => Variant::Vibrant,
            Self::Expressive => Variant::Expressive,
            Self::Fidelity => Variant::Fidelity,
            Self::Monochrome => Variant::Monochrome,
            Self::Neutral => Variant::Neutral,
            Self::Rainbow => Variant::Rainbow,
            Self::FruitSalad => Variant::FruitSalad,
        }
    }
}

impl fmt::Display for SchemeVariant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for SchemeVariant {
    type Err = TermonetError;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "content" => Ok(Self::Content),
            "tonal-spot" | "tonal_spot" => Ok(Self::TonalSpot),
            "vibrant" => Ok(Self::Vibrant),
            "expressive" => Ok(Self::Expressive),
            "fidelity" => Ok(Self::Fidelity),
            "monochrome" => Ok(Self::Monochrome),
            "neutral" => Ok(Self::Neutral),
            "rainbow" => Ok(Self::Rainbow),
            "fruit-salad" | "fruit_salad" => Ok(Self::FruitSalad),
            _ => Err(TermonetError::Config(format!(
                "Invalid scheme variant '{}'. Expected one of: content, tonal-spot, vibrant, expressive, fidelity, monochrome, neutral, rainbow, fruit-salad",
                s.trim()
            ))),
        }
    }
}

/// Dynamic Material 3 palette generation options.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaletteOptions {
    /// Material 3 dynamic scheme algorithm variant.
    pub variant: SchemeVariant,
    /// Continuous contrast scaling level in `[-1.0, 1.0]`.
    pub contrast_level: f64,
}

impl Default for PaletteOptions {
    fn default() -> Self {
        Self {
            variant: SchemeVariant::Content,
            contrast_level: 0.0,
        }
    }
}

impl PaletteOptions {
    /// Validates a contrast level in `[-1.0, 1.0]` and normalizes `-0.0` to `0.0`.
    pub fn validate_contrast(level: f64) -> Result<f64> {
        if !level.is_finite() || !(-1.0..=1.0).contains(&level) {
            return Err(TermonetError::Config(format!(
                "Invalid contrast level '{level}': expected a finite number in range -1.0..=1.0"
            )));
        }
        Ok(if level == 0.0 { 0.0 } else { level })
    }

    /// Creates a validated and normalized `PaletteOptions` instance.
    pub fn normalized(variant: SchemeVariant, contrast_level: f64) -> Result<Self> {
        let contrast_level = Self::validate_contrast(contrast_level)?;
        Ok(Self {
            variant,
            contrast_level,
        })
    }

    /// Returns the contrast level scaled to integer milli-units for deterministic cache comparison.
    #[must_use]
    pub fn contrast_milli(&self) -> i32 {
        (self.contrast_level * 1000.0).round() as i32
    }
}

/// High-level structure containing both the Material You theme and the 16-color ANSI terminal palette.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeneratedPalette {
    /// Dominant seed color extracted from the wallpaper.
    pub seed_color: RgbColor,
    /// Light theme variant of Material You scheme.
    pub light: MaterialScheme,
    /// Dark theme variant of Material You scheme.
    pub dark: MaterialScheme,
    /// Terminal ANSI colors derived from tonal palettes and HCT color space (Dark theme).
    pub terminal: TerminalPalette,
    /// Terminal ANSI colors derived for Light theme.
    #[serde(default)]
    pub terminal_light: TerminalPalette,
}

impl GeneratedPalette {
    /// Returns the active MaterialScheme based on dark vs light preference.
    #[must_use]
    pub fn scheme_for(&self, is_dark: bool) -> &MaterialScheme {
        if is_dark { &self.dark } else { &self.light }
    }

    /// Returns the active TerminalPalette based on dark vs light preference.
    #[must_use]
    pub fn terminal_for(&self, is_dark: bool) -> &TerminalPalette {
        if is_dark {
            &self.terminal
        } else {
            &self.terminal_light
        }
    }
    /// Extracts colors and generates a complete Material You palette from an image file.
    ///
    /// # Arguments
    /// * `image_path` - Path to the image file (supports PNG, JPG, GIF, WebP).
    ///
    /// # Errors
    /// Returns `TermonetError` if file reading or decoding fails.
    #[cfg(feature = "images")]
    pub fn from_image_path<P: AsRef<Path>>(image_path: P) -> Result<Self> {
        Self::from_image_path_with_options(image_path, PaletteOptions::default())
    }

    /// Extracts colors and generates a complete Material You palette from an image file using custom engine options.
    ///
    /// # Errors
    /// Returns `TermonetError` if file reading or decoding fails.
    #[cfg(feature = "images")]
    pub fn from_image_path_with_options<P: AsRef<Path>>(
        image_path: P,
        options: PaletteOptions,
    ) -> Result<Self> {
        let image = load_and_preprocess_image(image_path)?;
        let pixels = to_material_pixels(&image);
        Ok(Self::from_pixels_with_options(&pixels, options))
    }

    /// Extracts colors, top-5 seed candidates, and generates a complete Material You palette
    /// from an image file in a single decode pass.
    ///
    /// # Errors
    /// Returns `TermonetError` if file reading or decoding fails.
    #[cfg(feature = "images")]
    pub fn from_image_path_with_candidates<P: AsRef<Path>>(
        image_path: P,
        options: PaletteOptions,
    ) -> Result<(Self, Vec<RgbColor>)> {
        let image = load_and_preprocess_image(image_path)?;
        let pixels = to_material_pixels(&image);
        Ok(Self::from_pixels_with_candidates(&pixels, options))
    }

    /// Generates a palette directly from a slice of Material RGB pixels.
    #[cfg(feature = "images")]
    #[must_use]
    pub fn from_pixels(pixels: &[MaterialRgb]) -> Self {
        Self::from_pixels_with_options(pixels, PaletteOptions::default())
    }

    /// Generates a palette directly from a slice of Material RGB pixels using custom engine options.
    #[cfg(feature = "images")]
    #[must_use]
    pub fn from_pixels_with_options(pixels: &[MaterialRgb], options: PaletteOptions) -> Self {
        let seed_rgb = Self::extract_best_seed(pixels);
        Self::from_seed_color_with_options(seed_rgb, options)
    }

    /// Generates a palette and returns up to 5 ranked seed candidates from a slice of Material RGB pixels.
    #[cfg(feature = "images")]
    #[must_use]
    pub fn from_pixels_with_candidates(
        pixels: &[MaterialRgb],
        options: PaletteOptions,
    ) -> (Self, Vec<RgbColor>) {
        let candidates = Self::extract_seed_candidates(pixels);
        let seed_rgb = candidates
            .first()
            .copied()
            .unwrap_or_else(|| MaterialRgb::new(0x3d, 0x66, 0x47));
        let palette = Self::from_seed_color_with_options(seed_rgb, options);
        let rgb_candidates = candidates.into_iter().map(RgbColor::from).collect();
        (palette, rgb_candidates)
    }

    /// Extracts up to 5 deduplicated seed color candidates from an image.
    ///
    /// Index `0` is guaranteed to match `extract_best_seed(pixels)`, placing the first
    /// vibrant candidate (`chroma >= 25.0`) at the front followed by the remaining
    /// unique MCU-ranked colors.
    #[cfg(feature = "images")]
    #[must_use]
    pub fn extract_seed_candidates(pixels: &[MaterialRgb]) -> Vec<MaterialRgb> {
        let fallback = MaterialRgb::new(0x3d, 0x66, 0x47);
        if pixels.is_empty() {
            return vec![fallback];
        }

        let result = QuantizerCelebi::quantize(pixels, 128);
        let ranked = Score::score(&result.color_to_count, Some(5), None, Some(true));

        if ranked.is_empty() {
            return vec![fallback];
        }

        let best_idx = ranked
            .iter()
            .position(|&c| {
                let hct: Hct = c.into();
                hct.get_chroma() >= 25.0
            })
            .unwrap_or(0);

        let mut out = Vec::with_capacity(ranked.len().min(5));
        out.push(ranked[best_idx]);
        for &c in &ranked {
            if !out.contains(&c) {
                out.push(c);
                if out.len() >= 5 {
                    break;
                }
            }
        }
        out
    }

    /// Extracts the most representative and vibrant seed color from an image.
    ///
    /// In Google MCU, `Score::score` ranks colors with 70% weight on pixel population.
    /// This causes dark or muted backgrounds (like clouds, dark asphalt, or shadows)
    /// to occasionally rank above the true vibrant theme accent (e.g. sunsets, neon).
    /// This method prioritizes top-ranked candidates with vibrant chroma (>= 25.0),
    /// gracefully falling back to the top candidate for low-contrast/monochrome images.
    #[cfg(feature = "images")]
    #[must_use]
    pub fn extract_best_seed(pixels: &[MaterialRgb]) -> MaterialRgb {
        Self::extract_seed_candidates(pixels)
            .first()
            .copied()
            .unwrap_or_else(|| MaterialRgb::new(0x3d, 0x66, 0x47))
    }

    /// Generates light/dark schemes and harmonized terminal colors from a given seed color.
    #[must_use]
    pub fn from_seed_color(seed: MaterialRgb) -> Self {
        Self::from_seed_color_with_options(seed, PaletteOptions::default())
    }

    /// Generates light/dark schemes and harmonized terminal colors from a seed color and engine options.
    #[must_use]
    pub fn from_seed_color_with_options(seed: MaterialRgb, options: PaletteOptions) -> Self {
        let contrast = if options.contrast_level.is_finite() {
            options.contrast_level.clamp(-1.0, 1.0)
        } else {
            0.0
        };

        // Omitting `.contrast_level()` when contrast == 0.0 preserves material-colors' exact default.
        let mut builder =
            ThemeBuilder::with_source(seed).variant(options.variant.to_material_variant());
        if contrast != 0.0 {
            builder = builder.contrast_level(contrast);
        }
        let theme = builder.build();

        let seed_hct = Hct::new(seed);
        let (chroma, bright_chroma, normal_chroma_light) = match options.variant {
            SchemeVariant::Monochrome => (0.0, 0.0, 0.0),
            SchemeVariant::Neutral => {
                let c = seed_hct.get_chroma().clamp(4.0, 14.0);
                (c, c + 4.0, c + 2.0)
            }
            _ => {
                // Tasteful chroma clamp (16.0..36.0) to match the atmospheric saturation of the wallpaper
                let c = seed_hct.get_chroma().clamp(16.0, 36.0);
                (c, c + 6.0, c + 4.0)
            }
        };

        let dark_scheme = theme.schemes.dark;
        let light_scheme = theme.schemes.light;

        // Base semantic ANSI hues (Red, Green, Yellow, Blue, Magenta, Cyan)
        let base_hues = [
            25.0,  // Red
            140.0, // Green
            85.0,  // Yellow
            250.0, // Blue
            310.0, // Magenta
            195.0, // Cyan
        ];

        // Harmonize each semantic hue towards the wallpaper seed color via Google MCU.
        // Skip expensive HCT + harmonize conversions in Monochrome where chroma is 0.0.
        let harm_hues = if options.variant == SchemeVariant::Monochrome {
            base_hues
        } else {
            let mut hues = [0.0f64; 6];
            for (i, &base_hue) in base_hues.iter().enumerate() {
                let base_rgb: MaterialRgb = Hct::from(base_hue, 40.0, 50.0).into();
                let harmonized_rgb = harmonize(base_rgb, seed);
                let harmonized_hct = Hct::new(harmonized_rgb);
                hues[i] = harmonized_hct.get_hue();
            }
            hues
        };

        let normal_tone = (72.0 + contrast * 12.0).clamp(56.0, 88.0);
        let bright_tone = (86.0 + contrast * 8.0).clamp(74.0, 96.0);
        let muted_black_tone = (45.0 + contrast * 10.0).clamp(32.0, 60.0);
        let bright_white_tone = (95.0 + contrast * 3.0).clamp(88.0, 99.0);

        let red_normal: MaterialRgb = Hct::from(harm_hues[0], chroma, normal_tone).into();
        let red_bright: MaterialRgb = Hct::from(harm_hues[0], bright_chroma, bright_tone).into();

        let green_normal: MaterialRgb = Hct::from(harm_hues[1], chroma, normal_tone).into();
        let green_bright: MaterialRgb = Hct::from(harm_hues[1], bright_chroma, bright_tone).into();

        let yellow_normal: MaterialRgb = Hct::from(harm_hues[2], chroma, normal_tone).into();
        let yellow_bright: MaterialRgb = Hct::from(harm_hues[2], bright_chroma, bright_tone).into();

        let blue_normal: MaterialRgb = Hct::from(harm_hues[3], chroma, normal_tone).into();
        let blue_bright: MaterialRgb = Hct::from(harm_hues[3], bright_chroma, bright_tone).into();

        let magenta_normal: MaterialRgb = Hct::from(harm_hues[4], chroma, normal_tone).into();
        let magenta_bright: MaterialRgb =
            Hct::from(harm_hues[4], bright_chroma, bright_tone).into();

        let cyan_normal: MaterialRgb = Hct::from(harm_hues[5], chroma, normal_tone).into();
        let cyan_bright: MaterialRgb = Hct::from(harm_hues[5], bright_chroma, bright_tone).into();

        let muted_black: MaterialRgb =
            Hct::from(seed_hct.get_hue(), chroma * 0.3, muted_black_tone).into();
        let bright_white: MaterialRgb =
            Hct::from(seed_hct.get_hue(), chroma * 0.1, bright_white_tone).into();

        let terminal = TerminalPalette {
            // Normal 0..7
            color0: dark_scheme.surface_container_lowest.into(),
            color1: red_normal.into(),
            color2: green_normal.into(),
            color3: yellow_normal.into(),
            color4: blue_normal.into(),
            color5: magenta_normal.into(),
            color6: cyan_normal.into(),
            color7: dark_scheme.on_surface.into(),

            // Bright 8..15
            color8: muted_black.into(),
            color9: red_bright.into(),
            color10: green_bright.into(),
            color11: yellow_bright.into(),
            color12: blue_bright.into(),
            color13: magenta_bright.into(),
            color14: cyan_bright.into(),
            color15: bright_white.into(),

            // Special
            background: dark_scheme.background.into(),
            foreground: dark_scheme.on_surface.into(),
            cursor: dark_scheme.primary.into(),
        };

        // --- Light Terminal ANSI Colors ---
        let normal_tone_light = (38.0 - contrast * 14.0).clamp(20.0, 54.0);
        let bright_tone_light = (52.0 - contrast * 12.0).clamp(36.0, 66.0);
        let dark_gray_light_tone = (20.0 - contrast * 8.0).clamp(10.0, 32.0);
        let soft_gray_light_tone = (50.0 - contrast * 10.0).clamp(36.0, 62.0);

        let red_normal_light: MaterialRgb =
            Hct::from(harm_hues[0], normal_chroma_light, normal_tone_light).into();
        let red_bright_light: MaterialRgb =
            Hct::from(harm_hues[0], bright_chroma, bright_tone_light).into();

        let green_normal_light: MaterialRgb =
            Hct::from(harm_hues[1], normal_chroma_light, normal_tone_light).into();
        let green_bright_light: MaterialRgb =
            Hct::from(harm_hues[1], bright_chroma, bright_tone_light).into();

        let yellow_normal_light: MaterialRgb =
            Hct::from(harm_hues[2], normal_chroma_light, normal_tone_light).into();
        let yellow_bright_light: MaterialRgb =
            Hct::from(harm_hues[2], bright_chroma, bright_tone_light).into();

        let blue_normal_light: MaterialRgb =
            Hct::from(harm_hues[3], normal_chroma_light, normal_tone_light).into();
        let blue_bright_light: MaterialRgb =
            Hct::from(harm_hues[3], bright_chroma, bright_tone_light).into();

        let magenta_normal_light: MaterialRgb =
            Hct::from(harm_hues[4], normal_chroma_light, normal_tone_light).into();
        let magenta_bright_light: MaterialRgb =
            Hct::from(harm_hues[4], bright_chroma, bright_tone_light).into();

        let cyan_normal_light: MaterialRgb =
            Hct::from(harm_hues[5], normal_chroma_light, normal_tone_light).into();
        let cyan_bright_light: MaterialRgb =
            Hct::from(harm_hues[5], bright_chroma, bright_tone_light).into();

        let dark_gray_light: MaterialRgb =
            Hct::from(seed_hct.get_hue(), chroma * 0.2, dark_gray_light_tone).into();
        let soft_gray_light: MaterialRgb =
            Hct::from(seed_hct.get_hue(), chroma * 0.2, soft_gray_light_tone).into();
        let light_gray_light: MaterialRgb =
            Hct::from(seed_hct.get_hue(), chroma * 0.1, 85.0).into();
        let pure_white_light: MaterialRgb =
            Hct::from(seed_hct.get_hue(), chroma * 0.05, 98.0).into();

        let terminal_light = TerminalPalette {
            // Normal 0..7
            color0: dark_gray_light.into(),
            color1: red_normal_light.into(),
            color2: green_normal_light.into(),
            color3: yellow_normal_light.into(),
            color4: blue_normal_light.into(),
            color5: magenta_normal_light.into(),
            color6: cyan_normal_light.into(),
            color7: light_gray_light.into(),

            // Bright 8..15
            color8: soft_gray_light.into(),
            color9: red_bright_light.into(),
            color10: green_bright_light.into(),
            color11: yellow_bright_light.into(),
            color12: blue_bright_light.into(),
            color13: magenta_bright_light.into(),
            color14: cyan_bright_light.into(),
            color15: pure_white_light.into(),

            // Special
            background: light_scheme.background.into(),
            foreground: light_scheme.on_surface.into(),
            cursor: light_scheme.primary.into(),
        };

        Self {
            seed_color: seed.into(),
            light: light_scheme.into(),
            dark: dark_scheme.into(),
            terminal,
            terminal_light,
        }
    }
}

#[cfg(test)]
#[path = "palette_tests.rs"]
mod tests;
