//! What the measurements ask the system about processes, on macOS from `ps`.

/// One line of `ps` for each process: these columns, without their names.
fn ps(columns: &str) -> Vec<Vec<String>> {
    let out = std::process::Command::new("ps")
        .args(["-axo", columns])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|line| line.split_whitespace().map(String::from).collect())
        .collect()
}

fn of(pid: u32, column: &str) -> Option<String> {
    let mut rows = ps(&format!("pid=,{column}=")).into_iter();
    rows.find(|r| r[0] == pid.to_string())?.into_iter().nth(1)
}

/// User plus system CPU time of a process (`self` for this one), in
/// hundredths of a second.
pub(super) fn ticks(pid: &str) -> u64 {
    let pid = pid.parse().unwrap_or(std::process::id());
    // Minutes, seconds and hundredths, as in 12:34.56.
    let time = of(pid, "time").unwrap_or_default();
    let parts = time.split([':', '.']).map(|p| p.parse().unwrap_or(0));
    match parts.collect::<Vec<u64>>()[..] {
        [minutes, seconds, hundredths] => (minutes * 60 + seconds) * 100 + hundredths,
        _ => 0,
    }
}

/// A process and everything below it.
pub(super) fn family(root: u32) -> Vec<u32> {
    let number = |text: &String| text.parse::<u32>().unwrap_or(0);
    let rows = ps("pid=,ppid=");
    let mut members = vec![root];
    let mut i = 0;
    while i < members.len() {
        let parent = members[i];
        let below = rows.iter().filter(|r| number(&r[1]) == parent);
        members.extend(below.map(|r| number(&r[0])));
        i += 1;
    }
    members
}

/// The memory of a process in kB as Activity Monitor counts it: what the
/// system would get back if it ended, without pages others use too.
pub(super) fn pss(pid: u32) -> u64 {
    let out = std::process::Command::new("top")
        .args(["-l", "1", "-pid", &pid.to_string(), "-stats", "mem"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    // The last line, as in 1904K, 86M or 1G, with a sign when it changed.
    let said = text.lines().last().unwrap_or_default().trim();
    let said = said.trim_end_matches(['+', '-']);
    let digits = said.trim_end_matches(|c: char| !c.is_ascii_digit());
    let unit = match &said[digits.len()..] {
        "K" => 1,
        "M" => 1024,
        "G" => 1024 * 1024,
        _ => return 0,
    };
    digits.parse::<u64>().unwrap_or(0) * unit
}

pub(super) fn alive(pid: u32) -> bool {
    // One that ended and is not waited for yet is no longer running.
    of(pid, "stat").is_some_and(|s| !s.starts_with('Z'))
}
