#![windows_subsystem = "windows"]

use freeplay::ui::App;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // freeplay.exe --measure file.txt: writes one measurement as text and quits.
    if let [a, path] = &args[..]
        && a == "--measure"
    {
        if let Err(e) = std::fs::write(path, freeplay::measure()) {
            fail(&format!("{path}: {e}"));
        }
        return;
    }
    let ctx = egui::Context::default();
    let app = App::start(&ctx, args.iter().any(|a| a == "--demo"));
    let size = app.settings.size;
    if let Err(e) = freeplay::window::run(app, ctx, size) {
        fail(&e);
    }
}

/// There is no console to write to.
fn fail(s: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
    let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    unsafe { MessageBoxW(std::ptr::null_mut(), w(s).as_ptr(), w("Freeplay").as_ptr(), MB_ICONERROR) };
}
