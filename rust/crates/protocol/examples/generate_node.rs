//! Run the locked Node generator with the same vendored protoc as Rust builds.
use std::{
    error::Error,
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    process::Command,
};

const NODE_FILES: &[&str] = &[
    "accounts.proto",
    "relay.proto",
    "control.proto",
    "computers.proto",
    "authentication.proto",
    "conversations.proto",
    "server_tools.proto",
];
const DESKTOP_FILES: &[&str] = &[
    "computers.proto",
    "authentication.proto",
    "conversations.proto",
];

fn main() -> Result<(), Box<dyn Error>> {
    let output = std::env::args_os().nth(1).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "An output directory is required",
        )
    })?;
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let output = PathBuf::from(output);
    generate(
        &root,
        &output,
        NODE_FILES,
        "outputServices=grpc-js,env=node",
    )?;
    let desktop = output.join("wire");
    std::fs::create_dir_all(&desktop)?;
    generate(
        &root,
        &desktop,
        DESKTOP_FILES,
        "outputServices=false,env=browser",
    )
}

fn generate(
    root: &Path,
    output: &Path,
    files: &[&str],
    flavor: &str,
) -> Result<(), Box<dyn Error>> {
    let plugin = root.join("typescript/packages/rpc-client/node_modules/.bin/protoc-gen-ts_proto");
    let mut plugin_argument = OsString::from("--plugin=protoc-gen-ts_proto=");
    plugin_argument.push(plugin);
    let mut output_argument = OsString::from("--ts_proto_out=");
    output_argument.push(output);
    let status = Command::new(protoc_bin_vendored::protoc_bin_path()?)
        .arg(plugin_argument)
        .arg(output_argument)
        .arg(format!("--ts_proto_opt={flavor},esModuleInterop=true,importSuffix=.js,forceLong=bigint,useDate=false,outputJsonMethods=false"))
        .arg("-I")
        .arg(root.join("proto/chapchoo"))
        .arg("-I")
        .arg(protoc_bin_vendored::include_path()?)
        .args(files.iter().map(|file| root.join("proto/chapchoo").join(file)))
        .status()?;
    if !status.success() {
        return Err(io::Error::other("TypeScript protocol generation failed").into());
    }
    Ok(())
}
