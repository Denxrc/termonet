//! TUI state machine and main interaction loop.

use crate::config::{
    AppConfig, AppPaths, DisplayServer, FontMode, Language, TuiTheme, WallpaperBackend,
};
use crate::core::GeneratedPalette;
use crate::error::Result;
use crate::i18n::get_translations;
#[cfg(feature = "registry")]
use crate::registry::{AutoUpdateOutcome, PreparedInstall, RegistryOps};
use crate::registry::{CatalogEntry, CatalogStatus};
#[cfg(feature = "registry")]
use crate::template::HookTrustLevel;
use crate::template::{ProgramRule, TemplateEngine};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::path::PathBuf;
#[cfg(feature = "registry")]
use std::sync::Arc;
#[cfg(feature = "registry")]
use std::sync::mpsc::{self, Receiver, TryRecvError};

/// Active navigation step in the top panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Step {
    #[default]
    Palette = 0,
    Programs = 1,
    Hooks = 2,
    Apply = 3,
}

impl Step {
    /// Advances to the next step.
    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::Palette => Self::Programs,
            Self::Programs => Self::Hooks,
            Self::Hooks => Self::Apply,
            Self::Apply => Self::Apply,
        }
    }

    /// Moves back to the previous step.
    #[must_use]
    pub fn previous(self) -> Self {
        match self {
            Self::Palette => Self::Palette,
            Self::Programs => Self::Palette,
            Self::Hooks => Self::Programs,
            Self::Apply => Self::Hooks,
        }
    }

    /// Returns index of the step (0..3).
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }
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

