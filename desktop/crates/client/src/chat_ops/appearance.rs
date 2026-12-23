//! Shared with web's ThemePreference. Merge only changed keys onto a fresh
//! read because the settings API replaces an entire section on PUT.
use super::*;
pub mod better_discord;
pub mod color;
mod custom;
mod file;
pub mod kept;
pub use custom::{Custom, Problem, ROLES};
pub use file::{Imported, Refusal};
use std::sync::Arc;
pub const PRESETS: [&str; 6] = [
    "midnight",
    "slate",
    "evergreen",
    "harbor",
    "amethyst",
    "ink",
];
/// How the account's wallpaper is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backdrop {
    pub shade: u8,
    pub blur: u8,
    /// The web's stand-in while its picture loads. It belongs to one
    /// picture, so it goes when another takes its place.
    pub placeholder: Option<Arc<str>>,
}
impl Default for Backdrop {
    fn default() -> Self {
        Self {
            shade: 80,
            blur: 0,
            placeholder: None,
        }
    }
}
impl Backdrop {
    fn read(v: &Value) -> Option<Self> {
        let part = |key: &str, most: u64, usual: u8| {
            v[key]
                .as_u64()
                .filter(|n| *n <= most)
                .map_or(usual, |n| n as u8)
        };
        v.is_object().then(|| Self {
            shade: part("shade", 100, 80),
            blur: part("blur", 24, 0),
            placeholder: v["placeholder"].as_str().map(Into::into),
        })
    }
    fn write(&self) -> Value {
        let mut v = json!({"shade": self.shade, "blur": self.blur});
        if let Some(text) = &self.placeholder {
            v["placeholder"] = json!(**text);
        }
        v
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Theme {
    pub custom: Option<Arc<Custom>>,
    pub own: bool,
    /// None keeps the account's picture and shows none.
    pub wallpaper: Option<Backdrop>,
    pub preset: usize,
    pub accent: Option<u32>,
    pub system: bool,
    pub light: bool,
    pub high: bool,
    pub compact: bool,
    pub size: i8,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub before: Theme,
    pub after: Theme,
    pub reset: bool,
}
impl Theme {
    pub fn selected(&self) -> Option<&Custom> {
        self.custom.as_deref().filter(|_| self.own)
    }
    fn parse(v: &Value) -> Self {
        let id = v["palette"].as_str().unwrap_or_default();
        let preset = PRESETS.iter().position(|p| *p == id).unwrap_or_default();
        let accent = v["accent"]
            .as_str()
            .and_then(|s| s.strip_prefix('#'))
            .filter(|s| s.len() == 6 && s.bytes().all(|c| c.is_ascii_hexdigit()))
            .and_then(|s| u32::from_str_radix(s, 16).ok());
        let custom = Custom::read(&v["custom"]).map(Arc::new);
        Self {
            own: id == "custom" && custom.is_some(),
            custom,
            wallpaper: Backdrop::read(&v["wallpaper"]),
            preset,
            accent,
            system: v["scheme"] == "system",
            light: v["scheme"] == "light",
            high: v["contrast"] == "high",
            compact: v["density"] == "compact",
            size: match v["size"].as_str() {
                Some("sm") => -1,
                Some("lg") => 1,
                _ => 0,
            },
        }
    }
    /// The whole theme as the account keeps it.
    fn wire(&self) -> Value {
        let mut v = Value::Null;
        // Only a colour or a palette that cannot be is refused.
        _ = Change {
            before: Self::default(),
            after: self.clone(),
            reset: true,
        }
        .merge(&mut v);
        v
    }
}
impl Change {
    /// `base` with what this change set, and the rest as it was.
    pub fn over(&self, base: &Theme) -> Theme {
        self.merge(&mut base.wire())
            .unwrap_or_else(|_| self.after.clone())
    }
    fn merge(&self, v: &mut Value) -> ResultWire<Theme> {
        let (a, b) = (&self.before, &self.after);
        if v.is_null() {
            *v = json!({})
        }
        if !v.is_object() {
            return Err(INVALID);
        }
        let switched = self.reset || a.preset != b.preset || a.own != b.own;
        // The last palette saved is the one that stays, as on the web. One
        // chosen here and gone from the account goes back with the choice.
        if a.custom != b.custom || switched && b.own && Custom::read(&v["custom"]).is_none() {
            v["custom"] = b.custom.as_ref().map_or(Value::Null, |c| c.write());
        }
        if switched {
            v["palette"] = if b.own && b.custom.is_some() {
                json!("custom")
            } else {
                json!(PRESETS.get(b.preset).ok_or(INVALID)?)
            };
        }
        if switched || a.accent != b.accent {
            if let Some(rgb) = b.accent {
                if rgb > 0xffffff {
                    return Err(INVALID);
                }
                v["accent"] = json!(format!("#{rgb:06x}"))
            } else {
                v.as_object_mut().unwrap().remove("accent");
            }
        }
        if self.reset || (a.system, a.light) != (b.system, b.light) {
            v["scheme"] = json!(if b.system {
                "system"
            } else if b.light {
                "light"
            } else {
                "dark"
            })
        }
        if self.reset || a.compact != b.compact {
            v["density"] = json!(if b.compact { "compact" } else { "cozy" })
        }
        if self.reset || a.size != b.size {
            v["size"] = json!(match b.size {
                -1 => "sm",
                1 => "lg",
                _ => "md",
            })
        }
        if self.reset || a.high != b.high {
            v["contrast"] = json!(if b.high { "high" } else { "normal" })
        }
        if self.reset || a.wallpaper != b.wallpaper {
            v["wallpaper"] = b.wallpaper.as_ref().map_or(Value::Null, Backdrop::write);
        }
        Ok(Theme::parse(v))
    }
}
async fn section(api: &Api, data: &mut Value) -> ResultWire<String> {
    let url = format!("{}/api/me/settings", api.origin);
    *data = read(api.session(api.client.get(&url))).await?;
    Ok(url)
}
/// The account's theme. Its answer already holds the language and what is
/// translated into it, so they are told too.
pub(super) async fn load(api: &Api, out: &crate::Output) -> ResultWire<Theme> {
    use crate::translation::Update;
    let mut data = Value::Null;
    section(api, &mut data).await?;
    let locale = crate::language::section(&mut data, None);
    out.emit(crate::Event::Language(None, locale)).await;
    if let Ok(choice) = crate::translation::section(&mut data, None) {
        let update = Update::Account(choice, crate::translation::automatic(choice));
        out.emit(crate::Event::Translation(update)).await;
    }
    Ok(Theme::parse(data.get("appearance").ok_or(INVALID)?))
}
/// Puts one change on the account, over what other devices set since.
pub(crate) async fn save(api: &Api, change: &Change) -> ResultWire<()> {
    let mut data = Value::Null;
    let url = section(api, &mut data).await?;
    let theme = data.get_mut("appearance").ok_or(INVALID)?;
    change.merge(theme)?;
    checked(api.session(api.client.put(format!("{url}/appearance")).json(theme))).await?;
    Ok(())
}
#[test]
fn edit_density_preserves_custom_palette_wallpaper_and_newer_device_changes() {
    let mut value = json!({"wallpaper":{"shade":30},"custom":{"colors":{}},"palette":"custom","scheme":"light","accent":"#af0024","future":1});
    let mut expected = value.clone();
    expected["density"] = json!("compact");
    let edit = Change {
        before: Theme::default(),
        after: Theme {
            compact: true,
            ..Default::default()
        },
        reset: false,
    };
    let saved = edit.merge(&mut value).unwrap();
    assert_eq!(expected, value);
    assert!(saved.light && saved.compact && saved.accent == Some(0xaf0024));
    assert!(edit.merge(&mut json!([])).is_err());
}

#[test]
fn web_fork_derivations_and_the_last_palette_saved() {
    // design/colour.ts deriveFaint and deriveNeutral on the six web presets.
    for (i, expected) in [
        (0x979ca7, 275, 10),
        (0xaaacb4, 264, 10),
        (0x9b9b9b, 0, 0),
        (0xc0c6ca, 254, 44),
        (0x9999a2, 286, 7),
        (0x8d959f, 257, 20),
    ]
    .into_iter()
    .enumerate()
    {
        let c = Custom::fork(i);
        assert_eq!(c.derived(), expected);
        assert_eq!(Custom::read(&c.write()), Some(c));
    }
    let edited = Theme {
        own: true,
        custom: Some(Custom::fork(3).into()),
        ..Default::default()
    };
    let change = Change {
        before: Theme::default(),
        after: edited.clone(),
        reset: false,
    };
    // Another device's palette gives way to the one saved last.
    let mut section = json!({"custom":Custom::fork(4).write(),"future":true});
    assert_eq!(change.merge(&mut section).unwrap(), edited);
    let reset = Change {
        before: edited.clone(),
        after: Theme {
            custom: edited.custom.clone(),
            ..Default::default()
        },
        reset: true,
    };
    assert_eq!(reset.merge(&mut section).unwrap(), reset.after);
    assert_eq!(section["future"], true);
}

#[test]
fn a_change_goes_over_a_newer_theme_and_leaves_the_rest() {
    let mine = Theme {
        custom: Some(Custom::fork(3).into()),
        own: true,
        wallpaper: Some(Backdrop {
            shade: 35,
            blur: 4,
            placeholder: Some("dot".into()),
        }),
        high: true,
        ..Default::default()
    };
    // Every setting survives the way to the account and back.
    assert_eq!(Theme::parse(&mine.wire()), mine);
    let newer = Theme {
        compact: true,
        light: true,
        ..mine.clone()
    };
    let hidden = Change {
        before: mine.clone(),
        after: Theme {
            wallpaper: None,
            high: false,
            ..mine.clone()
        },
        reset: false,
    };
    assert_eq!(
        hidden.over(&newer),
        Theme {
            wallpaper: None,
            high: false,
            ..newer.clone()
        }
    );
    // A palette dropped elsewhere comes back with the choice of it here.
    let chosen = Change {
        before: Theme {
            own: false,
            ..mine.clone()
        },
        after: mine.clone(),
        reset: false,
    };
    let dropped = Theme {
        custom: None,
        own: false,
        ..newer.clone()
    };
    assert_eq!(chosen.over(&dropped), newer);
}
