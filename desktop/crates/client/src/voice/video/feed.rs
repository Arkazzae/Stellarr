//! Pictures a system hands over itself, on a thread of its own, in place of
//! an FFmpeg that reads the device. Only the newest waits to be taken. A stop
//! ends the feed before it returns, and whatever the system still hands over
//! after that is dropped unread.
use super::{capture::i420_size, profile::Profile, *};
use std::sync::Condvar;

/// How often a device is looked after, and one that rests is asked again.
const TURN: Duration = Duration::from_millis(200);

/// An I420 picture and its size.
#[derive(Clone)]
pub(super) struct Raw {
    pub data: Arc<[u8]>,
    pub width: u32,
    pub height: u32,
}

#[derive(Default)]
struct State {
    next: Option<Raw>,
    ended: bool,
}
#[derive(Default)]
pub(super) struct Feed {
    state: Mutex<State>,
    ready: Condvar,
}
impl std::fmt::Debug for Feed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Feed")
    }
}
impl Feed {
    /// Takes the picture `read` makes, in place of one still waiting. After
    /// the end nothing is read, and what was being read then is dropped.
    pub fn put(&self, read: impl FnOnce() -> Option<Raw>) {
        if self.ended() {
            return;
        }
        let Some(raw) = read() else { return };
        let mut state = self.state.lock().unwrap();
        if !state.ended {
            state.next = Some(raw);
            self.ready.notify_one();
        }
    }
    pub fn end(&self) {
        let mut state = self.state.lock().unwrap();
        state.ended = true;
        state.next = None;
        self.ready.notify_all();
    }
    pub fn ended(&self) -> bool {
        self.state.lock().unwrap().ended
    }
    /// The next picture, waited for a turn at most; an error once ended.
    fn next(&self) -> Result<Option<Raw>, ()> {
        let state = self.state.lock().unwrap();
        let (mut state, _) = self
            .ready
            .wait_timeout_while(state, TURN, |s| s.next.is_none() && !s.ended)
            .unwrap();
        if state.ended {
            return Err(());
        }
        Ok(state.next.take())
    }
}

/// The camera or screen behind a feed, closed when dropped. A camera may open
/// on another thread than the one that then reads it.
pub(super) trait Device: Send {
    /// Looks after it, every turn. False once it is gone.
    fn tend(&mut self) -> bool;
    /// Whether it gives a picture only when something changed. The last one
    /// then stands for it every turn, so a receiver that asks for a keyframe
    /// gets one from a still screen too.
    fn rests(&self) -> bool;
}

/// A feed and its device, as the capture reads them.
pub(super) struct Fed {
    feed: Arc<Feed>,
    device: Box<dyn Device>,
    last: Option<Raw>,
    tended: Instant,
}
impl Fed {
    pub fn new(feed: Arc<Feed>, device: Box<dyn Device>) -> Self {
        Self {
            feed,
            device,
            last: None,
            tended: Instant::now(),
        }
    }
    /// The next picture; none once the feed ended or the device is gone.
    pub fn next(&mut self) -> Option<Raw> {
        loop {
            let next = self.feed.next().ok()?;
            if self.tended.elapsed() >= TURN {
                self.tended = Instant::now();
                if !self.device.tend() {
                    return None;
                }
            }
            if self.device.rests() && next.is_some() {
                self.last.clone_from(&next);
            }
            if let Some(raw) = next.or_else(|| self.last.clone()) {
                return Some(raw);
            }
        }
    }
}

#[cfg(test)]
impl Fed {
    /// A camera that stays for as long as its pictures are read.
    pub fn handed(feed: Arc<Feed>) -> Self {
        struct There;
        impl Device for There {
            fn tend(&mut self) -> bool {
                true
            }
            fn rests(&self) -> bool {
                false
            }
        }
        Self::new(feed, Box::new(There))
    }
}

/// The size pictures of `width` by `height` are taken at for a preset, as
/// `Profile::scale` has FFmpeg do it: inside a camera's box or under a
/// screen's height, in their own shape, never enlarged and both sides even.
pub(super) fn fit(p: Profile, (width, height): (u32, u32)) -> (u32, u32) {
    let (w, h) = (f64::from(width.max(1)), f64::from(height.max(1)));
    let mut scale = (f64::from(p.height) / h).min(1.);
    if p.width > 0 {
        scale = scale.min(f64::from(p.width) / w);
    }
    // A hair more, so a side that comes out whole is not cut to the one below.
    let even = |side: f64| ((side * scale + 0.001) as u32 & !1).max(2);
    (even(w), even(h))
}

