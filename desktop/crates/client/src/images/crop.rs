//! The square a person keeps of a picture before it becomes their avatar or
//! a server's icon, as the web's `AvatarUpload` has it: which files it
//! takes, how the square follows a drag and the zoom, and what is sent. The
//! server keeps the bytes it is given, so what this makes is what everyone
//! downloads.
use super::{gallery, measured};
use image::{DynamicImage, GenericImageView, ImageFormat, Rgba, RgbaImage, codecs};
use std::{io::Read, path::Path, sync::Arc};

/// The largest file taken, before and after.
const MOST: u64 = 4 * 1024 * 1024;
/// The longest side sent.
const OUTPUT: u32 = 512;
/// The web asks its canvas for WebP at 0.9.
const QUALITY: u8 = 90;
/// The shorter sides a picture is shown from: the largest is enough for the
/// closest zoom in a box of 240 px on a display at 200 %.
const SHOWN: (u32, u32) = (240, 1440);

/// Why a file is not opened at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Not a JPEG, PNG, GIF or WebP by its name.
    Format,
    /// Over 4 MB.
    Size,
}

fn taken(format: ImageFormat) -> bool {
    use ImageFormat::*;
    matches!(format, Jpeg | Png | Gif | WebP)
}

/// Whether the web's field would take the file at `path`. What is in it is
/// only seen once it is opened.
pub fn admit(path: &Path) -> Result<(), Refused> {
    if !ImageFormat::from_path(path).is_ok_and(taken) {
        return Err(Refused::Format);
    }
    if path.metadata().is_ok_and(|m| m.len() > MOST) {
        return Err(Refused::Size);
    }
    Ok(())
}

/// The square of a picture that is kept, in the picture's own pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub x: f64,
    pub y: f64,
    pub side: f64,
}
/// A part's numbers come from [`Framing::part`], which makes no NaN.
impl Eq for Part {}

/// Where the square stands on a picture and how close it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Framing {
    size: (f64, f64),
    /// In shares of the picture's width and height.
    centre: (f64, f64),
    /// In percent, 100 to 300.
    pub zoom: i32,
}

impl Framing {
    /// The zoom's least and most, in percent.
    pub const ZOOM: (i32, i32) = (100, 300);

    pub fn new((width, height): (u32, u32)) -> Self {
        Self {
            size: (width.max(1).into(), height.max(1).into()),
            centre: (0.5, 0.5),
            zoom: Self::ZOOM.0,
        }
    }
    fn around(&self, centre: (f64, f64)) -> Part {
        let (width, height) = self.size;
        let (least, most) = Self::ZOOM;
        let side = width.min(height) * 100. / f64::from(self.zoom.clamp(least, most));
        let start = |whole: f64, at: f64| (at * whole - side / 2.).min(whole - side).max(0.);
        Part {
            x: start(width, centre.0),
            y: start(height, centre.1),
            side,
        }
    }
    /// The square itself, always inside the picture.
    pub fn part(&self) -> Part {
        self.around(self.centre)
    }
    /// Carries the picture under the square by `x` and `y`, in widths of the
    /// square. At an edge it stops there, so the way back starts at once.
    pub fn carry(&mut self, x: f64, y: f64) {
        let (width, height) = self.size;
        let now = self.part();
        let next = self.around((
            (now.x + (0.5 - x) * now.side) / width,
            (now.y + (0.5 - y) * now.side) / height,
        ));
        let half = next.side / 2.;
        self.centre = ((next.x + half) / width, (next.y + half) / height);
    }
    /// Back to the middle, as close as it was.
    pub fn recentre(&mut self) {
        self.centre = (0.5, 0.5);
    }
}

/// A file opened to be framed.
pub struct Opened {
    /// It is animated, and a square cut out of it would stand still.
    pub moves: bool,
    /// None when nothing here can show it.
    pub picture: Option<Shown>,
    file: Arc<[u8]>,
}

/// A picture as the card shows it: copies of it, each half the last, so that
/// a square of any zoom is drawn from about as many pixels as it takes.
pub struct Shown {
    /// The way up it is meant to be seen.
    pub size: (u32, u32),
    copies: Vec<RgbaImage>,
}

