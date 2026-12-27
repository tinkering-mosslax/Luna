// Hide the console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // started only to limit an agent (see write_scope.rs): no window, no settings, no tray
    if let Some(code) = luna_lib::agent_helper() {
        std::process::exit(code);
    }
    luna_lib::run()
}
