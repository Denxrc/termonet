//! Palette extraction and Material You scheme generation.

use material_colors::{
    color::Rgb as MaterialRgb, dynamic_color::Variant, hct::Hct, theme::ThemeBuilder,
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
        let seed_hue = seed_hct.get_hue();
        let (dark_chroma, bright_chroma, light_chroma) =
            ansi_chroma_profile(options.variant, seed_hct.get_chroma());

        let dark_scheme = theme.schemes.dark;
        let light_scheme = theme.schemes.light;
        let dark_bg: RgbColor = dark_scheme.background.into();
        let light_bg: RgbColor = light_scheme.background.into();

        // Semantic ANSI hues (Red, Green, Yellow, Blue, Magenta, Cyan) with angular separation.
        let harm_hues = harmonize_ansi_hues(seed_hue, options.variant);

        let min_ratio = target_ansi_contrast(contrast);
        let bright_min_ratio = (min_ratio + 0.5).min(7.5);
        let comment_floor = if contrast >= 0.0 {
            3.0 + contrast * 1.5
        } else {
            2.4
        };

        let normal_tone = (72.0 + contrast * 11.0).clamp(58.0, 88.0);
        let bright_tone = (83.0 + contrast * 9.0).clamp(72.0, 96.0);
        let muted_black_tone = (46.0 + contrast * 12.0).clamp(34.0, 64.0);
        let bright_white_tone = (95.0 + contrast * 3.0).clamp(89.0, 99.0);

        let mut dark_normal = [RgbColor::new(0, 0, 0); 6];
        let mut dark_bright = [RgbColor::new(0, 0, 0); 6];
        for i in 0..6 {
            let offset = DARK_TONE_OFFSETS[i];
            dark_normal[i] = hct_with_contrast_floor(
                harm_hues[i],
                dark_chroma,
                normal_tone + offset,
                dark_bg,
                true,
                min_ratio,
            );
            dark_bright[i] = hct_with_contrast_floor(
                harm_hues[i],
                bright_chroma,
                bright_tone + offset,
                dark_bg,
                true,
                bright_min_ratio,
            );
        }

        let muted_black = hct_with_contrast_floor(
            seed_hue,
            dark_chroma * 0.25,
            muted_black_tone,
            dark_bg,
            true,
            comment_floor,
        );
        let bright_white: MaterialRgb =
            Hct::from(seed_hue, dark_chroma * 0.1, bright_white_tone).into();

        let terminal = TerminalPalette {
            // Normal 0..7
            color0: dark_scheme.surface_container_lowest.into(),
            color1: dark_normal[0],
            color2: dark_normal[1],
            color3: dark_normal[2],
            color4: dark_normal[3],
            color5: dark_normal[4],
            color6: dark_normal[5],
            color7: dark_scheme.on_surface.into(),

            // Bright 8..15
            color8: muted_black,
            color9: dark_bright[0],
            color10: dark_bright[1],
            color11: dark_bright[2],
            color12: dark_bright[3],
            color13: dark_bright[4],
            color14: dark_bright[5],
            color15: bright_white.into(),

            // Special
            background: dark_bg,
            foreground: dark_scheme.on_surface.into(),
            cursor: dark_scheme.primary.into(),
        };

        // --- Light Terminal ANSI Colors ---
        // Bright slots are deeper (not washed out) than normal slots on light backgrounds.
        let normal_tone_light = (41.0 - contrast * 13.0).clamp(22.0, 54.0);
        let bright_tone_light = (normal_tone_light - 6.0).clamp(16.0, 48.0);
        let dark_gray_light_tone = (20.0 - contrast * 8.0).clamp(10.0, 32.0);
        let soft_gray_light_tone = (48.0 - contrast * 12.0).clamp(32.0, 60.0);

        let mut light_normal = [RgbColor::new(0, 0, 0); 6];
        let mut light_bright = [RgbColor::new(0, 0, 0); 6];
        for i in 0..6 {
            let offset = LIGHT_TONE_OFFSETS[i];
            light_normal[i] = hct_with_contrast_floor(
                harm_hues[i],
                light_chroma,
                normal_tone_light + offset,
                light_bg,
                false,
                min_ratio,
            );
            light_bright[i] = hct_with_contrast_floor(
                harm_hues[i],
                bright_chroma,
                bright_tone_light + offset,
                light_bg,
                false,
                bright_min_ratio,
            );
        }

        let dark_gray_light: MaterialRgb =
            Hct::from(seed_hue, dark_chroma * 0.2, dark_gray_light_tone).into();
        let soft_gray_light = hct_with_contrast_floor(
            seed_hue,
            dark_chroma * 0.2,
            soft_gray_light_tone,
            light_bg,
            false,
            comment_floor,
        );
        let light_gray_light: MaterialRgb = Hct::from(seed_hue, dark_chroma * 0.1, 82.0).into();
        let pure_white_light: MaterialRgb = Hct::from(seed_hue, dark_chroma * 0.05, 98.0).into();

        let terminal_light = TerminalPalette {
            // Normal 0..7
            color0: dark_gray_light.into(),
            color1: light_normal[0],
            color2: light_normal[1],
            color3: light_normal[2],
            color4: light_normal[3],
            color5: light_normal[4],
            color6: light_normal[5],
            color7: light_gray_light.into(),

            // Bright 8..15
            color8: soft_gray_light,
            color9: light_bright[0],
            color10: light_bright[1],
            color11: light_bright[2],
            color12: light_bright[3],
            color13: light_bright[4],
            color14: light_bright[5],
            color15: pure_white_light.into(),

            // Special
            background: light_bg,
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

/// Base semantic ANSI hues indexed as `[Red, Green, Yellow, Blue, Magenta, Cyan]`.
const BASE_ANSI_HUES: [f64; 6] = [24.0, 142.0, 92.0, 258.0, 316.0, 200.0];

/// Indices into `BASE_ANSI_HUES` ordered around the 360-degree hue circle:
/// Red -> Yellow -> Green -> Cyan -> Blue -> Magenta.
const HUE_RING_ORDER: [usize; 6] = [0, 2, 1, 5, 3, 4];

const MIN_HUE_GAP: f64 = 32.0;

const DARK_TONE_OFFSETS: [f64; 6] = [-1.0, 1.0, 5.0, -2.0, 0.0, 2.0];
const LIGHT_TONE_OFFSETS: [f64; 6] = [-1.0, -2.0, -4.0, 0.0, -1.0, -2.0];

/// Returns `(dark_normal_chroma, bright_chroma, light_normal_chroma)` scaled to the scheme variant.
fn ansi_chroma_profile(variant: SchemeVariant, seed_chroma: f64) -> (f64, f64, f64) {
    match variant {
        SchemeVariant::Monochrome => (0.0, 0.0, 0.0),
        SchemeVariant::Neutral => {
            let c = seed_chroma.clamp(8.0, 18.0);
            (c, (c + 5.0).min(24.0), (c + 2.0).min(20.0))
        }
        SchemeVariant::Content | SchemeVariant::TonalSpot => {
            let c = seed_chroma.clamp(24.0, 44.0);
            (c, (c + 8.0).min(54.0), (c + 4.0).min(48.0))
        }
        SchemeVariant::Fidelity => {
            let c = seed_chroma.clamp(22.0, 52.0);
            (c, (c + 8.0).min(64.0), (c + 4.0).min(56.0))
        }
        SchemeVariant::Vibrant
        | SchemeVariant::Expressive
        | SchemeVariant::Rainbow
        | SchemeVariant::FruitSalad => {
            let c = seed_chroma.clamp(36.0, 62.0);
            (c, (c + 10.0).min(74.0), (c + 6.0).min(68.0))
        }
    }
}

/// Harmonizes the 6 semantic ANSI hues gently toward `seed_hue` while guaranteeing
/// at least `MIN_HUE_GAP` degrees of angular separation between ring neighbors.
fn harmonize_ansi_hues(seed_hue: f64, variant: SchemeVariant) -> [f64; 6] {
    if variant == SchemeVariant::Monochrome {
        return BASE_ANSI_HUES;
    }

    let (factor, max_shift) = match variant {
        SchemeVariant::Neutral => (0.25, 10.0),
        SchemeVariant::Content | SchemeVariant::TonalSpot | SchemeVariant::Fidelity => (0.35, 14.0),
        SchemeVariant::Vibrant
        | SchemeVariant::Expressive
        | SchemeVariant::Rainbow
        | SchemeVariant::FruitSalad => (0.45, 18.0),
        SchemeVariant::Monochrome => (0.0, 0.0),
    };

    let mut hues = BASE_ANSI_HUES;
    for hue in &mut hues {
        let delta = (seed_hue - *hue + 540.0).rem_euclid(360.0) - 180.0;
        let shift = (delta * factor).clamp(-max_shift, max_shift);
        *hue = (*hue + shift).rem_euclid(360.0);
    }

    for _ in 0..2 {
        for pos in 0..HUE_RING_ORDER.len() {
            let curr_idx = HUE_RING_ORDER[pos];
            let next_idx = HUE_RING_ORDER[(pos + 1) % HUE_RING_ORDER.len()];
            let dist = (hues[next_idx] - hues[curr_idx]).rem_euclid(360.0);
            if dist < MIN_HUE_GAP {
                let half = (MIN_HUE_GAP - dist) / 2.0;
                hues[curr_idx] = (hues[curr_idx] - half).rem_euclid(360.0);
                hues[next_idx] = (hues[next_idx] + half).rem_euclid(360.0);
            }
        }
    }

    hues
}

/// Computes the target WCAG 2.1 contrast floor for chromatic ANSI slots.
fn target_ansi_contrast(contrast: f64) -> f64 {
    if contrast >= 0.5 {
        7.0
    } else if contrast >= 0.0 {
        4.5 + (contrast / 0.5) * 2.5
    } else {
        (4.5 + contrast * 1.5).clamp(3.0, 4.5)
    }
}

/// Resolves an HCT color and adjusts only its tone (upward on dark backgrounds, downward
/// on light backgrounds) via binary search until it satisfies `min_ratio` against `bg`.
fn hct_with_contrast_floor(
    hue: f64,
    chroma: f64,
    initial_tone: f64,
    bg: RgbColor,
    is_dark: bool,
    min_ratio: f64,
) -> RgbColor {
    let tone = initial_tone.clamp(4.0, 98.0);
    let initial: RgbColor = MaterialRgb::from(Hct::from(hue, chroma, tone)).into();
    if initial.contrast_ratio(&bg) >= min_ratio {
        return initial;
    }

    let (mut lo, mut hi) = if is_dark { (tone, 98.0) } else { (4.0, tone) };
    let mut best: Option<RgbColor> = None;

    for _ in 0..10 {
        let mid = (lo + hi) * 0.5;
        let candidate: RgbColor = MaterialRgb::from(Hct::from(hue, chroma, mid)).into();
        if candidate.contrast_ratio(&bg) >= min_ratio {
            best = Some(candidate);
            if is_dark {
                hi = mid;
            } else {
                lo = mid;
            }
        } else if is_dark {
            lo = mid;
        } else {
            hi = mid;
        }
    }

    best.unwrap_or_else(|| {
        MaterialRgb::from(Hct::from(hue, chroma, if is_dark { 98.0 } else { 4.0 })).into()
    })
}

#[cfg(test)]
#[path = "palette_test.rs"]
mod tests;