/// Reads the file at `path` whole and decodes it: work for a thread.
pub fn open(path: &Path) -> Opened {
    let mut bytes = vec![];
    let read = std::fs::File::open(path)
        .and_then(|file| file.take(MOST + 1).read_to_end(&mut bytes))
        .is_ok_and(|read| read as u64 <= MOST);
    if !read {
        bytes.clear();
    }
    opened(bytes.into())
}
fn opened(file: Arc<[u8]>) -> Opened {
    let format = image::guess_format(&file).ok().filter(|f| taken(*f));
    Opened {
        moves: format.is_some_and(|format| measured::moves(&file, format)),
        picture: whole(&file).and_then(Shown::new),
        file,
    }
}
/// The picture in `file`, turned as a camera says it was held: a browser
/// turns it by itself.
fn whole(file: &[u8]) -> Option<DynamicImage> {
    let format = image::guess_format(file).ok().filter(|f| taken(*f))?;
    let (mut image, held) = gallery::open(file, format, measured::own())?;
    image.apply_orientation(held);
    Some(image)
}

impl Opened {
    /// What is sent for it: the square alone, or the file as it was chosen.
    pub fn framed(&self, part: Option<Part>) -> Framed {
        Framed {
            file: self.file.clone(),
            part,
        }
    }
}

impl Shown {
    fn new(image: DynamicImage) -> Option<Self> {
        let size @ (width, height) = image.dimensions();
        let short = width.min(height);
        if short == 0 {
            return None;
        }
        let (least, most) = SHOWN;
        let whole = [0., 0., width.into(), height.into()];
        let first = if short > most {
            let side = |side: u32| (u64::from(side) * u64::from(most) / u64::from(short)) as u32;
            drawn(&image, whole, (side(width), side(height)))
        } else {
            image.into_rgba8()
        };
        let mut copies = vec![first];
        while let Some(last) = copies.last()
            && last.width().min(last.height()) / 2 >= least
        {
            let (width, height) = last.dimensions();
            let whole = [0., 0., width.into(), height.into()];
            let half = drawn(last, whole, (width / 2, height / 2));
            copies.push(half);
        }
        Some(Self { size, copies })
    }
    /// The square `part` of the picture as `edge` by `edge` RGBA pixels.
    pub fn view(&self, part: Part, edge: u32) -> Vec<u8> {
        let across = |copy: &RgbaImage| f64::from(copy.width()) / f64::from(self.size.0);
        let down = |copy: &RgbaImage| f64::from(copy.height()) / f64::from(self.size.1);
        // The smallest copy that need not be stretched for it.
        let enough = |copy: &&RgbaImage| part.side * across(copy) >= f64::from(edge);
        let copy = self.copies.iter().rev().find(enough);
        let copy = copy.unwrap_or(&self.copies[0]);
        let (x, y) = (across(copy), down(copy));
        let from = [part.x * x, part.y * y, part.side * x, part.side * y];
        drawn(copy, from, (edge, edge)).into_raw()
    }
}

/// A picture on its way to the server.
#[derive(Clone, PartialEq, Eq)]
pub struct Framed {
    file: Arc<[u8]>,
    part: Option<Part>,
}
// The file would fill any log or failed assertion that printed it.
impl std::fmt::Debug for Framed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Framed")
            .field("bytes", &self.file.len())
            .field("part", &self.part)
            .finish()
    }
}
impl Framed {
    /// The file to send and its type. The square goes out at its own size,
    /// or at 512 px. The encoder here has no lossy WebP, so a picture that
    /// hides nothing becomes a JPEG, and one that is see-through anywhere a
    /// WebP that keeps every pixel.
    pub(crate) fn file(&self) -> Option<(Vec<u8>, ImageFormat)> {
        let Some(part) = self.part else {
            return Some((self.file.to_vec(), image::guess_format(&self.file).ok()?));
        };
        let edge = (part.side.round() as u32).clamp(1, OUTPUT);
        let from = [part.x, part.y, part.side, part.side];
        let cut = drawn(&whole(&self.file)?, from, (edge, edge));
        let mut out = vec![];
        let format = if cut.pixels().all(|p| p.0[3] == u8::MAX) {
            codecs::jpeg::JpegEncoder::new_with_quality(&mut out, QUALITY)
                .encode_image(&DynamicImage::from(cut).into_rgb8())
                .ok()?;
            ImageFormat::Jpeg
        } else {
            let kind = image::ExtendedColorType::Rgba8;
            codecs::webp::WebPEncoder::new_lossless(&mut out)
                .encode(cut.as_raw(), edge, edge, kind)
                .ok()?;
            ImageFormat::WebP
        };
        (out.len() as u64 <= MOST).then_some((out, format))
    }
}

