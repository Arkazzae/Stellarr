//! Whether the engine's own sandbox can run here: a page that only tries it
//! goes on without it where it cannot, and one that needs it does not start.
//! On Linux, Chromium's sandbox runs the page's processes in new
//! user, PID and network namespaces. A kernel that refuses them stops the
//! engine at start with "No usable sandbox": Ubuntu 24.04 does, for a
//! program without an AppArmor profile. So the helper first makes those
//! namespaces in a short process of its own, as the sandbox makes them.
//! Elsewhere CEF's bootstrap decides, and the answer is yes.

/// The argument that makes the helper that short process.
#[cfg(target_os = "linux")]
pub const PROBE: &str = "--stellarr-sandbox-probe";

/// Whether the sandbox can run here. On Linux, the probe ran and went
/// through every step.
pub fn allowed() -> Result<(), String> {
    #[cfg(target_os = "linux")]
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
    #[cfg(not(target_os = "linux"))]
    Ok(())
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
