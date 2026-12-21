//! Shared with web's ThemePreference. Merge only changed keys onto a fresh
//! read because the settings API replaces an entire section on PUT.
use super::*;
pub mod color;
mod custom;
mod file;
pub use custom::{Custom, ROLES};
pub use file::Imported;
use std::sync::Arc;
pub const PRESETS: [&str; 6] = [
    "midnight",
    "slate",
    "evergreen",
    "harbor",
    "amethyst",
    "ink",
];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Backdrop {
    pub shade: u8,
    pub blur: u8,
}
impl Default for Backdrop {
    fn default() -> Self {
        Self { shade: 80, blur: 0 }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Theme {
    pub custom: Option<Arc<Custom>>,
    pub own: bool,
    pub wallpaper: Backdrop,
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
            wallpaper: Backdrop {
                shade: v["wallpaper"]["shade"]
                    .as_u64()
                    .filter(|n| *n <= 100)
                    .unwrap_or(80) as u8,
                blur: v["wallpaper"]["blur"]
                    .as_u64()
                    .filter(|n| *n <= 24)
                    .unwrap_or(0) as u8,
            },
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
}
impl Change {
    fn merge(&self, v: &mut Value) -> ResultWire<Theme> {
        let (a, b) = (&self.before, &self.after);
        if v.is_null() {
            *v = json!({})
        }
        if !v.is_object() {
            return Err(INVALID);
        }
        if a.custom != b.custom {
            if Theme::parse(v).custom != a.custom {
                return Err(INVALID);
            }
            v["custom"] = b.custom.as_ref().map_or(Value::Null, |c| c.write());
        }
        let switched = self.reset || a.preset != b.preset || a.own != b.own;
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
            if v["wallpaper"].is_null() {
                v["wallpaper"] = json!({})
            }
            if !v["wallpaper"].is_object() || b.wallpaper.shade > 100 || b.wallpaper.blur > 24 {
                return Err(INVALID);
            }
            if self.reset || a.wallpaper.shade != b.wallpaper.shade {
                v["wallpaper"]["shade"] = json!(b.wallpaper.shade)
            }
            if self.reset || a.wallpaper.blur != b.wallpaper.blur {
                v["wallpaper"]["blur"] = json!(b.wallpaper.blur)
            }
        }
        Ok(Theme::parse(v))
    }
}
pub(super) async fn execute(
    api: &Api,
    change: Option<Change>,
    out: &crate::Output,
) -> ResultWire<Theme> {
    let url = format!("{}/api/me/settings", api.origin);
    let mut data: Value = read(api.session(api.client.get(&url))).await?;
    if change.is_none() {
        // The account snapshot already includes language. Avoid a second GET.
        let locale = crate::language::section(&mut data, None);
        out.emit(crate::Event::Language(None, locale)).await;
    }
    let section = data.get_mut("appearance").ok_or(INVALID)?;
    let Some(change) = change else {
        return Ok(Theme::parse(section));
    };
    let applied = change.merge(section)?;
    checked(api.session(api.client.put(format!("{url}/appearance")).json(section))).await?;
    Ok(applied)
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
fn web_fork_derivations_and_account_conflicts() {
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
    let mut section = json!({"custom":Custom::fork(4).write(),"future":true});
    assert!(change.merge(&mut section).is_err());
    section["custom"] = Value::Null;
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
