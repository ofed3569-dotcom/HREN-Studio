// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#[cfg(windows)]
mod desktop;

#[cfg(windows)]
fn main() {
    if let Err(e) = desktop::launch() {
        let message = format!(
            "HREN Studio could not start. Check WebView2 and the local data directory.\n{e}"
        );
        eprintln!("{message}");
        #[cfg(not(feature = "preview"))]
        rfd::MessageDialog::new()
            .set_title("HREN Studio")
            .set_description(&message)
            .set_level(rfd::MessageLevel::Error)
            .show();
        std::process::exit(1);
    }
}
#[cfg(not(windows))]
fn main() {
    eprintln!(
        "The desktop application requires Windows. Run cargo test for the portable Rust engine."
    );
}
