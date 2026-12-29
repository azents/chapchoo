#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(target_os = "macos")]
mod client;
#[cfg(target_os = "macos")]
mod media;
#[cfg(target_os = "macos")]
mod standalone;
#[cfg(target_os = "macos")]
mod toolbar;
#[cfg(target_os = "macos")]
mod workspaces;

fn main() -> tauri::Result<()> {
    #[cfg(target_os = "macos")]
    {
        let mut args = std::env::args_os().skip(1);
        if args.next().is_some_and(|arg| arg == "github-computer") {
            let program = args
                .next()
                .ok_or_else(|| std::io::Error::other("Missing GitHub credential program"))?;
            return tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(chapchoo_harness::run_native_git_hub_helper(
                    &program,
                    args.collect(),
                ))
                .map_err(Into::into);
        }
        standalone::run()
    }
    #[cfg(not(target_os = "macos"))]
    tauri::Builder::default().run(tauri::generate_context!())
}
