//! A foreground, user-initiated download. Independent of avatar prefetch and
//! the socket worker, with one active decode and at most one waiting request.
use super::*;
use crate::http::{read, valid_id};
use image::{
    AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat,
    codecs::{gif::GifDecoder, webp::WebPDecoder},
    imageops::FilterType,
    metadata::Orientation,
};
use serde::Deserialize;

pub(crate) const MAX_FILE: usize = 16 * 1024 * 1024;
const MAX_RGBA: usize = 16 * 1024 * 1024;
const MAX_FRAMES: usize = 96;
const MAX_PIXELS: u64 = 24_000_000;
/// The longer side of an animation in the viewer.
const VIEWED: u32 = 768;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Photo {
    /// An asset path, a :shortcode: from the selected server, or a GIF's
    /// address at its provider.
    pub source: String,
    pub want: Want,
}
/// What a picture is fetched for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Want {
    #[default]
    Show,
    /// Only after an explicit press: into the downloads under this name,
    /// never a path. The file must still be the one on show, if one was.
    Save(String, Option<[u8; 32]>),
    /// For the clipboard, at its whole size.
    Copy,
}
#[derive(Clone, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub delay_ms: u32,
}
impl std::fmt::Debug for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Frame({}x{})", self.width, self.height)
    }
}
#[derive(Default)]
pub struct Picture {
    pub frames: Vec<Frame>,
    pub poster_only: bool,
    /// The file's own size, upright: its frames may be smaller copies.
    pub whole: (u32, u32),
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
    /// For the clipboard.
    Copy(Frame),
    /// What was asked for did not come.
    Failed(Want),
}

fn bounds() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    limits
}
/// The decoded file and how a camera says it was held, still to be applied:
/// a browser turns such pictures by itself.
pub(super) fn open(
    data: &[u8],
    format: ImageFormat,
    limits: Limits,
) -> Option<(DynamicImage, Orientation)> {
    let mut reader = ImageReader::with_format(Cursor::new(data), format);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let held = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    Some((DynamicImage::from_decoder(decoder).ok()?, held))
}
pub(super) fn on_its_side(held: Orientation) -> bool {
    matches!(
        held,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    )
}
fn still(data: &[u8], format: ImageFormat, side: u32) -> Option<Picture> {
    let (mut image, held) = open(data, format, bounds())?;
    let whole = upright(&image, held);
    // The surface takes no picture over 2048 px.
    let side = if side == VIEWED { 2048 } else { side };
    if image.width() > side || image.height() > side {
        image = image.thumbnail(side, side);
    }
    image.apply_orientation(held);
    Some(alone(image, whole))
}
/// The size of the picture once it is turned as it was held.
fn upright(image: &DynamicImage, held: Orientation) -> (u32, u32) {
    let (w, h) = (image.width(), image.height());
    if on_its_side(held) { (h, w) } else { (w, h) }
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
                whole: (w, h),
            });
        }
        let (num, den) = frame.delay().numer_denom_ms();
        let delay_ms = num.checked_div(den)?.clamp(67, 60_000);
        let bitmap = frame.into_buffer();
        if bitmap.dimensions() != (w, h) {
            return None;
        }
        let bitmap = if w.max(h) > side {
            DynamicImage::ImageRgba8(bitmap)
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
                whole: (w, h),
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
        whole: (w, h),
    })
}
pub(crate) fn private_picture(data: &[u8]) -> Option<Picture> {
    if data.len() > MAX_FILE {
        return None;
    }
    picture(data, image::guess_format(data).ok()?)
}

