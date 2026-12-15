//! Core state types and sub-state models for the TUI state machine.

use std::path::PathBuf;

use crate::config::{AppConfig, AppPaths};
use crate::core::presets::PresetInfo;
use crate::core::{GeneratedPalette, RgbColor, SchemeVariant};
#[cfg(feature = "registry")]
use crate::error::Result;
#[cfg(feature = "registry")]
use crate::registry::PreparedInstall;
use crate::registry::{CatalogEntry, CatalogStatus};
use crate::template::ProgramRule;

/// Active navigation step in the top panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Step {
    #[default]
    Theme = 0,
    Preview = 1,
    Apps = 2,
    Apply = 3,
}

impl Step {
    /// Advances to the next step.
    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::Theme => Self::Preview,
            Self::Preview => Self::Apps,
            Self::Apps => Self::Apply,
            Self::Apply => Self::Apply,
        }
    }

    /// Moves back to the previous step.
    #[must_use]
    pub fn previous(self) -> Self {
        match self {
            Self::Theme => Self::Theme,
            Self::Preview => Self::Theme,
            Self::Apps => Self::Preview,
            Self::Apply => Self::Apps,
        }
    }

    /// Returns index of the step (0..3).
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// Interactive control rows shown in `Step::Theme`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeControlRow {
    Mode,
    Source,
    Monitor,
    Seed,
    Variant,
    Contrast,
}

/// Toggleable right pane in `Step::Preview`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PreviewRightPane {
    #[default]
    Contrast,
    AnsiTable,
}

/// Snapshot of live palette state used for lossless `Esc` rollback in live-preview modals.
#[derive(Debug, Clone)]
pub struct PalettePreviewSnapshot {
    pub palette: Option<GeneratedPalette>,
    pub active_preset: Option<String>,
    pub active_preset_hash: Option<String>,
    pub wallpaper_path: Option<String>,
    pub custom_seed_color: Option<RgbColor>,
    pub seed_candidates: Vec<RgbColor>,
    pub selected_seed_idx: usize,
    pub session_scheme_variant: Option<SchemeVariant>,
    pub session_contrast_level: Option<f64>,
}

/// Selectable item inside `SourcePickerState`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourcePickerItem {
    #[cfg(feature = "wallpaper")]
    AutoDetectWallpaper,
    ManualWallpaperOrHex,
    Preset {
        info: PresetInfo,
        /// Pre-computed preview swatches: `[background, primary, secondary, tertiary]`.
        swatches: [RgbColor; 4],
        /// Cached resolved preset loaded once when opening the picker.
        resolved: Option<Box<crate::core::presets::ResolvedPreset>>,
    },
}

/// Interactive state for the theme source & preset live-preview picker modal.
#[derive(Debug, Clone)]
pub struct SourcePickerState {
    pub items: Vec<SourcePickerItem>,
    pub selected_idx: usize,
    pub snapshot: PalettePreviewSnapshot,
    pub warnings: Vec<String>,
}

/// Interactive state for the Material 3 scheme variant live-preview picker modal.
#[derive(Debug, Clone)]
pub struct VariantPickerState {
    pub selected_idx: usize,
    pub snapshot: PalettePreviewSnapshot,
}

/// Interactive state for the compact non-duplicated system settings modal.
#[derive(Debug, Clone, Default)]
pub struct SettingsModalState {
    pub selected_idx: usize,
}

/// Unified modal overlay stack for the TUI.
#[derive(Debug, Clone)]
pub enum ActiveModal {
    SourcePicker(SourcePickerState),
    VariantPicker(VariantPickerState),
    Settings(SettingsModalState),
    WallpaperInput(WallpaperInputState),
    #[cfg(feature = "registry")]
    Confirm(ConfirmModalState),
    Help,
}

/// First-run configuration wizard steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WizardStep {
    #[default]
    Language = 0,
    Appearance = 1,
    Environment = 2,
    Programs = 3,
    Finish = 4,
}

/// Contextual sub-phase within `WizardStep::Environment`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EnvSubStep {
    #[default]
    ServerAndBackend,
    Monitors,
}

