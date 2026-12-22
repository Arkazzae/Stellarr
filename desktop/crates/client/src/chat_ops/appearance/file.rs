use super::*;
use data_encoding::BASE64;
use std::{fs::File, io::Read, path::Path};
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
pub(super) fn picture(address: &str) -> Option<Arc<[u8]>> {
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
/// What kind of picture this is, among those a file may carry.
fn kind(picture: &[u8]) -> Option<&'static str> {
    use image::ImageFormat::*;
    match image::guess_format(picture).ok()? {
        Png => Some("image/png"),
        Jpeg => Some("image/jpeg"),
        WebP => Some("image/webp"),
        _ => None,
    }
}
impl Theme {
    /// The palette and the accent in use as a file, with the account's
    /// picture and how it is shown where one is given. Says whether the
    /// picture is in it. Whoever chose the place agreed to what it replaces.
    pub fn export(&self, path: &Path, picture: Option<&[u8]>) -> std::io::Result<bool> {
        let custom = self
            .selected()
            .cloned()
            .unwrap_or_else(|| Custom::fork(self.preset));
        let mut file = custom.export(self.accent);
        let picture = picture
            .and_then(|data| Some((kind(data)?, data)))
            .zip(self.wallpaper.as_ref());
        if let Some(((kind, data), shown)) = &picture {
            let image = format!("data:{kind};base64,{}", BASE64.encode(data));
            file["wallpaper"] = json!({"image": image, "shade": shown.shade, "blur": shown.blur});
        }
        std::fs::write(path, serde_json::to_string_pretty(&file)? + "\n")?;
        Ok(picture.is_some())
    }
    /// The palette's name without what a file system does not take.
    pub fn file_name(&self, untitled: &str) -> String {
        let name = match self.selected() {
            Some(own) => own.name.clone(),
            None => Custom::fork(self.preset).name,
        };
        let taken = |c: &char| !c.is_control() && !r#"\/:*?"<>|"#.contains(*c);
        let kept: String = name.chars().filter(taken).collect();
        let words = kept.split_whitespace().collect::<Vec<_>>().join(" ");
        let safe = match words.trim_start_matches('.') {
            "" => untitled,
            safe => safe,
        };
        format!("{safe}.stellarr-theme.json")
    }
}
#[test]
fn a_file_carries_the_palette_and_the_picture_and_nothing_else() {
    let path = std::env::temp_dir().join(format!("{}.stellarr-theme.json", uuid::Uuid::new_v4()));
    let theme = Theme {
        preset: 4,
        accent: Some(0xabcdef),
        high: true,
        ..Default::default()
    };
    assert!(!theme.export(&path, None).unwrap());
    let imported = Imported::load(&path).unwrap();
    assert_eq!(imported.custom.name, "Amethyst");
    assert_eq!(imported.custom.accent, 0xabcdef);
    assert!(imported.wallpaper.is_none());
    // A picture that a file cannot carry stays out, and so does one that the
    // theme does not show.
    let png: &[u8] = b"\x89PNG\r\n\x1a\npixels";
    assert!(!theme.export(&path, Some(png)).unwrap());
    let shown = Theme {
        wallpaper: Some(Backdrop {
            shade: 37,
            blur: 8,
            placeholder: Some("dot".into()),
        }),
        ..theme
    };
    assert!(!shown.export(&path, Some(&b"GIF89a"[..])).unwrap());
    // Written again over the same file.
    assert!(shown.export(&path, Some(png)).unwrap());
    let mut v: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(v.get("contrast").is_none() && v["wallpaper"].get("placeholder").is_none());
    let (picture, how) = Imported::load(&path).unwrap().wallpaper.unwrap();
    assert_eq!((how.shade, how.blur), (37, 8));
    assert_eq!(*picture, *png);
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
#[test]
fn a_file_is_named_after_the_palette() {
    let named = |name: &str| {
        let mut own = Custom::fork(0);
        own.rename(name);
        let theme = Theme {
            own: true,
            custom: Some(own.into()),
            ..Default::default()
        };
        theme.file_name("Własny motyw")
    };
    assert_eq!(named("..Noc: 1/2  *a*"), "Noc 12 a.stellarr-theme.json");
    assert_eq!(named("?"), "Własny motyw.stellarr-theme.json");
    assert_eq!(
        Theme::default().file_name(""),
        "Midnight.stellarr-theme.json"
    );
}
