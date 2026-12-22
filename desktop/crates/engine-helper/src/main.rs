//! The activity helper's executable: the app starts it, and CEF starts it
//! again for each of its own child processes.
#![cfg_attr(windows, windows_subsystem = "windows")]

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
