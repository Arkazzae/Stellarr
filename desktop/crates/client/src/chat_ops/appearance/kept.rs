//! The theme as this device last had it, for each account that signed in
//! here, as the web keeps it in the browser: it colours the first window
//! before the account answers, and a change that never reached the account
//! goes up at the next sign-in instead of being lost. A file that is
//! missing, too big, a link or damaged counts as nothing kept.
use super::*;

/// Accounts remembered, the last one used first.
const ACCOUNTS: usize = 4;
const BYTES: u64 = 256 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    /// What the account holds, as far as this device knows.
    pub held: Theme,
    /// What this device shows. Differs from `held` until it is saved.
    pub here: Theme,
    /// The defaults were restored and the account does not have them yet.
    pub reset: bool,
}

/// Where the themes are kept, beside the app's other settings.
pub fn location() -> Option<PathBuf> {
    Some(crate::system::config_dir()?.join("appearance-v1.json"))
}
fn accounts(path: &Path) -> Vec<Value> {
    std::fs::symlink_metadata(path)
        .is_ok_and(|m| m.is_file() && m.len() <= BYTES)
        .then(|| std::fs::read(path).ok())
        .flatten()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
pub fn read(path: &Path, account: &str) -> Option<Kept> {
    let entry = accounts(path)
        .into_iter()
        .find(|v| v["account"] == account)?;
    Some(Kept {
        held: Theme::parse(&entry["held"]),
        here: Theme::parse(&entry["here"]),
        reset: entry["reset"] == true,
    })
}
/// The account used last on this device and what it showed.
pub fn last(path: &Path) -> Option<(String, Theme)> {
    let entry = accounts(path).into_iter().next()?;
    Some((
        entry["account"].as_str()?.to_owned(),
        Theme::parse(&entry["here"]),
    ))
}
/// Keeps one account's theme, whole or not at all.
pub fn keep(path: &Path, account: &str, kept: &Kept) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut all = accounts(path);
    all.retain(|v| v["account"] != account);
    all.insert(
        0,
        json!({
            "account": account,
            "held": kept.held.wire(),
            "here": kept.here.wire(),
            "reset": kept.reset,
        }),
    );
    all.truncate(ACCOUNTS);
    let next = path.with_extension("json.new");
    std::fs::write(&next, serde_json::to_vec(&all)?)?;
    std::fs::rename(&next, path)
}

#[test]
fn each_account_finds_its_own_theme_and_a_damaged_file_finds_none() {
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let path = dir.join("appearance-v1.json");
    let kept = |preset| Kept {
        here: Theme {
            preset,
            custom: Some(Custom::fork(preset).into()),
            ..Default::default()
        },
        reset: preset == 2,
        ..Default::default()
    };
    for (account, preset) in [("ada", 1), ("bo", 2), ("ada", 3)] {
        keep(&path, account, &kept(preset)).unwrap();
    }
    assert_eq!(read(&path, "ada"), Some(kept(3)));
    assert_eq!(read(&path, "bo"), Some(kept(2)));
    assert_eq!(read(&path, "cy"), None);
    assert_eq!(last(&path), Some(("ada".into(), kept(3).here)));
    std::fs::write(&path, "[{").unwrap();
    assert_eq!(read(&path, "ada"), None);
    assert_eq!(last(&path), None);
    std::fs::remove_dir_all(dir).unwrap();
}
