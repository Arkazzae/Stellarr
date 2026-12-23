//! The entry in Windows' list of installed apps. The installer makes it, and
//! only the version in it changes with an update.

use crate::{Place, Version};

/// Tells Windows the version that is installed now, when the entry is this
/// copy's.
#[cfg(windows)]
pub(crate) fn tell(place: &Place, version: Version) {
    use crate::Kind;
    use std::ptr::null_mut;
    use windows_sys::Win32::{
        Foundation::ERROR_SUCCESS,
        System::Registry::{
            HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegGetValueW, RegSetKeyValueW,
        },
    };
    if place.kind != Kind::Installer {
        return;
    }
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\StellarrDesktop");
    let (location, shown) = (wide("InstallLocation"), wide("DisplayVersion"));
    let mut text = [0u16; 1024];
    let mut bytes = size_of_val(&text) as u32;
    // SAFETY: names that end in a NUL, and a place for the answer with its size
    // in bytes; all of it is there until the call returns.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            location.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            text.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    let text = &text[..text.len().min(bytes as usize / 2)];
    let text = text.split(|unit| *unit == 0).next().unwrap_or_default();
    let here = place.app.to_string_lossy();
    if read != ERROR_SUCCESS || !String::from_utf16_lossy(text).eq_ignore_ascii_case(&here) {
        return;
    }
    let version = wide(&version.to_string());
    // SAFETY: as above; the size is that of the text with its NUL.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            shown.as_ptr(),
            REG_SZ,
            version.as_ptr().cast(),
            size_of_val(&version[..]) as u32,
        );
    }
}

#[cfg(not(windows))]
pub(crate) fn tell(_: &Place, _: Version) {}
