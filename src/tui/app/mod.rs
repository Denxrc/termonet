//! TUI state machine and main interaction loop.

use crate::config::{AppConfig, AppPaths, Language};
use crate::core::GeneratedPalette;
use crate::error::Result;
use crate::i18n::get_translations;
use crate::registry::{CatalogEntry, CatalogStatus};
#[cfg(feature = "registry")]
use crate::registry::{PreparedInstall, RegistryOps};
use crate::template::ProgramRule;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::path::PathBuf;
#[cfg(feature = "registry")]
use std::sync::Arc;
#[cfg(feature = "registry")]
use std::sync::mpsc::Receiver;

mod registry;
#[cfg(test)]
mod tests;
mod wallpaper;
mod wizard;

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

    /// Toggles the currently selected hook item in Step 3.
    pub fn toggle_current_hook(&mut self) {
        let active = self.active_hook_indices();
        if let Some(&prog_idx) = active.get(self.selected_hook_idx)
            && let Some(p) = self.programs.get_mut(prog_idx)
        {
            p.hook_enabled = !p.hook_enabled;
        }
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
