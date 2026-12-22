//! Per-account wallpaper data lives in memory only. Do not mix private
//! background images into the thumbnail cache used for public avatars.
use super::{Api, Event, Output, placeholder};
use crate::{
    chat_ops::admin::{Account, assets::Picture as Kind},
    http::read,
    voice::Picture,
};
use image::{DynamicImage, ImageReader, RgbaImage, imageops};
use std::{io::Cursor, sync::Arc};
use tokio::sync::watch;

/// The longer side a wallpaper is kept at, as the web sends it.
const EDGE: u32 = 2560;

/// What the account has to lie behind the app.
#[derive(Debug, Default)]
pub enum Wall {
    /// Not known yet, or on its way: the theme's stand-in holds its place.
    #[default]
    Awaited,
    None,
    Here(Wallpaper),
}

/// A picture to lie behind the app. An opaque one is kept as video is, in
/// three eighths of the memory its pixels would take. A clone shares them.
#[derive(Clone)]
pub struct Wallpaper {
    size: (u32, u32),
    pixels: Pixels,
}
#[derive(Clone)]
enum Pixels {
    /// The picture, then halved again and again: a wide blur is made of a
    /// small copy.
    Solid(Vec<Picture>),
    /// See-through parts show what it lies on, which is the theme's.
    Clear(Arc<RgbaImage>),
}
impl Wallpaper {
    /// Straight RGBA, `width` by `height`.
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        let image = RgbaImage::from_raw(width, height, rgba)?;
        let pixels = if image.pixels().any(|p| p[3] < 255) {
            Pixels::Clear(Arc::new(image))
        } else {
            Pixels::Solid(halves(&image)?)
        };
        Some(Self {
            size: (width, height),
            pixels,
        })
    }
    /// The picture a theme's stand-in describes, for a blur of its own: it
    /// is drawn over the whole window, so its few pixels are spread first.
    pub fn stand_in(text: &str) -> Option<Self> {
        let small = placeholder::decode(text)?;
        let (w, h) = (4 * small.width, 4 * small.height);
        let small = RgbaImage::from_raw(small.width, small.height, small.rgba)?;
        let spread = imageops::resize(&small, w, h, imageops::FilterType::CatmullRom);
        Self::new(w, h, spread.into_raw())
    }
    pub fn size(&self) -> (u32, u32) {
        self.size
    }
    /// Whether what it lies on shows through parts of it.
    pub fn clear(&self) -> bool {
        matches!(self.pixels, Pixels::Clear(_))
    }
    /// The picture as it is drawn: on `ground`, which only see-through
    /// parts let through, and blurred by `sigma` of its own pixels, the
    /// standard deviation CSS counts in. A copy made for it belongs to
    /// `stream`.
    pub fn shown(&self, ground: [u8; 3], sigma: f32, stream: u64) -> Option<Picture> {
        let laid;
        let levels = match &self.pixels {
            Pixels::Solid(levels) => levels,
            Pixels::Clear(image) => {
                laid = halves(&on(image, ground))?;
                &laid
            }
        };
        if sigma <= 0. {
            return levels.first().cloned();
        }
        let (level, sigma) = level(levels, sigma);
        let from = levels.get(level)?;
        let (w, h) = (from.width(), from.height());
        let mut data = Vec::with_capacity(Picture::size(w, h));
        let [y, u, v] = from.planes();
        blur(y, w as usize, sigma, &mut data);
        for plane in [u, v] {
            blur(plane, w.div_ceil(2) as usize, sigma / 2., &mut data);
        }
        Picture::new(w, h, data, stream)
    }
}
impl std::fmt::Debug for Wallpaper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Wallpaper")
    }
}