/// A picture as the system lends it: the luma, then both chromas in turn,
/// each plane with the bytes from one of its rows to the next.
pub(super) struct Nv12<'a> {
    pub luma: (&'a [u8], usize),
    pub chroma: (&'a [u8], usize),
    pub width: u32,
    pub height: u32,
    /// Its colours are BT.709's, as a camera's of 720 lines and more are.
    pub hd: bool,
}
impl Nv12<'_> {
    /// The same picture as VP8 and VP9 receivers read it: I420 in BT.601.
    /// None when a plane is shorter than the size says.
    pub fn i420(&self) -> Option<Raw> {
        let (width, height) = (self.width as usize, self.height as usize);
        let (half, rows) = (width.div_ceil(2), height.div_ceil(2));
        let fits = |plane: &[u8], stride: usize, row: usize, rows: usize| {
            row > 0 && rows > 0 && stride >= row && plane.len() >= stride * (rows - 1) + row
        };
        let ((luma, across), (chroma, step)) = (self.luma, self.chroma);
        if !fits(luma, across, width, height) || !fits(chroma, step, half * 2, rows) {
            return None;
        }
        let size = i420_size(self.width, self.height);
        let mut data: Arc<[u8]> = std::iter::repeat_n(0, size).collect();
        let (y, uv) = Arc::get_mut(&mut data)?.split_at_mut(width * height);
        let (u, v) = uv.split_at_mut(half * rows);
        for (to, from) in y.chunks_exact_mut(width).zip(luma.chunks(across)) {
            to.copy_from_slice(&from[..width]);
        }
        let planes = u.chunks_exact_mut(half).zip(v.chunks_exact_mut(half));
        for ((u, v), from) in planes.zip(chroma.chunks(step)) {
            for ((u, v), &[cb, cr]) in u.iter_mut().zip(v).zip(from.as_chunks::<2>().0) {
                (*u, *v) = (cb, cr);
            }
        }
        if self.hd {
            to_bt601(y, u, v, width, half);
        }
        Some(Raw {
            data,
            width: self.width,
            height: self.height,
        })
    }
}

