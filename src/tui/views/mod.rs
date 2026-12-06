//! Individual TUI views and widgets.

pub mod apply;
pub mod header;
pub mod hooks;
pub mod preview;
pub mod programs;
pub mod theme;
pub mod wizard;

pub use apply::render_apply;
pub use header::render_header;
pub use hooks::render_hooks;
pub use preview::render_preview;
pub use programs::render_programs;
pub use theme::render_theme;
pub use wizard::render_wizard;
