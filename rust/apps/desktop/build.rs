#[allow(clippy::print_stdout, reason = "Cargo build-script change tracking")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=native/attachment_identity.c");
    if std::env::var("CARGO_CFG_TARGET_OS")?.as_str() == "macos" {
        build_identity_helper()?;
    }
    tauri_build::build();
    Ok(())
}

fn build_identity_helper() -> Result<(), Box<dyn std::error::Error>> {
    use std::{io, path::PathBuf, process::Command};
    let target = std::env::var("TARGET")?;
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH")?.as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        _ => return Err(io::Error::other("Unsupported macOS helper architecture").into()),
    };
    let root = PathBuf::from(
        std::env::var_os("CARGO_MANIFEST_DIR")
            .ok_or_else(|| io::Error::other("Missing manifest directory"))?,
    );
    let output = root.join("target/macos-helpers");
    std::fs::create_dir_all(&output)?;
    let executable = output.join(format!("chapchoo-attachment-identity-{target}"));
    let intermediate = output.join(format!(
        ".attachment-identity-{target}-{}",
        std::process::id()
    ));
    let status = Command::new("xcrun")
        .args([
            "--sdk",
            "macosx",
            "clang",
            "-std=c17",
            "-O2",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-mmacosx-version-min=14.0",
            "-arch",
            arch,
        ])
        .arg(root.join("native/attachment_identity.c"))
        .arg("-o")
        .arg(&intermediate)
        .status()?;
    if !status.success() {
        return Err(
            io::Error::other("Could not compile the macOS attachment identity helper").into(),
        );
    }
    std::fs::rename(intermediate, executable)?;
    Ok(())
}
