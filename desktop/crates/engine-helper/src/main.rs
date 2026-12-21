//! The activity helper's executable: the app starts it, and CEF starts it
//! again for each of its own child processes.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(any(target_os = "linux", windows))]
fn main() {
    // SAFETY: this process's own module handle and no sandbox information.
    let code = unsafe {
        stellarr_engine_helper::run(
            stellarr_engine_helper::arguments(),
            stellarr_engine_helper::module(),
            std::ptr::null_mut(),
        )
    };
    std::process::exit(code);
}

/// The engine has no bindings for this system; the app treats this code as
/// a missing engine.
#[cfg(not(any(target_os = "linux", windows)))]
fn main() {
    eprintln!("stellarr-engine-helper: no engine for this system");
    std::process::exit(70);
}