fn on(image: &RgbaImage, ground: [u8; 3]) -> RgbaImage {
    let mut image = image.clone();
    for p in image.pixels_mut() {
        let a = u32::from(p[3]);
        for (c, g) in p.0.iter_mut().zip(ground) {
            *c = ((u32::from(*c) * a + u32::from(g) * (255 - a) + 127) / 255) as u8;
        }
    }
    image
}
/// `image`, then ever smaller, until nothing is left to blur in it.
fn halves(image: &RgbaImage) -> Option<Vec<Picture>> {
    let (w, h) = image.dimensions();
    let mut levels = vec![Picture::from_rgba(w, h, image, Picture::stream_id())?];
    while let Some(p) = levels.last()
        && p.width().max(p.height()) > 64
    {
        levels.push(half(p)?);
    }
    Some(levels)
}
/// Each pixel the mean of four.
fn half(p: &Picture) -> Option<Picture> {
    let (w, h) = (p.width().div_ceil(2), p.height().div_ceil(2));
    let mut data = Vec::with_capacity(Picture::size(w, h));
    let widths = [p.width(), w, w];
    for (plane, width) in p.planes().into_iter().zip(widths) {
        for rows in plane.chunks(2 * width as usize) {
            let (upper, lower) = rows.split_at(width as usize);
            let lower = if lower.is_empty() { upper } else { lower };
            for (a, b) in upper.chunks(2).zip(lower.chunks(2)) {
                let sum = [a[0], a[a.len() - 1], b[0], b[b.len() - 1]].map(u32::from);
                data.push(((sum.iter().sum::<u32>() + 2) / 4) as u8);
            }
        }
    }
    Picture::new(w, h, data, p.stream())
}
/// Which level to blur, and by how much of its pixels. With three of them
/// nobody sees the lines drawn between its pixels; where the next larger
/// level is a large picture, one has to do.
fn level(levels: &[Picture], sigma: f32) -> (usize, f32) {
    let there = |i: usize| sigma / (1u32 << i) as f32;
    let large = |i: usize| levels[i].data().len() > 2 << 20;
    let level = (1..levels.len())
        .rev()
        .find(|&i| there(i) >= 3. || there(i) >= 1. && large(i - 1));
    match level {
        // Halving and drawing between the pixels blur a little themselves.
        Some(i) => (i, (there(i).powi(2) - 0.25).sqrt()),
        None => (0, sigma),
    }
}
/// Adds the plane to `out` blurred by `sigma` of its pixels, its edges
/// going on outside it.
fn blur(plane: &[u8], width: usize, sigma: f32, out: &mut Vec<u8>) {
    let reach = (3. * sigma).ceil() as usize;
    let bell = |i: usize| (-((i * i) as f32) / (2. * sigma * sigma)).exp();
    let whole = 1. + 2. * (1..=reach).map(bell).sum::<f32>();
    // Each weight counts for two pixels, the middle one's for itself twice.
    let bell: Vec<f32> = (0..=reach)
        .map(|i| bell(i) / whole / if i == 0 { 2. } else { 1. })
        .collect();
    let mut across = vec![0f32; plane.len()];
    // A row with its ends going on.
    let mut long = vec![0f32; width + 2 * reach];
    for (row, line) in plane.chunks(width).zip(across.chunks_mut(width)) {
        long[..reach].fill(row[0].into());
        for (to, from) in long[reach..].iter_mut().zip(row) {
            *to = (*from).into()
        }
        long[reach + width..].fill(row[width - 1].into());
        for (i, b) in bell.iter().enumerate() {
            add(line, *b, &long[reach - i..], &long[reach + i..])
        }
    }
    let rows: Vec<&[f32]> = across.chunks(width).collect();
    let mut line = vec![0f32; width];
    for y in 0..rows.len() {
        line.fill(0.5);
        for (i, b) in bell.iter().enumerate() {
            let below = (y + i).min(rows.len() - 1);
            add(&mut line, *b, rows[y.saturating_sub(i)], rows[below])
        }
        out.extend(line.iter().map(|v| *v as u8));
    }
}
/// Two rows of pixels at once: the compiler makes it many at a time.
fn add(line: &mut [f32], weight: f32, one: &[f32], other: &[f32]) {
    for ((v, a), b) in line.iter_mut().zip(one).zip(other) {
        *v += weight * (a + b)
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
            Kind::Wallpaper.url(a).map(str::to_owned),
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
pub(crate) fn decode(data: Vec<u8>) -> Option<Wallpaper> {
    let mut reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let mut image: DynamicImage = reader.decode().ok()?;
    if image.width().max(image.height()) > EDGE {
        image = image.thumbnail(EDGE, EDGE);
    }
    let image = image.into_rgba8();
    let (w, h) = image.dimensions();
    Wallpaper::new(w, h, image.into_raw())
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
/// The wallpaper last told of by its address, None for an account without
/// one; nothing while a picture is still on its way. It outlives a change
/// of server, which leaves the wallpaper where it is.
pub(crate) type Told = Option<Option<String>>;

pub(crate) async fn serve(
    api: Arc<Api>,
    user_id: String,
    mut rx: watch::Receiver<Refresh>,
    told: &mut Told,
    out: &Output,
) {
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
        if told.as_ref() == Some(&path) {
            continue;
        }
        *told = None;
        let Some(path) = path else {
            *told = Some(None);
            out.emit(Event::Wallpaper(Wall::None)).await;
            continue;
        };
        out.emit(Event::Wallpaper(Wall::Awaited)).await;
        if let Some(wall) = load(&api, &path).await
            && !rx.has_changed().unwrap_or(true)
        {
            *told = Some(Some(path));
            out.emit(Event::Wallpaper(Wall::Here(wall))).await;
        }
    }
}

#[test]
fn a_wallpaper_keeps_its_size_and_takes_little_memory() {
    let image = image::RgbImage::from_fn(3200, 1800, |x, _| image::Rgb([(x / 16) as u8; 3]));
    let mut data = Cursor::new(Vec::new());
    image.write_to(&mut data, image::ImageFormat::Png).unwrap();
    let wall = decode(data.into_inner()).unwrap();
    assert_eq!(wall.size(), (2560, 1440));
    let Pixels::Solid(levels) = &wall.pixels else {
        panic!("an opaque picture is kept as video is");
    };
    let bytes: usize = levels.iter().map(|p| p.data().len()).sum();
    assert!(bytes < 7_400_000, "{bytes}");
    // Unblurred it is the picture itself, not one more copy of it.
    let clear = wall.shown([0; 3], 0., 7).unwrap();
    assert_eq!(clear.serial(), levels[0].serial());
    // Each blur is made of a copy no larger than it needs.
    for (sigma, width) in [(1., 2560), (2., 1280), (12., 640), (48., 160)] {
        let copy = wall.shown([0; 3], sigma, 7).unwrap();
        assert_eq!((copy.width(), copy.stream()), (width, 7), "{sigma}");
    }
}

/// An edge between black and white turns into the curve a standard
/// deviation of `sigma` gives it, whichever copy the blur is made of.
#[test]
fn a_blur_is_as_wide_as_css_makes_it() {
    let edge = |x: u32| if x < 1280 { [0, 0, 0, 255] } else { [255; 4] };
    let rgba = (0..64 * 2560u32).flat_map(|i| edge(i % 2560)).collect();
    let wall = Wallpaper::new(2560, 64, rgba).unwrap();
    for sigma in [1.5f32, 6., 30.] {
        let copy = wall.shown([0; 3], sigma, 7).unwrap();
        let side = 2560 / copy.width();
        let row = &copy.planes()[0][..copy.width() as usize];
        // The distance between where it is an eighth and seven eighths
        // light, read between the copy's pixels: 2.3 deviations.
        let at = |level: f32| {
            let level = 16. + 219. * level;
            let i = row.iter().position(|&v| f32::from(v) >= level).unwrap();
            let (a, b) = (f32::from(row[i - 1]), f32::from(row[i]));
            (i as f32 - (b - level) / (b - a)) * side as f32
        };
        let wide = (at(0.875) - at(0.125)) / 2.3007;
        assert!((wide / sigma - 1.).abs() < 0.06, "{wide} is not {sigma}");
    }
}

#[test]
fn a_see_through_wallpaper_shows_what_it_lies_on() {
    let rgba = [[255, 255, 255, 255], [255, 255, 255, 0]]
        .repeat(2)
        .concat();
    let wall = Wallpaper::new(2, 2, rgba).unwrap();
    let light = |ground| {
        let p = wall.shown(ground, 0., 7).unwrap();
        [p.planes()[0][0], p.planes()[0][1]]
    };
    assert_eq!((light([0; 3]), light([255; 3])), ([235, 16], [235, 235]));
}

#[test]
fn a_stand_in_is_spread_before_it_is_blurred() {
    let wall = Wallpaper::stand_in("KaVyTs7u4u7u7u7u7O7u8t48S7u81i7S7u4=").unwrap();
    assert_eq!(wall.size(), (128, 72));
    assert!(Wallpaper::stand_in("not a picture").is_none());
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
