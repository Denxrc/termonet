//! Localized error templates for `src/wallpaper/`.

/// Error message templates for wallpaper detection backends and providers.
pub struct WallpaperErrorStrings {
    pub no_active_backend: &'static str,
    pub backend_feature_required: &'static str,
    pub auto_no_features: &'static str,
    pub auto_none_found: &'static str,
    pub backend_inactive: &'static str,
    pub thread_panicked: &'static str,
    pub not_in_gnome: &'static str,
    pub not_in_kde: &'static str,
    pub gnome_not_found: &'static str,
    pub kde_not_found: &'static str,
    pub feh_not_found: &'static str,
    pub nitrogen_not_found: &'static str,
    pub awww_not_found: &'static str,
    pub cache_or_home_unset: &'static str,
    pub awww_cache_empty: &'static str,
    pub hyprpaper_not_found: &'static str,
    pub swaybg_not_found: &'static str,
    pub mpvpaper_not_found: &'static str,
    pub proc_read_failed: &'static str,
    pub wpaperd_not_found: &'static str,
    pub wpaperd_dir_missing: &'static str,
    pub wpaperd_no_symlinks: &'static str,
}

impl WallpaperErrorStrings {
    /// Returns all `(key, value)` pairs for automated parity checks.
    #[cfg(test)]
    #[must_use]
    pub fn entries(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("wallpaper.no_active_backend", self.no_active_backend),
            (
                "wallpaper.backend_feature_required",
                self.backend_feature_required,
            ),
            ("wallpaper.auto_no_features", self.auto_no_features),
            ("wallpaper.auto_none_found", self.auto_none_found),
            ("wallpaper.backend_inactive", self.backend_inactive),
            ("wallpaper.thread_panicked", self.thread_panicked),
            ("wallpaper.not_in_gnome", self.not_in_gnome),
            ("wallpaper.not_in_kde", self.not_in_kde),
            ("wallpaper.gnome_not_found", self.gnome_not_found),
            ("wallpaper.kde_not_found", self.kde_not_found),
            ("wallpaper.feh_not_found", self.feh_not_found),
            ("wallpaper.nitrogen_not_found", self.nitrogen_not_found),
            ("wallpaper.awww_not_found", self.awww_not_found),
            ("wallpaper.cache_or_home_unset", self.cache_or_home_unset),
            ("wallpaper.awww_cache_empty", self.awww_cache_empty),
            ("wallpaper.hyprpaper_not_found", self.hyprpaper_not_found),
            ("wallpaper.swaybg_not_found", self.swaybg_not_found),
            ("wallpaper.mpvpaper_not_found", self.mpvpaper_not_found),
            ("wallpaper.proc_read_failed", self.proc_read_failed),
            ("wallpaper.wpaperd_not_found", self.wpaperd_not_found),
            ("wallpaper.wpaperd_dir_missing", self.wpaperd_dir_missing),
            ("wallpaper.wpaperd_no_symlinks", self.wpaperd_no_symlinks),
        ]
    }
}

pub(super) const EN: WallpaperErrorStrings = WallpaperErrorStrings {
    no_active_backend: "No active {backend} wallpaper detected",
    backend_feature_required: "{backend} backend requires the '{feature}' feature to be enabled",
    auto_no_features: "Automatic wallpaper detection failed: no wallpaper backend features (wayland, x11, de) are enabled",
    auto_none_found: "Automatic wallpaper detection failed: no active wallpapers found from compiled backends",
    backend_inactive: "{backend} inactive in current session",
    thread_panicked: "{backend} thread panicked",
    not_in_gnome: "Not in GNOME session",
    not_in_kde: "Not in KDE session",
    gnome_not_found: "No active GNOME wallpaper found via gsettings or wallpaper file does not exist",
    kde_not_found: "No active KDE Plasma wallpaper found in plasma-org.kde.plasma.desktop-appletsrc",
    feh_not_found: "No active feh wallpaper found in ~/.fehbg",
    nitrogen_not_found: "No active nitrogen wallpaper found in bg-saved.cfg",
    awww_not_found: "No active awww or swww wallpaper detected (checked awww query, swww query, and cache)",
    cache_or_home_unset: "Neither XDG_CACHE_HOME nor HOME directory is set",
    awww_cache_empty: "No active awww/swww wallpapers found in cache",
    hyprpaper_not_found: "No active hyprpaper wallpaper detected (socket, hyprctl, and hyprpaper.conf failed)",
    swaybg_not_found: "No active swaybg process found in proc",
    mpvpaper_not_found: "No active mpvpaper process found in proc",
    proc_read_failed: "Failed to read {path}: {err}",
    wpaperd_not_found: "No active wpaperd wallpapers found",
    wpaperd_dir_missing: "wpaperd directory {path} does not exist",
    wpaperd_no_symlinks: "No valid symlinks found in wpaperd directory",
};

pub(super) const RU: WallpaperErrorStrings = WallpaperErrorStrings {
    no_active_backend: "Активные обои для {backend} не обнаружены",
    backend_feature_required: "Бэкенд {backend} требует включённой фичи '{feature}'",
    auto_no_features: "Автоопределение обоев не удалось: не включена ни одна фича бэкендов (wayland, x11, de)",
    auto_none_found: "Автоопределение обоев не удалось: активные обои не найдены среди доступных бэкендов",
    backend_inactive: "{backend} неактивен в текущей сессии",
    thread_panicked: "Поток опроса {backend} аварийно завершился",
    not_in_gnome: "Текущая сессия не является GNOME",
    not_in_kde: "Текущая сессия не является KDE",
    gnome_not_found: "Активные обои GNOME не найдены через gsettings или файл обоев не существует",
    kde_not_found: "Активные обои KDE Plasma не найдены в plasma-org.kde.plasma.desktop-appletsrc",
    feh_not_found: "Активные обои feh не найдены в ~/.fehbg",
    nitrogen_not_found: "Активные обои nitrogen не найдены в bg-saved.cfg",
    awww_not_found: "Активные обои awww/swww не найдены (проверены awww query, swww query и кэш)",
    cache_or_home_unset: "Не заданы переменные окружения XDG_CACHE_HOME и HOME",
    awww_cache_empty: "Активные обои awww/swww не найдены в кэше",
    hyprpaper_not_found: "Активные обои hyprpaper не найдены (сокет, hyprctl и hyprpaper.conf не дали результата)",
    swaybg_not_found: "Активный процесс swaybg не найден в /proc",
    mpvpaper_not_found: "Активный процесс mpvpaper не найден в /proc",
    proc_read_failed: "Не удалось прочитать {path}: {err}",
    wpaperd_not_found: "Активные обои wpaperd не найдены",
    wpaperd_dir_missing: "Каталог wpaperd {path} не существует",
    wpaperd_no_symlinks: "В каталоге wpaperd не найдено корректных символических ссылок",
};
