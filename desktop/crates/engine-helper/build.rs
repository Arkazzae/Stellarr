//! The application manifest of stellarr-engine-helper.exe, which CEF also
//! starts for each of its own processes. Without it Windows tells the engine
//! it runs on Windows 8, which Chromium no longer supports, and scales its
//! windows itself. Written as a compiled resource (.res) file the linker
//! reads, as crates/app/build.rs does for the app.
use std::{env, fs, path::PathBuf};

const RT_MANIFEST: u16 = 24;
const LANGUAGE: u16 = 0x0409;

fn main() {
    let target = |key: &str| env::var(key).unwrap_or_default();
    if target("CARGO_CFG_TARGET_OS") != "windows" || target("CARGO_CFG_TARGET_ENV") != "msvc" {
        return;
    }
    let manifest = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
</assembly>
"#;
    let mut res = Vec::new();
    // The empty entry that marks a .res file, then the manifest as id 1.
    entry(&mut res, 0, 0, 0, 0, &[]);
    entry(
        &mut res,
        RT_MANIFEST,
        1,
        0x0030,
        LANGUAGE,
        manifest.as_bytes(),
    );
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("stellarr-engine-helper.res");
    fs::write(&out, res).unwrap();
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

/// One resource: its header with the type and name as numbers, then its
/// data, padded to four bytes.
fn entry(out: &mut Vec<u8>, kind: u16, id: u16, flags: u16, language: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes());
    for word in [0xffff, kind, 0xffff, id] {
        out.extend(word.to_le_bytes());
    }
    // Data version, memory flags, language, version and characteristics.
    out.extend(0u32.to_le_bytes());
    out.extend(flags.to_le_bytes());
    out.extend(language.to_le_bytes());
    out.extend([0; 8]);
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
}
