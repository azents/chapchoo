#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(target_os = "macos")]
mod client;
#[cfg(target_os = "macos")]
mod standalone;
#[cfg(target_os = "macos")]
mod toolbar;
#[cfg(target_os = "macos")]
mod workspaces;

fn main() -> tauri::Result<()> {
    #[cfg(target_os = "macos")]
    return standalone::run();
    #[cfg(not(target_os = "macos"))]
    tauri::Builder::default().run(tauri::generate_context!())
}
