//! Asset requests stay on the selected server. Scope the queue and cache to one login/server.
mod banner;
pub mod emoji;
pub use banner::default_banner;
pub(crate) mod gallery;
pub(crate) mod wallpaper;
use super::{Event, Output, http::Api};
pub use gallery::{Frame, Photo, PhotoResult, Picture};
use image::{ImageReader, Limits};
use std::{collections::VecDeque, io::Cursor};
use tokio::sync::mpsc;
pub use wallpaper::Wallpaper;

const LIMIT: usize = 4 * 1024 * 1024;
type Request = (String, bool);
pub(super) type Sender = mpsc::Sender<Request>;

pub fn valid(path: &str) -> bool {
    path.strip_prefix("/assets/")
        .map(|s| s.strip_suffix("/preview").unwrap_or(s))
        .is_some_and(|id| {
            !id.is_empty()
                && id.len() <= 128
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
}
pub(super) fn queue(tx: &Sender, url: &str, avatar: bool) {
    if valid(url) {
        let _ = tx.try_send((url.into(), avatar));
    }
}
async fn load(api: &Api, path: &str, avatar: bool) -> Option<Event> {
    let data = download(api, path, LIMIT).await?;
    let url = path.to_string();
    tokio::task::spawn_blocking(move || decode(url, data, avatar))
        .await
        .ok()?
}
async fn download(api: &Api, path: &str, limit: usize) -> Option<Vec<u8>> {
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
fn decode(url: String, data: Vec<u8>, avatar: bool) -> Option<Event> {
    let mut reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(48 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let bitmap = if avatar {
        image.resize_to_fill(64, 64, image::imageops::FilterType::Triangle)
    } else {
        image.thumbnail(384, 256)
    }
    .into_rgba8();
    Some(Event::Image(
        url,
        bitmap.width(),
        bitmap.height(),
        bitmap.into_raw(),
    ))
}

pub(super) async fn serve(api: Api, mut rx: mpsc::Receiver<Request>, out: &Output) {
    let mut seen: VecDeque<String> = VecDeque::new();
    while let Some((path, avatar)) = rx.recv().await {
        if seen.contains(&path) {
            continue;
        }
        if seen.len() >= 512 {
            seen.pop_front();
        }
        if let Some(event) = load(&api, &path, avatar).await {
            seen.push_back(path);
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
        for path in [
            "https://other.invalid",
            "/assets/../api",
            "/assets/",
            "/assets/%2e",
            "/assets/x?y",
            "//assets/x",
        ] {
            assert!(!valid(path))
        }
    }
    #[test]
    fn avatar_pixels() {
        let mut data = Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(32, 16)
            .write_to(&mut data, image::ImageFormat::Png)
            .unwrap();
        assert!(matches!(
            decode(String::new(), data.into_inner(), true),
            Some(Event::Image(_, 64, 64, _))
        ));
        assert!(decode(String::new(), vec![0; 128], false).is_none());
    }
}
