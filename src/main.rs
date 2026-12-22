// SPDX-License-Identifier: GPL-3.0-or-later

#![windows_subsystem = "windows"]

mod audio;
mod denoise;
mod panel;
mod sound;
mod startup;
mod storage;
mod tray;

fn main() {
    let arg = std::env::args_os().nth(1);
    if arg.as_deref() == Some("--panel".as_ref()) {
        panel::run();
    } else if let Err(e) = tray::run(arg.as_deref() == Some("--background".as_ref())) {
        tray::report(&format!("{e:#}"));
    }
}
