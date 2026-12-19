#![windows_subsystem = "windows"]

mod audio;
mod sound;
mod startup;
mod storage;
mod tray;

fn main() {
    let arg = std::env::args_os().nth(1);
    if let Err(e) = tray::run(arg.as_deref() == Some("--background".as_ref())) {
        tray::report(&format!("{e:#}"));
    }
}
