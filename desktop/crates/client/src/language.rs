//! Account locale. The server replaces an entire section on PUT.
use crate::{
    INVALID, ResultWire,
    http::{Api, checked, read},
};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};

// Presentation on the native UI thread only. Protocol workers retain the
// default locale, and never rely on display strings for wire values.
thread_local! {
    static ACTIVE: std::cell::Cell<Locale> = const {std::cell::Cell::new(Locale::Pl)};
}
/// The interface's language, as its place in `Locale::ALL`, for `follow`.
static SHOWN: AtomicUsize = AtomicUsize::new(0);
pub fn activate(locale: Locale) -> Locale {
    SHOWN.store(locale as usize, Ordering::Relaxed);
    ACTIVE.replace(locale)
}
/// Puts this thread, one that gives the system words to show, into the
/// interface's language. Whether it was in another.
pub fn follow() -> bool {
    let shown = Locale::ALL[SHOWN.load(Ordering::Relaxed)];
    ACTIVE.replace(shown) != shown
}
pub fn current() -> Locale {
    ACTIVE.get()
}

#[macro_export]
macro_rules! tr {
    ($pl:literal,$en:literal,$de:literal $(,)?) => {
        match $crate::language::current() {
            $crate::language::Locale::Pl => $pl,
            $crate::language::Locale::En => $en,
            $crate::language::Locale::De => $de,
        }
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Locale {
    #[default]
    Pl,
    En,
    De,
}
impl Locale {
    pub const ALL: [Self; 3] = [Self::Pl, Self::En, Self::De];
    pub fn code(self) -> &'static str {
        match self {
            Self::Pl => "pl",
            Self::En => "en",
            Self::De => "de",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Pl => "Polski",
            Self::En => "English",
            Self::De => "Deutsch",
        }
    }
    pub fn parse(tag: &str) -> Option<Self> {
        let code = tag.split(['-', '_', '.']).next()?;
        Self::ALL
            .into_iter()
            .find(|locale| code.eq_ignore_ascii_case(locale.code()))
    }
}

/// The language the account screens start in, in the web's order: the
/// person's own pick on this device, then a default, then English. The web's
/// default is the instance's; before it has reached a server the app's is the
/// system's interface language. `forced` (`STELLARR_LANG`) comes first.
pub fn choose(forced: Option<&str>, kept: Option<Locale>, system: Option<Locale>) -> Locale {
    forced
        .and_then(Locale::parse)
        .or(kept)
        .or(system)
        .unwrap_or(Locale::En)
}

/// The system's interface language, when the app has it.
#[cfg(windows)]
pub fn system() -> Option<Locale> {
    from_langid(crate::system::ui_language())
}
/// The first of the person's languages the app has, as macOS picks it.
#[cfg(target_os = "macos")]
pub fn system() -> Option<Locale> {
    (crate::system::languages().iter()).find_map(|tag| Locale::parse(tag))
}
/// The system's interface language, when the app has it.
#[cfg(not(any(windows, target_os = "macos")))]
pub fn system() -> Option<Locale> {
    from_posix(|name| std::env::var(name).ok())
}

/// A Windows LANGID's primary language: Polish, English or German in any
/// country.
#[cfg(any(windows, test))]
fn from_langid(id: u16) -> Option<Locale> {
    match id & 0x3ff {
        0x15 => Some(Locale::Pl),
        0x09 => Some(Locale::En),
        0x07 => Some(Locale::De),
        _ => None,
    }
}

/// The language of messages in a POSIX locale, as gettext picks it: the
/// first of LC_ALL, LC_MESSAGES and LANG that is set is the locale, and
/// LANGUAGE's list goes before it unless that locale is C.
#[cfg(any(not(any(windows, target_os = "macos")), test))]
fn from_posix(var: impl Fn(&str) -> Option<String>) -> Option<Locale> {
    let set = |name| var(name).filter(|v| !v.is_empty());
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(set)?;
    if locale == "C" || locale == "POSIX" || locale.starts_with("C.") {
        return None;
    }
    set("LANGUAGE")
        .iter()
        .flat_map(|list| list.split(':'))
        .find_map(Locale::parse)
        .or_else(|| Locale::parse(&locale))
}

fn choice_file() -> Option<std::path::PathBuf> {
    Some(crate::system::config_dir()?.join("language-v1.json"))
}

/// The language picked in the app on this device, as the web keeps it in
/// the browser.
pub fn remembered() -> Option<Locale> {
    read_choice(&choice_file()?)
}

/// Keeps a language the person picked, or their account's, for the next
/// start. A failure leaves the next start to the system's language.
pub fn remember(locale: Locale) {
    if let Some(path) = choice_file() {
        let _ = write_choice(&path, locale);
    }
}

fn read_choice(path: &std::path::Path) -> Option<Locale> {
    let small = std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() <= 64);
    let data: Value = serde_json::from_slice(&std::fs::read(path).ok().filter(|_| small)?).ok()?;
    Locale::parse(data["locale"].as_str()?)
}

fn write_choice(path: &std::path::Path, locale: Locale) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, json!({ "locale": locale.code() }).to_string())
}