/// Turns BT.709 colours of video range into BT.601's, in place.
fn to_bt601(y: &mut [u8], u: &mut [u8], v: &mut [u8], width: usize, half: usize) {
    // From the two standards' luma weights, in 65536ths. The first two carry
    // the ratio of the ranges, 219 steps of luma to 224 of chroma.
    const LUMA: [i32; 2] = [6509, 12564];
    const BLUE: [i32; 2] = [64871, -7252];
    const RED: [i32; 2] = [-4749, 64448];
    let mix = |[b, r]: [i32; 2], cb: i32, cr: i32| (b * cb + r * cr + (1 << 15)) >> 16;
    let rows = u.chunks_exact_mut(half).zip(v.chunks_exact_mut(half));
    for (lines, (u, v)) in y.chunks_mut(width * 2).zip(rows) {
        for line in lines.chunks_exact_mut(width) {
            let colours = u.iter().zip(v.iter());
            for (pair, (&cb, &cr)) in line.chunks_mut(2).zip(colours) {
                let more = mix(LUMA, i32::from(cb) - 128, i32::from(cr) - 128);
                for y in pair {
                    *y = (i32::from(*y) + more).clamp(16, 235) as u8;
                }
            }
        }
        for (u, v) in u.iter_mut().zip(v) {
            let (cb, cr) = (i32::from(*u) - 128, i32::from(*v) - 128);
            *u = (mix(BLUE, cb, cr) + 128).clamp(16, 240) as u8;
            *v = (mix(RED, cb, cr) + 128).clamp(16, 240) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(mark: u8) -> Raw {
        Raw {
            data: Arc::from(&[mark][..]),
            width: 1,
            height: 1,
        }
    }
    fn mark(raw: Option<Raw>) -> Option<u8> {
        raw.map(|r| r.data[0])
    }
    /// A device that is there for so many turns.
    struct Turns {
        left: usize,
        rests: bool,
    }
    impl Device for Turns {
        fn tend(&mut self) -> bool {
            self.left = self.left.saturating_sub(1);
            self.left > 0
        }
        fn rests(&self) -> bool {
            self.rests
        }
    }
    fn fed(feed: &Arc<Feed>, left: usize, rests: bool) -> Fed {
        Fed::new(feed.clone(), Box::new(Turns { left, rests }))
    }

    #[test]
    fn nothing_the_system_hands_over_passes_a_stop() {
        let permit = Permit::default();
        let feed = Arc::new(Feed::default());
        permit.hand(&feed, None).unwrap();
        let mut pictures = fed(&feed, 100, true);
        feed.put(|| Some(raw(1)));
        assert_eq!(mark(pictures.next()), Some(1));
        // One waits and another is still being read as the share stops, as
        // it does before a code shows on the screen.
        feed.put(|| Some(raw(2)));
        feed.put(|| {
            permit.stop();
            Some(raw(3))
        });
        assert!(pictures.next().is_none());
        // What comes later is not even read, nor is the last one repeated.
        feed.put(|| panic!("read after the stop"));
        assert!(pictures.next().is_none());
        // A stopped permit starts no other.
        assert!(permit.hand(&Arc::new(Feed::default()), None).is_err());
    }

    #[test]
    fn another_device_opens_only_after_the_one_before_ended() {
        let permit = Permit::default();
        let feeds = [(); 2].map(|()| Arc::new(Feed::default()));
        permit.hand(&feeds[0], None).unwrap();
        assert!(permit.hand(&feeds[1], None).is_err());
        permit.end_producer();
        assert!(feeds[0].ended());
        permit.hand(&feeds[1], None).unwrap();
        assert!(!feeds[1].ended());
        permit.stop();
        assert!(feeds[1].ended());
    }

    #[test]
    fn a_camera_opening_beside_the_one_in_use_ends_with_its_own_flag() {
        let permit = Permit::default();
        let [one, dark, two] = [(); 3].map(|()| Arc::new(Feed::default()));
        let [left, on_its_way] = [(); 2].map(|()| AtomicBool::new(false));
        permit.hand(&one, None).unwrap();
        permit.hand(&dark, Some(&left)).unwrap();
        permit.give_up(&left);
        assert!(dark.ended() && !one.ended());
        assert!(permit.hand(&dark, Some(&left)).is_err());
        // Given up again, it leaves the next one alone.
        permit.hand(&two, Some(&on_its_way)).unwrap();
        permit.give_up(&left);
        assert!(!two.ended());
        permit.adopt();
        assert!(one.ended() && !two.ended());
        permit.end_producer();
        assert!(two.ended());
    }

    #[test]
    fn the_newest_picture_is_taken_and_a_resting_screen_repeats_it() {
        let feed = Arc::new(Feed::default());
        let mut screen = fed(&feed, 3, true);
        feed.put(|| Some(raw(1)));
        feed.put(|| Some(raw(2)));
        assert_eq!(mark(screen.next()), Some(2));
        assert_eq!(mark(screen.next()), Some(2));
        feed.put(|| Some(raw(3)));
        assert_eq!(mark(screen.next()), Some(3));
        // It goes away on its third turn.
        while screen.device.tend() {}
        screen.tended = Instant::now() - TURN;
        assert!(screen.next().is_none());
        // A camera that gives nothing is waited for until it is gone.
        let mut camera = fed(&Arc::default(), 2, false);
        assert!(camera.next().is_none());
    }

    #[test]
    fn pictures_are_taken_at_the_size_ffmpeg_would_give_them() {
        use profile::{CAMERA, SCREEN, TILE};
        for (preset, size, taken) in [
            (CAMERA[0], (1280, 720), (1280, 720)),
            (CAMERA[0], (1920, 1080), (1280, 720)),
            (CAMERA[0], (1552, 1552), (720, 720)),
            (CAMERA[0], (640, 480), (640, 480)),
            (CAMERA[1], (1280, 720), (852, 480)),
            (TILE, (1280, 720), (320, 180)),
            (SCREEN[0], (3024, 1964), (1662, 1080)),
            (SCREEN[0], (1024, 768), (1024, 768)),
            (SCREEN[3], (5120, 2880), (3840, 2160)),
            (SCREEN[1], (801, 601), (800, 600)),
            (SCREEN[1], (3000, 1), (3000, 2)),
        ] {
            assert_eq!(fit(preset, size), taken, "{size:?}");
        }
    }

    /// A picture of one colour, its rows longer than the picture is wide.
    fn one_colour(width: u32, height: u32, [y, u, v]: [u8; 3], hd: bool) -> Option<Raw> {
        let across = width as usize + 7;
        let step = (width as usize).div_ceil(2) * 2 + 10;
        let luma = vec![y; across * height as usize];
        let chroma: Vec<u8> = (0..step * (height as usize).div_ceil(2))
            .map(|i| if (i % step).is_multiple_of(2) { u } else { v })
            .collect();
        Nv12 {
            luma: (&luma, across),
            chroma: (&chroma, step),
            width,
            height,
            hd,
        }
        .i420()
    }

    #[test]
    fn a_lent_picture_becomes_i420_in_bt601() {
        // Pure red, green and blue of video range in BT.709, then in BT.601.
        let colours = [
            ([63, 102, 240], [82, 90, 240]),
            ([173, 42, 26], [145, 54, 34]),
            ([32, 240, 118], [41, 240, 110]),
            ([126, 128, 128], [126, 128, 128]),
        ];
        for (hd, sd) in colours {
            for (width, height) in [(6, 4), (7, 5)] {
                let raw = one_colour(width, height, hd, true).unwrap();
                assert_eq!(raw.data.len(), i420_size(width, height));
                let luma = (width * height) as usize;
                let half = (raw.data.len() - luma) / 2;
                let planes = [
                    &raw.data[..luma],
                    &raw.data[luma..luma + half],
                    &raw.data[luma + half..],
                ];
                for (plane, want) in planes.into_iter().zip(sd) {
                    let near = |x: &u8| x.abs_diff(want) <= 1;
                    assert!(plane.iter().all(near), "{hd:?}: {plane:?}, not {want}");
                }
                // One that is BT.601 already keeps its values.
                let same = one_colour(width, height, sd, false).unwrap();
                assert!(same.data[..luma].iter().all(|y| *y == sd[0]));
                assert!(same.data[luma..luma + half].iter().all(|u| *u == sd[1]));
                assert!(same.data[luma + half..].iter().all(|v| *v == sd[2]));
            }
        }
        let short = Nv12 {
            luma: (&[0; 15], 4),
            chroma: (&[0; 8], 4),
            width: 4,
            height: 4,
            hd: false,
        };
        assert!(short.i420().is_none());
    }
}
