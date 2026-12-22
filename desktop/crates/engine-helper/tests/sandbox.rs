//! The engine's sandbox on Windows, as the packages ship it: CEF's bootstrap
//! as the helper, every renderer at low or untrusted integrity with a
//! restricted token, and every process of the engine inside the app's job.
//! Prints a row for each process of the engine, pass or fail. Needs the
//! engine pack in `STELLARR_ENGINE_DIR` and the bootstrap with the helper's
//! library in `STELLARR_ENGINE_HELPER`.
#![cfg(windows)]

mod support;

use std::collections::BTreeSet;
use std::fmt;
use std::process::Command;
use std::time::Duration;
use stellarr_engine::{FromHelper, Sandbox, ToHelper};
use support::{Run, open};
use windows_sys::Wdk::System::Threading::{
    NtQueryInformationProcess, ProcessCommandLineInformation,
};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, UNICODE_STRING};
use windows_sys::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, IsTokenRestricted,
    TOKEN_GROUPS, TOKEN_INFORMATION_CLASS, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenIntegrityLevel,
    TokenIsAppContainer, TokenRestrictedSids,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};

/// The highest integrity a sandboxed process may have: low.
const LOW: u32 = 0x1000;

#[test]
#[ignore = "needs the engine pack in STELLARR_ENGINE_DIR and the bootstrap in STELLARR_ENGINE_HELPER"]
fn the_engine_s_renderers_run_in_the_sandbox() {
    // An engine a test before this one closed can still be going.
    let image = image_name();
    let before = running(&image);
    let mut run = Run::start(
        "sandbox",
        Sandbox::On,
        &["host-resolver-rules=MAP * ~NOTFOUND".into()],
    )
    .unwrap();
    run.send(ToHelper::Resize {
        width: 640,
        height: 360,
        scale: 1.0,
    });
    run.send(open(
        "https://boot.test",
        "https://boot.test/_activity/none/index.html",
        &[],
    ));
    let painted = run.wait(Duration::from_secs(30), |e| {
        matches!(e, FromHelper::Frame { .. })
    });
    assert!(
        painted.is_some(),
        "no picture; said {:?}\nhelper log:\n{}\nengine log:\n{}",
        run.said,
        run.helper_log(),
        run.engine_log()
    );
    // The page's renderer, which starts beside the GPU process, loaded it.
    let loaded = run.hears(Duration::from_secs(30), |e| {
        matches!(e, FromHelper::Loaded { main: true, .. })
    });
    assert!(loaded, "{:?}", run.said);

    let helper = run.engine.pid().unwrap();
    // The engine starts and ends processes as it goes, and listing takes a
    // while. The list comes before the job, so one that started since is in
    // the job; one that ended since is in no later list.
    let mut listed = &running(&image) - &before;
    let job: BTreeSet<u32> = stellarr_engine::job_members()
        .unwrap()
        .into_iter()
        .collect();
    if !listed.is_subset(&job) {
        let still = running(&image);
        listed.retain(|pid| job.contains(pid) || still.contains(pid));
    }
    let rows: Vec<Process> = job
        .union(&listed)
        .map(|&pid| Process::read(pid, job.contains(&pid)))
        .collect();
    eprintln!("the helper is {image}, process {helper}");
    for row in &rows {
        eprintln!("{row}");
    }
    let log = run.engine_log();
    for line in log
        .lines()
        .filter(|l| l.to_ascii_lowercase().contains("sandbox") || l.contains("SBOX"))
    {
        eprintln!("engine log: {line}");
    }

    let sandboxed = run
        .said
        .iter()
        .any(|e| matches!(e, FromHelper::Hello { sandbox: true, .. }));
    assert!(
        sandboxed,
        "the helper started without the sandbox: STELLARR_ENGINE_HELPER must name CEF's bootstrap beside the helper's library"
    );
    assert!(job.contains(&helper), "the helper is outside the app's job");
    let outside: Vec<&u32> = listed.difference(&job).collect();
    assert!(
        outside.is_empty(),
        "processes of the engine outside the app's job: {outside:?}"
    );
    let renderers: Vec<&Process> = rows.iter().filter(|p| p.kind == "renderer").collect();
    assert!(!renderers.is_empty(), "no renderer runs");
    let unsandboxed: Vec<&&Process> = renderers.iter().filter(|p| !p.sandboxed()).collect();
    assert!(
        unsandboxed.is_empty(),
        "renderers outside the sandbox: {unsandboxed:?}"
    );
    assert!(
        run.engine
            .close(Duration::from_secs(10))
            .is_some_and(|s| s.success())
    );
}

/// The helper's image name, which CEF's own processes share.
fn image_name() -> String {
    std::env::var_os("STELLARR_ENGINE_HELPER")
        .map(std::path::PathBuf::from)
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "stellarr-engine-helper.exe".into())
}

/// Every process running from an image of that name.
fn running(image: &str) -> BTreeSet<u32> {
    let out = Command::new("tasklist")
        .args(["/FO", "CSV", "/NH", "/FI", &format!("IMAGENAME eq {image}")])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| line.split("\",\"").nth(1)?.parse().ok())
        .collect()
}

/// One process of the engine as Windows sees it.
#[derive(Debug, Default)]
struct Process {
    pid: u32,
    in_job: bool,
    /// CEF's `--type`, `browser` for the helper itself.
    kind: String,
    /// `--utility-sub-type`, `--service-sandbox-type` and `--no-sandbox`,
    /// when given.
    detail: String,
    /// The integrity level's relative id: 0 untrusted, 0x1000 low,
    /// 0x2000 medium.
    integrity: Option<u32>,
    restricted: Option<bool>,
    restricting_sids: Option<u32>,
    app_container: Option<bool>,
    error: Option<String>,
}

