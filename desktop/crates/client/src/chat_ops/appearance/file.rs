use super::*;
use crate::images::Wallpaper;
use data_encoding::BASE64;
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};
const LIMIT: u64 = 12 * 1024 * 1024;
pub struct Imported {
    pub custom: Custom,
    pub wallpaper: Option<(Wallpaper, Backdrop)>,
}
impl Imported {
    pub fn load(path: &Path) -> Option<Self> {
        if !path.metadata().ok()?.is_file() {
            return None;
        }
        let file = File::open(path).ok()?;
        if file.metadata().ok()?.len() > LIMIT {
            return None;
        }
        let mut bytes = Vec::new();
        file.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > LIMIT {
            return None;
        }
        let mut v: Value = serde_json::from_slice(&bytes).ok()?;
        if v["stellarrTheme"] != 1 || !v["colors"].is_object() {
            return None;
        }
        v["colors"]["accent"] = v["accent"].take();
        v["css"] = Value::Null;
        v["basedOn"] = Value::Null;
        let custom = Custom::read(&v)?;
        let wallpaper = v["wallpaper"]["image"].as_str().and_then(|s| {
            let (mime, data) = s.split_once(";base64,")?;
            if !matches!(
                mime,
                "data:image/png" | "data:image/jpeg" | "data:image/webp"
            ) {
                return None;
            }
            let raw = BASE64.decode(data.as_bytes()).ok()?;
            if raw.len() > 8 * 1024 * 1024 {
                return None;
            }
            let format = image::guess_format(&raw).ok()?;
            if format.to_mime_type() != mime.trim_start_matches("data:") {
                return None;
            }
            Some((
                crate::images::wallpaper::decode(raw)?,
                Theme::parse(&v).wallpaper,
            ))
        });
        Some(Self { custom, wallpaper })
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
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(4, 3)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let data = BASE64.encode(png.get_ref());
    v["wallpaper"] = json!({"image":format!("data:image/png;base64,{data}"),"shade":37,"blur":8});
    std::fs::write(&path, v.to_string()).unwrap();
    let (wall, settings) = Imported::load(&path).unwrap().wallpaper.unwrap();
    assert_eq!(settings, Backdrop { shade: 37, blur: 8 });
    assert_eq!(wall.layers()[0].width, 4);
    v["wallpaper"]["image"] = json!("https://example.test/never-fetch");
    std::fs::write(&path, v.to_string()).unwrap();
    assert!(Imported::load(&path).unwrap().wallpaper.is_none());
    v["colors"]["text"]["normal"] = json!("url(http://example.test)");
    std::fs::write(&path, v.to_string()).unwrap();
    assert!(Imported::load(&path).is_none());
    File::create(&path).unwrap().set_len(LIMIT + 1).unwrap();
    assert!(Imported::load(&path).is_none());
    std::fs::remove_file(path).unwrap();
}
