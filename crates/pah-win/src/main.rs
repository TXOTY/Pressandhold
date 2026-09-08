//! `pressandhold` — the Windows daemon.
//!
//! Run it and hold a vowel. There is no installer and no service: it is a
//! single windowless process that installs a low-level keyboard hook, draws a
//! small popup, and injects the character you pick.
//!
//! Build (on Windows):  `cargo build --release -p pah-win`
//! Run:                 `target\release\pressandhold.exe`
//! Configure:           `pah set false` / `pah set true`

#[cfg(not(windows))]
fn main() {
    eprintln!(
        "pah-win is the Windows backend and only does anything on Windows.\n\
         The behaviour it drives lives in `pah-core`, which builds everywhere:\n\
         run `cargo test -p pah-core` to exercise it here."
    );
}

// `windows-sys` only declares Get/SetWindowLongPtrW on 64-bit targets, and the
// popup stores its paint state there. A 32-bit build would need the
// Get/SetWindowLongW variants; nobody has asked for one yet, so fail loudly
// rather than mysteriously.
#[cfg(all(windows, not(target_pointer_width = "64")))]
compile_error!("pah-win currently supports 64-bit Windows only (see src/main.rs)");

#[cfg(any(windows, feature = "portable-check"))]
#[cfg_attr(not(windows), allow(dead_code))]
mod app;
#[cfg(any(windows, feature = "portable-check"))]
#[cfg_attr(not(windows), allow(dead_code))]
mod autostart;
#[cfg(any(windows, feature = "portable-check"))]
#[cfg_attr(not(windows), allow(dead_code))]
mod focus;
#[cfg(any(windows, feature = "portable-check"))]
#[cfg_attr(not(windows), allow(dead_code))]
mod inject;
#[cfg(any(windows, feature = "portable-check"))]
#[cfg_attr(not(windows), allow(dead_code))]
mod keys;
#[cfg(any(windows, feature = "portable-check"))]
#[cfg_attr(not(windows), allow(dead_code))]
mod popup;
#[cfg(any(windows, feature = "portable-check"))]
#[cfg_attr(not(windows), allow(dead_code))]
mod settings;
#[cfg(any(windows, feature = "portable-check"))]
#[cfg_attr(not(windows), allow(dead_code))]
mod tray;

#[cfg(windows)]
fn main() {
    if let Err(e) = app::run() {
        eprintln!("pressandhold: {e}");
        std::process::exit(1);
    }
}