/// A picture as its message shows it: at most 400 by 300 px, and a tile of
/// a gallery 136 px square, each at two device pixels for one.
pub(crate) fn message_picture(data: &[u8]) -> Option<Picture> {
    let format = image::guess_format(data).ok()?;
    let moves = match format {
        ImageFormat::Gif => true,
        ImageFormat::WebP => WebPDecoder::new(Cursor::new(data)).ok()?.has_animation(),
        _ => false,
    };
    if moves
        && let Some(picture) = sized(data, format, 480, MAX_RGBA, false)
        && picture.frames.len() > 1
    {
        return Some(picture);
    }
    fitted(data, format)
}
fn fitted(data: &[u8], format: ImageFormat) -> Option<Picture> {
    let (w, h) = ImageReader::with_format(Cursor::new(data), format)
        .into_dimensions()
        .ok()?;
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return None;
    }
    let (mut image, held) = open(data, format, bounds())?;
    let whole = upright(&image, held);
    let (w, h) = (f64::from(image.width()), f64::from(image.height()));
    let (most_w, most_h) = if on_its_side(held) {
        (600., 800.)
    } else {
        (800., 600.)
    };
    let scale = (most_w / w)
        .min(most_h / h)
        .max(272. / w.min(h))
        .min(2048. / w.max(h));
    if scale < 1. {
        let side = |v: f64| ((v * scale).round() as u32).max(1);
        image = image.resize_exact(side(w), side(h), FilterType::Triangle);
    }
    image.apply_orientation(held);
    Some(alone(image, whole))
}
fn alone(image: DynamicImage, whole: (u32, u32)) -> Picture {
    Picture {
        frames: vec![frame(image)],
        poster_only: false,
        whole,
    }
}
fn frame(image: DynamicImage) -> Frame {
    let image = image.into_rgba8();
    Frame {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
        delay_ms: 0,
    }
}
fn picture(data: &[u8], format: ImageFormat) -> Option<Picture> {
    sized(data, format, VIEWED, MAX_RGBA, false)
}
/// The picture upright at its whole size, a moving one's first frame.
fn full(data: &[u8], format: ImageFormat) -> Option<Frame> {
    let (mut image, held) = open(data, format, bounds())?;
    if u64::from(image.width()) * u64::from(image.height()) > MAX_PIXELS {
        return None;
    }
    image.apply_orientation(held);
    Some(frame(image))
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
    if valid(source) && !source.ends_with("/preview") || crate::gifs::hosted(source) {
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
    let bytes = if photo.source.starts_with("https://") {
        crate::gifs::file(&photo.source).await?
    } else {
        let path = resolve(api, &photo.source).await?;
        super::download(api, &path, MAX_FILE).await?
    };
    let want = photo.want.clone();
    tokio::task::spawn_blocking(move || {
        let format = image::guess_format(&bytes).ok()?;
        let hash: [u8; 32] = ring::digest::digest(&ring::digest::SHA256, &bytes)
            .as_ref()
            .try_into()
            .ok()?;
        Some(match want {
            Want::Show => PhotoResult::Loaded(picture(&bytes, format)?, hash),
            Want::Copy => PhotoResult::Copy(full(&bytes, format)?),
            Want::Save(mut name, shown) => {
                if shown.is_some_and(|shown| shown != hash) {
                    return None;
                }
                // A GIF is named by what it shows.
                if ImageFormat::from_path(&name).is_err()
                    && let Some(kind) = format.extensions_str().first()
                {
                    name = format!("{name}.{kind}");
                }
                let dir = crate::system::downloads()?;
                stellarr_downloads::save(&dir, &name, format.to_mime_type(), &bytes).ok()?;
                PhotoResult::Saved
            }
        })
    })
    .await
    .ok()?
}
pub(crate) async fn serve(
    api: std::sync::Arc<Api>,
    mut requests: mpsc::Receiver<Photo>,
    out: &Output,
) {
    let mut waiting = VecDeque::new();
    loop {
        let photo = match waiting.pop_front() {
            Some(photo) => photo,
            None => match requests.recv().await {
                Some(photo) => photo,
                None => return,
            },
        };
        if let Some(result) = one(&api, &photo, &mut requests, &mut waiting).await {
            out.emit(Event::Photo(photo.source, result)).await
        }
    }
}
/// Fetches `photo`; None once the viewer has stepped on to another picture
/// and nobody waits for this one.
async fn one(
    api: &Api,
    photo: &Photo,
    requests: &mut mpsc::Receiver<Photo>,
    waiting: &mut VecDeque<Photo>,
) -> Option<PhotoResult> {
    let show = |p: &Photo| p.want == Want::Show;
    let passed = |waiting: &VecDeque<Photo>| show(photo) && waiting.iter().any(show);
    let fetched = fetch(api, photo);
    tokio::pin!(fetched);
    loop {
        if passed(waiting) {
            return None;
        }
        tokio::select! {
            result = &mut fetched => {
                return Some(result.unwrap_or_else(|| PhotoResult::Failed(photo.want.clone())));
            }
            Some(next) = requests.recv() => waiting.push_back(next),
        }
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
    #[test]
    fn message_pictures_fit_their_place_and_stand_upright() {
        use image::ImageEncoder;
        // Red over blue, with the way the camera was held.
        let jpeg = |w: u32, h: u32, held: u8| {
            let mut bytes = vec![];
            let mut encoder = image::codecs::jpeg::JpegEncoder::new(&mut bytes);
            let mut exif = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
            exif.extend([held, 0, 0, 0, 0, 0, 0, 0]);
            encoder.set_exif_metadata(exif).unwrap();
            let image = image::RgbImage::from_fn(w, h, |_, y| {
                image::Rgb(if y < h / 2 { [250, 0, 0] } else { [0, 0, 250] })
            });
            encoder.encode_image(&image).unwrap();
            bytes
        };
        let shown = |data: &[u8]| {
            let mut p = message_picture(data).unwrap();
            let f = p.frames.remove(0);
            ((f.width, f.height), f.rgba)
        };
        assert_eq!(shown(&jpeg(1600, 900, 1)).0, (800, 450));
        // A small one is not made larger, and a strip keeps enough across
        // for a gallery's square.
        assert_eq!(shown(&jpeg(40, 30, 1)).0, (40, 30));
        assert_eq!(shown(&jpeg(400, 3000, 1)).0, (272, 2040));
        assert_eq!(shown(&jpeg(100, 4096, 1)).0, (50, 2048));
        // Held on its side: the top of the file is the right of the picture.
        let ((w, h), rgba) = shown(&jpeg(1600, 1200, 6));
        assert_eq!((w, h), (450, 600));
        let at = |x: u32| rgba[((h / 2 * w + x) * 4) as usize];
        assert!(at(20) < 60 && at(w - 20) > 200, "{} {}", at(20), at(w - 20));
        // Its own size is told upright, whatever it was reduced to.
        assert_eq!(
            message_picture(&jpeg(1600, 1200, 6)).unwrap().whole,
            (1200, 1600)
        );
        let copied = full(&jpeg(1600, 1200, 6), ImageFormat::Jpeg).unwrap();
        assert_eq!((copied.width, copied.height), (1200, 1600));
        // A moving one keeps its frames.
        assert_eq!(message_picture(&gif(3)).unwrap().frames.len(), 3);
        assert_eq!(message_picture(&gif(1)).unwrap().frames.len(), 1);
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
