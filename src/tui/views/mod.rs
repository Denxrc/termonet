//! Individual TUI views and widgets.

pub mod apply;
pub(crate) mod common;
pub mod header;
pub mod modals;
pub mod preview;
pub mod programs;
pub mod theme;
pub mod wizard;

pub use apply::render_apply;
pub use header::render_header;
pub use modals::render_active_modal;
pub use preview::render_preview;
pub use programs::render_apps;
pub use theme::render_theme;
pub use wizard::render_wizard;
