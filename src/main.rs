#![windows_subsystem = "windows"]

use rust_app_manager::platform::ipc::acquire_or_focus_existing;
use rust_app_manager::ui::window::run_app;

fn main() {
    let Some(_instance_guard) = acquire_or_focus_existing() else {
        return;
    };
    if let Err(err) = run_app() {
        eprintln!("rust-app-manager failed: {err}");
    }
}
