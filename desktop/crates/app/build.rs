//! The Windows resources of stellarr-desktop.exe: the icon Explorer, Start
//! and the taskbar show, the version its Details tab and Task Manager show,
//! and the application manifest. This script writes them as a compiled
//! resource (.res) file and hands it to the linker, which reads .res files
//! itself, so no resource compiler has to be found and no crate is needed.
use std::{env, fs, path::PathBuf};

const ICON: &str = "../../packaging/icons/stellarr.ico";
// Resource types and the language every entry is filed under (en-US).
const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
const RT_MANIFEST: u16 = 24;
const LANGUAGE: u16 = 0x0409;
// Unicode (1200) strings under en-US, as the version's string table names.
const CODE_PAGE: u16 = 1200;

fn main() {
    println!("cargo:rerun-if-changed={ICON}");
    let target = |key: &str| env::var(key).unwrap_or_default();
    if target("CARGO_CFG_TARGET_OS") != "windows" {
        return;
    }
    if target("CARGO_CFG_TARGET_ENV") != "msvc" {
        println!("cargo:warning=Only the MSVC linker reads the icon, version and manifest");
        return;
    }
    let version: [u16; 3] = ["MAJOR", "MINOR", "PATCH"].map(|part| {
        target(&format!("CARGO_PKG_VERSION_{part}"))
            .parse()
            .unwrap()
    });
    let architecture = match target("CARGO_CFG_TARGET_ARCH").as_str() {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "x86" => "x86",
        other => panic!("No manifest architecture for {other}"),
    };
    let icon = fs::read(ICON).expect("the icon from desktop/tools/bake-icons.mjs");
    let mut res = Res::default();
    res.icons(&icon);
    res.add(RT_VERSION, 1, &version_info(version));
    res.add(RT_MANIFEST, 1, manifest(version, architecture).as_bytes());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("stellarr-desktop.res");
    fs::write(&out, res.0).unwrap();
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

/// A .res file: an empty entry, then one header and one data block for
/// each resource, all aligned to four bytes.
struct Res(Vec<u8>);

impl Default for Res {
    fn default() -> Self {
        // The empty entry that marks a .res file.
        let mut res = Res(Vec::new());
        res.entry(0, 0, 0, 0, &[]);
        res
    }
}

impl Res {
    fn add(&mut self, kind: u16, id: u16, data: &[u8]) {
        // Moveable and pure, as the resource compiler files them.
        self.entry(kind, id, 0x0030, LANGUAGE, data)
    }

    fn entry(&mut self, kind: u16, id: u16, flags: u16, language: u16, data: &[u8]) {
        let out = &mut self.0;
        out.extend((data.len() as u32).to_le_bytes());
        // The header's size with the type and name given as numbers.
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
        pad(out);
    }

    /// Each image of an .ico file becomes an icon of its own, numbered from
    /// 1, and icon group 1 lists them with the file's directory entries.
    fn icons(&mut self, ico: &[u8]) {
        let word = |at: usize| u16::from_le_bytes([ico[at], ico[at + 1]]);
        let dword = |at: usize| u32::from_le_bytes(ico[at..at + 4].try_into().unwrap()) as usize;
        assert!(word(0) == 0 && word(2) == 1, "{ICON} is not an icon file");
        let count = word(4);
        let mut group = ico[..6].to_vec();
        for i in 0..count {
            let entry = 6 + 16 * usize::from(i);
            let (size, offset) = (dword(entry + 8), dword(entry + 12));
            self.add(RT_ICON, i + 1, &ico[offset..offset + size]);
            // The directory entry with the icon's number in place of the
            // offset into the file.
            group.extend(&ico[entry..entry + 12]);
            group.extend((i + 1).to_le_bytes());
        }
        self.add(RT_GROUP_ICON, 1, &group);
    }
}

fn pad(out: &mut Vec<u8>) {
    out.resize(out.len().next_multiple_of(4), 0);
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

enum Value<'a> {
    None,
    Bytes(&'a [u8]),
    Text(&'a str),
}

/// One block of the version resource: its length, the value's length,
/// whether the value is text, the key, then the value and the children,
/// each starting on a four-byte boundary. The length leaves out the padding
/// after the block.
fn block(key: &str, value: Value, children: &[Vec<u8>]) -> Vec<u8> {
    let (value_length, text, data) = match value {
        Value::None => (0, 1u16, Vec::new()),
        Value::Bytes(bytes) => (bytes.len(), 0, bytes.to_vec()),
        Value::Text(text) => (text.encode_utf16().count() + 1, 1, utf16(text)),
    };
    let mut out = vec![0, 0];
    out.extend((value_length as u16).to_le_bytes());
    out.extend(text.to_le_bytes());
    out.extend(utf16(key));
    if !data.is_empty() {
        pad(&mut out);
        out.extend(data);
    }
    for child in children {
        pad(&mut out);
        out.extend(child);
    }
    let length = out.len() as u16;
    out[..2].copy_from_slice(&length.to_le_bytes());
    out
}

fn version_info([major, minor, patch]: [u16; 3]) -> Vec<u8> {
    let dotted = format!("{major}.{minor}.{patch}");
    let high = (u32::from(major) << 16) | u32::from(minor);
    let low = u32::from(patch) << 16;
    let fixed: Vec<u8> = [
        0xfeef04bd, // signature
        0x0001_0000,
        high, // file version
        low,
        high, // product version
        low,
        0x3f,        // the flags below that are meaningful
        0,           // flags: none
        0x0004_0004, // VOS_NT_WINDOWS32
        1,           // VFT_APP
        0,
        0, // no file date
        0,
    ]
    .into_iter()
    .flat_map(u32::to_le_bytes)
    .collect();
    let strings = [
        ("CompanyName", "Stellarr"),
        ("FileDescription", "Stellarr Desktop"),
        ("FileVersion", dotted.as_str()),
        ("InternalName", "stellarr-desktop"),
        (
            "LegalCopyright",
            "Copyright (c) 2026 Arkazzae. MIT License.",
        ),
        ("OriginalFilename", "stellarr-desktop.exe"),
        ("ProductName", "Stellarr Desktop"),
        ("ProductVersion", dotted.as_str()),
    ]
    .map(|(key, text)| block(key, Value::Text(text), &[]));
    let table = format!("{LANGUAGE:04X}{CODE_PAGE:04X}");
    let translation: Vec<u8> = [LANGUAGE, CODE_PAGE]
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect();
    block(
        "VS_VERSION_INFO",
        Value::Bytes(&fixed),
        &[
            block(
                "StringFileInfo",
                Value::None,
                &[block(&table, Value::None, &strings)],
            ),
            block(
                "VarFileInfo",
                Value::None,
                &[block("Translation", Value::Bytes(&translation), &[])],
            ),
        ],
    )
}

/// Windows 10 and 11, sharp text on every monitor at any scale, paths
/// beyond 260 characters where the system allows them, and the themed
/// common controls for message boxes.
fn manifest([major, minor, patch]: [u16; 3], architecture: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="Stellarr.Desktop" version="{major}.{minor}.{patch}.0" processorArchitecture="{architecture}"/>
  <description>Stellarr Desktop</description>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}}"/>
    </application>
  </compatibility>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
</assembly>
"#
    )
}
