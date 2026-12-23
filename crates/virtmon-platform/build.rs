use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(has_embedded_virtmon_driver)");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let arch_dir = if target_arch == "aarch64" {
        "ARM64"
    } else {
        "x64"
    };

    let driver_dir = manifest_dir
        .join("..")
        .join("..")
        .join("dist")
        .join("windows-driver")
        .join(arch_dir);

    let dll = driver_dir.join("VirtMonIddCx.dll");
    let inf = driver_dir.join("VirtMonIddCx.inf");
    let cat = driver_dir.join("virtmoniddcx.cat");

    println!("cargo::rerun-if-changed={}", dll.display());
    println!("cargo::rerun-if-changed={}", inf.display());
    println!("cargo::rerun-if-changed={}", cat.display());

    if dll.exists() && inf.exists() && cat.exists() {
        let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
        let ok = fs::copy(&dll, out_dir.join("VirtMonIddCx.dll")).is_ok()
            && fs::copy(&inf, out_dir.join("VirtMonIddCx.inf")).is_ok()
            && fs::copy(&cat, out_dir.join("virtmoniddcx.cat")).is_ok();
        if ok {
            println!("cargo::rustc-cfg=has_embedded_virtmon_driver");
        }
    } else {
        println!(
            "cargo::warning=VirtMonIddCx driver package not found at {} — building without embedded driver.",
            driver_dir.display()
        );
    }
}
