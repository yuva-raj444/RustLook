//! RustLook: press Space on a file in Explorer or on the desktop to preview it.
#![cfg_attr(windows, windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]
mod geometry;

#[cfg(windows)]
mod dialog;
mod document;
mod extra;
mod formats;
mod office;
mod pipeline;
mod selection;

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod autostart;
#[cfg(windows)]
mod explorer;
#[cfg(windows)]
mod hook;
#[cfg(windows)]
mod lookup;
#[cfg(windows)]
mod preview;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod util;

#[cfg(windows)]
fn main() -> windows::core::Result<()> {
    app::run()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("RustLook only runs on Windows.");
}
