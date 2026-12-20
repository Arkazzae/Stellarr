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
    author: String,
    source: Option<String>,
    based_on: Option<usize>,
    css: Option<String>,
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
    pub fn declarations(&self, accent: Option<u32>) -> String {
        if let Some(source) = &self.css {
            return source.clone();
        }
        let mut body = format!(
            ":root {{\n  --palette-accent: #{:06x};\n",
            accent.unwrap_or(self.accent)
        );
        for (i, role) in ROLES.into_iter().enumerate() {
            body.push_str(&format!("  {}: #{};\n", token(role), self.hex(i)));
        }
        body.push_str("}\n");
        body
    }
    /// Only parse a flat :root block. No selector engine, evaluation or URL resolution.
    pub fn from_declarations(&self, source: &str) -> Option<Self> {
        if !fits(source) {
            return None;
        }
        let mut clean = String::new();
        let mut rest = source;
        while let Some((before, comment)) = rest.split_once("/*") {
            clean.push_str(before);
            rest = comment.split_once("*/")?.1;
        }
        clean.push_str(rest);
        let body = clean
            .trim()
            .strip_prefix(":root")?
            .trim_start()
            .strip_prefix('{')?
            .strip_suffix('}')?;
        let mut out = Self::fork(self.based_on.unwrap_or(0));
        out.name = self.name.clone();
        let tokens = ROLES.map(token);
        let mut any = false;
        for declaration in body.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            let (k, v) = declaration.split_once(':')?;
            let key = k.trim_end();
            let mut value = v.trim_start().to_owned();
            if matches!(value.len(), 4 | 5) && value.starts_with('#') && value.is_ascii() {
                value = format!(
                    "#{}",
                    value[1..].chars().flat_map(|c| [c, c]).collect::<String>()
                );
            }
            if key == "--palette-accent" {
                out.accent = parse(&value, false)? >> 8;
            } else {
                out.roles[tokens.iter().position(|t| t == key)?] = parse(&value, true)?;
            }
            any = true;
        }
        out.css = Some(source.to_owned());
        any.then_some(out)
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
#[test]
fn accepts_web_declarations_only() {
    let c = Custom::fork(3);
    let css = ":root { /* test */ --palette-border-default: #f003; --palette-accent: #ABC; }";
    let edited = c.from_declarations(css).unwrap();
    assert_eq!(edited.hex(12), "ff000033");
    assert_eq!(edited.accent, 0xaabbcc);
    assert_eq!(edited.declarations(None), css);
    assert_eq!(
        c.from_declarations(&c.declarations(None)).unwrap().roles,
        c.roles
    );
    for bad in [
        ":root {}",
        ":root{--palette-accent:#1234}",
        ":root{color:#fff}",
        ":root{--palette-info:url(https://example.test)}",
        ":root{--palette-info:#fff}body{}",
        ":root{--palette-info:var(--x)}",
        &format!(":root{{--palette-info:#fff;/*{}*/}}", "\n".repeat(2050)),
    ] {
        assert!(c.from_declarations(bad).is_none());
    }
}
