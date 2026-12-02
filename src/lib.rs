//! Termonet: Fast, secure Material You system theme and palette generator for Linux.

pub mod cli;
pub mod config;
pub mod core;
pub mod error;
pub mod i18n;
pub mod process;
#[cfg(any(feature = "registry", feature = "tui"))]
pub mod registry;
pub mod template;
#[cfg(feature = "tui")]
pub mod tui;
#[cfg(feature = "wallpaper")]
pub mod wallpaper;

pub use error::{Result, TermonetError};