impl WizardStep {
    /// Advances to the next wizard step.
    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::Language => Self::Appearance,
            Self::Appearance => Self::Environment,
            Self::Environment => Self::Programs,
            Self::Programs => Self::Finish,
            Self::Finish => Self::Finish,
        }
    }

    /// Moves back to the previous wizard step.
    #[must_use]
    pub fn prev(self) -> Self {
        match self {
            Self::Language => Self::Language,
            Self::Appearance => Self::Language,
            Self::Environment => Self::Appearance,
            Self::Programs => Self::Environment,
            Self::Finish => Self::Programs,
        }
    }

    /// Returns index of the step (0..4).
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// State tracking for the first-run configuration wizard.
#[derive(Debug, Clone)]
pub struct WizardState {
    pub step: WizardStep,
    pub selected_idx: usize,
    pub config: AppConfig,
    pub original_config: Option<AppConfig>,
    pub available_rules: Vec<ProgramRule>,
    pub catalog: Vec<CatalogEntry>,
    pub opened_from_main: bool,
    pub env_substep: EnvSubStep,
    pub discovered_monitors: Option<Vec<(String, PathBuf)>>,
    pub config_file_display: String,
    pub pending_downloads: Vec<String>,
}

pub(super) fn rules_to_local_catalog(rules: &[ProgramRule]) -> Vec<CatalogEntry> {
    rules
        .iter()
        .map(|r| CatalogEntry {
            id: r.effective_id(),
            name: r.name.clone(),
            category: "local".to_string(),
            description: String::new(),
            description_ru: String::new(),
            status: CatalogStatus::LocalCustom,
            output_path: Some(r.primary_display_path()),
            target_config: r
                .target_config
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
            reload_cmd: r.reload_cmd.clone(),
            min_termonet_version: None,
        })
        .collect()
}

impl WizardState {
    fn compute_config_file_display() -> String {
        AppPaths::config_file()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "~/.config/termonet/config.toml".into())
    }

    /// Recomputes cached pending download IDs from `catalog` and `config.enabled_programs`.
    pub fn refresh_pending_downloads(&mut self) {
        self.pending_downloads = self
            .config
            .enabled_programs
            .iter()
            .filter(|id| {
                self.catalog.iter().any(|entry| {
                    entry.id.eq_ignore_ascii_case(id)
                        && matches!(entry.status, CatalogStatus::Available { .. })
                })
            })
            .cloned()
            .collect();
    }

    /// Creates a wizard state without pre-loading rules from disk (populated immediately via `refresh_catalog`).
    #[must_use]
    pub fn new_deferred(config: AppConfig, opened_from_main: bool) -> Self {
        let original_config = if opened_from_main {
            Some(config.clone())
        } else {
            None
        };
        Self {
            step: WizardStep::Language,
            selected_idx: 0,
            original_config,
            config,
            available_rules: Vec::new(),
            catalog: Vec::new(),
            opened_from_main,
            env_substep: EnvSubStep::ServerAndBackend,
            discovered_monitors: None,
            config_file_display: Self::compute_config_file_display(),
            pending_downloads: Vec::new(),
        }
    }

    /// Creates a new wizard state initialized with the given base config.
    #[must_use]
    pub fn new(config: AppConfig) -> Self {
        let available_rules = ProgramRule::load_all().unwrap_or_default();
        let catalog = rules_to_local_catalog(&available_rules);
        let mut s = Self {
            step: WizardStep::Language,
            selected_idx: 0,
            config,
            original_config: None,
            available_rules,
            catalog,
            opened_from_main: false,
            env_substep: EnvSubStep::ServerAndBackend,
            discovered_monitors: None,
            config_file_display: Self::compute_config_file_display(),
            pending_downloads: Vec::new(),
        };
        s.refresh_pending_downloads();
        s
    }

    /// Creates a wizard state invoked from within the main running TUI session.
    #[must_use]
    pub fn new_from_main(config: AppConfig) -> Self {
        let available_rules = ProgramRule::load_all().unwrap_or_default();
        let catalog = rules_to_local_catalog(&available_rules);
        let mut s = Self {
            step: WizardStep::Language,
            selected_idx: 0,
            original_config: Some(config.clone()),
            config,
            available_rules,
            catalog,
            opened_from_main: true,
            env_substep: EnvSubStep::ServerAndBackend,
            discovered_monitors: None,
            config_file_display: Self::compute_config_file_display(),
            pending_downloads: Vec::new(),
        };
        s.refresh_pending_downloads();
        s
    }

    /// Returns the number of selectable options for the active wizard step.
    #[must_use]
    pub fn max_options(&self) -> usize {
        match self.step {
            WizardStep::Language => 2,
            WizardStep::Appearance => 5,
            WizardStep::Environment => match self.env_substep {
                EnvSubStep::ServerAndBackend => {
                    2 + self.config.display_server.supported_backends().len()
                }
                EnvSubStep::Monitors => self
                    .discovered_monitors
                    .as_ref()
                    .map(|m| m.len())
                    .unwrap_or(0),
            },
            WizardStep::Programs => self.catalog.len(),
            WizardStep::Finish => 3,
        }
    }
}

