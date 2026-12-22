//! Wallpaper query implementations for Wayland compositors and daemons.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use crate::wallpaper::path::validate_wallpaper_path;

mod awww;
mod hyprpaper;
mod mpvpaper;
mod swaybg;
mod wpaperd;

#[cfg(test)]
use awww::parse_awww_cache_bytes;
#[cfg(test)]
pub(crate) use awww::read_bounded_cache_file;
pub use awww::{parse_awww_or_swww_output, query_awww_or_swww, query_awww_or_swww_cache};
pub(crate) use hyprpaper::{
    hyprpaper_conf_candidates, hyprpaper_socket_path, read_hyprpaper_socket_response,
};
pub use hyprpaper::{parse_hyprpaper_active_output, parse_hyprpaper_conf, query_hyprpaper};
pub use mpvpaper::{
    MpvpaperDiagnosticNote, MpvpaperParsedArgs, is_network_or_virtual_uri, parse_mpv_options,
    parse_mpvpaper_args, query_mpvpaper, query_mpvpaper_diagnostic_from_proc,
    query_mpvpaper_from_proc,
};
pub use swaybg::{parse_swaybg_args, query_swaybg, query_swaybg_from_proc};
pub(crate) use wpaperd::wpaperd_state_dir_candidates;
pub use wpaperd::{parse_wpaperctl_output, query_wpaperd, query_wpaperd_from_dir};

pub(super) const WAYLAND_CMD_TIMEOUT: Duration = Duration::from_millis(1500);

pub(super) fn retain_existing(mut map: HashMap<String, PathBuf>) -> HashMap<String, PathBuf> {
    map.retain(|_, p| validate_wallpaper_path(p));
    map
}

#[cfg(test)]
#[path = "mod_test.rs"]
mod tests;
