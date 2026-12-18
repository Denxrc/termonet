//! Isolated RAII wrapper around upstream `rav1d` (`rlib`) for AV1 first-frame decoding.

use std::mem::MaybeUninit;
use std::ptr::NonNull;

use rav1d::include::dav1d::dav1d::{Dav1dContext, Dav1dSettings};
use rav1d::src::lib::{dav1d_close, dav1d_default_settings, dav1d_open};

use crate::error::{Result, TermonetError};

/// Safe RAII owner for an opened `rav1d` decoder context.
pub struct Av1Decoder {
    ctx: Option<Dav1dContext>,
}

impl Av1Decoder {
    /// Initializes a single-threaded `rav1d` decoder context.
    pub fn new() -> Result<Self> {
        let mut settings = MaybeUninit::<Dav1dSettings>::uninit();
        // SAFETY: `settings` points to valid writable stack memory for `Dav1dSettings`.
        let mut settings = unsafe {
            let ptr = NonNull::new_unchecked(settings.as_mut_ptr());
            dav1d_default_settings(ptr);
            settings.assume_init()
        };
        // Single-threaded decoding minimizes latency and thread-spawn overhead for 1 frame.
        settings.n_threads = 1;
        settings.max_frame_delay = 1;
        settings.apply_grain = 0;

        let mut ctx: Option<Dav1dContext> = None;
        // SAFETY: `ctx` and `settings` are valid stack pointers matching `dav1d_open` ABI.
        let rc = unsafe {
            dav1d_open(
                NonNull::new(&mut ctx),
                NonNull::new(&mut settings),
            )
        };
        if rc.0 != 0 || ctx.is_none() {
            return Err(TermonetError::Video(format!(
                "Failed to initialize rav1d AV1 decoder (code {})",
                rc.0
            )));
        }

        Ok(Self { ctx })
    }
}

impl Drop for Av1Decoder {
    fn drop(&mut self) {
        if self.ctx.is_some() {
            // SAFETY: `self.ctx` was created by `dav1d_open` and has not been closed yet.
            unsafe { dav1d_close(NonNull::new(&mut self.ctx)) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rav1d_open_and_close_rlib() {
        let dec = Av1Decoder::new().expect("rav1d decoder should initialize as pure-Rust rlib");
        drop(dec);
    }
}
