// A screen saver has no console window.
#![windows_subsystem = "windows"]

mod args;
mod colors;
mod effect;
mod options;
mod render;
mod saver;
mod settings;
mod win;

use args::Mode;
use options::Options;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_SYSTEM_AWARE, SetProcessDpiAwarenessContext,
};

fn main() {
    std::panic::set_hook(Box::new(|info| {
        win::error_box(&format!("FATAL ERROR!\nError: {info}"));
    }));

    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let mode = match args::parse(&args) {
        Ok(mode) => mode,
        Err(message) => return win::error_box(&message),
    };

    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE) };
    if let Err(message) = render::startup() {
        return win::error_box(&message);
    }

    let options = Options::load();
    match mode {
        Mode::Settings => settings::show(&options),
        Mode::Run => saver::report(saver::run(&options)),
        Mode::Preview(parent) => saver::report(saver::preview(&options, parent as _)),
    }
}
