//! A picture of video, decoded or captured, as it travels from the call or a
//! message to the screen: I420 at the stream's own size, made once and shared.
use std::{
    fmt,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

/// The longest side a picture may have.
pub(super) const SIDE: u32 = 8192;

static SERIALS: AtomicU64 = AtomicU64::new(1);
static STREAMS: AtomicU64 = AtomicU64::new(1);

/// The standard that took a picture's colours apart into Y, U and V.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Matrix {
    #[default]
    Bt601,
    Bt709,
    Bt2020,
}
/// How the numbers of a picture are read. A call's are BT.601 in the studio
/// range; a film says for itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Colours {
    pub matrix: Matrix,
    /// They use all of 0 to 255.
    pub full: bool,
}

/// 8-bit I420 at the stream's own size: Y (`width` × `height`), then U, then
/// V (each `(width + 1) / 2` × `(height + 1) / 2`), all tightly packed.
/// Shared as `Arc<Picture>`, never copied.
#[derive(Clone)]
pub struct Picture {
    width: u32,
    height: u32,
    data: Arc<[u8]>,
    stream: u64,
    serial: u64,
    due: Option<Instant>,
    colours: Colours,
}

/// By its serial: every picture made is its own.
impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        self.serial == other.serial
    }
}
impl fmt::Debug for Picture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Picture")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("stream", &self.stream)
            .field("serial", &self.serial)
            .finish_non_exhaustive()
    }
}

impl Picture {
    /// None unless each side is 1 to 8192 and `data` holds exactly one I420
    /// picture of that size. Each picture made gets a serial of its own.
    pub fn new(width: u32, height: u32, data: impl Into<Arc<[u8]>>, stream: u64) -> Option<Self> {
        let data = data.into();
        if !(1..=SIDE).contains(&width)
            || !(1..=SIDE).contains(&height)
            || data.len() != Self::size(width, height)
        {
            return None;
        }
        Some(Self {
            width,
            height,
            data,
            stream,
            serial: SERIALS.fetch_add(1, Ordering::Relaxed),
            due: None,
            colours: Colours::default(),
        })
    }

    /// The same picture, its numbers read as `colours` says.
    pub fn read_as(mut self, colours: Colours) -> Self {
        self.colours = colours;
        self
    }

    pub fn colours(&self) -> Colours {
        self.colours
    }

    /// The same picture, to be seen at `due`.
    pub fn at(mut self, due: Instant) -> Self {
        self.due = Some(due);
        self
    }

    /// When it is to be seen; none for at once.
    pub fn due(&self) -> Option<Instant> {
        self.due
    }

