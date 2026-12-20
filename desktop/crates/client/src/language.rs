//! Account locale. The server replaces an entire section on PUT.
use crate::{
    INVALID, ResultWire,
    http::{Api, checked, read},
};
use serde_json::{Value, json};

// Presentation on the native UI thread only. Protocol workers retain the
// default locale, and never rely on display strings for wire values.
thread_local! {
    static ACTIVE: std::cell::Cell<Locale> = const {std::cell::Cell::new(Locale::Pl)};
}
pub fn activate(locale: Locale) -> Locale {
    ACTIVE.replace(locale)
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
