//! TUI state machine and main interaction loop.

use std::collections::HashMap;
use std::path::PathBuf;
#[cfg(feature = "registry")]
use std::sync::Arc;
#[cfg(feature = "registry")]
use std::sync::mpsc::Receiver;

use crate::config::{AppConfig, Language};
use crate::core::{GeneratedPalette, HolidayId};
use crate::error::Result;
use crate::i18n::get_translations;
use crate::registry::CatalogStatus;
#[cfg(feature = "registry")]
use crate::registry::RegistryOps;
use crate::template::{ProgramRule, TemplateEngine};

mod input;
mod registry;
mod settings_modal;
#[cfg(test)]
#[path = "mod_test.rs"]
mod tests;
mod theme;
mod types;
mod wallpaper;
mod wizard;

pub use theme::{CONTRAST_PRESETS, format_contrast_input, parse_contrast_input};
pub use types::{
    ActiveModal, ContrastInputState, EnvSubStep, PalettePreviewSnapshot, PreviewRightPane,
    ProgramItem, SettingsModalState, SourcePickerItem, SourcePickerState, Step, ThemeControlRow,
    VariantPickerState, WallpaperInputState, WizardState, WizardStep,
};
#[cfg(feature = "registry")]
pub use types::{ConfirmAction, ConfirmModalState, RegistryTaskResult};

#[cfg(feature = "registry")]
pub(super) type QueuedRegistryTask =
    Box<dyn FnOnce(Arc<dyn RegistryOps>) -> RegistryTaskResult + Send>;

/// TUI application state.
pub struct AppState {
    pub current_step: Step,
    pub is_running: bool,
    pub config: AppConfig,
    pub resolved_is_dark: bool,
    pub active_holiday: Option<HolidayId>,
    pub atmosphere: crate::tui::atmosphere::AtmosphereState,
    pub palette: Option<GeneratedPalette>,
    pub wallpaper_path: Option<String>,
    pub custom_seed_color: Option<crate::core::RgbColor>,
    // Session-only CLI preview & preset overrides (never leaked into saved config.toml)
    pub active_preset: Option<String>,
    pub active_preset_hash: Option<String>,
    pub session_scheme_variant: Option<crate::core::SchemeVariant>,
    pub session_contrast_level: Option<f64>,
    pub session_create_backups: Option<bool>,
    pub status_message: Option<String>,
    pub status_is_error: bool,
    pub status_expires_at: Option<std::time::Instant>,

    // Step 1: Theme controls & wallpaper seed candidates
    pub selected_theme_row: usize,
    pub preview_right_pane: PreviewRightPane,
    pub seed_candidates: Vec<crate::core::RgbColor>,
    pub selected_seed_idx: usize,

    // Step 3: Apps interactive state
    pub programs: Vec<ProgramItem>,
    pub selected_program_idx: usize,

    // First-run setup wizard state
    pub is_wizard: bool,
    pub wizard_state: Option<WizardState>,

    // Unified active modal overlay state
    pub active_modal: Option<ActiveModal>,

    // Multi-monitor active displays and cycling
    pub active_monitors: Vec<(String, PathBuf)>,
    pub current_monitor_idx: usize,
    // In-memory palette + seed candidates cache keyed by wallpaper path + non-empty file fingerprint
    pub monitor_palettes: HashMap<PathBuf, (String, GeneratedPalette, Vec<crate::core::RgbColor>)>,

    // Registry service and non-fatal status notice
    #[cfg(feature = "registry")]
    pub registry: Option<Arc<dyn RegistryOps>>,
    #[cfg(feature = "registry")]
    pub registry_notice: Option<String>,

    // Optional isolated config path override (used in tests)
    pub custom_config_path: Option<PathBuf>,
    // Optional isolated rules directory override (used in tests)
    pub custom_rules_dir: Option<PathBuf>,
    // Optional isolated templates directory override (used in tests)
    pub custom_templates_dir: Option<PathBuf>,
    // Optional isolated state cache file override (used in tests)
    pub custom_state_path: Option<PathBuf>,
    // Optional isolated presets directory override (used in tests)
    pub custom_presets_dir: Option<PathBuf>,
    // Scroll offset for Step 4 summary and Help overlay
    pub apply_scroll: u16,
    pub help_scroll: u16,
    // Enables non-blocking background threads for registry actions (enabled in `run_tui`)
    pub async_registry: bool,
    // Pending background registry worker receiver (explicit user actions)
    #[cfg(feature = "registry")]
    pub pending_registry_task: Option<Receiver<RegistryTaskResult>>,
    // Separate receiver for silent background startup auto-update so it never blocks user actions
    #[cfg(feature = "registry")]
    pub pending_startup_task: Option<Receiver<RegistryTaskResult>>,
    // Single queued user registry action waiting for an in-flight startup auto-update to finish
    #[cfg(feature = "registry")]
    pub(super) pending_queued_registry_task: Option<QueuedRegistryTask>,
    // Deferred weekly startup auto-update timestamp triggered non-blockingly inside `run_tui`
    #[cfg(feature = "registry")]
    pub pending_startup_auto_update: Option<u64>,
    // Reusable MiniJinja engine preserving compiled template cache across apply invocations
    pub(crate) template_engine: TemplateEngine,
}

