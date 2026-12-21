//! A foreground, user-initiated download. Independent of avatar prefetch and
//! the socket worker, with one active decode and at most one waiting request.
use super::*;
use crate::{
    chat_ops,
    http::{read, valid_id},
};
use image::{
    AnimationDecoder, ImageDecoder, ImageFormat,
    codecs::{gif::GifDecoder, webp::WebPDecoder},
};
use serde::Deserialize;

pub(crate) const MAX_FILE: usize = 16 * 1024 * 1024;
const MAX_RGBA: usize = 16 * 1024 * 1024;
const MAX_FRAMES: usize = 96;
const MAX_PIXELS: u64 = 24_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Photo {
    /// An asset path, or a :shortcode: from the selected server.
    pub source: String,
    /// Present only after an explicit Save click. Never a path.
    pub save: Option<(String, [u8; 32])>,
}
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub delay_ms: u32,
}
pub struct Picture {
    pub frames: Vec<Frame>,
    pub poster_only: bool,
}
impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Picture")
            .field("frames", &self.frames.len())
            .finish()
    }
}
#[derive(Debug)]
pub enum PhotoResult {
    Loaded(Picture, [u8; 32]),
    Saved,
    Failed,
}

fn bounds() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    limits
}
fn still(data: &[u8], format: ImageFormat, side: u32) -> Option<Picture> {
    let mut reader = ImageReader::with_format(Cursor::new(data), format);
    reader.limits(bounds());
    let image = reader.decode().ok()?;
    let (w, h) = if side == 768 {
        (1920, 1600)
    } else {
        (side, side)
    };
    let image = if image.width() > w || image.height() > h {
        image.thumbnail(w, h)
    } else {
        image
    }
    .into_rgba8();
    Some(Picture {
        frames: vec![Frame {
            width: image.width(),
            height: image.height(),
            rgba: image.into_raw(),
            delay_ms: 0,
        }],
        poster_only: false,
    })
}
fn animation<'a>(
    mut decoder: impl AnimationDecoder<'a> + ImageDecoder,
    side: u32,
    budget: usize,
) -> Option<Picture> {
    decoder.set_limits(bounds()).ok()?;
    let (w, h) = decoder.dimensions();
    let pixels = u64::from(w) * u64::from(h);
    // Animated codecs need a compositing canvas and can retain the previous
    // disposal frame in addition to the current frame and the scaled copies.
    if pixels > 4_194_304 {
        return None;
    }
    let mut frames = Vec::new();
    let mut bytes = 0;
    for frame in decoder.into_frames() {
        let frame = frame.ok()?;
        if frames.len() >= MAX_FRAMES || pixels * (frames.len() as u64 + 1) > MAX_PIXELS {
            frames.truncate(1);
            return Some(Picture {
                frames,
                poster_only: true,
            });
        }
        let (num, den) = frame.delay().numer_denom_ms();
        let delay_ms = num.checked_div(den)?.clamp(67, 60_000);
        let bitmap = frame.into_buffer();
        if bitmap.dimensions() != (w, h) {
            return None;
        }
        let bitmap = if w.max(h) > side {
            image::DynamicImage::ImageRgba8(bitmap)
                .thumbnail(side, side)
                .into_rgba8()
        } else {
            bitmap
        };
        bytes += bitmap.len();
        if bytes > budget {
            frames.truncate(1);
            return Some(Picture {
                frames,
                poster_only: true,
            });
        }
        frames.push(Frame {
            width: bitmap.width(),
            height: bitmap.height(),
            rgba: bitmap.into_raw(),
            delay_ms,
        });
    }
    (!frames.is_empty()).then_some(Picture {
        frames,
        poster_only: false,
    })
}
pub(crate) fn private_picture(data: &[u8]) -> Option<Picture> {
    if data.len() > MAX_FILE {
        return None;
    }
    picture(data, image::guess_format(data).ok()?)
}

