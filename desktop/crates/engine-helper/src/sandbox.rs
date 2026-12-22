//! Whether the engine's own sandbox can run here: a page that only tries it
//! goes on without it where it cannot, and one that needs it does not start.
//! On Linux, Chromium's sandbox runs the page's processes in new
//! user, PID and network namespaces. A kernel that refuses them stops the
//! engine at start with "No usable sandbox": Ubuntu 24.04 does, for a
//! program without an AppArmor profile. So the helper first makes those
//! namespaces in a short process of its own, as the sandbox makes them.
//! On macOS such a process enters a sandbox and asks the kernel about it, and
//! each process of the engine asks for itself again (`macos::Sandbox`).
//! On Windows CEF's bootstrap decides, and the answer is yes.

/// The argument that makes the helper that short process.
#[cfg(unix)]
pub const PROBE: &str = "--stellarr-sandbox-probe";

/// Whether the sandbox can run here: on Linux and macOS, whether the probe
/// ran and went through every step.
pub fn allowed() -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::process::{Command, Stdio};
        let exe = std::env::current_exe().map_err(|e| format!("no own path: {e}"))?;
        let status = Command::new(exe)
            .arg(PROBE)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| format!("no probe: {e}"))?;
        match status.code() {
            Some(0) => Ok(()),
            Some(step) => Err(format!("refused at step {step}")),
            None => Err(format!("probe ended by {status}")),
        }
    }
    #[cfg(not(unix))]
    Ok(())
}

/// The probe's process on a Mac: a sandbox that forbids everything (step 1),
/// which the kernel confirms (2) and which keeps a file from it that every
/// program may read (3). A process already in someone else's sandbox gets no
/// other one. Returns the step that failed, or 0.
#[cfg(target_os = "macos")]
pub fn probe() -> i32 {
    use std::ffi::{c_char, c_int};
    unsafe extern "C" {
        fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
    }
    let mut error = std::ptr::null_mut();
    // SAFETY: a constant profile; the process ends right after, and the
    // message with it.
    if unsafe { sandbox_init(c"(version 1)(deny default)".as_ptr(), 0, &mut error) } != 0 {
        return 1;
    }
    if !crate::macos::sandboxed() {
        return 2;
    }
    if std::fs::File::open("/etc/hosts").is_ok() {
        return 3;
    }
    0
}

/// The probe's process: a new user namespace and its maps (step 1 and 2),
/// new PID and network namespaces inside it (3), and the change of root the
/// sandbox makes (4). Returns the step that failed, or 0.
#[cfg(target_os = "linux")]
pub fn probe() -> i32 {
    use std::ffi::{c_char, c_int};
    unsafe extern "C" {
        fn unshare(flags: c_int) -> c_int;
        fn chroot(path: *const c_char) -> c_int;
        safe fn getuid() -> u32;
        safe fn getgid() -> u32;
    }
    const CLONE_NEWUSER: c_int = 0x1000_0000;
    const CLONE_NEWPID: c_int = 0x2000_0000;
    const CLONE_NEWNET: c_int = 0x4000_0000;
    let (uid, gid) = (getuid(), getgid());
    // SAFETY: this process runs one thread, which a new user namespace needs.
    if unsafe { unshare(CLONE_NEWUSER) } != 0 {
        return 1;
    }
    let write = |file: &str, text: String| std::fs::write(file, text).is_ok();
    if !(write("/proc/self/setgroups", "deny".into())
        && write("/proc/self/uid_map", format!("{uid} {uid} 1\n"))
        && write("/proc/self/gid_map", format!("{gid} {gid} 1\n")))
    {
        return 2;
    }
    // SAFETY: plain system calls on this process alone.
    if unsafe { unshare(CLONE_NEWPID | CLONE_NEWNET) } != 0 {
        return 3;
    }
    // SAFETY: a constant path; the process ends right after.
    if unsafe { chroot(c"/".as_ptr()) } != 0 {
        return 4;
    }
    0
}
