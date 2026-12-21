use super::*;
use data_encoding::BASE64;
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};
/// Room for a palette and an embedded wallpaper.
const LIMIT: u64 = 12 * 1024 * 1024;
pub struct Imported {
    pub custom: Custom,
    /// A picture's bytes, not decoded yet, and how it is shown.
    pub wallpaper: Option<(Arc<[u8]>, Backdrop)>,
}
/// Why a file is not taken, as the web tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Unreadable,
    TooLarge,
    NotOurs,
    /// No complete palette written as colour codes.
    Colours,
}
/// A raster picture as a base64 data address, and nothing else.
fn picture(address: &str) -> Option<Arc<[u8]>> {
    let (kind, data) = address.split_once(";base64,")?;
    if !matches!(
        kind,
        "data:image/png" | "data:image/jpeg" | "data:image/webp"
    ) {
        return None;
    }
    Some(BASE64.decode(data.as_bytes()).ok()?.into())
}
impl Imported {
    pub fn load(path: &Path) -> Result<Self, Refusal> {
        // Asked by name first: opening a pipe would wait for its writer.
        let meta = path.metadata().map_err(|_| Refusal::Unreadable)?;
        if !meta.is_file() {
            return Err(Refusal::Unreadable);
        }
        let file = File::open(path).map_err(|_| Refusal::Unreadable)?;
        if meta.len() > LIMIT {
            return Err(Refusal::TooLarge);
        }
        let mut bytes = Vec::new();
        file.take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Refusal::Unreadable)?;
        if bytes.len() as u64 > LIMIT {
            return Err(Refusal::TooLarge);
        }
        let mut v: Value = serde_json::from_slice(&bytes).map_err(|_| Refusal::NotOurs)?;
        if v["stellarrTheme"] != 1 {
            return Err(Refusal::NotOurs);
        }
        if !v["colors"].is_object() {
            return Err(Refusal::Colours);
        }
        v["colors"]["accent"] = v["accent"].take();
        v["css"] = Value::Null;
        v["basedOn"] = Value::Null;
        let custom = Custom::read(&v).ok_or(Refusal::Colours)?;
        let wallpaper = v["wallpaper"]["image"]
            .as_str()
            .and_then(picture)
            .zip(Backdrop::read(&v["wallpaper"]))
            .map(|(image, shown)| {
                let shown = Backdrop {
                    placeholder: None,
                    ..shown
                };
                (image, shown)
            });
        Ok(Self { custom, wallpaper })
    }
}
impl Theme {
    pub fn export(&self, path: &Path) -> std::io::Result<()> {
        let custom = self
            .selected()
            .cloned()
            .unwrap_or_else(|| Custom::fork(self.preset));
        let data = serde_json::to_string_pretty(&custom.export(self.accent))?;
        let mut f = File::create_new(path)?;
        writeln!(f, "{data}")
    }
}
#[test]
fn file_is_palette_only_and_never_clobbers() {
    let path = std::env::temp_dir().join(format!("{}.stellarr-theme.json", uuid::Uuid::new_v4()));
    let theme = Theme {
        preset: 4,
        accent: Some(0xabcdef),
        high: true,
        ..Default::default()
    };
    theme.export(&path).unwrap();
    assert!(Theme::default().export(&path).is_err());
    let imported = Imported::load(&path).unwrap();
    assert_eq!(imported.custom.name, "Amethyst");
    assert_eq!(imported.custom.accent, 0xabcdef);
    let mut v: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(v.get("contrast").is_none());
    let data = BASE64.encode(b"pixels");
    v["wallpaper"] = json!({"image":format!("data:image/png;base64,{data}"),"shade":37,"blur":8});
    std::fs::write(&path, v.to_string()).unwrap();
    let (picture, shown) = Imported::load(&path).unwrap().wallpaper.unwrap();
    assert_eq!((shown.shade, shown.blur), (37, 8));
    assert_eq!(*picture, *b"pixels");
    v["wallpaper"]["image"] = json!("https://example.test/never-fetch");
    std::fs::write(&path, v.to_string()).unwrap();
    assert!(Imported::load(&path).unwrap().wallpaper.is_none());
    let refused = |path: &Path| Imported::load(path).err().unwrap();
    v["colors"]["text"]["normal"] = json!("url(http://example.test)");
    std::fs::write(&path, v.to_string()).unwrap();
    assert_eq!(refused(&path), Refusal::Colours);
    std::fs::write(&path, r#"{"name":"Laguna"}"#).unwrap();
    assert_eq!(refused(&path), Refusal::NotOurs);
    File::create(&path).unwrap().set_len(LIMIT + 1).unwrap();
    assert_eq!(refused(&path), Refusal::TooLarge);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(refused(&path), Refusal::Unreadable);
}