fn picture(data: &[u8], format: ImageFormat) -> Option<Picture> {
    sized(data, format, 768, MAX_RGBA, false)
}
pub(crate) fn gif_picture(data: &[u8], preview: bool, reduce: bool) -> Option<Picture> {
    let (side, budget) = if preview {
        (160, 2 * 1024 * 1024)
    } else {
        (480, MAX_RGBA)
    };
    sized(data, image::guess_format(data).ok()?, side, budget, reduce)
}
fn sized(
    data: &[u8],
    format: ImageFormat,
    side: u32,
    budget: usize,
    reduce: bool,
) -> Option<Picture> {
    let (w, h) = ImageReader::with_format(Cursor::new(data), format)
        .into_dimensions()
        .ok()?;
    if w == 0 || h == 0 || w > 8192 || h > 8192 || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return None;
    }
    if reduce {
        return still(data, format, side);
    }
    match format {
        ImageFormat::Gif => animation(GifDecoder::new(Cursor::new(data)).ok()?, side, budget),
        ImageFormat::WebP => {
            let decoder = WebPDecoder::new(Cursor::new(data)).ok()?;
            if decoder.has_animation() {
                animation(decoder, side, budget)
            } else {
                still(data, format, side)
            }
        }
        ImageFormat::Png | ImageFormat::Jpeg => still(data, format, side),
        _ => None,
    }
}
async fn resolve(api: &Api, source: &str) -> Option<String> {
    if valid(source) && !source.ends_with("/preview") {
        return Some(source.into());
    }
    let code = source.strip_prefix(':')?.strip_suffix(':')?;
    if !(2..=64).contains(&code.len())
        || !code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || !valid_id(&api.server)
    {
        return None;
    }
    #[derive(Deserialize)]
    struct Emoji {
        id: String,
        shortcode: String,
    }
    let list: Vec<Emoji> = read(api.session(api.client.get(format!("{}/api/emoji", api.origin))))
        .await
        .ok()?;
    let item = list
        .iter()
        .find(|e| e.shortcode == source && valid_id(&e.id))?;
    Some(format!(
        "/api/emoji/{}/image?serverId={}",
        item.id, api.server
    ))
}
async fn fetch(api: &Api, photo: &Photo) -> Option<PhotoResult> {
    let path = resolve(api, &photo.source).await?;
    let bytes = super::download(api, &path, MAX_FILE).await?;
    let name = photo.save.clone();
    tokio::task::spawn_blocking(move || {
        let format = image::guess_format(&bytes).ok()?;
        let hash: [u8; 32] = ring::digest::digest(&ring::digest::SHA256, &bytes)
            .as_ref()
            .try_into()
            .ok()?;
        if let Some((name, expected)) = name {
            if hash != expected {
                return None;
            }
            let file = stellarr_cache::Attachment {
                id: String::new(),
                name,
                size: bytes.len() as u64,
                content_type: format.to_mime_type().into(),
                preview_url: None,
                is_voice_message: false,
                ..Default::default()
            };
            chat_ops::save(&std::env::home_dir()?.join("Downloads"), &file, &bytes).ok()?;
            Some(PhotoResult::Saved)
        } else {
            Some(PhotoResult::Loaded(picture(&bytes, format)?, hash))
        }
    })
    .await
    .ok()?
}
pub(crate) async fn serve(
    api: std::sync::Arc<Api>,
    mut requests: mpsc::Receiver<Photo>,
    out: &Output,
) {
    while let Some(photo) = requests.recv().await {
        let result = fetch(&api, &photo).await.unwrap_or(PhotoResult::Failed);
        out.emit(Event::Photo(photo.source, result)).await
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn gif(n: u32) -> Vec<u8> {
        let mut bytes = vec![];
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut bytes);
        for i in 0..n {
            encoder
                .encode_frame(image::Frame::from_parts(
                    image::RgbaImage::from_pixel(40, 24, image::Rgba([i as u8, 4, 50, 255])),
                    0,
                    0,
                    image::Delay::from_numer_denom_ms(if i == 0 { 10 } else { 160 }, 1),
                ))
                .unwrap();
        }
        drop(encoder);
        bytes
    }
    #[test]
    fn gif_respects_delay_and_memory_ceiling() {
        let p = picture(&gif(2), ImageFormat::Gif).unwrap();
        assert_eq!(p.frames.len(), 2);
        assert_eq!(p.frames[0].delay_ms, 67);
        assert_eq!(p.frames[1].delay_ms, 160);
        assert_ne!(p.frames[0].rgba, p.frames[1].rgba);
        let poster = picture(&gif(MAX_FRAMES as u32 + 1), ImageFormat::Gif).unwrap();
        assert!(poster.poster_only);
        assert_eq!(poster.frames.len(), 1);
        assert!(picture(&gif(1)[..10], ImageFormat::Gif).is_none());
    }
}

#[test]
fn webp_renders_distinct_animation_frames() {
    fn chunk(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut bytes = tag.to_vec();
        bytes.extend((data.len() as u32).to_le_bytes());
        bytes.extend(data);
        if data.len() % 2 == 1 {
            bytes.push(0)
        }
        bytes
    }
    let mut webp = b"WEBP".to_vec();
    webp.extend(chunk(b"VP8X", &[2, 0, 0, 0, 7, 0, 0, 7, 0, 0]));
    webp.extend(chunk(b"ANIM", &[0; 6]));
    for byte in [10, 240] {
        let mut frame = vec![0, 0, 0, 0, 0, 0, 7, 0, 0, 7, 0, 0, 100, 0, 0, 2];
        let mut encoded = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            8,
            8,
            image::Rgb([byte, 40, 40]),
        ))
        .write_to(&mut encoded, ImageFormat::WebP)
        .unwrap();
        frame.extend(&encoded.into_inner()[12..]);
        webp.extend(chunk(b"ANMF", &frame));
    }
    let picture = picture(&chunk(b"RIFF", &webp), ImageFormat::WebP).unwrap();
    assert_eq!(picture.frames.len(), 2);
    assert_eq!(picture.frames[1].delay_ms, 100);
    assert_ne!(picture.frames[0].rgba, picture.frames[1].rgba);
}