    /// The bytes of one I420 picture of this size.
    pub fn size(width: u32, height: u32) -> usize {
        let (w, h) = (width as usize, height as usize);
        w * h + 2 * w.div_ceil(2) * h.div_ceil(2)
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Y, U and V.
    pub fn planes(&self) -> [&[u8]; 3] {
        let (w, h) = (self.width as usize, self.height as usize);
        let (y, chroma) = self.data.split_at(w * h);
        let (u, v) = chroma.split_at(w.div_ceil(2) * h.div_ceil(2));
        [y, u, v]
    }

    /// The whole picture, for a renderer that keeps it until it is drawn.
    pub fn data(&self) -> &Arc<[u8]> {
        &self.data
    }

    /// The producer: one id per remote track or capture. Its pictures
    /// share one texture set on the screen.
    pub fn stream(&self) -> u64 {
        self.stream
    }

    /// Unique per picture in the process: each is uploaded once.
    pub fn serial(&self) -> u64 {
        self.serial
    }

    /// A fresh producer id, for each new remote track or capture.
    pub fn stream_id() -> u64 {
        STREAMS.fetch_add(1, Ordering::Relaxed)
    }

    /// Straight RGBA, `width` × `height`, converted as a camera's would
    /// be: BT.601 studio range, chroma averaged over each 2 × 2 block.
    pub fn from_rgba(width: u32, height: u32, rgba: &[u8], stream: u64) -> Option<Self> {
        let (w, h) = (width as usize, height as usize);
        if rgba.len() != w.checked_mul(h)?.checked_mul(4)? {
            return None;
        }
        let at = |x: usize, y: usize| {
            let i = 4 * (y.min(h - 1) * w + x.min(w - 1));
            [rgba[i], rgba[i + 1], rgba[i + 2]].map(f32::from)
        };
        let byte = |v: f32| v.round().clamp(0., 255.) as u8;
        let mut data = Vec::with_capacity(Self::size(width, height));
        for y in 0..h {
            for x in 0..w {
                let [r, g, b] = at(x, y);
                data.push(byte(16. + (65.481 * r + 128.553 * g + 24.966 * b) / 255.));
            }
        }
        let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
        let mut v = Vec::with_capacity(cw * ch);
        for y in 0..ch {
            for x in 0..cw {
                let mut sum = [0.; 3];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let c = at(2 * x + dx, 2 * y + dy);
                    sum = std::array::from_fn(|i| sum[i] + c[i] / 4.);
                }
                let [r, g, b] = sum;
                data.push(byte(128. + (-37.797 * r - 74.203 * g + 112. * b) / 255.));
                v.push(byte(128. + (112. * r - 93.786 * g - 18.214 * b) / 255.));
            }
        }
        data.extend(v);
        Self::new(width, height, data, stream)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_holds_three_planes_of_its_own_size() {
        assert_eq!(Picture::size(1920, 1080), 1920 * 1080 * 3 / 2);
        // Odd sides round the chroma planes up.
        assert_eq!(Picture::size(5, 3), 15 + 2 * 3 * 2);
        let mut data = vec![16; 15];
        data.extend([128; 6]);
        data.extend([200; 6]);
        let stream = Picture::stream_id();
        let p = Picture::new(5, 3, data, stream).unwrap();
        let [y, u, v] = p.planes();
        assert_eq!((y.len(), u.len(), v.len()), (15, 6, 6));
        assert!(y.iter().all(|&b| b == 16) && u.iter().all(|&b| b == 128));
        assert!(v.iter().all(|&b| b == 200));
        assert_eq!((p.width(), p.height(), p.stream()), (5, 3, stream));
        assert_eq!(p.data().len(), 27);
    }

    #[test]
    fn a_picture_of_the_wrong_size_is_refused() {
        assert!(Picture::new(4, 4, vec![0; 23], 1).is_none());
        assert!(Picture::new(4, 4, vec![0; 25], 1).is_none());
        assert!(Picture::new(0, 4, Vec::new(), 1).is_none());
        let side = SIDE + 2;
        assert!(Picture::new(side, 2, vec![0; Picture::size(side, 2)], 1).is_none());
        assert!(Picture::new(4, 4, vec![0; 24], 1).is_some());
    }

    #[test]
    fn rgba_converts_to_studio_range() {
        let rgba = [[255, 0, 0, 255], [255, 255, 255, 255]].repeat(2).concat();
        let p = Picture::from_rgba(2, 2, &rgba, 1).unwrap();
        let [y, u, v] = p.planes();
        // Red and white: Y 81 and 235, the chroma their average.
        assert_eq!(y, [81, 235, 81, 235]);
        assert_eq!((u[0], v[0]), (109, 184));
        assert!(Picture::from_rgba(2, 2, &rgba[4..], 1).is_none());
    }

    #[test]
    fn every_picture_and_stream_has_its_own_number() {
        let shared: Arc<[u8]> = vec![0; 6].into();
        let a = Picture::new(2, 2, shared.clone(), 7).unwrap();
        let b = Picture::new(2, 2, shared, 7).unwrap();
        assert_ne!(a.serial(), b.serial());
        assert!(Arc::ptr_eq(a.data(), b.data()));
        assert_ne!(Picture::stream_id(), Picture::stream_id());
    }
}
