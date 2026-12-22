//! Asset requests stay on the selected server. Scope the queue and cache to one login/server.
mod banner;
pub mod crop;
pub mod emoji;
pub use banner::{Scene, default_banner, default_scene};
pub mod film;
pub(crate) mod gallery;
pub(crate) mod measured;
pub mod placeholder;
pub(crate) mod stills;
pub(crate) mod wallpaper;
use super::{Event, Output, http::Api};
pub use film::{Film, Reel};
pub use gallery::{Frame, Photo, PhotoResult, Picture, Want};
use image::{ImageReader, Limits};
use std::{collections::VecDeque, io::Cursor};
pub use stills::Wants;
use tokio::sync::mpsc;
pub use wallpaper::{Wall, Wallpaper};

const LIMIT: usize = 4 * 1024 * 1024;
/// The size an image is decoded to, for where it is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fit {
    Avatar,
    Preview,
    /// A profile banner spans a whole card, so it keeps a card's width.
    Banner,
    /// A video's first picture fills the clip's card, and in full screen
    /// the window until the video's own pictures arrive.
    Poster,
}
type Request = (String, Fit);
pub(super) type Sender = mpsc::Sender<Request>;

pub fn valid(path: &str) -> bool {
    path.strip_prefix("/assets/")
        .map(|s| {
            s.strip_suffix("/preview")
                .or_else(|| s.strip_suffix("/poster"))
                .unwrap_or(s)
        })
        .is_some_and(|id| {
            !id.is_empty()
                && id.len() <= 128
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
        || activity_art(path).is_some()
}
/// Which picture of an activity package a path asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Art {
    Icon,
    Cover,
}
/// An activity's icon or cover, exactly as the activity list names it:
/// `/api/activities/{personal or channel}/art/{install}/{SHA-256}/{kind}`.
pub fn activity_art(path: &str) -> Option<Art> {
    let id = |s: &str| {
        s.len() == 36
            && s.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    b == b'-'
                } else {
                    b.is_ascii_hexdigit()
                }
            })
    };
    let mut parts = path.strip_prefix("/api/activities/")?.split('/');
    let [place, art, install, digest, kind] = std::array::from_fn(|_| parts.next());
    let (place, install, digest) = (place?, install?, digest?);
    if parts.next().is_some()
        || art != Some("art")
        || !(place == "personal" || id(place))
        || !id(install)
        || digest.len() != 64
        || !digest.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    match kind? {
        "icon" => Some(Art::Icon),
        "cover" => Some(Art::Cover),
        _ => None,
    }
}
pub(super) fn queue(tx: &Sender, url: &str, avatar: bool) {
    send(tx, url, if avatar { Fit::Avatar } else { Fit::Preview })
}
/// Asks for a profile banner at the width the settings card shows it.
pub(super) fn queue_banner(tx: &Sender, url: &str) {
    send(tx, url, Fit::Banner)
}
/// Asks for a video's poster at the size its card can show.
pub(super) fn queue_poster(tx: &Sender, url: &str) {
    send(tx, url, Fit::Poster)
}
fn send(tx: &Sender, url: &str, fit: Fit) {
    if valid(url) {
        let _ = tx.try_send((url.into(), fit));
    }
}
async fn load(api: &Api, path: &str, fit: Fit) -> Option<Event> {
    let data = download(api, path, LIMIT).await?;
    let url = path.to_string();
    tokio::task::spawn_blocking(move || decode(url, data, fit))
        .await
        .ok()?
}
pub(crate) async fn download(api: &Api, path: &str, limit: usize) -> Option<Vec<u8>> {
    let request =
        api.client
            .get(format!("{}{path}", api.origin))
            .timeout(std::time::Duration::from_secs(if limit > LIMIT {
                90
            } else {
                15
            }));
    let mut response = api.session(request).send().await.ok()?;
    if !response.status().is_success()
        || response.content_length().is_some_and(|n| n > limit as u64)
    {
        return None;
    }
    let mut data = Vec::new();
    while let Some(bytes) = response.chunk().await.ok()? {
        if data.len() + bytes.len() > limit {
            return None;
        }
        data.extend_from_slice(&bytes);
    }
    Some(data)
}
fn decode(url: String, data: Vec<u8>, fit: Fit) -> Option<Event> {
    let mut reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(48 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let bitmap = match fit {
        Fit::Avatar => image.resize_to_fill(64, 64, image::imageops::FilterType::Triangle),
        // Square, as the marks and the cards crop it.
        Fit::Preview if activity_art(&url) == Some(Art::Icon) => {
            image.resize_to_fill(192, 192, image::imageops::FilterType::Triangle)
        }
        Fit::Preview => image.thumbnail(384, 256),
        // The widest card column is under 1024 px, so a wide banner is
        // only ever cropped and scaled down to fill it, never stretched.
        Fit::Banner if image.width() > 1024 || image.height() > 1024 => {
            image.resize(1024, 1024, image::imageops::FilterType::Triangle)
        }
        Fit::Banner => image,
        Fit::Poster => image.thumbnail(840, 840),
    }
    .into_rgba8();
    Some(Event::Image(
        url,
        bitmap.width(),
        bitmap.height(),
        bitmap.into_raw(),
    ))
}

/// Whether an image already decoded for `had` serves a request for `fit`.
/// A banner replaces a preview of the same path, which then stays large.
fn covers(had: Fit, fit: Fit) -> bool {
    had == fit || had == Fit::Banner && fit == Fit::Preview
}
pub(super) async fn serve(api: Api, mut rx: mpsc::Receiver<Request>, out: &Output) {
    let mut seen: VecDeque<Request> = VecDeque::new();
    while let Some((path, fit)) = rx.recv().await {
        if seen.iter().any(|(p, had)| *p == path && covers(*had, fit)) {
            continue;
        }
        if seen.len() >= 512 {
            seen.pop_front();
        }
        if let Some(event) = load(&api, &path, fit).await {
            seen.retain(|(p, _)| *p != path);
            seen.push_back((path, fit));
            out.emit(event).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_local_assets() {
        assert!(valid("/assets/04ac-45/preview"));
        assert!(valid("/assets/04ac-45/poster"));
        for path in [
            "https://other.invalid",
            "/assets/../api",
            "/assets/",
            "/assets/%2e",
            "/assets/x?y",
            "//assets/x",
            "/assets/x/poster/preview",
            "/assets//poster",
        ] {
            assert!(!valid(path))
        }
    }
    #[test]
    fn only_activity_art_as_listed() {
        let install = "4f1b2a9e-3c8d-4b7a-9e2f-1a2b3c4d5e6f";
        let digest = "c".repeat(64);
        let art = |place: &str, kind: &str| {
            activity_art(&format!(
                "/api/activities/{place}/art/{install}/{digest}/{kind}"
            ))
        };
        assert_eq!(art("personal", "icon"), Some(Art::Icon));
        assert_eq!(art(install, "cover"), Some(Art::Cover));
        assert!(valid(&format!(
            "/api/activities/personal/art/{install}/{digest}/icon"
        )));
        for path in [
            format!("/api/activities/personal/art/{install}/{digest}/manifest"),
            format!("/api/activities/personal/files/{install}/{digest}/icon"),
            format!("/api/activities/other/art/{install}/{digest}/icon"),
            format!(
                "/api/activities/personal/art/{install}/{}/icon",
                "c".repeat(63)
            ),
            format!("/api/activities/personal/art/{install}/{digest}/icon/x"),
            format!("/api/activities/personal/art/../{digest}/icon"),
            format!("/api/activities/personal/art/{install}/{digest}/icon?x"),
            format!("https://other.invalid/api/activities/personal/art/{install}/{digest}/icon"),
        ] {
            assert!(!valid(&path), "{path}");
        }
    }
    #[test]
    fn activity_icons_are_square() {
        let mut data = Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(400, 100)
            .write_to(&mut data, image::ImageFormat::Png)
            .unwrap();
        let path = format!(
            "/api/activities/personal/art/{}/{}/icon",
            "4f1b2a9e-3c8d-4b7a-9e2f-1a2b3c4d5e6f",
            "c".repeat(64)
        );
        assert!(matches!(
            decode(
                path.replace("/icon", "/cover"),
                data.get_ref().clone(),
                Fit::Preview
            ),
            Some(Event::Image(_, 384, 96, _))
        ));
        assert!(matches!(
            decode(path, data.into_inner(), Fit::Preview),
            Some(Event::Image(_, 192, 192, _))
        ));
    }
    #[test]
    fn avatar_pixels() {
        let mut data = Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(32, 16)
            .write_to(&mut data, image::ImageFormat::Png)
            .unwrap();
        assert!(matches!(
            decode(String::new(), data.into_inner(), Fit::Avatar),
            Some(Event::Image(_, 64, 64, _))
        ));
        assert!(decode(String::new(), vec![0; 128], Fit::Preview).is_none());
    }
    #[test]
    fn banners_keep_a_card_width_and_replace_previews() {
        let mut data = Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(1600, 440)
            .write_to(&mut data, image::ImageFormat::Png)
            .unwrap();
        let data = data.into_inner();
        assert!(matches!(
            decode(String::new(), data.clone(), Fit::Banner),
            Some(Event::Image(_, 1024, 281 | 282, _))
        ));
        assert!(matches!(
            decode(String::new(), data, Fit::Preview),
            Some(Event::Image(_, 384, 105 | 106, _))
        ));
        assert!(covers(Fit::Banner, Fit::Preview));
        assert!(!covers(Fit::Preview, Fit::Banner));
        assert!(!covers(Fit::Avatar, Fit::Preview));
    }
}
