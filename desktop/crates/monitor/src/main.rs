//! Optional Linux audio monitor. Invoked only after consent by the desktop
//! capture worker: what other programs play, never Stellarr itself. Keep the desktop binary independent of libpulse.so.
#![forbid(unsafe_code)]
#[cfg(target_os = "linux")]
mod mix;
#[cfg(target_os = "linux")]
mod pulse;

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    use std::io::Read;
    let mut request = [0; 8];
    if std::io::stdin().read_exact(&mut request).is_err() || &request != b"monitor\n" {
        return std::process::ExitCode::FAILURE;
    }
    // Exit immediately if the parent closes or crashes, even during silence.
    std::thread::spawn(|| {
        let _ = std::io::stdin().read_exact(&mut [0u8]);
        std::process::exit(0);
    });
    let _ = pulse::run();
    std::process::ExitCode::FAILURE
}

#[cfg(not(target_os = "linux"))]
fn main() {}
