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
