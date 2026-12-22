//! `stellarr-desktop --engine-test`: whether the engine that came with this
//! app starts on this system and draws, in the sandbox a page would get, and
//! how many pictures a second the app gets of a page that moves. Checks of a
//! package run it, and somebody whose activities do not start or move badly
//! can. It shows a page of the helper's own (`host/test.html`), framed as an
//! activity is, and reaches nothing on a network.
use super::super::picture_size;
use super::*;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Instant;
use stellarr_engine::wire::HELD;
use stellarr_engine::{Picture, ToHelper};

const ORIGIN: &str = "https://engine.test";
/// The first start after an installation reads a few hundred megabytes, which
/// the system may look through first.
const FIRST_START: Duration = Duration::from_secs(60);
/// The boxes the page is measured in and the display's scale: a call's stage
/// on a common display, and a window on a sharp one.
const BOXES: [(u32, u32, f32); 2] = [(1280, 720, 1.), (1440, 900, 2.)];
/// How long the page runs in a box before it is measured, and how long then.
const SETTLES: Duration = Duration::from_secs(1);
const MEASURED: Duration = Duration::from_secs(4);
/// The numbers the page's frames go through (`host/test.html`).
const NUMBERS: u32 = 1 << 14;

impl Setup {
    /// What the engine is, how soon it drew and how evenly, or why it did
    /// not.
    pub(in super::super) fn check(mut self) -> Result<String, String> {
        self.patience = FIRST_START;
        self.switches
            .push("host-resolver-rules=MAP * ~NOTFOUND".into());
        let page = Open {
            origin: ORIGIN.into(),
            src: format!("{ORIGIN}/_stellarr/host/test.html"),
            title: "Test".into(),
            locale: "en".into(),
            ..Default::default()
        };
        let started = Instant::now();
        let profile = self.profile().map_err(|e| e.to_string())?;
        let (engine, said) = self
            .spawn(&profile, &page, Box::new(|| ()))
            .map_err(|e| format!("the engine did not start: {e}"))?;
        let ready = started.elapsed();
        let mut test = Test {
            engine: &engine,
            said,
            hello: None,
            picture: Picture::default(),
            held: 0,
        };
        let drew = test.run(page, started, ready);
        let closed = engine.close(Duration::from_secs(10));
        let _ = std::fs::remove_dir_all(&profile);
        let drew = drew?;
        if !closed.is_some_and(|status| status.success()) {
            return Err(format!("the engine did not close: {closed:?}"));
        }
        Ok(drew)
    }
}

/// The page while it is tested.
struct Test<'a> {
    engine: &'a Engine,
    said: Receiver<FromHelper>,
    /// The engine's version, and whether it runs in its sandbox.
    hello: Option<(String, bool)>,
    picture: Picture,
    /// The pictures the helper could not hand over, as the app held every
    /// slot for one.
    held: usize,
}