fn rules_to_local_catalog(rules: &[ProgramRule]) -> Vec<CatalogEntry> {
    rules
        .iter()
        .map(|r| CatalogEntry {
            id: r.effective_id(),
            name: r.name.clone(),
            category: "local".to_string(),
            description: String::new(),
            description_ru: String::new(),
            status: CatalogStatus::LocalCustom,
            output_path: Some(r.output_path.to_string_lossy().to_string()),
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
    pub focus_cancel: bool,
}

/// Completed background registry worker outcome delivered over `mpsc`.
#[cfg(feature = "registry")]
pub enum RegistryTaskResult {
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramItem {
    pub id: String,
    pub name: String,
    pub output_path: String,
    pub enabled: bool,
    pub reload_cmd: Option<String>,
    pub reload_desc: Option<String>,
    pub hook_enabled: bool,
    pub rule: Option<ProgramRule>,
    pub catalog_status: Option<CatalogStatus>,
}

/// TUI application state.
pub struct AppState {
    pub current_step: Step,
    pub is_running: bool,
    pub config: AppConfig,
    pub resolved_is_dark: bool,
    pub palette: Option<GeneratedPalette>,
    pub wallpaper_path: Option<String>,
    pub custom_seed_color: Option<crate::core::RgbColor>,
    pub status_message: Option<String>,
    pub status_is_error: bool,

    // Step 2: Programs interactive state
    pub programs: Vec<ProgramItem>,
    pub selected_program_idx: usize,

    // Step 3: Hooks interactive state (pointer into active hooks)
    pub selected_hook_idx: usize,

    // First-run setup wizard state
    pub is_wizard: bool,
    pub wizard_state: Option<WizardState>,

    // Interactive wallpaper path input modal state
    pub wallpaper_input: Option<WallpaperInputState>,

    // Registry confirmation / warning modal state
    #[cfg(feature = "registry")]
    pub confirm_modal: Option<ConfirmModalState>,

    // Multi-monitor active displays and cycling
    pub active_monitors: Vec<(String, PathBuf)>,
    pub current_monitor_idx: usize,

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
    // Scroll offset for Step 4 summary
    pub apply_scroll: u16,
    // Enables non-blocking background threads for registry actions (enabled in `run_tui`)
    pub async_registry: bool,
    // Pending background registry worker receiver
    #[cfg(feature = "registry")]
    pub pending_registry_task: Option<Receiver<RegistryTaskResult>>,
}

impl AppState {
    fn build_program_item_from_rule(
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
                "kitty" => t.hook_desc_kitty,
                "waybar" => t.hook_desc_waybar,
                "hyprland" => t.hook_desc_hyprland,
                "dunst" => t.hook_desc_dunst,
                "sway" => t.hook_desc_sway,
                _ => t.hook_desc_generic,
            };
            Some(desc.to_string())
        } else {
            None
        };

        let hook_default = eff_cmd.is_some();

        ProgramItem {
            id,
            name: rule.name.clone(),
            output_path: rule.output_path.to_string_lossy().to_string(),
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

    fn create_default_programs_from(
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

    /// Creates a new TUI application state with given configuration.
    #[must_use]
    pub fn new(config: AppConfig) -> Self {
        let programs = Self::create_default_programs(&config.enabled_programs, config.language);
        let resolved_is_dark = config.tui_theme.is_dark();

        Self {
            current_step: Step::Palette,
            is_running: true,
            config,
            resolved_is_dark,
            palette: None,
            wallpaper_path: None,
            custom_seed_color: None,
            status_message: None,
            status_is_error: false,
            programs,
            selected_program_idx: 0,
            selected_hook_idx: 0,
            is_wizard: false,
            wizard_state: None,
            wallpaper_input: None,
            #[cfg(feature = "registry")]
            confirm_modal: None,
            active_monitors: Vec::new(),
            current_monitor_idx: 0,
            #[cfg(feature = "registry")]
            registry: None,
            #[cfg(feature = "registry")]
            registry_notice: None,
            custom_config_path: None,
            custom_rules_dir: None,
            custom_templates_dir: None,
            custom_state_path: None,
            apply_scroll: 0,
            async_registry: false,
            #[cfg(feature = "registry")]
            pending_registry_task: None,
        }
    }

    /// Creates a new TUI application state started directly in First-Run Wizard mode.
    #[must_use]
    pub fn new_wizard(config: AppConfig) -> Self {
        let programs = Self::create_default_programs(&config.enabled_programs, config.language);
        let resolved_is_dark = config.tui_theme.is_dark();
        let wizard_state = WizardState::new(config.clone());

        Self {
            current_step: Step::Palette,
            is_running: true,
            config,
            resolved_is_dark,
            palette: None,
            wallpaper_path: None,
            custom_seed_color: None,
            status_message: None,
            status_is_error: false,
            programs,
            selected_program_idx: 0,
            selected_hook_idx: 0,
            is_wizard: true,
            wizard_state: Some(wizard_state),
            wallpaper_input: None,
            #[cfg(feature = "registry")]
            confirm_modal: None,
            active_monitors: Vec::new(),
            current_monitor_idx: 0,
            #[cfg(feature = "registry")]
            registry: None,
            #[cfg(feature = "registry")]
            registry_notice: None,
            custom_config_path: None,
            custom_rules_dir: None,
            custom_templates_dir: None,
            custom_state_path: None,
            apply_scroll: 0,
            async_registry: false,
            #[cfg(feature = "registry")]
            pending_registry_task: None,
        }
    }

    /// Attaches a registry service (system or mock) to this `AppState`.
    #[cfg(feature = "registry")]
    pub fn set_registry(&mut self, registry: Arc<dyn RegistryOps>) {
        self.registry = Some(registry);
    }

    /// Runs weekly auto-update at TUI startup without blocking or failing offline.
    #[cfg(feature = "registry")]
    pub fn run_startup_auto_update(&mut self, now_epoch_secs: u64) {
        let Some(ref reg) = self.registry else {
            return;
        };
        let t = get_translations(self.config.language);
        match reg.maybe_auto_update(&self.config, now_epoch_secs) {
            AutoUpdateOutcome::Completed(report) if !report.updated.is_empty() => {
                self.set_status(
                    format!(
                        "{} {}",
                        t.registry_updated_success,
                        report.updated.join(", ")
                    ),
                    false,
                );
            }
            AutoUpdateOutcome::FailedNonFatal(warn) => {
                self.registry_notice = Some(format!("{} {}", t.registry_offline_notice, warn));
            }
            _ => {}
        }
    }

    fn refresh_local_catalog(&mut self) {
        let rules = if let Some(ref rules_dir) = self.custom_rules_dir {
            ProgramRule::load_all_with_warnings_from(Some(rules_dir))
                .map(|(rules, _)| rules)
                .unwrap_or_default()
        } else {
            ProgramRule::load_all().unwrap_or_default()
        };

        let catalog = rules_to_local_catalog(&rules);
        self.programs = rules
            .into_iter()
            .map(|rule| {
                Self::build_program_item_from_rule(
                    rule,
                    &self.config.enabled_programs,
                    Some(CatalogStatus::LocalCustom),
                    self.config.language,
                )
            })
            .collect();

        if self.selected_program_idx >= self.programs.len() {
            self.selected_program_idx = self.programs.len().saturating_sub(1);
        }
        if let Some(ref mut wizard) = self.wizard_state {
            wizard.catalog = catalog;
            wizard.refresh_pending_downloads();
            if wizard.step == WizardStep::Programs && wizard.selected_idx >= wizard.catalog.len() {
                wizard.selected_idx = wizard.catalog.len().saturating_sub(1);
            }
        }
        self.ensure_hook_index_valid();
    }

    /// Refreshes `programs` and `wizard_state.catalog` from attached registry + local rules.
    pub fn refresh_catalog(&mut self) {
        #[cfg(feature = "registry")]
        {
            let Some(ref reg) = self.registry else {
                self.refresh_local_catalog();
                return;
            };

            let rules_dir = reg.rules_dir().to_path_buf();
            let (local_rules, _) =
                ProgramRule::load_all_with_warnings_from(Some(&rules_dir)).unwrap_or_default();
            let mut rules_by_id: std::collections::HashMap<String, ProgramRule> = local_rules
                .into_iter()
                .map(|r| (r.effective_id(), r))
                .collect();

            match reg.catalog() {
                Ok((catalog, _warnings)) => {
                    let mut items = Vec::with_capacity(catalog.len());
                    for entry in &catalog {
                        match &entry.status {
                            CatalogStatus::Installed { repo, .. } => {
                                if let Some(rule) = rules_by_id.remove(&entry.id) {
                                    items.push(Self::build_program_item_from_rule(
                                        rule,
                                        &self.config.enabled_programs,
                                        Some(entry.status.clone()),
                                        self.config.language,
                                    ));
                                } else {
                                    let enabled = self.config.enabled_programs.iter().any(|p| {
                                        p.eq_ignore_ascii_case(&entry.id)
                                            || p.eq_ignore_ascii_case(&entry.name)
                                    });
                                    items.push(ProgramItem {
                                        id: entry.id.clone(),
                                        name: entry.name.clone(),
                                        output_path: format!("[{repo}] (missing local rule)"),
                                        enabled,
                                        reload_cmd: None,
                                        reload_desc: None,
                                        hook_enabled: false,
                                        rule: None,
                                        catalog_status: Some(entry.status.clone()),
                                    });
                                }
                            }
                            CatalogStatus::LocalCustom => {
                                if let Some(rule) = rules_by_id.remove(&entry.id) {
                                    items.push(Self::build_program_item_from_rule(
                                        rule,
                                        &self.config.enabled_programs,
                                        Some(entry.status.clone()),
                                        self.config.language,
                                    ));
                                }
                            }
                            CatalogStatus::Available { repo, compatible } => {
                                let display_path = if *compatible {
                                    format!("[{repo}]")
                                } else {
                                    let t = get_translations(self.config.language);
                                    format!("[{repo}] {}", t.programs_badge_incompatible)
                                };
                                items.push(ProgramItem {
                                    id: entry.id.clone(),
                                    name: entry.name.clone(),
                                    output_path: display_path,
                                    enabled: false,
                                    reload_cmd: None,
                                    reload_desc: None,
                                    hook_enabled: false,
                                    rule: None,
                                    catalog_status: Some(entry.status.clone()),
                                });
                            }
                        }
                    }
                    self.programs = items;
                    if self.selected_program_idx >= self.programs.len() {
                        self.selected_program_idx = self.programs.len().saturating_sub(1);
                    }
                    if let Some(ref mut wizard) = self.wizard_state {
                        wizard.catalog = catalog;
                        wizard.refresh_pending_downloads();
                        if wizard.step == WizardStep::Programs
                            && wizard.selected_idx >= wizard.catalog.len()
                        {
                            wizard.selected_idx = wizard.catalog.len().saturating_sub(1);
                        }
                    }
                    self.ensure_hook_index_valid();
                }
                Err(err) => {
                    let t = get_translations(self.config.language);
                    self.registry_notice = Some(format!("{} {}", t.registry_offline_notice, err));
                }
            }
        }
        #[cfg(not(feature = "registry"))]
        {
            self.refresh_local_catalog();
        }
    }

    /// Returns whether a background worker thread is currently in flight.
    #[must_use]
    pub fn has_active_background_task(&self) -> bool {
        #[cfg(feature = "registry")]
        {
            self.pending_registry_task.is_some()
        }
        #[cfg(not(feature = "registry"))]
        {
            false
        }
    }

    /// Polls any pending background registry task; returns true when state updated and needs redraw.
    pub fn poll_background_tasks(&mut self) -> bool {
        #[cfg(feature = "registry")]
        {
            let Some(ref rx) = self.pending_registry_task else {
                return false;
            };
            match rx.try_recv() {
                Ok(res) => {
                    self.pending_registry_task = None;
                    self.apply_registry_task_result(res);
                    true
                }
                Err(TryRecvError::Disconnected) => {
                    self.pending_registry_task = None;
                    let t = get_translations(self.config.language);
                    self.set_status(
                        format!("{} Registry worker disconnected", t.status_error_prefix),
                        true,
                    );
                    true
                }
                Err(TryRecvError::Empty) => false,
            }
        }
        #[cfg(not(feature = "registry"))]
        {
            false
        }
    }

    #[cfg(feature = "registry")]
    fn run_or_spawn_registry<F>(&mut self, task_fn: F)
    where
        F: FnOnce(Arc<dyn RegistryOps>) -> RegistryTaskResult + Send + 'static,
    {
        let t = get_translations(self.config.language);
        let Some(ref reg) = self.registry else {
            self.set_status(t.registry_unavailable_err.to_string(), true);
            return;
        };

        if self.async_registry {
            if self.pending_registry_task.is_some() {
                return;
            }
            let reg_c = Arc::clone(reg);
            let (tx, rx) = mpsc::channel();
            self.pending_registry_task = Some(rx);
            self.set_status(t.registry_loading.to_string(), false);
            std::thread::spawn(move || {
                let res = task_fn(reg_c);
                let _ = tx.send(res);
            });
        } else {
            let res = task_fn(Arc::clone(reg));
            self.apply_registry_task_result(res);
        }
    }

    #[cfg(feature = "registry")]
    fn apply_registry_task_result(&mut self, result: RegistryTaskResult) {
        let t = get_translations(self.config.language);
        match result {
            RegistryTaskResult::WizardSync(res) => {
                if let Err(err) = res {
                    self.registry_notice = Some(format!("{} {}", t.registry_offline_notice, err));
                }
                self.refresh_catalog();
                if self.registry_notice.is_none()
                    && self.status_message.as_deref() == Some(t.registry_loading)
                {
                    self.status_message = None;
                }
            }
            RegistryTaskResult::PrepareSingleInstall { id, result } => match result {
                Ok(prepared) => {
                    let has_yellow = prepared
                        .iter()
                        .any(|p| p.preview.reload_trust == HookTrustLevel::Yellow);
                    let warning_lines = Self::build_install_warning_lines(&prepared);
                    self.confirm_modal = Some(ConfirmModalState {
                        title: t.registry_confirm_install_title.to_string(),
                        warning_lines,
                        action: ConfirmAction::InstallProgram { id, prepared },
                        scroll: 0,
                        default_cancel: has_yellow,
                        focus_cancel: has_yellow,
                    });
                    if self.status_message.as_deref() == Some(t.registry_loading) {
                        self.status_message = None;
                    }
                }
                Err(err) => {
                    self.set_status(format!("{} {}", t.status_error_prefix, err), true);
                }
            },
            RegistryTaskResult::PrepareWizardInstall {
                saved_config,
                result,
            } => match result {
                Ok(prepared) => {
                    let has_yellow = prepared
                        .iter()
                        .any(|p| p.preview.reload_trust == HookTrustLevel::Yellow);
                    let warning_lines = Self::build_install_warning_lines(&prepared);
                    let title = if prepared.len() > 1 {
                        format!(
                            "{} ({}) ",
                            t.registry_confirm_install_title.trim_end(),
                            prepared.len()
                        )
                    } else {
                        t.registry_confirm_install_title.to_string()
                    };
                    self.confirm_modal = Some(ConfirmModalState {
                        title,
                        warning_lines,
                        action: ConfirmAction::WizardInstall {
                            saved_config,
                            prepared,
                        },
                        scroll: 0,
                        default_cancel: has_yellow,
                        focus_cancel: has_yellow,
                    });
                    if self.status_message.as_deref() == Some(t.registry_loading) {
                        self.status_message = None;
                    }
                }
                Err(err) => {
                    self.set_status(format!("{} {}", t.status_error_prefix, err), true);
                }
            },
            RegistryTaskResult::CheckUpdates(res) => match res {
                Ok(report) => {
                    self.refresh_catalog();
                    if !report.skipped_modified.is_empty()
                        || !report.skipped_hook_changed.is_empty()
                    {
                        let mut ids = Vec::new();
                        for id in report
                            .skipped_modified
                            .iter()
                            .chain(report.skipped_hook_changed.iter())
                        {
                            if !ids.contains(id) {
                                ids.push(id.clone());
                            }
                        }
                        let mut warning_lines = Vec::new();
                        if !report.skipped_modified.is_empty() {
                            warning_lines.push(format!(
                                "⚠ {} {}",
                                t.registry_modal_update_intro,
                                report.skipped_modified.join(", ")
                            ));
                        }
                        if !report.skipped_hook_changed.is_empty() {
                            warning_lines.push(format!(
                                "{} {}",
                                t.registry_hook_changed_notice,
                                report.skipped_hook_changed.join(", ")
                            ));
                        }
                        warning_lines.push(t.registry_modal_update_desc.to_string());
                        self.confirm_modal = Some(ConfirmModalState {
                            title: t.registry_confirm_update_title.to_string(),
                            warning_lines,
                            action: ConfirmAction::ForceUpdatePrograms { ids },
                            scroll: 0,
                            default_cancel: true,
                            focus_cancel: true,
                        });
                        if self.status_message.as_deref() == Some(t.registry_loading) {
                            self.status_message = None;
                        }
                    } else if !report.updated.is_empty() {
                        self.set_status(
                            format!(
                                "{} {}",
                                t.registry_updated_success,
                                report.updated.join(", ")
                            ),
                            false,
                        );
                    } else if !report.errors.is_empty() {
                        self.set_status(
                            format!("{} {}", t.status_error_prefix, report.errors.join("; ")),
                            true,
                        );
                    } else {
                        self.set_status(t.registry_up_to_date.to_string(), false);
                    }
                }
                Err(err) => {
                    self.set_status(format!("{} {}", t.status_error_prefix, err), true);
                }
            },
            RegistryTaskResult::CommitSingleInstall { id, result } => match result {
                Ok(_) => {
                    if !self
                        .config
                        .enabled_programs
                        .iter()
                        .any(|p| p.eq_ignore_ascii_case(&id))
                    {
                        self.config.enabled_programs.push(id.clone());
                    }
                    let save_res = self.save_config_target(&self.config);
                    self.refresh_catalog();
                    match save_res {
                        Ok(()) => self
                            .set_status(format!("{} {}", t.registry_installed_success, id), false),
                        Err(e) => {
                            self.set_status(format!("{} {}", t.status_config_save_error, e), true)
                        }
                    }
                }
                Err(err) => {
                    self.set_status(format!("{} {}", t.status_error_prefix, err), true);
                }
            },
            RegistryTaskResult::CommitWizardInstall {
                saved_config,
                result,
            } => match result {
                Ok(_) => {
                    let _ = self.complete_wizard_save(*saved_config);
                }
                Err(err) => {
                    self.set_status(format!("{} {}", t.status_error_prefix, err), true);
                }
            },
            RegistryTaskResult::ForceUpdate { ids, result } => match result {
                Ok(report) => {
                    self.refresh_catalog();
                    if !report.errors.is_empty() {
                        self.set_status(
                            format!("{} {}", t.status_error_prefix, report.errors.join("; ")),
                            true,
                        );
                    } else if report.updated.is_empty() {
                        self.set_status(
                            format!(
                                "{} {} ({})",
                                t.status_error_prefix,
                                t.registry_no_programs_updated,
                                ids.join(", ")
                            ),
                            true,
                        );
                    } else {
                        self.set_status(
                            format!(
                                "{} {}",
                                t.registry_updated_success,
                                report.updated.join(", ")
                            ),
                            false,
                        );
                    }
                }
                Err(err) => {
                    self.set_status(format!("{} {}", t.status_error_prefix, err), true);
                }
            },
            RegistryTaskResult::RemoveProgram { id, result } => match result {
                Ok(()) => {
                    self.config
                        .enabled_programs
                        .retain(|p| !p.eq_ignore_ascii_case(&id));
                    let save_res = self.save_config_target(&self.config);
                    self.refresh_catalog();
                    match save_res {
                        Ok(()) => {
                            self.set_status(format!("{} {}", t.registry_removed_success, id), false)
                        }
                        Err(e) => {
                            self.set_status(format!("{} {}", t.status_config_save_error, e), true)
                        }
                    }
                }
                Err(err) => {
                    self.set_status(format!("{} {}", t.status_error_prefix, err), true);
                }
            },
        }
    }

    /// Fetches only `registry.toml` indexes (if cache is empty) upon entering `WizardStep::Programs`.
    pub fn enter_wizard_programs_step(&mut self) {
        #[cfg(feature = "registry")]
        {
            self.registry_notice = None;
            if self.registry.is_some() {
                self.run_or_spawn_registry(|reg| {
                    let res = reg
                        .sync_indexes_if_empty()
                        .map(|_| ())
                        .map_err(|e| e.to_string());
                    RegistryTaskResult::WizardSync(res)
                });
                return;
            }
        }
        self.refresh_catalog();
    }

    /// Re-evaluates cached dark/light state from the current `tui_theme` setting.
    pub fn refresh_theme_mode(&mut self) {
        self.resolved_is_dark = self.config.tui_theme.is_dark();
    }

    fn set_status(&mut self, msg: String, is_error: bool) {
        self.status_message = Some(msg);
        self.status_is_error = is_error;
    }

    fn save_config_target(&self, cfg: &AppConfig) -> Result<()> {
        if let Some(ref custom_path) = self.custom_config_path {
            cfg.save_to_path(custom_path)
        } else {
            cfg.save().map(|_| ())
        }
    }

    /// Returns IDs selected in the wizard that are not yet downloaded from any repository.
    #[cfg(feature = "registry")]
    #[must_use]
    pub fn pending_wizard_downloads(&self) -> Vec<String> {
        let Some(ref wizard) = self.wizard_state else {
            return Vec::new();
        };
        wizard
            .config
            .enabled_programs
            .iter()
            .filter(|id| {
                wizard.catalog.iter().any(|entry| {
                    entry.id.eq_ignore_ascii_case(id)
                        && matches!(entry.status, CatalogStatus::Available { .. })
                })
            })
            .cloned()
            .collect()
    }

    #[cfg(feature = "registry")]
    fn build_install_warning_lines(prepared: &[PreparedInstall]) -> Vec<String> {
        let mut warning_lines = Vec::new();
        for p in prepared {
            let pv = &p.preview;
            warning_lines.push(format!(
                "{} ({}) [{}] v{}/t{}",
                pv.id, pv.name, pv.repo, pv.rule_version, pv.template_version
            ));
            warning_lines.push(format!("output_path: {}", pv.output_path));
            if let Some(ref target) = pv.target_config {
                warning_lines.push(format!("target_config: {target}"));
            }
            if let Some(ref cmd) = pv.reload_cmd {
                let prefix = if pv.reload_trust == HookTrustLevel::Yellow {
                    "WARNING [Yellow] reload_cmd"
                } else {
                    "WARNING reload_cmd"
                };
                warning_lines.push(format!("{prefix}: {cmd}"));
            }
        }
        warning_lines
    }

    fn complete_wizard_save(&mut self, saved_config: AppConfig) -> Result<()> {
        let t = get_translations(saved_config.language);
        if let Err(e) = self.save_config_target(&saved_config) {
            self.set_status(format!("{} {}", t.status_config_save_error, e), true);
            return Err(e);
        }

        self.config = saved_config;
        self.refresh_theme_mode();

        self.is_wizard = false;
        self.wizard_state = None;
        self.refresh_catalog();

        #[cfg(feature = "images")]
        {
            // Automatically attempt wallpaper detection and palette generation with new settings
            if let Err(e) = self.reload_wallpaper() {
                self.set_status(format!("{} {})", t.status_config_saved_wall_err, e), false);
            } else {
                self.set_status(t.wizard_saved_success.to_string(), false);
            }
        }
        #[cfg(not(feature = "images"))]
        {
            self.set_status(t.wizard_saved_success.to_string(), false);
        }
        Ok(())
    }

    /// Finalizes the wizard; when new downloads are pending, opens the confirmation modal before committing.
    pub fn finish_wizard(&mut self) -> Result<()> {
        let Some(ref wizard) = self.wizard_state else {
            return Ok(());
        };
        let saved_config = wizard.config.clone();

        #[cfg(feature = "registry")]
        {
            let t = get_translations(saved_config.language);
            let pending_ids = self.pending_wizard_downloads();

            if !pending_ids.is_empty() {
                if self.registry.is_none() {
                    let err = crate::error::TermonetError::Registry(
                        t.registry_unavailable_err.to_string(),
                    );
                    self.set_status(format!("{} {}", t.status_error_prefix, err), true);
                    return Err(err);
                }
                if self.async_registry {
                    let cfg_box = Box::new(saved_config);
                    self.run_or_spawn_registry(move |reg| {
                        let result = reg.prepare_install(&pending_ids, false);
                        RegistryTaskResult::PrepareWizardInstall {
                            saved_config: cfg_box,
                            result,
                        }
                    });
                    return Ok(());
                } else {
                    let Some(ref reg) = self.registry else {
                        unreachable!();
                    };
                    let prepared = match reg.prepare_install(&pending_ids, false) {
                        Ok(p) => p,
                        Err(e) => {
                            self.set_status(format!("{} {}", t.status_error_prefix, e), true);
                            return Err(e);
                        }
                    };
                    self.apply_registry_task_result(RegistryTaskResult::PrepareWizardInstall {
                        saved_config: Box::new(saved_config),
                        result: Ok(prepared),
                    });
                    return Ok(());
                }
            }
        }

        self.complete_wizard_save(saved_config)
    }

    /// Opens the settings wizard on demand from the active main TUI screen.
    pub fn open_settings(&mut self) {
        let wizard = WizardState::new_from_main(self.config.clone());
        self.wizard_state = Some(wizard);
        self.is_wizard = true;
        self.refresh_catalog();
        if let Some(ref mut wizard) = self.wizard_state
            && !wizard.catalog.is_empty()
        {
            wizard.config.enabled_programs.retain(|prog| {
                wizard.catalog.iter().any(|entry| {
                    !matches!(entry.status, CatalogStatus::Available { .. })
                        && (entry.id.eq_ignore_ascii_case(prog)
                            || entry.name.eq_ignore_ascii_case(prog))
                })
            });
        }
    }

    /// Opens the manual wallpaper path input dialog.
    pub fn open_wallpaper_input(&mut self) {
        let current_path = if self.is_wizard {
            self.wizard_state
                .as_ref()
                .and_then(|w| w.config.manual_wallpaper_path.as_deref())
                .or(self.wallpaper_path.as_deref())
        } else {
            self.wallpaper_path
                .as_deref()
                .or(self.config.manual_wallpaper_path.as_deref())
        };
        self.wallpaper_input = Some(WallpaperInputState::new(current_path));
    }

    /// Attempts to apply the entered wallpaper path or HEX color, generating a new palette.
    pub fn apply_manual_wallpaper(&mut self, raw_path: &str) -> bool {
        let t = get_translations(self.config.language);
        let trimmed = raw_path.trim();
        if trimmed.is_empty() {
            if let Some(ref mut input_state) = self.wallpaper_input {
                input_state.error_msg = Some(t.status_input_empty.to_string());
            }
            return false;
        }

        let explicit_hex =
            trimmed.starts_with('#') || trimmed.starts_with("0x") || trimmed.starts_with("0X");

        #[cfg(feature = "wallpaper")]
        let resolved_candidate = crate::wallpaper::clean_wallpaper_path(trimmed)
            .unwrap_or_else(|| crate::config::paths::AppPaths::expand_tilde(trimmed));
        #[cfg(not(feature = "wallpaper"))]
        let resolved_candidate = crate::config::paths::AppPaths::expand_tilde(trimmed);

        // 1. Check if input is a HEX color (unless an explicit existing file matches a bare hex name)
        if (explicit_hex || !resolved_candidate.is_file())
            && let Ok(color) = crate::core::RgbColor::from_hex(trimmed)
        {
            let palette = GeneratedPalette::from_seed_color(color.into());
            self.palette = Some(palette);
            self.custom_seed_color = Some(color);
            self.wallpaper_path = None;
            self.set_status(
                format!("{} {}", t.status_seed_applied, color.to_hex()),
                false,
            );
            self.wallpaper_input = None;
            return true;
        }

        // 2. Otherwise treat as wallpaper file path
        #[cfg(not(feature = "images"))]
        {
            let _ = resolved_candidate;
            if let Some(ref mut input_state) = self.wallpaper_input {
                input_state.error_msg = Some(t.status_images_disabled.to_string());
            }
            false
        }

        #[cfg(feature = "images")]
        {
            if !resolved_candidate.exists() {
                if let Some(ref mut input_state) = self.wallpaper_input {
                    input_state.error_msg = Some(format!(
                        "{}: {}",
                        t.wallpaper_error_not_found,
                        resolved_candidate.display()
                    ));
                }
                return false;
            }

            match GeneratedPalette::from_image_path(&resolved_candidate) {
                Ok(palette) => {
                    let path_str = resolved_candidate.display().to_string();
                    self.palette = Some(palette);
                    self.wallpaper_path = Some(path_str.clone());
                    self.custom_seed_color = None;

                    if self.is_wizard {
                        if let Some(ref mut wizard) = self.wizard_state {
                            wizard.config.manual_wallpaper_path = Some(path_str);
                            wizard.config.wallpaper_backend = WallpaperBackend::Manual;
                        }
                        self.set_status(t.wallpaper_applied_success.to_string(), false);
                    } else {
                        self.config.manual_wallpaper_path = Some(path_str);
                        self.config.wallpaper_backend = WallpaperBackend::Manual;
                        if let Err(e) = self.save_config_target(&self.config) {
                            self.set_status(format!("{} {}", t.status_config_save_error, e), true);
                        } else {
                            self.set_status(t.wallpaper_applied_success.to_string(), false);
                        }
                    }

                    self.wallpaper_input = None;
                    true
                }
                Err(e) => {
                    if let Some(ref mut input_state) = self.wallpaper_input {
                        input_state.error_msg =
                            Some(format!("{}: {}", t.wallpaper_error_decode, e));
                    }
                    false
                }
            }
        }
    }

    /// Automatically detects and reloads the active wallpaper based on current configuration.
    pub fn reload_wallpaper(&mut self) -> Result<()> {
        let t = get_translations(self.config.language);

        #[cfg(feature = "wallpaper")]
        let path = {
            let manual_str = self.config.manual_wallpaper_path.as_deref();
            if self.config.wallpaper_backend != WallpaperBackend::Manual {
                let monitors = crate::wallpaper::get_wallpaper_monitors(
                    &self.config.wallpaper_backend,
                    manual_str,
                )?;
                if monitors.has_divergent_wallpapers() {
                    let sorted = monitors.sorted_outputs();
                    self.active_monitors = sorted;
                    self.current_monitor_idx =
                        if let Some(ref primary) = self.config.primary_monitor {
                            self.active_monitors
                                .iter()
                                .position(|(name, _)| name == primary)
                                .unwrap_or(0)
                        } else {
                            0
                        };
                    self.active_monitors[self.current_monitor_idx].1.clone()
                } else {
                    self.active_monitors.clear();
                    self.current_monitor_idx = 0;
                    monitors
                        .resolve_primary(self.config.primary_monitor.as_deref())
                        .ok_or_else(|| {
                            crate::error::TermonetError::WallpaperNotFound(
                                "No active wallpaper detected".into(),
                            )
                        })?
                }
            } else {
                self.active_monitors.clear();
                self.current_monitor_idx = 0;
                crate::wallpaper::get_current_wallpaper(
                    &self.config.wallpaper_backend,
                    manual_str,
                    self.config.primary_monitor.as_deref(),
                )?
            }
        };

        #[cfg(all(not(feature = "wallpaper"), feature = "images"))]
        let path = {
            if self.config.wallpaper_backend != WallpaperBackend::Manual {
                return Err(crate::error::TermonetError::WallpaperNotFound(
                    t.status_wallpaper_disabled.to_string(),
                ));
            }
            self.active_monitors.clear();
            self.current_monitor_idx = 0;
            let raw = self
                .config
                .manual_wallpaper_path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    crate::error::TermonetError::WallpaperNotFound(
                        "No manual wallpaper path configured".into(),
                    )
                })?;
            let candidate = crate::config::paths::AppPaths::expand_tilde(raw);
            if !candidate.exists() {
                return Err(crate::error::TermonetError::WallpaperNotFound(format!(
                    "{}: {}",
                    t.wallpaper_error_not_found,
                    candidate.display()
                )));
            }
            candidate
        };

        #[cfg(feature = "images")]
        {
            let palette = GeneratedPalette::from_image_path(&path)?;
            let path_str = path.display().to_string();
            self.palette = Some(palette);
            self.wallpaper_path = Some(path_str);
            self.custom_seed_color = None;
            self.set_status(t.status_wallpaper_reloaded.to_string(), false);
            Ok(())
        }

        #[cfg(not(feature = "images"))]
        {
            Err(crate::error::TermonetError::WallpaperNotFound(
                t.status_wallpaper_disabled.to_string(),
            ))
        }
    }

    /// Cycles through active multi-monitor outputs on Step 1 (Palette), previewing the wallpaper in memory.
    pub fn cycle_monitor_wallpaper(&mut self) {
        if self.active_monitors.len() <= 1 {
            return;
        }
        let t = get_translations(self.config.language);

        self.current_monitor_idx = (self.current_monitor_idx + 1) % self.active_monitors.len();
        let (name, path) = self.active_monitors[self.current_monitor_idx].clone();
        self.config.primary_monitor = Some(name.clone());

        #[cfg(feature = "images")]
        match GeneratedPalette::from_image_path(&path) {
            Ok(palette) => {
                self.wallpaper_path = Some(path.display().to_string());
                self.custom_seed_color = None;
                self.palette = Some(palette);
                self.set_status(format!("{} {}", t.status_monitor_switched, name), false);
            }
            Err(e) => {
                self.set_status(
                    format!("{} ({}): {}", t.wallpaper_error_decode, name, e),
                    true,
                );
            }
        }

        #[cfg(not(feature = "images"))]
        {
            let _ = path;
            self.set_status(t.status_images_disabled.to_string(), true);
        }
    }

    /// Switches to automatic wallpaper detection mode, persists the setting to config,
    /// and generates a new palette from the actively detected wallpaper.
    pub fn switch_to_auto_and_reload(&mut self) -> Result<()> {
        #[cfg(feature = "wallpaper")]
        {
            self.config.wallpaper_backend = WallpaperBackend::Auto;
            self.save_config_target(&self.config)?;
            self.reload_wallpaper()
        }

        #[cfg(not(feature = "wallpaper"))]
        {
            let t = get_translations(self.config.language);
            Err(crate::error::TermonetError::WallpaperNotFound(
                t.status_wallpaper_disabled.to_string(),
            ))
        }
    }

    /// Advances to the next step.
    pub fn next_step(&mut self) {
        self.current_step = self.current_step.next();
        self.ensure_hook_index_valid();
    }

    /// Returns to the previous step.
    pub fn prev_step(&mut self) {
        self.current_step = self.current_step.previous();
        self.ensure_hook_index_valid();
    }

    /// Sets the current active step directly.
    pub fn set_step(&mut self, step: Step) {
        self.current_step = step;
        self.ensure_hook_index_valid();
    }

    /// Quits the TUI event loop.
    pub fn quit(&mut self) {
        self.is_running = false;
    }

    /// Returns list of indices of programs that are enabled and have an associated reload command.
    pub fn active_hook_indices(&self) -> Vec<usize> {
        self.programs
            .iter()
            .enumerate()
            .filter(|(_, p)| p.enabled && p.reload_cmd.is_some())
            .map(|(idx, _)| idx)
            .collect()
    }

    /// Returns the number of programs that are enabled and have an associated reload command.
    #[must_use]
    pub fn active_hook_count(&self) -> usize {
        self.programs
            .iter()
            .filter(|p| p.enabled && p.reload_cmd.is_some())
            .count()
    }

    fn ensure_hook_index_valid(&mut self) {
        let active_count = self.active_hook_count();
        if active_count == 0 {
            self.selected_hook_idx = 0;
        } else if self.selected_hook_idx >= active_count {
            self.selected_hook_idx = active_count.saturating_sub(1);
        }
    }

    /// Toggles the currently selected program item in Step 2, or opens install warning for `[↓]` items.
    pub fn toggle_current_program(&mut self) {
        let Some(item) = self.programs.get(self.selected_program_idx).cloned() else {
            return;
        };

        if let Some(CatalogStatus::Available { compatible, .. }) = item.catalog_status {
            let t = get_translations(self.config.language);
            if !compatible {
                self.set_status(t.registry_incompatible_err.to_string(), true);
                return;
            }
            #[cfg(feature = "registry")]
            {
                let item_id = item.id;
                let id_for_task = item_id.clone();
                self.run_or_spawn_registry(move |reg| {
                    let result = reg.prepare_install(std::slice::from_ref(&id_for_task), false);
                    RegistryTaskResult::PrepareSingleInstall {
                        id: item_id,
                        result,
                    }
                });
            }
            #[cfg(not(feature = "registry"))]
            {
                self.set_status(t.registry_unavailable_err.to_string(), true);
            }
            return;
        }

        if let Some(item_mut) = self.programs.get_mut(self.selected_program_idx) {
            item_mut.enabled = !item_mut.enabled;
        }
        self.ensure_hook_index_valid();
    }

    /// Triggers manual repository index sync and updates installed programs.
    #[cfg(feature = "registry")]
    pub fn trigger_registry_update(&mut self) {
        let create_backups = self.config.create_backups;
        self.run_or_spawn_registry(move |reg| {
            let res = reg.update_installed(false, create_backups);
            RegistryTaskResult::CheckUpdates(res)
        });
    }

    /// Prompts to delete downloaded files for a registry-tracked program in Step 2.
    #[cfg(feature = "registry")]
    pub fn trigger_remove_program(&mut self) {
        let t = get_translations(self.config.language);
        let Some(item) = self.programs.get(self.selected_program_idx).cloned() else {
            return;
        };
        if !matches!(item.catalog_status, Some(CatalogStatus::Installed { .. })) {
            self.set_status(t.registry_local_remove_blocked.to_string(), true);
            return;
        }
        let template_name = item
            .rule
            .as_ref()
            .map(|r| r.template.clone())
            .unwrap_or_else(|| format!("{}.tmpl", item.id));
        self.confirm_modal = Some(ConfirmModalState {
            title: t.registry_confirm_remove_title.to_string(),
            warning_lines: vec![
                t.registry_modal_remove_desc.to_string(),
                format!("• rules/{}.toml", item.id),
                format!("• templates/{}", template_name),
                t.registry_modal_remove_safe.to_string(),
            ],
            action: ConfirmAction::RemoveProgram { id: item.id },
            scroll: 0,
            default_cancel: false,
            focus_cancel: false,
        });
    }

    /// Handles keyboard confirmation inside `ConfirmModalState`.
    #[cfg(feature = "registry")]
    pub fn handle_confirm_modal_key(&mut self, key: KeyEvent) {
        let Some(modal) = self.confirm_modal.clone() else {
            return;
        };
        let t = get_translations(self.config.language);

        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                if let Some(ref mut m) = self.confirm_modal {
                    m.scroll = m.scroll.saturating_sub(1);
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if let Some(ref mut m) = self.confirm_modal {
                    m.scroll = m.scroll.saturating_add(1);
                }
            }
            KeyCode::PageUp => {
                if let Some(ref mut m) = self.confirm_modal {
                    m.scroll = m.scroll.saturating_sub(5);
                }
            }
            KeyCode::PageDown => {
                if let Some(ref mut m) = self.confirm_modal {
                    m.scroll = m.scroll.saturating_add(5);
                }
            }
            KeyCode::Left | KeyCode::Right | KeyCode::Tab => {
                if let Some(ref mut m) = self.confirm_modal {
                    m.focus_cancel = !m.focus_cancel;
                }
            }
            KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                self.confirm_modal = None;
            }
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.confirm_modal = None;
            }
            KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('Y') => {
                let explicit_yes = matches!(key.code, KeyCode::Char('y') | KeyCode::Char('Y'));
                if !explicit_yes && modal.focus_cancel {
                    self.confirm_modal = None;
                    return;
                }
                if self.registry.is_none() {
                    self.confirm_modal = None;
                    self.set_status(t.registry_unavailable_err.to_string(), true);
                    return;
                }
                self.confirm_modal = None;
                let create_backups = self.config.create_backups;
                match modal.action {
                    ConfirmAction::InstallProgram { id, prepared } => {
                        self.run_or_spawn_registry(move |reg| {
                            let result = reg.commit_install(&prepared, false, create_backups);
                            RegistryTaskResult::CommitSingleInstall { id, result }
                        });
                    }
                    ConfirmAction::WizardInstall {
                        saved_config,
                        prepared,
                    } => {
                        let bak = saved_config.create_backups;
                        self.run_or_spawn_registry(move |reg| {
                            let result = reg.commit_install(&prepared, false, bak);
                            RegistryTaskResult::CommitWizardInstall {
                                saved_config,
                                result,
                            }
                        });
                    }
                    ConfirmAction::ForceUpdatePrograms { ids } => {
                        let ids_task = ids.clone();
                        self.run_or_spawn_registry(move |reg| {
                            let result = reg.update_specific_ids(&ids_task, true, true);
                            RegistryTaskResult::ForceUpdate { ids, result }
                        });
                    }
                    ConfirmAction::RemoveProgram { id } => {
                        let id_task = id.clone();
                        self.run_or_spawn_registry(move |reg| {
                            let result = reg.remove_program(&id_task);
                            RegistryTaskResult::RemoveProgram { id, result }
                        });
                    }
                }
            }
            _ => {}
        }
    }

    /// Toggles the currently selected hook item in Step 3.
    pub fn toggle_current_hook(&mut self) {
        let active = self.active_hook_indices();
        if let Some(&prog_idx) = active.get(self.selected_hook_idx)
            && let Some(p) = self.programs.get_mut(prog_idx)
        {
            p.hook_enabled = !p.hook_enabled;
        }
    }

    /// Toggles or updates the selected setting in the current wizard step.
    pub fn toggle_wizard_option(&mut self) {
        let mut theme_changed = false;
        {
            let Some(wizard) = &mut self.wizard_state else {
                return;
            };

            match wizard.step {
                WizardStep::Language => {
                    match wizard.selected_idx {
                        0 => wizard.config.language = Language::Ru,
                        1 => wizard.config.language = Language::En,
                        _ => {}
                    }
                    self.config.language = wizard.config.language;
                }
                WizardStep::Appearance => {
                    match wizard.selected_idx {
                        0 => {
                            wizard.config.tui_theme = TuiTheme::Dark;
                            theme_changed = true;
                        }
                        1 => {
                            wizard.config.tui_theme = TuiTheme::Light;
                            theme_changed = true;
                        }
                        2 => {
                            wizard.config.tui_theme = TuiTheme::System;
                            theme_changed = true;
                        }
                        3 => wizard.config.font_mode = FontMode::Pixel,
                        4 => wizard.config.font_mode = FontMode::Standard,
                        _ => {}
                    }
                    self.config.tui_theme = wizard.config.tui_theme;
                    self.config.font_mode = wizard.config.font_mode;
                }
                WizardStep::Environment => match wizard.env_substep {
                    EnvSubStep::ServerAndBackend => {
                        if wizard.selected_idx <= 1 {
                            let target_server = if wizard.selected_idx == 0 {
                                DisplayServer::Wayland
                            } else {
                                DisplayServer::X11
                            };
                            wizard.config.display_server = target_server;
                            let supported = target_server.supported_backends();
                            if !supported.contains(&wizard.config.wallpaper_backend) {
                                wizard.config.wallpaper_backend = supported
                                    .first()
                                    .copied()
                                    .unwrap_or(WallpaperBackend::Manual);
                            }
                        } else {
                            let backends = wizard.config.display_server.supported_backends();
                            let backend_idx = wizard.selected_idx.saturating_sub(2);
                            if let Some(&backend) = backends.get(backend_idx) {
                                wizard.config.wallpaper_backend = backend;
                            }
                        }
                        wizard.selected_idx = wizard
                            .selected_idx
                            .min(wizard.max_options().saturating_sub(1));
                        wizard.discovered_monitors = None;
                    }
                    EnvSubStep::Monitors => {
                        if let Some(ref monitors) = wizard.discovered_monitors
                            && let Some((name, _)) = monitors.get(wizard.selected_idx)
                        {
                            wizard.config.primary_monitor = Some(name.clone());
                        }
                    }
                },
                WizardStep::Programs => {
                    if let Some(entry) = wizard.catalog.get(wizard.selected_idx) {
                        if let CatalogStatus::Available {
                            compatible: false, ..
                        } = entry.status
                        {
                            let t = get_translations(self.config.language);
                            self.set_status(t.registry_incompatible_err.to_string(), true);
                            return;
                        }
                        let before_len = wizard.config.enabled_programs.len();
                        wizard.config.enabled_programs.retain(|p| {
                            !p.eq_ignore_ascii_case(&entry.id)
                                && !p.eq_ignore_ascii_case(&entry.name)
                        });
                        if wizard.config.enabled_programs.len() == before_len {
                            wizard.config.enabled_programs.push(entry.id.clone());
                        }
                        wizard.refresh_pending_downloads();
                    }
                }
                WizardStep::Finish => {
                    match wizard.selected_idx {
                        0 => wizard.config.create_backups = false,
                        1 => wizard.config.create_backups = true,
                        _ => {}
                    }
                    self.config.create_backups = wizard.config.create_backups;
                }
            }
        }
        if theme_changed {
            self.refresh_theme_mode();
        }
    }

    /// Handles keyboard interaction when the First-Run Wizard is active.
    pub fn handle_wizard_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('q') => self.quit(),
            KeyCode::Esc => {
                if let Some(ref mut w) = self.wizard_state
                    && w.opened_from_main
                {
                    // Cancel and restore original in-memory config without modifying saved config
                    if let Some(orig) = w.original_config.take() {
                        self.config = orig;
                    }
                    self.refresh_theme_mode();
                    self.is_wizard = false;
                    self.wizard_state = None;
                } else {
                    self.quit();
                }
            }
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => self.quit(),

            // Wizard step navigation
            KeyCode::Right | KeyCode::Char('l') => self.handle_wizard_next(),
            KeyCode::Left | KeyCode::Char('h') => self.handle_wizard_prev(),
            KeyCode::Char('1') => {
                if let Some(ref mut wizard) = self.wizard_state {
                    wizard.step = WizardStep::Language;
                    wizard.selected_idx = 0;
                    wizard.env_substep = EnvSubStep::ServerAndBackend;
                }
            }
            KeyCode::Char('2') => {
                if let Some(ref mut wizard) = self.wizard_state {
                    wizard.step = WizardStep::Appearance;
                    wizard.selected_idx = 0;
                    wizard.env_substep = EnvSubStep::ServerAndBackend;
                }
            }
            KeyCode::Char('3') => {
                if let Some(ref mut wizard) = self.wizard_state {
                    wizard.step = WizardStep::Environment;
                    wizard.selected_idx = 0;
                    wizard.env_substep = EnvSubStep::ServerAndBackend;
                }
            }
            KeyCode::Char('4') => {
                if let Some(ref mut wizard) = self.wizard_state {
                    wizard.step = WizardStep::Programs;
                    wizard.selected_idx = 0;
                }
                self.enter_wizard_programs_step();
            }
            KeyCode::Char('5') => {
                if let Some(ref mut wizard) = self.wizard_state {
                    wizard.step = WizardStep::Finish;
                    wizard.selected_idx = 2;
                }
            }

            // Move cursor between options inside active step
            KeyCode::Up | KeyCode::Char('k') => {
                if let Some(ref mut wizard) = self.wizard_state
                    && wizard.selected_idx > 0
                {
                    wizard.selected_idx -= 1;
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if let Some(ref mut wizard) = self.wizard_state {
                    let max = wizard.max_options();
                    if max > 0 && wizard.selected_idx + 1 < max {
                        wizard.selected_idx += 1;
                    }
                }
            }

            // Select or toggle current option
            KeyCode::Char(' ') => {
                let current_step = self.wizard_state.as_ref().map(|w| w.step);
                let selected_idx = self
                    .wizard_state
                    .as_ref()
                    .map(|w| w.selected_idx)
                    .unwrap_or(0);
                if current_step == Some(WizardStep::Finish) && selected_idx == 2 {
                    if let Err(e) = self.finish_wizard() {
                        let t = get_translations(self.config.language);
                        self.set_status(format!("{} {}", t.status_error_prefix, e), true);
                    }
                } else {
                    self.toggle_wizard_option();
                }
            }

            KeyCode::Char('w') => {
                let in_env_backend = self.wizard_state.as_ref().is_some_and(|w| {
                    w.step == WizardStep::Environment
                        && w.env_substep == EnvSubStep::ServerAndBackend
                });
                if in_env_backend {
                    self.open_wallpaper_input();
                }
            }

            KeyCode::Enter => self.handle_wizard_enter(),
            _ => {}
        }
    }

    fn handle_wizard_next(&mut self) {
        let mut entered_programs = false;
        if let Some(ref mut wizard) = self.wizard_state {
            if wizard.step == WizardStep::Environment {
                match wizard.env_substep {
                    EnvSubStep::ServerAndBackend => {
                        #[cfg(feature = "wallpaper")]
                        {
                            let manual_str = wizard.config.manual_wallpaper_path.as_deref();
                            if let Ok(monitors) = crate::wallpaper::get_wallpaper_monitors(
                                &wizard.config.wallpaper_backend,
                                manual_str,
                            ) && monitors.has_divergent_wallpapers()
                            {
                                let sorted = monitors.sorted_outputs();
                                let cur_idx =
                                    if let Some(ref primary) = wizard.config.primary_monitor {
                                        sorted
                                            .iter()
                                            .position(|(name, _)| name == primary)
                                            .unwrap_or(0)
                                    } else {
                                        if let Some(first) = sorted.first() {
                                            wizard.config.primary_monitor = Some(first.0.clone());
                                        }
                                        0
                                    };
                                wizard.discovered_monitors = Some(sorted);
                                wizard.env_substep = EnvSubStep::Monitors;
                                wizard.selected_idx = cur_idx;
                                return;
                            }
                        }

                        wizard.discovered_monitors = None;
                        wizard.env_substep = EnvSubStep::ServerAndBackend;
                        wizard.step = WizardStep::Programs;
                        wizard.selected_idx = 0;
                        entered_programs = true;
                    }
                    EnvSubStep::Monitors => {
                        wizard.step = WizardStep::Programs;
                        wizard.selected_idx = 0;
                        entered_programs = true;
                    }
                }
            } else {
                wizard.step = wizard.step.next();
                wizard.selected_idx = if wizard.step == WizardStep::Finish {
                    2
                } else {
                    0
                };
                if wizard.step == WizardStep::Programs {
                    entered_programs = true;
                }
            }
        }
        if entered_programs {
            self.enter_wizard_programs_step();
        }
    }

    fn handle_wizard_prev(&mut self) {
        let mut entered_programs = false;
        if let Some(ref mut wizard) = self.wizard_state {
            if wizard.step == WizardStep::Programs {
                if wizard.discovered_monitors.is_some() {
                    wizard.step = WizardStep::Environment;
                    wizard.env_substep = EnvSubStep::Monitors;
                    wizard.selected_idx = wizard
                        .config
                        .primary_monitor
                        .as_ref()
                        .and_then(|p| {
                            wizard
                                .discovered_monitors
                                .as_ref()?
                                .iter()
                                .position(|(n, _)| n == p)
                        })
                        .unwrap_or(0);
                } else {
                    wizard.step = WizardStep::Environment;
                    wizard.env_substep = EnvSubStep::ServerAndBackend;
                    wizard.selected_idx = 0;
                }
            } else if wizard.step == WizardStep::Environment {
                match wizard.env_substep {
                    EnvSubStep::Monitors => {
                        wizard.env_substep = EnvSubStep::ServerAndBackend;
                        wizard.selected_idx = 0;
                    }
                    EnvSubStep::ServerAndBackend => {
                        wizard.step = WizardStep::Appearance;
                        wizard.selected_idx = 0;
                    }
                }
            } else {
                wizard.step = wizard.step.prev();
                wizard.selected_idx = if wizard.step == WizardStep::Finish {
                    2
                } else {
                    0
                };
                if wizard.step == WizardStep::Programs {
                    entered_programs = true;
                }
            }
        }
        if entered_programs {
            self.enter_wizard_programs_step();
        }
    }

    fn handle_wizard_enter(&mut self) {
        let current_step = self.wizard_state.as_ref().map(|w| w.step);
        let selected_idx = self
            .wizard_state
            .as_ref()
            .map(|w| w.selected_idx)
            .unwrap_or(0);

        if current_step == Some(WizardStep::Finish) {
            if selected_idx == 2 {
                if let Err(e) = self.finish_wizard() {
                    let t = get_translations(self.config.language);
                    self.set_status(format!("{} {}", t.status_error_prefix, e), true);
                }
            } else {
                self.toggle_wizard_option();
                if let Some(ref mut wizard) = self.wizard_state {
                    wizard.selected_idx = 2;
                }
            }
        } else if current_step == Some(WizardStep::Environment)
            && self.wizard_state.as_ref().map(|w| w.env_substep)
                == Some(EnvSubStep::ServerAndBackend)
        {
            let is_manual = if let Some(ref w) = self.wizard_state {
                if w.selected_idx >= 2 {
                    let backends = w.config.display_server.supported_backends();
                    backends.get(w.selected_idx - 2) == Some(&WallpaperBackend::Manual)
                } else {
                    false
                }
            } else {
                false
            };

            self.toggle_wizard_option();
            if is_manual {
                self.open_wallpaper_input();
            }
        } else {
            // Toggle current option without jumping screens
            self.toggle_wizard_option();
        }
    }

    /// Handles keyboard interaction when typing a manual wallpaper path.
    pub fn handle_wallpaper_input_key(&mut self, key: KeyEvent) {
        let Some(ref mut input_state) = self.wallpaper_input else {
            return;
        };

        match key.code {
            KeyCode::Esc => {
                self.wallpaper_input = None;
            }
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.wallpaper_input = None;
            }
            KeyCode::Enter => {
                let input = input_state.input.clone();
                self.apply_manual_wallpaper(&input);
            }
            KeyCode::Backspace => {
                if input_state.cursor_pos > 0
                    && let Some((prev_idx, _)) = input_state.input[..input_state.cursor_pos]
                        .char_indices()
                        .last()
                {
                    input_state.input.remove(prev_idx);
                    input_state.cursor_pos = prev_idx;
                    input_state.error_msg = None;
                }
            }
            KeyCode::Delete => {
                if input_state.cursor_pos < input_state.input.len() {
                    input_state.input.remove(input_state.cursor_pos);
                    input_state.error_msg = None;
                }
            }
            KeyCode::Left => {
                if input_state.cursor_pos > 0
                    && let Some((prev_idx, _)) = input_state.input[..input_state.cursor_pos]
                        .char_indices()
                        .last()
                {
                    input_state.cursor_pos = prev_idx;
                }
            }
            KeyCode::Right => {
                if input_state.cursor_pos < input_state.input.len() {
                    if let Some((next_offset, _)) = input_state.input[input_state.cursor_pos..]
                        .char_indices()
                        .nth(1)
                    {
                        input_state.cursor_pos += next_offset;
                    } else {
                        input_state.cursor_pos = input_state.input.len();
                    }
                }
            }
            KeyCode::Home => {
                input_state.cursor_pos = 0;
            }
            KeyCode::End => {
                input_state.cursor_pos = input_state.input.len();
            }
            KeyCode::Char(c) => {
                input_state.input.insert(input_state.cursor_pos, c);
                input_state.cursor_pos += c.len_utf8();
                input_state.error_msg = None;
            }
            _ => {}
        }
    }

    /// Renders templates for all enabled programs, safely writes them, and executes reload hooks in background.
    pub fn apply_theme(&mut self) -> Result<()> {
        let t = get_translations(self.config.language);
        let Some(ref palette) = self.palette else {
            return Err(crate::error::TermonetError::Config(
                t.status_no_palette.into(),
            ));
        };

        let engine = TemplateEngine::new();
        let is_dark = self.is_dark_mode();
        let mut rule_errors = Vec::new();

        // 1. Render and apply each enabled program, collecting any failures without short-circuiting
        for prog in &self.programs {
            if prog.enabled
                && let Some(ref rule) = prog.rule
            {
                let res = if let Some(ref tpl_dir) = self.custom_templates_dir {
                    rule.apply_with_hook_detached_from(
                        &engine,
                        palette,
                        is_dark,
                        self.config.create_backups,
                        prog.hook_enabled,
                        Some(tpl_dir.as_path()),
                    )
                } else {
                    rule.apply_with_hook_detached(
                        &engine,
                        palette,
                        is_dark,
                        self.config.create_backups,
                        prog.hook_enabled,
                    )
                };
                if let Err(err) = res {
                    rule_errors.push(format!("{}: {}", prog.name, err));
                }
            }
        }

        // 2. Synchronize enabled programs into configuration before saving
        self.config.enabled_programs = self
            .programs
            .iter()
            .filter(|p| p.enabled)
            .map(|p| {
                if p.id.is_empty() {
                    p.name.to_lowercase()
                } else {
                    p.id.clone()
                }
            })
            .collect();

        // 3. Save configuration (persisting any monitor switch or selection update)
        self.save_config_target(&self.config)?;

        if !rule_errors.is_empty() {
            return Err(crate::error::TermonetError::Config(rule_errors.join("; ")));
        }

        // 4. Update state cache only when all enabled rules succeeded
        let state_path = match self.custom_state_path {
            Some(ref p) => p.clone(),
            None => AppPaths::state_file()?,
        };
        let lock_path = state_path.with_extension("toml.lock");
        if let Some(parent) = lock_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let lock_file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&lock_path)?;
        let start = std::time::Instant::now();
        loop {
            match lock_file.try_lock() {
                Ok(()) => break,
                Err(std::fs::TryLockError::WouldBlock)
                    if start.elapsed() < std::time::Duration::from_secs(5) =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                Err(err) => {
                    return Err(crate::error::TermonetError::Config(format!(
                        "Failed locking state cache '{}': {err}",
                        lock_path.display()
                    )));
                }
            }
        }

        let rules_dir = self
            .custom_rules_dir
            .clone()
            .or_else(|| AppPaths::rules_dir().ok());
        let templates_dir = self
            .custom_templates_dir
            .clone()
            .or_else(|| AppPaths::templates_dir().ok());
        let config_fp = Some(crate::config::AppStateCache::compute_config_fingerprint(
            &self.config.enabled_programs,
            rules_dir.as_deref(),
            templates_dir.as_deref(),
        ));
        let mut cache =
            crate::config::AppStateCache::load_from_path(&state_path).unwrap_or_default();
        if let Some(color) = self.custom_seed_color {
            cache.update_source_with_fingerprint(
                &crate::config::CacheSource::Color(color),
                is_dark,
                &color,
                config_fp,
            );
            cache.save_to_path(&state_path)?;
        } else if let Some(ref wall_path) = self.wallpaper_path {
            cache.update_source_with_fingerprint(
                &crate::config::CacheSource::Wallpaper(std::path::Path::new(wall_path)),
                is_dark,
                &palette.seed_color,
                config_fp,
            );
            cache.save_to_path(&state_path)?;
        }

        self.set_status(t.status_theme_applied.to_string(), false);
        Ok(())
    }

    /// Returns true if the active theme mode resolves to Dark (cached in `AppState`).
    #[must_use]
    pub const fn is_dark_mode(&self) -> bool {
        self.resolved_is_dark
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
        if self.is_dark_mode() {
            ratatui::style::Color::Gray
        } else {
            ratatui::style::Color::Rgb(70, 75, 80)
        }
    }

    /// Dim / disabled text color (low contrast).
    #[must_use]
    pub fn text_dim(&self) -> ratatui::style::Color {
        if self.is_dark_mode() {
            ratatui::style::Color::DarkGray
        } else {
            ratatui::style::Color::Rgb(115, 120, 125)
        }
    }

    /// Returns whether a keyboard event should trigger a state update and redraw.
    #[must_use]
    pub fn is_actionable_key(&self, key: &KeyEvent) -> bool {
        match key.kind {
            crossterm::event::KeyEventKind::Release => false,
            crossterm::event::KeyEventKind::Press => true,
            crossterm::event::KeyEventKind::Repeat => {
                if self.wallpaper_input.is_some() {
                    matches!(
                        key.code,
                        KeyCode::Char(_)
                            | KeyCode::Backspace
                            | KeyCode::Delete
                            | KeyCode::Left
                            | KeyCode::Right
                            | KeyCode::Home
                            | KeyCode::End
                    )
                } else {
                    matches!(
                        key.code,
                        KeyCode::Up
                            | KeyCode::Down
                            | KeyCode::Char('j')
                            | KeyCode::Char('k')
                            | KeyCode::PageUp
                            | KeyCode::PageDown
                    )
                }
            }
        }
    }

    /// Handles keyboard events.
    pub fn handle_key(&mut self, key: KeyEvent) {
        if !self.is_actionable_key(&key) {
            return;
        }
        #[cfg(feature = "registry")]
        if self.confirm_modal.is_some() {
            self.handle_confirm_modal_key(key);
            return;
        }

        if self.wallpaper_input.is_some() {
            self.handle_wallpaper_input_key(key);
            return;
        }

        if self.is_wizard {
            self.handle_wizard_key(key);
            return;
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => self.quit(),
            KeyCode::Char('s') | KeyCode::F(2) => self.open_settings(),
            #[cfg(feature = "registry")]
            KeyCode::Char('u') if self.current_step == Step::Programs => {
                self.trigger_registry_update();
            }
            #[cfg(feature = "registry")]
            KeyCode::Char('d') | KeyCode::Delete if self.current_step == Step::Programs => {
                self.trigger_remove_program();
            }
            KeyCode::Char('w') | KeyCode::Char('o') if self.current_step == Step::Palette => {
                self.open_wallpaper_input();
            }
            KeyCode::Char('r') if self.current_step == Step::Palette => {
                if let Err(e) = self.switch_to_auto_and_reload() {
                    let t = get_translations(self.config.language);
                    self.set_status(format!("{} {}", t.status_auto_detect_error, e), true);
                }
            }
            KeyCode::Tab | KeyCode::Char('m') if self.current_step == Step::Palette => {
                self.cycle_monitor_wallpaper();
            }
            KeyCode::Right | KeyCode::Char('l') => self.next_step(),
            KeyCode::Left | KeyCode::Char('h') => self.prev_step(),
            KeyCode::Char('1') => self.set_step(Step::Palette),
            KeyCode::Char('2') => self.set_step(Step::Programs),
            KeyCode::Char('3') => self.set_step(Step::Hooks),
            KeyCode::Char('4') => self.set_step(Step::Apply),

            // Navigation within lists
            KeyCode::Up | KeyCode::Char('k') => match self.current_step {
                Step::Programs if self.selected_program_idx > 0 => {
                    self.selected_program_idx -= 1;
                }
                Step::Hooks if self.selected_hook_idx > 0 => {
                    self.selected_hook_idx -= 1;
                }
                Step::Apply => {
                    self.apply_scroll = self.apply_scroll.saturating_sub(1);
                }
                _ => {}
            },
            KeyCode::Down | KeyCode::Char('j') => match self.current_step {
                Step::Programs if self.selected_program_idx + 1 < self.programs.len() => {
                    self.selected_program_idx += 1;
                }
                Step::Hooks => {
                    let active_len = self.active_hook_count();
                    if active_len > 0 && self.selected_hook_idx + 1 < active_len {
                        self.selected_hook_idx += 1;
                    }
                }
                Step::Apply => {
                    self.apply_scroll = self.apply_scroll.saturating_add(1);
                }
                _ => {}
            },
            KeyCode::PageUp if self.current_step == Step::Apply => {
                self.apply_scroll = self.apply_scroll.saturating_sub(5);
            }
            KeyCode::PageDown if self.current_step == Step::Apply => {
                self.apply_scroll = self.apply_scroll.saturating_add(5);
            }
            KeyCode::Char(' ') => match self.current_step {
                Step::Programs => self.toggle_current_program(),
                Step::Hooks => self.toggle_current_hook(),
                _ => {}
            },
            KeyCode::Enter => {
                if self.current_step == Step::Apply
                    && let Err(e) = self.apply_theme()
                {
                    let t = get_translations(self.config.language);
                    self.set_status(format!("{} {}", t.status_error_prefix, e), true);
                }
            }
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => self.quit(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tui_submit_hex_in_wallpaper_modal_works_without_images() {
        let mut state = AppState::new(AppConfig::default());
        state.open_wallpaper_input();
        for ch in "#385e72".chars() {
            state.handle_key(KeyEvent::from(KeyCode::Char(ch)));
        }
        state.handle_key(KeyEvent::from(KeyCode::Enter));

        assert!(state.wallpaper_input.is_none());
        let expected = crate::core::RgbColor::new(0x38, 0x5e, 0x72);
        assert_eq!(state.custom_seed_color, Some(expected));
        assert_eq!(state.palette.as_ref().map(|p| p.seed_color), Some(expected));

        #[cfg(not(feature = "images"))]
        {
            state.open_wallpaper_input();
            if let Some(ref mut inp) = state.wallpaper_input {
                inp.input.clear();
                inp.cursor_pos = 0;
            }
            for ch in "/tmp/termonet-nonexistent.png".chars() {
                state.handle_key(KeyEvent::from(KeyCode::Char(ch)));
            }
            state.handle_key(KeyEvent::from(KeyCode::Enter));

            let err = state
                .wallpaper_input
                .as_ref()
                .and_then(|w| w.error_msg.as_deref())
                .expect("expected error message when images feature is disabled");
            assert!(
                err.contains("images"),
                "expected error mentioning 'images', got: {err}"
            );
        }
    }

    #[test]
    fn test_tui_initial_programs_catalog_status_matches_registry_feature() {
        let temp_dir = std::env::temp_dir().join(format!(
            "termonet_tui_default_programs_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(&temp_dir).unwrap();
        std::fs::write(
            temp_dir.join("foot.toml"),
            "version = 2\nname = \"Foot\"\ntemplate = \"foot.tmpl\"\noutput_path = \"~/.config/foot/colors.ini\"\n",
        )
        .unwrap();

        let programs = AppState::create_default_programs_from(
            &["foot".to_string()],
            Some(&temp_dir),
            crate::config::Language::En,
        );
        assert_eq!(programs.len(), 1);
        assert_eq!(programs[0].id, "foot");
        #[cfg(not(feature = "registry"))]
        assert_eq!(programs[0].catalog_status, Some(CatalogStatus::LocalCustom));
        #[cfg(feature = "registry")]
        assert_eq!(programs[0].catalog_status, None);

        let state = AppState::new(AppConfig::default());
        for program in &state.programs {
            #[cfg(not(feature = "registry"))]
            assert_eq!(program.catalog_status, Some(CatalogStatus::LocalCustom));
            #[cfg(feature = "registry")]
            assert_eq!(program.catalog_status, None);
        }

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[cfg(not(feature = "images"))]
    #[test]
    fn test_tui_complete_wizard_save_without_images_sets_success_status() {
        let temp_cfg = std::env::temp_dir().join(format!(
            "termonet_wizard_save_no_images_{}.toml",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&temp_cfg);

        let mut state = AppState::new_wizard(AppConfig::default());
        state.custom_config_path = Some(temp_cfg.clone());
        state.complete_wizard_save(AppConfig::default()).unwrap();

        let t = get_translations(state.config.language);
        assert!(!state.is_wizard);
        assert!(!state.status_is_error);
        assert_eq!(
            state.status_message.as_deref(),
            Some(t.wizard_saved_success)
        );

        let _ = std::fs::remove_file(&temp_cfg);
    }

    #[cfg(not(feature = "registry"))]
    #[test]
    fn test_tui_refresh_catalog_uses_local_rules_without_registry() {
        let temp_dir =
            std::env::temp_dir().join(format!("termonet_tui_local_rules_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(&temp_dir).unwrap();
        std::fs::write(
            temp_dir.join("foot.toml"),
            "version = 2\nname = \"Foot\"\ntemplate = \"foot.tmpl\"\noutput_path = \"~/.config/foot/colors.ini\"\n",
        )
        .unwrap();

        let mut state = AppState::new_wizard(AppConfig::default());
        state.custom_rules_dir = Some(temp_dir.clone());
        state.refresh_catalog();

        assert_eq!(state.programs.len(), 1);
        assert_eq!(state.programs[0].id, "foot");
        assert_eq!(
            state.programs[0].catalog_status,
            Some(CatalogStatus::LocalCustom)
        );
        let wizard = state.wizard_state.as_ref().unwrap();
        assert_eq!(wizard.catalog.len(), 1);
        assert_eq!(wizard.catalog[0].id, "foot");
        assert_eq!(wizard.catalog[0].status, CatalogStatus::LocalCustom);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[cfg(not(feature = "wallpaper"))]
    #[test]
    fn test_tui_reload_wallpaper_reports_missing_feature() {
        let mut state = AppState::new(AppConfig::default());
        let err = state.reload_wallpaper().unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("wallpaper"),
            "expected error mentioning 'wallpaper', got: {msg}"
        );
    }

    #[cfg(all(not(feature = "wallpaper"), feature = "images"))]
    #[test]
    fn test_tui_reload_wallpaper_manual_works_without_wallpaper_feature() {
        let temp_file = std::env::temp_dir().join(format!(
            "termonet_tui_manual_img_{}.png",
            std::process::id()
        ));
        let png_bytes = [
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00,
            0x00, 0x90, 0x77, 0x53, 0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x08,
            0xd7, 0x63, 0xf8, 0xcf, 0xc0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xdd, 0x8d,
            0xb0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
        ];
        std::fs::write(&temp_file, png_bytes).unwrap();

        let cfg = AppConfig {
            wallpaper_backend: WallpaperBackend::Manual,
            manual_wallpaper_path: Some(temp_file.display().to_string()),
            ..Default::default()
        };
        let mut state = AppState::new(cfg);
        state.reload_wallpaper().unwrap();
        assert!(state.palette.is_some());
        assert_eq!(
            state.wallpaper_path.as_deref(),
            Some(temp_file.to_string_lossy().as_ref())
        );

        let _ = std::fs::remove_file(&temp_file);
    }
}
