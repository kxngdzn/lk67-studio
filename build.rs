//! Embed the Windows version resource used by Explorer and code-signing tools.

use std::env;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");

    if env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() != "windows" {
        return;
    }

    let version = env::var("CARGO_PKG_VERSION").expect("Cargo sets CARGO_PKG_VERSION");
    let fixed = fixed_version(&version);
    let mut resource = winresource::WindowsResource::new();
    resource
        .set("ProductName", "LK67 Studio")
        .set(
            "FileDescription",
            "RGB lighting, remap and macro studio for the LK67 65% keyboard",
        )
        .set("ProductVersion", &version)
        .set("FileVersion", &version)
        .set("CompanyName", "LK67 Studio")
        .set("OriginalFilename", "lk67-studio.exe")
        .set("LegalCopyright", "Copyright (c) 2026 kxngdzn. MIT License.")
        .set("Comments", "https://github.com/kxngdzn/lk67-studio")
        .set_language(0x0409)
        .set_version_info(winresource::VersionInfo::FILEVERSION, fixed)
        .set_version_info(winresource::VersionInfo::PRODUCTVERSION, fixed);
    resource
        .compile()
        .expect("failed to compile Windows product metadata");
}

/// Convert the Cargo semver into the four 16-bit words used by VS_FIXEDFILEINFO.
fn fixed_version(version: &str) -> u64 {
    let core = version.split(['-', '+']).next().unwrap_or(version);
    let mut parts = core
        .split('.')
        .map(|part| part.parse::<u64>().unwrap_or(0).min(u16::MAX as u64));
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    let patch = parts.next().unwrap_or(0);
    (major << 48) | (minor << 32) | (patch << 16)
}
