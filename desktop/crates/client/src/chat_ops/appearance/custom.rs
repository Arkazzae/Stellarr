use super::*;
pub const ROLES: [(&str, &str); 18] = [
    ("backgrounds", "darkest"),
    ("backgrounds", "dark"),
    ("backgrounds", "primary"),
    ("backgrounds", "secondary"),
    ("backgrounds", "tertiary"),
    ("backgrounds", "hover"),
    ("backgrounds", "active"),
    ("backgrounds", "floating"),
    ("text", "normal"),
    ("text", "muted"),
    ("text", "faint"),
    ("borders", "subtle"),
    ("borders", "default"),
    ("borders", "strong"),
    ("semantic", "success"),
    ("semantic", "warning"),
    ("semantic", "danger"),
    ("semantic", "info"),
];
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Custom {
    pub name: String,
    pub accent: u32,
    pub(super) roles: [u32; 18],
    pub author: String,
    source: Option<String>,
    /// The ready palette it was made from.
    pub based_on: Option<usize>,
    css: Option<String>,
}
/// Why CSS is not taken as a palette, as the web tells it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Longer than the account keeps.
    Size,
    Syntax,
    /// Not a variable of the palette.
    Property(String),
    /// No colour code, or a see-through accent.
    Colour(String),
}
fn name(value: &Value) -> String {
    value.as_str().unwrap_or_default().chars().take(256).filter(|c|!c.is_control()&&!matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')).collect::<String>().trim().chars().take(64).collect::<String>().trim().into()
}
fn parse(s: &str, alpha: bool) -> Option<u32> {
    let s = s.strip_prefix('#')?;
    if !(s.len() == 6 || alpha && s.len() == 8) || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(s, 16).ok()?;
    Some(if s.len() == 6 { n << 8 | 255 } else { n })
}
fn fits(s: &str) -> bool {
    s.len() <= 4096 && json!(s).to_string().len() <= 4096
}
impl Custom {
    pub fn fork(id: usize) -> Self {
        let data: Value = serde_json::from_str(include_str!("presets.json")).unwrap();
        Self::read(&data[id]).unwrap()
    }
    pub(super) fn read(v: &Value) -> Option<Self> {
        let colors = &v["colors"];
        let mut roles = [0; 18];
        for (slot, (group, key)) in roles.iter_mut().zip(ROLES) {
            *slot = parse(colors[group][key].as_str()?, true)?;
        }
        Some(Self {
            name: name(&v["name"]),
            roles,
            accent: parse(colors["accent"].as_str()?, false)? >> 8,
            author: name(&v["author"]),
            based_on: PRESETS.iter().position(|&s| v["basedOn"] == s),
            source: v["source"]
                .as_str()
                .filter(|s| s.encode_utf16().count() <= 512)
                .and_then(|s| url::Url::parse(s).ok())
                .filter(|u| matches!(u.scheme(), "http" | "https"))
                .map(Into::into),
            css: v["css"].as_str().filter(|s| fits(s)).map(Into::into),
        })
    }
    pub fn hex(&self, i: usize) -> String {
        let n = self.roles[i];
        if n & 255 == 255 {
            format!("{:06x}", n >> 8)
        } else {
            format!("{n:08x}")
        }
    }
    pub(super) fn write(&self) -> Value {
        let (f, h, k) = self.derived();
        let mut v = json!({"name":self.name,"colors":{"accent":format!("#{:06x}",self.accent)},"accessibleFaint":format!("#{f:06x}"),"neutral":{"hue":h,"chroma":k as f64/10.}});
        for (i, (group, key)) in ROLES.into_iter().enumerate() {
            v["colors"][group][key] = json!(format!("#{}", self.hex(i)));
        }
        if !self.author.is_empty() {
            v["author"] = json!(self.author);
        }
        if let Some(source) = &self.source {
            v["source"] = json!(source);
        }
        if let Some(id) = self.based_on {
            v["basedOn"] = json!(PRESETS[id]);
        }
        if let Some(css) = &self.css {
            v["css"] = json!(css);
        }
        v
    }
}

const ACCENT: &str = "--palette-accent";
fn token((group, key): (&str, &str)) -> String {
    let prefix = match group {
        "backgrounds" => "background-",
        "text" => "text-",
        "borders" => "border-",
        _ => "",
    };
    format!("--palette-{prefix}{key}")
}
impl Custom {
    pub fn rename(&mut self, text: &str) {
        self.name = name(&json!(text));
    }
    pub fn set_hex(&mut self, i: usize, s: &str) -> bool {
        let Some(value) = parse(&format!("#{s}"), true) else {
            return false;
        };
        let Some(slot) = self.roles.get_mut(i) else {
            return false;
        };
        *slot = value;
        self.css = None;
        true
    }
    pub(super) fn export(&self, accent: Option<u32>) -> Value {
        let mut v = self.write();
        v["stellarrTheme"] = json!(1);
        v["accent"] = json!(format!("#{:06x}", accent.unwrap_or(self.accent)));
        v["colors"].as_object_mut().unwrap().remove("accent");
        v.as_object_mut().unwrap().retain(|k, _| {
            matches!(
                k.as_str(),
                "stellarrTheme" | "accent" | "name" | "author" | "source" | "colors"
            )
        });
        v
    }
}
impl Theme {
    /// What the CSS editor opens on: the person's own palette, in use or not,
    /// or else the ready one in use.
    pub fn css(&self) -> String {
        let ready;
        let (palette, accent) = match &self.custom {
            Some(own) => {
                if let Some(source) = &own.css {
                    return source.clone();
                }
                (&**own, self.accent.filter(|_| self.own))
            }
            None => {
                ready = Custom::fork(self.preset);
                (&ready, self.accent)
            }
        };
        let accent = accent.unwrap_or(palette.accent);
        let mut body = format!(":root {{\n  {ACCENT}: #{accent:06x};\n");
        for (i, role) in ROLES.into_iter().enumerate() {
            body.push_str(&format!("  {}: #{};\n", token(role), palette.hex(i)));
        }
        body.push_str("}\n");
        body
    }
    /// One flat `:root` block of the palette's variables as the person's own
    /// palette. What it leaves out is the palette's it was made from. There
    /// is no selector engine, nothing is evaluated and no address is opened.
    pub fn read_css(&self, source: &str, name: &str) -> Result<Custom, Problem> {
        if !fits(source) {
            return Err(Problem::Size);
        }
        let mut clean = String::new();
        let mut rest = source;
        while let Some((before, comment)) = rest.split_once("/*") {
            let Some((_, after)) = comment.split_once("*/") else {
                break;
            };
            clean.push_str(before);
            rest = after;
        }
        clean.push_str(rest);
        let body = (clean.trim().strip_prefix(":root"))
            .and_then(|s| s.trim_start().strip_prefix('{')?.strip_suffix('}'))
            .filter(|s| !s.contains(['{', '}']))
            .ok_or(Problem::Syntax)?;
        let own = self.custom.as_ref().and_then(|c| c.based_on);
        let base = own.unwrap_or(if self.own { 0 } else { self.preset });
        let mut out = Custom::fork(base);
        out.rename(name);
        let tokens = ROLES.map(token);
        let mut any = false;
        for part in body.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            let (key, value) = part.split_once(':').ok_or(Problem::Syntax)?;
            let (key, value) = (key.trim_end(), value.trim_start());
            let named = key.strip_prefix("--").is_some_and(|key| {
                let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-');
                !key.is_empty() && key.bytes().all(plain)
            });
            if !named || value.is_empty() || value.contains('\n') {
                return Err(Problem::Syntax);
            }
            let role = tokens.iter().position(|t| t == key);
            if role.is_none() && key != ACCENT {
                return Err(Problem::Property(key.into()));
            }
            // #rgb and #rgba write each digit once.
            let short = matches!(value.len(), 4 | 5) && value.is_ascii();
            let doubled = match value.strip_prefix('#').filter(|_| short) {
                Some(digits) => {
                    let twice = digits.chars().flat_map(|c| [c, c]);
                    format!("#{}", twice.collect::<String>())
                }
                None => value.to_owned(),
            };
            let colour = parse(&doubled, role.is_some());
            let colour = colour.ok_or_else(|| Problem::Colour(key.into()))?;
            match role {
                Some(i) => out.roles[i] = colour,
                None => out.accent = colour >> 8,
            }
            any = true;
        }
        if !any {
            return Err(Problem::Syntax);
        }
        out.css = Some(source.to_owned());
        Ok(out)
    }
}
#[test]
fn css_is_read_as_on_the_web_and_says_what_is_wrong_with_it() {
    let mine = Custom::fork(3);
    let theme = Theme {
        custom: Some(mine.clone().into()),
        accent: Some(0x123456),
        ..Default::default()
    };
    let css = ":root { /* test */ --palette-border-default: #f003; --palette-accent: #ABC; }";
    let read = theme.read_css(css, "Laguna").unwrap();
    assert_eq!((read.hex(12).as_str(), read.accent), ("ff000033", 0xaabbcc));
    assert_eq!((read.name.as_str(), read.based_on), ("Laguna", Some(3)));
    // Its own comments come back with it, until a colour is changed.
    let mut saved = Theme {
        custom: Some(read.clone().into()),
        own: true,
        ..Default::default()
    };
    assert_eq!(saved.css(), css);
    let mut changed = read;
    assert!(changed.set_hex(0, "010203"));
    saved.custom = Some(changed.into());
    assert!(
        saved
            .css()
            .contains("--palette-background-darkest: #010203;")
    );
    // A palette not in use is written with its own accent.
    assert!(
        theme
            .css()
            .contains(&format!("--palette-accent: #{:06x};", mine.accent))
    );
    assert_eq!(theme.read_css(&theme.css(), "").unwrap().roles, mine.roles);

    let syntax = [
        ":root {}",
        ":root{--palette-info:#fff}body{}",
        ":root{color:#fff}",
        "body{--palette-info:#fff}",
    ];
    for bad in syntax {
        assert_eq!(theme.read_css(bad, ""), Err(Problem::Syntax), "{bad}");
    }
    let property = Problem::Property("--palette-x".into());
    assert_eq!(theme.read_css(":root{--palette-x:red}", ""), Err(property));
    for (key, value) in [
        ("--palette-accent", "#1234"),
        ("--palette-info", "url(https://example.test)"),
        ("--palette-info", "var(--x)"),
        ("--palette-info", "#fff /*"),
    ] {
        let bad = format!(":root{{{key}:{value}}}");
        assert_eq!(theme.read_css(&bad, ""), Err(Problem::Colour(key.into())));
    }
    // The account counts the source as it is written in JSON.
    let long = format!(":root{{--palette-info:#fff;/*{}*/}}", "\n".repeat(2050));
    assert_eq!(theme.read_css(&long, ""), Err(Problem::Size));
}