/// For each of `out` equal steps along `length` from `from`, the first of
/// `pixels` it takes from and the share it takes of that one and the next:
/// between two pixels where the picture grows, an average where it shrinks.
fn shares(from: f64, length: f64, out: u32, pixels: u32) -> Vec<(u32, Vec<f32>)> {
    let step = length / f64::from(out);
    let reach = step.max(1.);
    let one = |i: u32| {
        let middle = from + (f64::from(i) + 0.5) * step;
        let first = ((middle - reach).max(0.) as u32).min(pixels - 1);
        let end = ((middle + reach).ceil() as u32).clamp(first + 1, pixels);
        let share = |p: u32| (1. - (f64::from(p) + 0.5 - middle).abs() / reach).max(0.);
        let whole: f64 = (first..end).map(share).sum();
        let of = |p: u32| (share(p) / whole) as f32;
        (first, (first..end).map(of).collect())
    };
    (0..out).map(one).collect()
}

/// The rectangle `[x, y, width, height]` of `image` at another size. What is
/// see-through lends no colour to what is not.
fn drawn(
    image: &impl GenericImageView<Pixel = Rgba<u8>>,
    [x, y, width, height]: [f64; 4],
    (to_width, to_height): (u32, u32),
) -> RgbaImage {
    let columns = shares(x, width, to_width, image.width());
    let rows = shares(y, height, to_height, image.height());
    let mut sums = vec![[0f32; 4]; to_width as usize * to_height as usize];
    let top = rows.first().map_or(0, |(first, _)| *first);
    let foot = rows.last().map_or(0, |(first, s)| first + s.len() as u32);
    for line in top..foot {
        let across = |(first, shares): &(u32, Vec<f32>)| {
            let mut sum = [0f32; 4];
            for (x, share) in (*first..).zip(shares) {
                let [r, g, b, a] = image.get_pixel(x, line).0.map(f32::from);
                let a = a * share;
                for (to, value) in sum.iter_mut().zip([r * a, g * a, b * a, a]) {
                    *to += value;
                }
            }
            sum
        };
        let across: Vec<_> = columns.iter().map(across).collect();
        for ((first, shares), out) in rows.iter().zip(sums.chunks_exact_mut(to_width as usize)) {
            let share = line.checked_sub(*first);
            let Some(share) = share.and_then(|k| shares.get(k as usize)) else {
                continue;
            };
            for (to, from) in out.iter_mut().flatten().zip(across.iter().flatten()) {
                *to += from * share;
            }
        }
    }
    let pixel = |[r, g, b, a]: &[f32; 4]| {
        let whole = a.max(f32::MIN_POSITIVE);
        [r / whole, g / whole, b / whole, *a].map(|v| v.round() as u8)
    };
    let pixels = sums.iter().flat_map(pixel).collect();
    RgbaImage::from_raw(to_width, to_height, pixels).expect("four bytes for every pixel")
}

