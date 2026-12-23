//! Whether messages are translated and into which language: a choice of the
//! account, kept with its language. That it goes by itself is a choice of
//! this device, as on the web, since it needs the model.
use super::Language;
use crate::{
    INVALID, ResultWire,
    http::{Api, checked, read},
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub on: bool,
    pub into: Language,
}
/// As the web starts.
impl Default for Choice {
    fn default() -> Self {
        Self {
            on: false,
            into: Language::English,
        }
    }
}

fn code(language: Language) -> &'static str {
    match language {
        Language::Polish => "pl",
        Language::English => "en",
    }
}

/// The choice in the account's settings, after `change`. The rest of the
/// section stays as it is, since the server replaces all of it.
pub(crate) fn section(data: &mut Value, change: Option<Choice>) -> ResultWire<Choice> {
    const ON: &str = "chatTranslationEnabled";
    const INTO: &str = "chatTranslationTargetLanguage";
    let v = data.get_mut("language").ok_or(INVALID)?;
    if v.is_null() && change.is_some() {
        *v = json!({});
    }
    if !v.is_null() && !v.is_object() {
        return Err(INVALID);
    }
    if let Some(choice) = change {
        v[ON] = json!(choice.on);
        v[INTO] = json!(code(choice.into));
    }
    Ok(Choice {
        on: v[ON] == true,
        into: match v[INTO].as_str() {
            Some("pl") => Language::Polish,
            _ => Language::English,
        },
    })
}

pub(crate) async fn save(api: &Api, change: Choice) -> ResultWire<()> {
    let url = format!("{}/api/me/settings", api.origin);
    let mut data: Value = read(api.session(api.client.get(&url))).await?;
    section(&mut data, Some(change))?;
    let request = api.client.put(format!("{url}/language"));
    checked(api.session(request.json(&data["language"]))).await?;
    Ok(())
}

fn device() -> Option<PathBuf> {
    Some(crate::system::config_dir()?.join("translation-v1.json"))
}

/// Whether messages are translated by themselves on this device. Turned on
/// for one language, it is not on for the other.
pub(crate) fn automatic(choice: Choice) -> bool {
    device().is_some_and(|path| read_automatic(&path, choice))
}

/// Keeps that for the next start. A failure leaves it off.
pub fn keep_automatic(on: bool, into: Language) {
    if let Some(path) = device() {
        let _ = write_automatic(&path, on, into);
    }
}

fn read_automatic(path: &Path, choice: Choice) -> bool {
    let small = std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() <= 64);
    let data = std::fs::read(path).ok().filter(|_| small);
    let data: Value = data
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default();
    choice.on && data["automatic"] == true && data["into"] == code(choice.into)
}

fn write_automatic(path: &Path, on: bool, into: Language) -> std::io::Result<()> {
    let data = json!({ "automatic": on, "into": code(into) });
    crate::voice::preferences::replace(path, data.to_string().as_bytes())
}

#[test]
fn only_the_choice_changes_in_the_accounts_section() {
    let mut data = json!({"language": {"locale": "pl", "future": [true]}});
    assert_eq!(section(&mut data, None), Ok(Choice::default()));
    let polish = Choice {
        on: true,
        into: Language::Polish,
    };
    assert_eq!(section(&mut data, Some(polish)), Ok(polish));
    let expected = json!({"language": {"locale": "pl", "future": [true],
        "chatTranslationEnabled": true, "chatTranslationTargetLanguage": "pl"}});
    assert_eq!(data, expected);
    // A language only another version knows falls back as on the web.
    data["language"]["chatTranslationTargetLanguage"] = json!("sv");
    let into = |data: &mut Value| section(data, None).unwrap().into;
    assert_eq!(into(&mut data), Language::English);
    assert_eq!(
        section(&mut json!({"language": null}), None),
        Ok(Choice::default())
    );
    assert!(section(&mut json!({"language": []}), Some(polish)).is_err());
    assert!(section(&mut json!({}), None).is_err());
}

#[test]
fn it_goes_by_itself_only_for_the_language_it_was_turned_on_for() {
    let dir = std::env::temp_dir().join(format!("stellarr-choice-{}", std::process::id()));
    let path = dir.join("translation-v1.json");
    let choice = |on, into| Choice { on, into };
    let english = choice(true, Language::English);
    assert!(!read_automatic(&path, english));
    write_automatic(&path, true, Language::English).unwrap();
    assert!(read_automatic(&path, english));
    assert!(!read_automatic(&path, choice(true, Language::Polish)));
    assert!(!read_automatic(&path, choice(false, Language::English)));
    write_automatic(&path, false, Language::English).unwrap();
    assert!(!read_automatic(&path, english));
    std::fs::remove_dir_all(dir).unwrap();
}
