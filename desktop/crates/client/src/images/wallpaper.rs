//! Per-account wallpaper data lives in memory only. Do not mix private
//! background images into the thumbnail cache used for public avatars.
use super::{Api, Event, Frame, Output};
use crate::{
    chat_ops::admin::{Account, assets::Picture},
    http::read,
};
use image::ImageReader;
use std::{io::Cursor, sync::Arc};
use tokio::sync::watch;

pub struct Wallpaper {
    layers: Vec<Frame>,
    serial: u64,
}
impl Wallpaper {
    /// A wallpaper of these layers, told apart from every other one made
    /// while the program runs, so a copy kept of its pixels stays its own.
    pub fn new(layers: Vec<Frame>) -> Self {
        static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Self { layers, serial }
    }
    /// The clear picture, then ever more blurred small ones.
    pub fn layers(&self) -> &[Frame] {
        &self.layers
    }
    pub fn serial(&self) -> u64 {
        self.serial
    }
}
impl std::fmt::Debug for Wallpaper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Wallpaper")
    }
}

#[derive(Clone, Default)]
pub(crate) enum Refresh {
    #[default]
    Account,
    Known(Option<String>, bool, bool, crate::attention::Settings),
}
impl Refresh {
    pub(crate) fn account(a: &Account) -> Self {
        Self::Known(
            Picture::Wallpaper.url(a).map(str::to_owned),
            a.preferences
                .get("reducedMotion")
                .copied()
                .unwrap_or_default(),
            a.preferences
                .get("developerMode")
                .copied()
                .unwrap_or_default(),
            a.preferences.alerts.clone(),
        )
    }
}
/// Layer 0 is the clear image. Small prefiltered copies let the slider
/// preview changes without performing a full convolution on the UI thread.
pub(crate) fn decode(data: Vec<u8>) -> Option<Wallpaper> {
    let mut reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let original = reader.decode().ok()?;
    let clear = if original.width() > 1024 || original.height() > 720 {
        original.thumbnail(1024, 720)
    } else {
        original
    };
    let small = clear
        .thumbnail(clear.width().min(384), clear.height().min(270))
        .into_rgba8();
    let frame = |pixels: image::RgbaImage| Frame {
        width: pixels.width(),
        height: pixels.height(),
        rgba: pixels.into_raw(),
        delay_ms: 0,
    };
    let mut layers = vec![frame(clear.into_rgba8())];
    for step in 1..=6 {
        layers.push(frame(image::imageops::fast_blur(
            &small,
            step as f32 * 1.25,
        )));
    }
    Some(Wallpaper::new(layers))
}
async fn load(api: &Api, path: &str) -> Option<Wallpaper> {
    if !super::valid(path) || path.ends_with("/preview") {
        return None;
    }
    let bytes = super::download(api, path, 8 * 1024 * 1024).await?;
    tokio::task::spawn_blocking(move || decode(bytes))
        .await
        .ok()?
}
pub(crate) async fn serve(
    api: Arc<Api>,
    user_id: String,
    mut rx: watch::Receiver<Refresh>,
    out: &Output,
) {
    let mut cached = None;
    while rx.changed().await.is_ok() {
        let mut refresh = rx.borrow_and_update().clone();
        if matches!(refresh, Refresh::Account) {
            let Ok(a) =
                read::<Account>(api.session(api.client.get(format!("{}/api/me", api.origin))))
                    .await
            else {
                continue;
            };
            if a.id != user_id {
                continue;
            }
            refresh = Refresh::account(&a);
            out.emit(Event::Account(Box::new(a))).await;
        }
        let Refresh::Known(path, reduce, developer, alerts) = refresh else {
            continue;
        };
        if rx.has_changed().unwrap_or(true) {
            continue;
        }
        out.emit(Event::Alerts(alerts)).await;
        out.emit(Event::ReducedMotion(reduce)).await;
        out.emit(Event::DeveloperMode(developer)).await;
        if path != cached {
            cached = None;
            out.emit(Event::Wallpaper(None)).await;
            if let Some(path) = path
                && let Some(wall) = load(&api, &path).await
                && !rx.has_changed().unwrap_or(true)
            {
                cached = Some(path);
                out.emit(Event::Wallpaper(Some(wall))).await;
            }
        }
    }
}

#[test]
fn private_layers_are_bounded_and_blurred() {
    let mut data = Cursor::new(Vec::new());
    let image = image::RgbImage::from_fn(1600, 900, |x, y| {
        image::Rgb([if (x + y) % 11 > 5 { 255 } else { 0 }, 0, 0])
    });
    image.write_to(&mut data, image::ImageFormat::Png).unwrap();
    let wall = decode(data.into_inner()).unwrap();
    assert_eq!(wall.layers.len(), 7);
    assert!(wall.layers.iter().map(|f| f.rgba.len()).sum::<usize>() <= 6 * 1024 * 1024);
    assert_ne!(wall.layers[1].rgba, wall.layers[6].rgba);
}

#[test]
fn account_refresh_reads_developer_mode() {
    let account = |preferences: serde_json::Value| -> Account {
        serde_json::from_value(serde_json::json!({
            "id": "a",
            "displayName": "Ada",
            "customStatus": "",
            "bio": "",
            "pronouns": "",
            "preferences": preferences,
        }))
        .unwrap()
    };
    let developer = |a: &Account| match Refresh::account(a) {
        Refresh::Known(_, _, developer, _) => developer,
        Refresh::Account => unreachable!(),
    };
    assert!(developer(&account(
        serde_json::json!({"developerMode": true})
    )));
    assert!(!developer(&account(
        serde_json::json!({"developerMode": "yes"})
    )));
    assert!(!developer(&account(serde_json::json!({}))));
}