/// Interactive state for the manual wallpaper path input modal.
#[derive(Debug, Clone, Default)]
pub struct WallpaperInputState {
    pub input: String,
    pub cursor_pos: usize,
    pub error_msg: Option<String>,
}

impl WallpaperInputState {
    /// Creates a new wallpaper path input state initialized with current wallpaper path if available.
    #[must_use]
    pub fn new(initial_text: Option<&str>) -> Self {
        let text = initial_text.unwrap_or("").to_string();
        let len = text.len();
        Self {
            input: text,
            cursor_pos: len,
            error_msg: None,
        }
    }
}

/// Pending registry confirmation action requiring explicit user acknowledgment.
#[cfg(feature = "registry")]
#[derive(Debug, Clone)]
pub enum ConfirmAction {
    InstallProgram {
        id: String,
        prepared: Vec<PreparedInstall>,
    },
    WizardInstall {
        saved_config: Box<AppConfig>,
        prepared: Vec<PreparedInstall>,
    },
    ForceUpdatePrograms {
        ids: Vec<String>,
    },
    RemoveProgram {
        id: String,
    },
}

/// Interactive confirmation modal with security/conflict warnings.
#[cfg(feature = "registry")]
#[derive(Debug, Clone)]
pub struct ConfirmModalState {
    pub title: String,
    pub warning_lines: Vec<String>,
    pub action: ConfirmAction,
    pub scroll: u16,
    pub default_cancel: bool,
    pub show_yellow_hook_warning: bool,
    pub focus_cancel: bool,
}

/// Completed background registry worker outcome delivered over `mpsc`.
#[cfg(feature = "registry")]
pub enum RegistryTaskResult {
    StartupAutoUpdate(crate::registry::AutoUpdateOutcome),
    WizardSync(std::result::Result<(), String>),
    PrepareSingleInstall {
        id: String,
        result: Result<Vec<PreparedInstall>>,
    },
    PrepareWizardInstall {
        saved_config: Box<AppConfig>,
        result: Result<Vec<PreparedInstall>>,
    },
    CheckUpdates(Result<crate::registry::UpdateReport>),
    CommitSingleInstall {
        id: String,
        result: Result<Vec<String>>,
    },
    CommitWizardInstall {
        saved_config: Box<AppConfig>,
        result: Result<Vec<String>>,
    },
    ForceUpdate {
        ids: Vec<String>,
        result: Result<crate::registry::UpdateReport>,
    },
    RemoveProgram {
        id: String,
        result: Result<()>,
    },
}

/// Represents an application target in the TUI list, including its reload hook and registry status.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgramItem {
    pub id: String,
    pub name: String,
    pub output_path: String,
    pub extra_targets: Vec<String>,
    pub enabled: bool,
    pub reload_cmd: Option<String>,
    pub reload_desc: Option<String>,
    pub hook_enabled: bool,
    pub rule: Option<ProgramRule>,
    pub catalog_status: Option<CatalogStatus>,
}