pub(crate) fn section(data: &mut Value, change: Option<Locale>) -> ResultWire<Option<Locale>> {
    let v = data.get_mut("language").ok_or(INVALID)?;
    if v.is_null() && change.is_some() {
        *v = json!({});
    }
    if !v.is_null() && !v.is_object() {
        return Err(INVALID);
    }
    if let Some(locale) = change {
        v["locale"] = json!(locale.code());
    }
    Ok(v["locale"].as_str().and_then(Locale::parse))
}

pub(crate) async fn execute(api: &Api, change: Option<Locale>) -> ResultWire<Option<Locale>> {
    let url = format!("{}/api/me/settings", api.origin);
    let mut data: Value = read(api.session(api.client.get(&url))).await?;
    let result = section(&mut data, change)?;
    if change.is_some() {
        checked(
            api.session(
                api.client
                    .put(format!("{url}/language"))
                    .json(&data["language"]),
            ),
        )
        .await?;
    }
    Ok(result)
}

#[test]
fn language_only_changes_the_locale_on_explicit_selection() {
    let mut data = json!({"language":{"locale":"en","future":[true],"chatTranslationEnabled":true,"chatTranslationTargetLanguage":"sv"}});
    let mut expected = data.clone();
    assert_eq!(section(&mut data, None), Ok(Some(Locale::En)));
    assert_eq!(data, expected);
    expected["language"]["locale"] = json!("de");
    assert_eq!(section(&mut data, Some(Locale::De)), Ok(Some(Locale::De)));
    assert_eq!(data, expected);
    assert!(section(&mut json!({"language":[]}), Some(Locale::Pl)).is_err());
    assert!(section(&mut json!({}), Some(Locale::Pl)).is_err());
    assert_eq!(section(&mut json!({"language":null}), None), Ok(None));
    assert_eq!(Locale::parse("de_DE.UTF-8"), Some(Locale::De));
}

#[test]
fn the_start_language_follows_the_webs_order() {
    use Locale::*;
    assert_eq!(choose(Some("de_DE.UTF-8"), Some(Pl), Some(En)), De);
    assert_eq!(choose(Some("fr"), Some(Pl), Some(De)), Pl);
    assert_eq!(choose(None, Some(Pl), Some(De)), Pl);
    assert_eq!(choose(None, None, Some(De)), De);
    // English, as the web falls back, not Polish.
    assert_eq!(choose(None, None, None), En);
}

#[test]
fn windows_interface_languages_map_by_their_primary_language() {
    use Locale::*;
    assert_eq!(from_langid(0x0415), Some(Pl));
    assert_eq!(from_langid(0x0409), Some(En));
    assert_eq!(from_langid(0x0809), Some(En));
    assert_eq!(from_langid(0x0407), Some(De));
    assert_eq!(from_langid(0x0c07), Some(De));
    assert_eq!(from_langid(0x040c), None);
    assert_eq!(choose(None, None, from_langid(0x0415)), Pl);
    assert_eq!(choose(None, None, from_langid(0x0411)), En);
}

#[test]
fn posix_locales_pick_the_language_of_messages() {
    use Locale::*;
    let env = |pairs: &'static [(&str, &str)]| {
        move |name: &str| {
            pairs
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| v.to_string())
        }
    };
    assert_eq!(from_posix(env(&[("LANG", "pl_PL.UTF-8")])), Some(Pl));
    assert_eq!(
        from_posix(env(&[
            ("LC_MESSAGES", "de_AT@euro"),
            ("LANG", "en_US.UTF-8")
        ])),
        Some(De)
    );
    assert_eq!(
        from_posix(env(&[("LC_ALL", ""), ("LANG", "de_DE.UTF-8")])),
        Some(De)
    );
    assert_eq!(
        from_posix(env(&[("LANGUAGE", "fr:de:en"), ("LANG", "pl_PL.UTF-8")])),
        Some(De)
    );
    assert_eq!(
        from_posix(env(&[("LANGUAGE", "fr"), ("LANG", "pl_PL.UTF-8")])),
        Some(Pl)
    );
    // C ignores LANGUAGE, as gettext does, and names no language.
    assert_eq!(
        from_posix(env(&[
            ("LANGUAGE", "de"),
            ("LC_ALL", "C.UTF-8"),
            ("LANG", "pl_PL")
        ])),
        None
    );
    assert_eq!(from_posix(env(&[("LANG", "fr_FR.UTF-8")])), None);
    assert_eq!(from_posix(env(&[])), None);
}

#[test]
fn a_picked_language_is_kept_on_the_device() {
    let dir = std::env::temp_dir().join(format!("stellarr-language-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("stellarr").join("language-v1.json");
    assert_eq!(read_choice(&path), None);
    write_choice(&path, Locale::De).unwrap();
    assert_eq!(read_choice(&path), Some(Locale::De));
    write_choice(&path, Locale::Pl).unwrap();
    assert_eq!(read_choice(&path), Some(Locale::Pl));
    std::fs::write(&path, "{\"locale\":\"xx\"}").unwrap();
    assert_eq!(read_choice(&path), None);
    std::fs::remove_dir_all(dir).unwrap();
}
