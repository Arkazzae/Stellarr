//! The shared picture on macOS: a POSIX shared memory object, which has a
//! name but no folder and is never written to a disk. A mapped file would be:
//! macOS keeps no folder in memory.

use std::ffi::CString;
use std::fs::File;
use std::io;
use std::os::fd::FromRawFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// A name of at most 31 bytes, all that macOS takes.
pub(super) fn place(_dir: &Path) -> PathBuf {
    format!("/stellarr-{:016x}", crate::random()).into()
}

fn name(path: &Path) -> io::Result<CString> {
    Ok(CString::new(path.as_os_str().as_bytes())?)
}

/// Opens the object at `path`, or makes it when `new`, for this user alone.
pub(super) fn open(path: &Path, new: bool) -> io::Result<File> {
    let flags = libc::O_RDWR | if new { libc::O_CREAT | libc::O_EXCL } else { 0 };
    // SAFETY: a NUL-terminated name; the mode is the call's third argument.
    let fd = unsafe { libc::shm_open(name(path)?.as_ptr(), flags, 0o600 as libc::c_uint) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a descriptor this process just got and nobody else owns.
    Ok(unsafe { File::from_raw_fd(fd) })
}

pub(super) fn remove(path: &Path) -> io::Result<()> {
    // SAFETY: a NUL-terminated name.
    match unsafe { libc::shm_unlink(name(path)?.as_ptr()) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}