impl Test<'_> {
    fn run(&mut self, page: Open, started: Instant, ready: Duration) -> Result<String, String> {
        let mut page = Some(page);
        let mut rates = String::new();
        let mut first = None;
        for (width, height, scale) in BOXES {
            let (width, height, scale) = picture_size(width, height, scale);
            self.send(ToHelper::Resize {
                width,
                height,
                scale,
            })?;
            if let Some(page) = page.take() {
                self.send(ToHelper::Open(page))?;
            }
            let drawn = self.until(Instant::now() + FIRST_START, |p| {
                (p.width, p.height) == (width, height)
            })?;
            let (from, _) = drawn.ok_or("the engine drew nothing")?;
            first.get_or_insert(from - started);
            self.until(from + SETTLES, |_| false)?;
            rates += &self.rate(width, height)?;
        }
        let (version, sandbox) = self.hello.take().ok_or("it said no hello")?;
        Ok(format!(
            "{version}, sandbox {}, ready after {} ms, first picture after {} ms{rates}",
            if sandbox { "on" } else { "off" },
            ready.as_millis(),
            first.unwrap_or_default().as_millis()
        ))
    }

    fn send(&self, message: ToHelper) -> Result<(), String> {
        self.engine.send(&message).map_err(|e| e.to_string())
    }

    /// Takes the pictures that come until `end`, or until one of the page is
    /// `enough`: when that came, and the number of the frame in it.
    fn until(
        &mut self,
        end: Instant,
        mut enough: impl FnMut(&Picture) -> bool,
    ) -> Result<Option<(Instant, u32)>, String> {
        loop {
            match self
                .said
                .recv_timeout(end.saturating_duration_since(Instant::now()))
            {
                Ok(FromHelper::Hello {
                    engine, sandbox, ..
                }) => self.hello = Some((engine, sandbox)),
                Ok(FromHelper::Frame {
                    slot,
                    width,
                    height,
                    dirty,
                }) => {
                    let came = Instant::now();
                    self.picture
                        .take(self.engine, slot, width, height, dirty)
                        .map_err(|e| e.to_string())?;
                    if let Some(number) = number(&self.picture).filter(|_| enough(&self.picture)) {
                        return Ok(Some((came, number)));
                    }
                }
                Ok(FromHelper::Console { text, .. }) if text == HELD => self.held += 1,
                Ok(FromHelper::Closed) | Err(RecvTimeoutError::Disconnected) => {
                    return Err("the engine ended before it drew".into());
                }
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => return Ok(None),
            }
        }
    }

    /// A line on the pictures of the moving page that come in a while: those
    /// with a new frame of the page in them, the frames it drew meanwhile and
    /// where the others went, and how far apart the pictures were.
    fn rate(&mut self, width: u32, height: u32) -> Result<String, String> {
        let (end, held) = (Instant::now() + MEASURED, self.held);
        let mut came: Vec<(Instant, u32)> = vec![];
        while let Some(new) = self.until(end, |_| true)? {
            if came.last().is_none_or(|last| last.1 != new.1) {
                came.push(new)
            }
        }
        let ([first, .., last], mut apart) = (&came[..], gaps(&came)) else {
            return Err(format!("the pictures stopped at {width}x{height}"));
        };
        apart.sort_unstable_by(f64::total_cmp);
        let seconds = (last.0 - first.0).as_secs_f64();
        let drawn = (last.1 + NUMBERS - first.1) % NUMBERS;
        // The engine itself leaves out a frame that is not ready when the
        // view is drawn, if the next one is by the time it is drawn again.
        let left_out = (drawn as usize).saturating_sub(apart.len());
        let held = self.held - held;
        Ok(format!(
            "\n{width}x{height}: {:.1} pictures a second of the {:.1} frames the page drew ({left_out} left out, the app late {held} times), {:.1} ms apart, 95 % within {:.1} ms, at most {:.1} ms",
            apart.len() as f64 / seconds,
            f64::from(drawn) / seconds,
            apart[apart.len() / 2],
            apart[(apart.len() * 95).div_ceil(100) - 1],
            apart[apart.len() - 1]
        ))
    }
}

/// The milliseconds from each picture to the next.
fn gaps(came: &[(Instant, u32)]) -> Vec<f64> {
    let gap = |pair: &[(Instant, u32)]| (pair[1].0 - pair[0].0).as_secs_f64() * 1000.;
    came.windows(2).map(gap).collect()
}

/// The number of the page's frame in a picture, from the squares along its
/// top; None for a picture without them.
fn number(p: &Picture) -> Option<u32> {
    let side = p.width / 16;
    let lit = |i: u32| {
        let at = 4 * (side / 2 * p.width + side * i + side / 2) as usize;
        p.rgba.get(at).is_some_and(|red| *red > 127)
    };
    let bits = (2..16).map(|i| u32::from(lit(i)) << (i - 2));
    (side > 0 && lit(0) && !lit(1)).then(|| bits.sum())
}