impl AppState {
    pub(super) fn build_program_item_from_rule(
        rule: ProgramRule,
        enabled_list: &[String],
        catalog_status: Option<CatalogStatus>,
        language: Language,
    ) -> ProgramItem {
        let t = get_translations(language);
        let id = rule.effective_id();
        let name_lower = rule.name.to_lowercase();
        let is_enabled = rule.matches_enabled_list(enabled_list);

        let eff_cmd = rule.effective_reload_cmd().map(str::to_string);
        let reload_desc = if eff_cmd.is_some() {
            let desc = match name_lower.as_str() {
                "kitty" => t.tui.hook_desc_kitty,
                "waybar" => t.tui.hook_desc_waybar,
                "hyprland" => t.tui.hook_desc_hyprland,
                "dunst" => t.tui.hook_desc_dunst,
                "sway" => t.tui.hook_desc_sway,
                _ => t.tui.hook_desc_generic,
            };
            Some(desc.to_string())
        } else {
            None
        };

        let hook_default = eff_cmd.is_some();
        let output_path = rule.primary_display_path();
        let extra_targets = rule.extra_display_targets();

        ProgramItem {
            id,
            name: rule.name.clone(),
            output_path,
            extra_targets,
            enabled: is_enabled,
            reload_cmd: eff_cmd,
            reload_desc,
            hook_enabled: hook_default,
            rule: Some(rule),
            catalog_status,
        }
    }

    /// Creates program items dynamically from discovered rules on disk.
    fn create_default_programs(enabled_list: &[String], language: Language) -> Vec<ProgramItem> {
        Self::create_default_programs_from(enabled_list, None, language)
    }

    pub(super) fn create_default_programs_from(
        enabled_list: &[String],
        rules_dir: Option<&std::path::Path>,
        language: Language,
    ) -> Vec<ProgramItem> {
        let rules = match rules_dir {
            Some(dir) => ProgramRule::load_all_with_warnings_from(Some(dir))
                .map(|(rules, _)| rules)
                .unwrap_or_default(),
            None => ProgramRule::load_all().unwrap_or_default(),
        };
        #[cfg(not(feature = "registry"))]
        let default_status = Some(CatalogStatus::LocalCustom);
        #[cfg(feature = "registry")]
        let default_status = None;

        rules
            .into_iter()
            .map(|rule| {
                Self::build_program_item_from_rule(
                    rule,
                    enabled_list,
                    default_status.clone(),
                    language,
                )
            })
            .collect()
    }

    fn init_state(
        config: AppConfig,
        programs: Vec<ProgramItem>,
        is_wizard: bool,
        wizard_state: Option<WizardState>,
    ) -> Self {
        let resolved_is_dark = config.tui_theme.is_dark();
        let active_holiday = crate::core::holiday::active_holiday(config.holiday_mode);

        Self {
            current_step: Step::Theme,
            is_running: true,
            config,
            resolved_is_dark,
            active_holiday,
            atmosphere: crate::tui::atmosphere::AtmosphereState::new(),
            palette: None,
            wallpaper_path: None,
            custom_seed_color: None,
            active_preset: None,
            active_preset_hash: None,
            session_scheme_variant: None,
            session_contrast_level: None,
            session_create_backups: None,
            status_message: None,
            status_is_error: false,
            status_expires_at: None,
            selected_theme_row: 0,
            preview_right_pane: PreviewRightPane::Contrast,
            seed_candidates: Vec::new(),
            selected_seed_idx: 0,
            programs,
            selected_program_idx: 0,
            is_wizard,
            wizard_state,
            active_modal: None,
            active_monitors: Vec::new(),
            current_monitor_idx: 0,
            monitor_palettes: HashMap::new(),
            #[cfg(feature = "registry")]
            registry: None,
            #[cfg(feature = "registry")]
            registry_notice: None,
            custom_config_path: None,
            custom_rules_dir: None,
            custom_templates_dir: None,
            custom_state_path: None,
            custom_presets_dir: None,
            apply_scroll: 0,
            help_scroll: 0,
            async_registry: false,
            #[cfg(feature = "registry")]
            pending_registry_task: None,
            #[cfg(feature = "registry")]
            pending_startup_task: None,
            #[cfg(feature = "registry")]
            pending_queued_registry_task: None,
            #[cfg(feature = "registry")]
            pending_startup_auto_update: None,
            template_engine: TemplateEngine::new(),
        }
    }