impl Process {
    fn sandboxed(&self) -> bool {
        self.integrity.is_some_and(|i| i <= LOW) && self.restricted == Some(true)
    }

    fn read(pid: u32, in_job: bool) -> Process {
        let mut row = Process {
            pid,
            in_job,
            ..Default::default()
        };
        // SAFETY: plain calls on handles this function opens and closes.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                row.error = Some(format!("open: {}", std::io::Error::last_os_error()));
                return row;
            }
            match command_line(process) {
                Some(line) => {
                    let switch = |name: &str| {
                        line.split_whitespace()
                            .find_map(|a| a.strip_prefix(name))
                            .map(|v| v.trim_matches('"').to_owned())
                    };
                    row.kind = switch("--type=").unwrap_or_else(|| "browser".into());
                    let mut detail: Vec<String> = [
                        switch("--utility-sub-type="),
                        switch("--service-sandbox-type="),
                    ]
                    .into_iter()
                    .flatten()
                    .collect();
                    if line.split_whitespace().any(|a| a == "--no-sandbox") {
                        detail.push("--no-sandbox".into());
                    }
                    row.detail = detail.join(", ");
                }
                None => row.kind = "?".into(),
            }
            let mut token: HANDLE = std::ptr::null_mut();
            if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
                row.error = Some(format!("token: {}", std::io::Error::last_os_error()));
                CloseHandle(process);
                return row;
            }
            if let Some(label) = information(token, TokenIntegrityLevel) {
                let label = &*label.as_ptr().cast::<TOKEN_MANDATORY_LABEL>();
                let sid = label.Label.Sid;
                let count = *GetSidSubAuthorityCount(sid) as u32;
                row.integrity = Some(*GetSidSubAuthority(sid, count.saturating_sub(1)));
            }
            row.restricted = Some(IsTokenRestricted(token) != 0);
            if let Some(groups) = information(token, TokenRestrictedSids) {
                row.restricting_sids = Some((*groups.as_ptr().cast::<TOKEN_GROUPS>()).GroupCount);
            }
            if let Some(flag) = information(token, TokenIsAppContainer) {
                row.app_container = Some(*flag.as_ptr().cast::<u32>() != 0);
            }
            CloseHandle(token);
            CloseHandle(process);
        }
        row
    }
}

impl fmt::Display for Process {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let integrity = match self.integrity {
            Some(0) => "untrusted".to_owned(),
            Some(0x1000) => "low".to_owned(),
            Some(0x2000) => "medium".to_owned(),
            Some(0x2100) => "medium plus".to_owned(),
            Some(0x3000) => "high".to_owned(),
            Some(0x4000) => "system".to_owned(),
            Some(other) => format!("{other:#x}"),
            None => "?".to_owned(),
        };
        let flag = |v: Option<bool>| match v {
            Some(true) => "yes",
            Some(false) => "no",
            None => "?",
        };
        write!(
            f,
            "SANDBOX pid {} | {}{} | in the app's job {} | integrity {integrity} | restricted token {} ({} restricting SIDs) | app container {} | sandboxed {}",
            self.pid,
            self.kind,
            if self.detail.is_empty() {
                String::new()
            } else {
                format!(" ({})", self.detail)
            },
            if self.in_job { "yes" } else { "no" },
            flag(self.restricted),
            self.restricting_sids
                .map_or_else(|| "?".into(), |n| n.to_string()),
            flag(self.app_container),
            if self.sandboxed() { "yes" } else { "no" },
        )?;
        if let Some(error) = &self.error {
            write!(f, " | {error}")?;
        }
        Ok(())
    }
}

/// A process's command line, which Windows keeps for anyone who may query
/// the process.
///
/// # Safety
/// `process` is open with query rights.
unsafe fn command_line(process: HANDLE) -> Option<String> {
    // Aligned for the string's header; the characters follow it.
    let mut buffer = vec![0u64; 8192];
    let mut wrote = 0u32;
    // SAFETY: the buffer is ours and as long as we say.
    let status = unsafe {
        NtQueryInformationProcess(
            process,
            ProcessCommandLineInformation,
            buffer.as_mut_ptr().cast(),
            size_of_val(buffer.as_slice()) as u32,
            &mut wrote,
        )
    };
    if status != 0 {
        return None;
    }
    // SAFETY: Windows wrote the header and the characters it points to,
    // inside the buffer.
    unsafe {
        let text = &*buffer.as_ptr().cast::<UNICODE_STRING>();
        if text.Buffer.is_null() {
            return None;
        }
        let units = std::slice::from_raw_parts(text.Buffer, text.Length as usize / 2);
        Some(String::from_utf16_lossy(units))
    }
}

/// One class of a token's information, in a buffer aligned for its header.
///
/// # Safety
/// `token` is open with query rights.
unsafe fn information(token: HANDLE, class: TOKEN_INFORMATION_CLASS) -> Option<Vec<u64>> {
    let mut length = 0u32;
    // SAFETY: asks only for the length.
    unsafe { GetTokenInformation(token, class, std::ptr::null_mut(), 0, &mut length) };
    if length == 0 {
        return None;
    }
    let mut buffer = vec![0u64; (length as usize).div_ceil(8)];
    // SAFETY: the buffer is ours and at least as long as asked.
    let read = unsafe {
        GetTokenInformation(
            token,
            class,
            buffer.as_mut_ptr().cast(),
            length,
            &mut length,
        )
    };
    (read != 0).then_some(buffer)
}