/// A picture file for a test, red on the left half and blue on the right: a
/// PNG, or a GIF of two frames when it is to move.
#[cfg(any(test, feature = "fixtures"))]
pub fn sample(width: u32, height: u32, moves: bool) -> Vec<u8> {
    let half =
        |x: u32, _| Rgba([[220, 20, 20, 255], [20, 20, 220, 255]][usize::from(x >= width / 2)]);
    let image = RgbaImage::from_fn(width, height, half);
    let mut out = vec![];
    if moves {
        let mut gif = codecs::gif::GifEncoder::new(&mut out);
        for _ in 0..2 {
            let frame = image::Frame::new(image.clone());
            gif.encode_frame(frame).expect("a GIF frame");
        }
    } else {
        let mut out = std::io::Cursor::new(&mut out);
        image.write_to(&mut out, ImageFormat::Png).expect("a PNG");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const RED: [u8; 4] = [220, 20, 20, 255];
    const BLUE: [u8; 4] = [20, 20, 220, 255];

    /// The square, to a millionth of a pixel.
    fn part(framing: &Framing) -> (f64, f64, f64) {
        let Part { x, y, side } = framing.part();
        let near = |v: f64| (v * 1e6).round() / 1e6;
        (near(x), near(y), near(side))
    }
    fn near(a: &[u8], b: [u8; 4]) -> bool {
        a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 6)
    }

    #[test]
    fn the_square_starts_in_the_middle_and_shrinks_towards_it() {
        let mut framing = Framing::new((900, 600));
        assert_eq!(part(&framing), (150., 0., 600.));
        framing.zoom = 200;
        assert_eq!(part(&framing), (300., 150., 300.));
        framing.zoom = 300;
        assert_eq!(part(&framing), (350., 200., 200.));
    }

    #[test]
    fn a_picture_is_carried_with_the_hand_and_stops_at_its_edges() {
        let mut framing = Framing::new((900, 600));
        // To the right: more of the picture's left shows.
        framing.carry(0.1, 0.);
        assert_eq!(part(&framing), (90., 0., 600.));
        framing.carry(5., 5.);
        assert_eq!(part(&framing), (0., 0., 600.));
        // What went past the edge is not owed on the way back.
        framing.carry(-0.05, 0.);
        assert_eq!(part(&framing), (30., 0., 600.));
        framing.recentre();
        assert_eq!(part(&framing), (150., 0., 600.));
        // Closer in, a share of the square is fewer pixels.
        framing.zoom = 200;
        framing.carry(0., -0.1);
        assert_eq!(part(&framing), (300., 180., 300.));
        framing.recentre();
        assert_eq!((framing.zoom, part(&framing)), (200, (300., 150., 300.)));
    }

    #[test]
    fn zooming_out_at_an_edge_stays_in_the_picture() {
        let mut framing = Framing::new((900, 600));
        framing.zoom = 300;
        framing.carry(-9., -9.);
        assert_eq!(part(&framing), (700., 400., 200.));
        framing.zoom = 100;
        assert_eq!(part(&framing), (300., 0., 600.));
    }

    #[test]
    fn files_are_refused_by_their_name_and_size() {
        let dir = std::env::temp_dir().join(crate::new_message_id());
        std::fs::create_dir(&dir).unwrap();
        let file = |name: &str, length: u64| {
            let path = dir.join(name);
            std::fs::File::create(&path)
                .and_then(|f| f.set_len(length))
                .unwrap();
            path
        };
        for name in ["a.png", "a.jpg", "a.JPEG", "a.gif", "a.webp"] {
            assert_eq!(admit(&file(name, MOST)), Ok(()), "{name}");
        }
        assert_eq!(admit(&file("b.png", MOST + 1)), Err(Refused::Size));
        for name in ["a.bmp", "a.svg", "a"] {
            assert_eq!(admit(&file(name, 1)), Err(Refused::Format), "{name}");
        }
        // An image by its name only is seen for what it is once opened.
        let opened = open(&file("c.png", 40));
        assert!(!opened.moves && opened.picture.is_none());
        assert!(open(&dir.join("gone.png")).picture.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_square_is_shown_as_it_will_be_cut() {
        let opened = opened(sample(900, 600, false).into());
        let shown = opened.picture.as_ref().unwrap();
        assert_eq!((shown.size, opened.moves), ((900, 600), false));
        // Smaller copies are ready for the box at 100 %, down to its size.
        let sizes: Vec<_> = shown.copies.iter().map(|c| c.dimensions()).collect();
        assert_eq!(sizes, [(900, 600), (450, 300)]);
        let mut framing = Framing::new(shown.size);
        for zoom in [100, 170, 300] {
            framing.zoom = zoom;
            for edge in [240, 480] {
                let view = shown.view(framing.part(), edge);
                assert_eq!(view.len(), 4 * edge as usize * edge as usize);
                let at = |x: u32| &view[4 * (edge * edge / 2 + x) as usize..][..4];
                assert!(near(at(edge / 4), RED), "{zoom} {edge}");
                assert!(near(at(edge * 3 / 4), BLUE), "{zoom} {edge}");
            }
        }
        framing.zoom = 300;
        framing.carry(9., 0.);
        let view = shown.view(framing.part(), 240);
        assert!(view.as_chunks::<4>().0.iter().all(|p| near(p, RED)));
    }

    #[test]
    fn large_and_small_pictures_are_shown_too() {
        for (size, copies) in [((3000, 2000), 3), ((1440, 1440), 3), ((40, 30), 1)] {
            let shown = opened(sample(size.0, size.1, false).into());
            let shown = shown.picture.unwrap();
            assert_eq!((shown.size, shown.copies.len()), (size, copies));
            assert!(shown.copies[0].width().min(shown.copies[0].height()) <= SHOWN.1);
            let view = shown.view(Framing::new(size).part(), 240);
            assert!(near(&view[..4], RED), "{size:?}");
            assert!(near(&view[4 * 239..][..4], BLUE), "{size:?}");
        }
    }

    #[test]
    fn a_square_is_sent_at_its_own_size_up_to_512() {
        let opened = opened(sample(900, 600, false).into());
        let mut framing = Framing::new((900, 600));
        for (zoom, edge) in [(100, 512), (117, 512), (120, 500), (300, 200)] {
            framing.zoom = zoom;
            let (file, format) = opened.framed(Some(framing.part())).file().unwrap();
            assert_eq!(format, ImageFormat::Jpeg);
            assert_eq!(image::guess_format(&file).unwrap(), format);
            let sent = image::load_from_memory(&file).unwrap().into_rgba8();
            assert_eq!(sent.dimensions(), (edge, edge), "{zoom}");
            assert!(near(&sent.get_pixel(edge / 4, edge / 2).0, RED));
            assert!(near(&sent.get_pixel(edge * 3 / 4, edge / 2).0, BLUE));
        }
        let dot = super::opened(sample(1, 1, false).into());
        let (file, _) = dot
            .framed(Some(Framing::new((1, 1)).part()))
            .file()
            .unwrap();
        assert_eq!(image::load_from_memory(&file).unwrap().dimensions(), (1, 1));
    }

    #[test]
    fn a_see_through_picture_stays_so_and_keeps_its_colours() {
        // Clear pixels are stored black, as most editors leave them.
        let badge = RgbaImage::from_fn(1200, 1200, |x, _| Rgba(if x < 601 { RED } else { [0; 4] }));
        let mut file = vec![];
        badge
            .write_to(&mut Cursor::new(&mut file), ImageFormat::Png)
            .unwrap();
        let opened = opened(file.into());
        let part = Framing::new((1200, 1200)).part();
        let (file, format) = opened.framed(Some(part)).file().unwrap();
        assert_eq!(format, ImageFormat::WebP);
        let sent = image::load_from_memory(&file).unwrap().into_rgba8();
        assert_eq!(sent.dimensions(), (512, 512));
        assert_eq!(sent.get_pixel(500, 9).0[3], 0);
        let edge = sent.get_pixel(256, 9).0;
        assert!((1..255).contains(&edge[3]), "{edge:?}");
        assert!(edge[0] > 210, "no dark seam: {edge:?}");
    }

    #[test]
    fn moving_pictures_are_known_and_can_go_whole() {
        let gif = sample(48, 40, true);
        let opened = opened(gif.clone().into());
        assert!(opened.moves);
        let size = opened.picture.as_ref().unwrap().size;
        assert_eq!(size, (48, 40));
        let whole = opened.framed(None).file().unwrap();
        assert_eq!(whole, (gif, ImageFormat::Gif));
        let cut = opened.framed(Some(Framing::new(size).part()));
        assert_eq!(cut.file().unwrap().1, ImageFormat::Jpeg);
        assert_ne!(cut, opened.framed(None));
        // Its bytes stay out of a log.
        assert!(format!("{cut:?}").len() < 120, "{cut:?}");
    }
}