    /// Creates a new TUI application state with given configuration.
    #[must_use]
    pub fn new(config: AppConfig) -> Self {
        let programs = Self::create_default_programs(&config.enabled_programs, config.language);
        Self::init_state(config, programs, false, None)
    }

    /// Creates a new TUI application state started directly in First-Run Wizard mode.
    #[must_use]
    pub fn new_wizard(config: AppConfig) -> Self {
        let programs = Self::create_default_programs(&config.enabled_programs, config.language);
        let wizard_state = WizardState::new(config.clone());
        Self::init_state(config, programs, true, Some(wizard_state))
    }

    /// Creates a new TUI application state without eagerly loading disk rules.
    /// Intended for callers that immediately attach a registry and invoke `refresh_catalog()`.
    #[must_use]
    pub fn new_deferred(config: AppConfig, is_wizard: bool) -> Self {
        let wizard_state = if is_wizard {
            Some(WizardState::new_deferred(config.clone(), false))
        } else {
            None
        };
        Self::init_state(config, Vec::new(), is_wizard, wizard_state)
    }

    /// Re-evaluates cached dark/light state from the current `tui_theme` setting.
    pub fn refresh_theme_mode(&mut self) {
        self.resolved_is_dark = self.config.tui_theme.is_dark();
    }

    /// Re-evaluates the active runtime holiday from `config.holiday_mode` and `TERMONET_HOLIDAY`.
    pub fn refresh_active_holiday(&mut self) {
        self.active_holiday = crate::core::holiday::active_holiday(self.config.holiday_mode);
        if self.active_holiday.is_none() {
            self.atmosphere.reset(std::time::Instant::now());
        }
    }

    /// Returns `true` when TUI header holiday animations are currently active.
    #[must_use]
    pub const fn is_atmosphere_active(&self) -> bool {
        self.active_holiday.is_some()
    }

    pub(super) fn set_status(&mut self, msg: String, is_error: bool) {
        self.status_message = Some(msg);
        self.status_is_error = is_error;
        self.status_expires_at = if is_error {
            None
        } else {
            Some(std::time::Instant::now() + std::time::Duration::from_secs(4))
        };
    }

    /// Clears non-error status messages whose display deadline has elapsed.
    pub fn tick_status_expiry(&mut self) -> bool {
        if self
            .status_expires_at
            .is_some_and(|exp| std::time::Instant::now() >= exp)
        {
            self.status_message = None;
            self.status_expires_at = None;
            self.status_is_error = false;
            true
        } else {
            false
        }
    }

    /// Recomputes localized reload-hook descriptions for all programs after a language switch.
    pub(super) fn refresh_localized_program_descriptions(&mut self) {
        let t = get_translations(self.config.language);
        for item in &mut self.programs {
            if item.reload_cmd.is_some() {
                let name_lower = item.name.to_lowercase();
                let desc = match name_lower.as_str() {
                    "kitty" => t.tui.hook_desc_kitty,
                    "waybar" => t.tui.hook_desc_waybar,
                    "hyprland" => t.tui.hook_desc_hyprland,
                    "dunst" => t.tui.hook_desc_dunst,
                    "sway" => t.tui.hook_desc_sway,
                    _ => t.tui.hook_desc_generic,
                };
                item.reload_desc = Some(desc.to_string());
            }
        }
    }

    pub(super) fn save_config_target(&self, cfg: &AppConfig) -> Result<()> {
        if let Some(ref custom_path) = self.custom_config_path {
            cfg.save_to_path(custom_path)
        } else {
            cfg.save().map(|_| ())
        }
    }

    pub(super) fn effective_presets_dir(&self) -> Option<PathBuf> {
        self.custom_presets_dir
            .clone()
            .or_else(|| crate::config::AppPaths::presets_dir().ok())
    }

