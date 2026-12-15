use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let ico_path = manifest_dir
        .join("..")
        .join("..")
        .join("assets")
        .join("icons")
        .join("vexpl.ico");

    println!("cargo:rerun-if-changed={}", ico_path.display());

    if !ico_path.exists() {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let rc_path = out_dir.join("vexpl_icon.rc");
    let res_path = out_dir.join("vexpl_icon.o");

    let ico_escaped = ico_path.to_string_lossy().replace('\\', "\\\\");
    let rc_contents = format!("1 ICON \"{ico_escaped}\"\n");
    if fs::write(&rc_path, rc_contents).is_err() {
        return;
    }

    // Use WinLibs windres to compile the .ico resource into COFF object for x86_64-pc-windows-gnu
    if let Ok(status) = Command::new("windres")
        .arg(&rc_path)
        .arg("-O")
        .arg("coff")
        .arg("-o")
        .arg(&res_path)
        .status()
    {
        if status.success() {
            println!("cargo:rustc-link-arg-bin=vexpl={}", res_path.display());
        }
    }
}