    /// Returns a reference to the active `WallpaperInputState` when that modal is open.
    #[must_use]
    pub fn wallpaper_input(&self) -> Option<&WallpaperInputState> {
        match self.active_modal.as_ref() {
            Some(ActiveModal::WallpaperInput(state)) => Some(state),
            _ => None,
        }
    }

    /// Returns a reference to the active `ConfirmModalState` when that modal is open.
    #[cfg(feature = "registry")]
    #[must_use]
    pub fn confirm_modal(&self) -> Option<&ConfirmModalState> {
        match self.active_modal.as_ref() {
            Some(ActiveModal::Confirm(state)) => Some(state),
            _ => None,
        }
    }

    /// Returns true if the active theme mode resolves to Dark (cached in `AppState`).
    #[must_use]
    pub const fn is_dark_mode(&self) -> bool {
        self.resolved_is_dark
    }

    /// Returns effective Material 3 palette options combining session overrides with saved config.
    #[must_use]
    pub fn effective_palette_options(&self) -> crate::core::PaletteOptions {
        let variant = self
            .session_scheme_variant
            .unwrap_or(self.config.scheme_variant);
        let raw_contrast = self
            .session_contrast_level
            .unwrap_or(self.config.contrast_level);
        let contrast_level = if raw_contrast.is_finite() {
            let clamped = raw_contrast.clamp(-1.0, 1.0);
            if clamped == 0.0 { 0.0 } else { clamped }
        } else {
            0.0
        };
        crate::core::PaletteOptions {
            variant,
            contrast_level,
        }
    }

    /// Returns effective backup policy combining session overrides with saved config.
    #[must_use]
    pub fn effective_create_backups(&self) -> bool {
        self.session_create_backups
            .unwrap_or(self.config.create_backups)
    }

    /// Returns the active MaterialScheme based on configuration and system settings.
    #[must_use]
    pub fn active_scheme(&self) -> Option<&crate::core::MaterialScheme> {
        self.palette
            .as_ref()
            .map(|p| p.scheme_for(self.is_dark_mode()))
    }

    /// Returns the active TerminalPalette based on configuration and system settings.
    #[must_use]
    pub fn active_terminal(&self) -> Option<&crate::core::TerminalPalette> {
        self.palette
            .as_ref()
            .map(|p| p.terminal_for(self.is_dark_mode()))
    }

    /// Primary and secondary UI accent colors for TUI rendering.
    #[must_use]
    pub fn ui_colors(&self) -> (ratatui::style::Color, ratatui::style::Color) {
        if let Some(scheme) = self.active_scheme() {
            (
                ratatui::style::Color::from(scheme.primary),
                ratatui::style::Color::from(scheme.secondary),
            )
        } else {
            (
                ratatui::style::Color::Rgb(173, 198, 255),
                ratatui::style::Color::Rgb(191, 198, 220),
            )
        }
    }

    /// Primary text color (high contrast against active theme background).
    #[must_use]
    pub fn text_color(&self) -> ratatui::style::Color {
        if self.config.tui_style == crate::config::TuiStyle::Expressive
            && let Some(scheme) = self.active_scheme()
        {
            return ratatui::style::Color::from(scheme.on_surface);
        }
        if self.is_dark_mode() {
            ratatui::style::Color::White
        } else if let Some(scheme) = self.active_scheme() {
            ratatui::style::Color::from(scheme.on_surface)
        } else {
            ratatui::style::Color::Rgb(25, 28, 32)
        }
    }

    /// Secondary / muted text color (medium contrast).
    #[must_use]
    pub fn text_muted(&self) -> ratatui::style::Color {
        if self.config.tui_style == crate::config::TuiStyle::Expressive
            && let Some(scheme) = self.active_scheme()
        {
            return ratatui::style::Color::from(scheme.on_surface_variant);
        }
        if self.is_dark_mode() {
            ratatui::style::Color::Gray
        } else {
            ratatui::style::Color::Rgb(70, 75, 80)
        }
    }

    /// Dim / disabled text color (low contrast).
    #[must_use]
    pub fn text_dim(&self) -> ratatui::style::Color {
        if self.config.tui_style == crate::config::TuiStyle::Expressive
            && let Some(scheme) = self.active_scheme()
        {
            return ratatui::style::Color::from(scheme.outline);
        }
        if self.is_dark_mode() {
            ratatui::style::Color::DarkGray
        } else {
            ratatui::style::Color::Rgb(115, 120, 125)
        }
    }
}
