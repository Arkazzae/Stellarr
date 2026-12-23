//! `--pacing`: how evenly frames reach the display while something moves.
//! The window draws as it does for a person, by the clock and on demand, and
//! a script on a thread of its own scrolls, turns a wheel and changes the
//! view, as input that comes when it likes. `STELLARR_PACING=hand` leaves
//! the scrolling to whoever sits there.
mod rooms;

use crate::Wake;
use rooms::Rooms;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use stellarr_ui::animation::{ScrollCurve, ScrollDuration};
use winit::{
    event::{MouseScrollDelta, WindowEvent},
    event_loop::EventLoopProxy,
    window::{Window, WindowLevel},
};

/// What moves for a while, each measured apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// A touchpad under fingers at an even speed.
    Touchpad,
    /// What runs on once they left it.
    Momentum,
    /// Single notches of a mouse wheel, which ease.
    Wheel,
    /// Rooms, whose messages and pictures follow, and the settings.
    Views,
    /// Whatever the person does.
    Hand,
}

/// One step of the script.
pub enum Step {
    /// The window comes over all others, or is looked at whether it did.
    Raise,
    Part(Part),
    /// So many pixels from a touchpad, up the history.
    Pixels(f64),
    Notch,
    /// Opens a room, or the settings, or closes those.
    View(Option<usize>),
    /// The messages of a room came.
    Room(usize),
    /// A picture the scene asked for came, by its path.
    Picture(String, Option<stellarr_client::images::Picture>),
    End,
}
impl Step {
    /// What the app has to take in with it.
    pub fn name(&self) -> Option<&'static str> {
        Some(match self {
            Self::Pixels(_) => "a touchpad's report",
            Self::Notch => "a wheel's notch",
            Self::View(_) => "a change of view",
            Self::Room(_) => "a room's messages",
            Self::Picture(..) => "a picture",
            Self::Raise | Self::Part(_) | Self::End => return None,
        })
    }
}

/// A touchpad's speed, in pixels a second, and its reports a second.
const SPEED: f64 = 900.;
const REPORTS: f64 = 125.;
/// The speed momentum starts at, how long it takes to fall to a third or so
/// of it, and the reports a second it comes in.
const FLUNG: f64 = 2400.;
const FADES: f64 = 0.325;
const FLUNG_REPORTS: f64 = 60.;
/// A wheel's notch on macOS and Windows alike: three lines.
const LINES: f32 = 3.;
const NOTCHES: usize = 8;
/// The views gone through, and how often.
const VIEWS: [Option<usize>; 5] = [Some(1), Some(2), Some(0), None, None];
const ROUNDS: usize = 3;
/// How long the script waits for a window that other ones cover.
const COVERED: Duration = Duration::from_secs(20);
/// How many of the frames that took longest the report tells of.
const LONGEST: usize = 8;

/// How far fingers or their momentum have scrolled after `t` seconds.
fn way(part: Part, t: f64) -> f64 {
    let t = t.max(0.);
    match part {
        Part::Momentum => FLUNG * FADES * (1. - (-t / FADES).exp()),
        _ => SPEED * t,
    }
}

/// The script, each step at its seconds after the start.
fn script(by_hand: bool) -> Vec<(f64, Step)> {
    let mut at = 0.;
    let mut steps = Vec::new();
    if by_hand {
        steps.push((at, Step::Part(Part::Hand)));
        steps.push((at + 15., Step::End));
        return steps;
    }
    for (part, every, reports) in [
        (Part::Touchpad, 1. / REPORTS, 375),
        (Part::Momentum, 1. / FLUNG_REPORTS, 90),
    ] {
        steps.push((at, Step::Part(part)));
        for n in 1..=reports {
            let [from, to] = [n - 1, n].map(|n| way(part, f64::from(n) * every));
            steps.push((at + f64::from(n) * every, Step::Pixels(to - from)));
        }
        at += f64::from(reports) * every + 0.5;
    }
    steps.push((at, Step::Part(Part::Wheel)));
    for _ in 0..NOTCHES {
        at += 0.5;
        steps.push((at, Step::Notch));
    }
    at += 0.5;
    steps.push((at, Step::Part(Part::Views)));
    for view in VIEWS.repeat(ROUNDS) {
        at += 0.5;
        steps.push((at, Step::View(view)));
        if let Some(room) = view {
            steps.push((at + rooms::ANSWER.as_secs_f64(), Step::Room(room)));
        }
    }
    steps.push((at + 0.5, Step::End));
    steps
}

/// When something was so, for as long as the app has run.
#[derive(Default)]
struct Spells {
    since: Option<Instant>,
    past: Vec<(Instant, Instant)>,
}
impl Spells {
    fn turn(&mut self, on: bool) {
        match self.since {
            None if on => self.since = Some(Instant::now()),
            Some(from) if !on => {
                self.since = None;
                self.past.push((from, Instant::now()))
            }
            _ => {}
        }
    }
    /// The seconds of it from one moment to another.
    fn within(&self, from: Instant, to: Instant) -> f64 {
        let spells = self.past.iter().copied();
        spells
            .chain(self.since.map(|since| (since, to)))
            .map(|(a, b)| seconds(a.max(from), b.min(to)).max(0.))
            .fold(0., |sum, spell| sum + spell)
    }
    fn count(&self) -> usize {
        self.past.len() + usize::from(self.since.is_some())
    }
}

/// When the main window went through each step of a frame.
pub struct Times {
    /// It asked for a picture to draw into, and had it.
    pub asked: Instant,
    pub started: Instant,
    /// What moves had moved, all was painted, and the GPU had it.
    pub moved: Instant,
    pub painted: Instant,
    pub submitted: Instant,
    /// It was given to the display, and nothing was left to do.
    pub given: Instant,
    pub done: Instant,
}

/// A frame of the main window.
struct Frame {
    /// The moment the scene was drawn at.
    at: Instant,
    /// How long it waited for a picture to draw into, and then took.
    waited: Duration,
    worked: Duration,
    /// The parts of the work, and what came after it.
    spent: [Duration; 4],
    /// What the app took in since the frame before, and the bytes that went
    /// to the GPU.
    took: Duration,
    uploaded: u64,
    given: Instant,
    /// Its number for the display, and when that showed it.
    #[cfg_attr(not(target_os = "macos"), expect(dead_code))]
    number: u64,
    shown: Option<Instant>,
    /// Where the messages stood, and how many reports of a touchpad or a
    /// wheel came since the frame before.
    y: f64,
    reports: usize,
}

/// A motion of its own among the frames: which they are, and how far it had
/// scrolled at a moment.
struct Run<'a> {
    frames: &'a [Frame],
    ideal: Option<Box<dyn Fn(Instant) -> f64 + 'a>>,
}

pub struct Pacing {
    start: Instant,
    /// Lets the script begin, and how often it has asked for that.
    ready: Arc<AtomicBool>,
    asked: usize,
    /// While other windows covered this one or another had the keyboard.
    covered: Spells,
    away: Spells,
    parts: Vec<(Part, Instant)>,
    /// When each notch and each change of view began, with the scene's clock
    /// and the pixels of a notch.
    begun: Vec<(Instant, u64, f64)>,
    frames: Vec<Frame>,
    reports: usize,
    /// What was taken in, how long each took, and that of all since the last
    /// frame.
    taken: Vec<(&'static str, Duration)>,
    took: Duration,
    refresh: Duration,
    rooms: Rooms,
    by_hand: bool,
    /// Whether the app was the active one when last looked at.
    #[cfg(target_os = "macos")]
    active: bool,
    #[cfg(target_os = "macos")]
    display: Option<stellarr_client::display::Shown>,
}

impl Pacing {
    /// Starts the script; the window is measured from here on.
    pub fn new(window: &Window, wake: EventLoopProxy<Wake>) -> Self {
        let by_hand = std::env::var("STELLARR_PACING").is_ok_and(|v| v == "hand");
        let rooms = Rooms::new();
        rooms.answer(wake.clone());
        let ready = Arc::new(AtomicBool::new(false));
        let go = ready.clone();
        std::thread::spawn(move || {
            #[cfg(target_os = "macos")]
            stellarr_client::display::prompt();
            let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
            // The first frames are the window's own, then come the messages.
            wait(300);
            let _ = wake.send_event(Wake::Pace(Step::Room(0)));
            wait(700);
            let asked = Instant::now();
            while !go.load(Ordering::Acquire) {
                let step = if asked.elapsed() < COVERED {
                    Step::Raise
                } else {
                    Step::End
                };
                let over = matches!(step, Step::End);
                if wake.send_event(Wake::Pace(step)).is_err() || over {
                    return;
                }
                wait(250);
            }
            wait(1000);
            let start = Instant::now();
            for (at, step) in script(by_hand) {
                let due = start + Duration::from_secs_f64(at);
                std::thread::sleep(due.saturating_duration_since(Instant::now()));
                if wake.send_event(Wake::Pace(step)).is_err() {
                    return;
                }
            }
        });
        let start = Instant::now();
        Self {
            start,
            ready,
            asked: 0,
            covered: Spells::default(),
            away: Spells {
                since: Some(start),
                past: Vec::new(),
            },
            parts: Vec::new(),
            begun: Vec::new(),
            frames: Vec::new(),
            reports: 0,
            taken: Vec::new(),
            took: Duration::ZERO,
            refresh: crate::beat::refresh(window),
            rooms,
            by_hand,
            #[cfg(target_os = "macos")]
            active: false,
            #[cfg(target_os = "macos")]
            display: crate::address(window).and_then(stellarr_client::display::Shown::follow),
        }
    }

    /// What the window shows meanwhile.
    pub fn rooms(&self) -> &Rooms {
        &self.rooms
    }

    /// The open room has no messages. A person opened it: the script sends
    /// those of its rooms by itself, as it does the first one's.
    pub fn empty(&self, room: usize) {
        if self.by_hand && self.asked > 0 {
            self.rooms.opened(room)
        }
    }

    /// Brings the window over all others, where it stays, so that neither the
    /// shell it was started from nor a click elsewhere covers it. The script
    /// begins once it shows. A person's window stays an ordinary one, and is
    /// waited for until it has the keyboard.
    pub fn raise(&mut self, window: &Window) {
        self.asked += 1;
        self.look(window);
        let waits = self.covered.since.is_some() || self.by_hand && self.away.since.is_some();
        if self.asked > 1 && !waits {
            self.ready.store(true, Ordering::Release);
            return;
        }
        if self.by_hand {
            if self.asked == 1 {
                window.set_maximized(true);
                window.focus_window();
                println!("click the window, then scroll and change views for 15 s");
            }
            return;
        }
        if self.asked == 1 {
            window.set_maximized(true);
            window.set_window_level(WindowLevel::AlwaysOnTop);
        }
        #[cfg(target_os = "macos")]
        if let Some(view) = crate::address(window) {
            stellarr_client::display::raise(view)
        }
        if self.asked == 5 {
            let most = COVERED.as_secs();
            println!("the window is covered: waiting for up to {most} s until it is not");
        }
    }
    /// Where the system can be asked how the window stands, its word counts.
    fn look(&mut self, window: &Window) {
        #[cfg(target_os = "macos")]
        if let Some([seen, keyboard, active]) =
            crate::address(window).and_then(stellarr_client::display::stands)
        {
            self.covered.turn(!seen);
            self.away.turn(!keyboard);
            self.active = active;
        }
        #[cfg(not(target_os = "macos"))]
        let _ = window;
    }
    /// What the window is told of itself.
    pub fn told(&mut self, event: &WindowEvent) {
        match event {
            WindowEvent::Occluded(hidden) => self.covered.turn(*hidden),
            WindowEvent::Focused(focused) => self.away.turn(!focused),
            _ => {}
        }
    }

    pub fn part(&self) -> Option<Part> {
        self.parts.last().map(|p| p.0)
    }
    pub fn begin(&mut self, part: Part) {
        self.parts.push((part, Instant::now()));
    }
    /// A notch of so many pixels or a change of view, at `now` for the scene.
    pub fn begun(&mut self, now: u64, pixels: f64) {
        self.begun.push((Instant::now(), now, pixels));
    }
    /// A touchpad or a wheel reported.
    pub fn reported(&mut self) {
        self.reports += 1;
    }

    /// The number the display knows the frame just acquired by.
    pub fn number(&self) -> u64 {
        #[cfg(target_os = "macos")]
        if let Some(display) = &self.display {
            return display.last();
        }
        0
    }
    /// The app took in what `name` stands for.
    pub fn took(&mut self, name: &'static str, took: Duration) {
        self.taken.push((name, took));
        self.took += took;
    }
    /// A frame of the moment `at` was presented, with the bytes that went to
    /// the GPU for it and where the messages stood in it.
    pub fn frame(&mut self, number: u64, at: Instant, t: &Times, uploaded: u64, y: Option<u64>) {
        self.frames.push(Frame {
            at,
            waited: t.started - t.asked,
            worked: t.submitted - t.started,
            spent: [
                t.moved - t.started,
                t.painted - t.moved,
                t.submitted - t.painted,
                t.done - t.submitted,
            ],
            took: std::mem::take(&mut self.took),
            uploaded,
            given: t.given,
            number,
            shown: None,
            y: y.unwrap_or_default() as f64,
            reports: std::mem::take(&mut self.reports),
        });
    }

    /// Prints what each part came to.
    pub fn report(&mut self, window: &Window) {
        self.look(window);
        #[cfg(target_os = "macos")]
        if let Some(display) = &self.display {
            for (number, shown) in display.told() {
                if let Ok(i) = self.frames.binary_search_by_key(&number, |f| f.number) {
                    self.frames[i].shown = shown;
                }
            }
        }
        let told = self.frames.iter().any(|f| f.shown.is_some());
        println!(
            "{:.1} Hz, times {}",
            1. / self.refresh.as_secs_f64(),
            if told {
                "as the display showed the frames"
            } else {
                "as the app presented the frames: this display does not tell"
            }
        );
        let now = Instant::now();
        let when = |f: Option<&Frame>| f.map_or(f64::NAN, |f| seconds(self.start, f.given));
        println!(
            "window: {} frames, from {:.1} to {:.1} s of {:.1}; covered {} times, for {:.1} s; \
             without the keyboard {} times, for {:.1} s",
            self.frames.len(),
            when(self.frames.first()),
            when(self.frames.last()),
            seconds(self.start, now),
            self.covered.count(),
            self.covered.within(self.start, now),
            self.away.count(),
            self.away.within(self.start, now),
        );
        #[cfg(target_os = "macos")]
        println!(
            "the app {} the active one",
            if self.active { "is" } else { "is not" }
        );
        if self.parts.is_empty() {
            println!("nothing measured: the window stayed covered");
        }
        for (i, &(part, from)) in self.parts.iter().enumerate() {
            let to = self.parts.get(i + 1).map(|next| next.1);
            let frames = between(&self.frames, from, to);
            let covered = self.covered.within(from, to.unwrap_or(now));
            if covered > 0. {
                println!("{part:?}: not measured, the window was covered for {covered:.1} s of it");
                continue;
            }
            println!("{part:?}: {} frames", frames.len());
            if frames.is_empty() {
                continue;
            }
            if told {
                let unseen = frames.iter().filter(|f| f.shown.is_none()).count();
                if unseen > 0 {
                    println!("  never shown: {unseen}");
                }
            }
            for line in self.lines(part, from, frames, told) {
                println!("  {line}");
            }
        }
        self.tell_longest();
    }

    /// Prints how long the app took over what came in, and the frames that
    /// held it up longest.
    fn tell_longest(&self) {
        let ms = |d: Duration| d.as_secs_f64() * 1000.;
        let mut names: Vec<_> = self.taken.iter().map(|t| t.0).collect();
        names.sort_unstable();
        names.dedup();
        println!("taking in, ms:");
        for name in names {
            let of = self.taken.iter().filter(|t| t.0 == name);
            let took: Vec<_> = of.map(|t| ms(t.1)).collect();
            println!("  {name}, {} times: {}", took.len(), spread(took));
        }
        let held = |f: &Frame| f.took + f.spent.iter().sum::<Duration>();
        let mut frames: Vec<_> = self.frames.iter().collect();
        frames.sort_by_key(|f| std::cmp::Reverse(held(f)));
        println!("the longest frames, ms with what came in before them:");
        for f in frames.into_iter().take(LONGEST) {
            let part = self.parts.iter().rev().find(|p| p.1 <= f.given);
            let part = part.map_or("before the script".into(), |p| format!("{:?}", p.0));
            let [moved, painted, submitted, rest] = f.spent.map(ms);
            println!(
                "  {:.1} at {:.2} s, {part}: taking in {:.1}, moving {moved:.1}, painting \
                 {painted:.1}, to the GPU {submitted:.1} with {:.1} MiB, afterwards {rest:.1}",
                ms(held(f)),
                seconds(self.start, f.given),
                ms(f.took),
                f.uploaded as f64 / 1_048_576.,
            );
        }
    }

    /// The motions of one part.
    fn runs<'a>(&'a self, part: Part, from: Instant, frames: &'a [Frame]) -> Vec<Run<'a>> {
        match part {
            Part::Touchpad | Part::Momentum => vec![Run {
                frames,
                ideal: Some(Box::new(move |t| -way(part, seconds(from, t)))),
            }],
            Part::Hand => frames
                .chunk_by(|a, b| b.given - a.given < Duration::from_millis(100))
                .map(|frames| Run {
                    frames,
                    ideal: None,
                })
                .collect(),
            Part::Wheel | Part::Views => self
                .begun
                .iter()
                .filter(|(at, ..)| *at >= from)
                .take(if part == Part::Wheel {
                    NOTCHES
                } else {
                    VIEWS.len() * ROUNDS
                })
                .map(|&(at, now, pixels)| Run {
                    // Both motions are over by then.
                    frames: between(frames, at, Some(at + Duration::from_millis(300))),
                    ideal: (part == Part::Wheel).then(|| eased(at, now, -pixels)),
                })
                .collect(),
        }
    }

    fn lines(&self, part: Part, from: Instant, frames: &[Frame], told: bool) -> Vec<String> {
        let runs = self.runs(part, from, frames);
        let out = |f: &Frame| if told { f.shown } else { Some(f.given) };
        let ms = |d: Duration| d.as_secs_f64() * 1000.;
        let refresh = ms(self.refresh);
        let mut lines = Vec::new();
        let mut gaps = Vec::new();
        for run in &runs {
            let shown: Vec<_> = run.frames.iter().filter_map(out).collect();
            gaps.extend(shown.windows(2).map(|w| seconds(w[0], w[1]) * 1000.));
        }
        let late = gaps.iter().filter(|&&gap| gap > 1.5 * refresh).count();
        let gaps = spread(gaps);
        lines.push(format!(
            "between frames, ms: {gaps}, over 1.5 refreshes: {late}"
        ));
        let all = || runs.iter().flat_map(|run| run.frames);
        let waits = spread(all().map(|f| ms(f.waited)).collect());
        lines.push(format!("waiting for a picture, ms: {waits}"));
        let work = spread(all().map(|f| ms(f.worked)).collect());
        lines.push(format!("drawing, ms: {work}"));
        let mut lag: Vec<_> = all()
            .filter_map(|f| out(f).map(|shown| seconds(f.at, shown) * 1000.))
            .collect();
        lag.sort_unstable_by(f64::total_cmp);
        let usual = at(&lag, 50);
        let within = at(&lag, 95) - at(&lag, 5);
        lines.push(format!(
            "from the moment a frame shows to the display, ms: {}, 90 % within {within:.1}",
            spread(lag)
        ));
        // Against the frames of an even motion, as long after the clock.
        let late = Duration::from_secs_f64(usual.max(0.) / 1000.);
        let mut off = Vec::new();
        for run in &runs {
            let Some(ideal) = &run.ideal else { continue };
            let due = |t: Instant| ideal(t.checked_sub(late).unwrap_or(t));
            let shown: Vec<_> = run
                .frames
                .iter()
                .filter_map(|f| Some((out(f)?, f.y)))
                .collect();
            off.extend(
                shown
                    .windows(2)
                    .map(|w| ((w[1].1 - w[0].1) - (due(w[1].0) - due(w[0].0))).abs()),
            );
        }
        if !off.is_empty() {
            lines.push(format!("steps off the even ones, px: {}", spread(off)));
        }
        if matches!(part, Part::Touchpad | Part::Momentum | Part::Hand) {
            let mut frames = [0; 4];
            for f in all() {
                frames[f.reports.min(3)] += 1;
            }
            let [none, one, two, more] = frames;
            lines.push(format!(
                "frames by reports in them: none {none}, one {one}, two {two}, more {more}"
            ));
        }
        if part == Part::Views {
            let begun = self.begun.iter().filter(|b| b.0 >= from);
            let first = runs.iter().zip(begun).filter_map(|(run, begun)| {
                let f = run.frames.first()?;
                Some((seconds(begun.0, out(f)?) * 1000., ms(f.worked)))
            });
            let (seen, work): (Vec<_>, Vec<_>) = first.unzip();
            lines.push(format!(
                "to the first frame of a view, ms: {}",
                spread(seen)
            ));
            lines.push(format!("drawing that one, ms: {}", spread(work)));
        }
        lines
    }
}

/// Where a notch of `pixels` that came at `began`, `now` for the scene, has
/// scrolled to at a moment.
fn eased(began: Instant, now: u64, pixels: f64) -> Box<dyn Fn(Instant) -> f64> {
    let curve = ScrollCurve::new(ScrollDuration::Wheel, 0., pixels, now);
    Box::new(move |t| {
        let t = now as f64 + seconds(began, t).max(0.) * 1000.;
        let [a, b] = [t.floor(), t.ceil()].map(|t| curve.value(t as u64));
        a + (b - a) * t.fract()
    })
}

/// A notch as winit has it, up the history.
pub fn notch() -> MouseScrollDelta {
    MouseScrollDelta::LineDelta(0., LINES)
}

/// The frames presented from one moment to another.
fn between(frames: &[Frame], from: Instant, to: Option<Instant>) -> &[Frame] {
    let start = frames.partition_point(|f| f.given < from);
    let end = to.map_or(frames.len(), |to| frames.partition_point(|f| f.given < to));
    &frames[start..end.max(start)]
}

/// The seconds from one moment to another, below zero for one before it.
fn seconds(from: Instant, to: Instant) -> f64 {
    to.saturating_duration_since(from).as_secs_f64()
        - from.saturating_duration_since(to).as_secs_f64()
}

/// The value that `q` percent of the sorted ones do not exceed.
fn at(sorted: &[f64], q: usize) -> f64 {
    let i = (sorted.len() * q).div_ceil(100).max(1) - 1;
    sorted.get(i).copied().unwrap_or(f64::NAN)
}

fn spread(mut values: Vec<f64>) -> String {
    values.sort_unstable_by(f64::total_cmp);
    let [p50, p95, p99] = [50, 95, 99].map(|q| at(&values, q));
    let most = values.last().copied().unwrap_or(f64::NAN);
    format!("p50={p50:.1} p95={p95:.1} p99={p99:.1} most={most:.1}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_scrolls_as_far_as_the_way_it_is_held_against() {
        let steps = script(false);
        assert!(steps.is_sorted_by(|a, b| a.0 <= b.0));
        assert!(matches!(steps.last(), Some((_, Step::End))));
        let mut part = None;
        let mut gone = [0.; 2];
        for (_, step) in &steps {
            match step {
                Step::Part(next) => part = Some(*next),
                Step::Pixels(by) => gone[usize::from(part == Some(Part::Momentum))] += by,
                _ => {}
            }
        }
        assert!((gone[0] - way(Part::Touchpad, 3.)).abs() < 1e-6);
        assert!((gone[1] - way(Part::Momentum, 1.5)).abs() < 1e-6);
    }

    #[test]
    fn percentiles_take_the_value_that_many_do_not_exceed() {
        let ten: Vec<_> = (1..=10).map(f64::from).collect();
        assert_eq!([at(&ten, 5), at(&ten, 50), at(&ten, 95)], [1., 5., 10.]);
        assert!(at(&[], 50).is_nan());
    }

    #[test]
    fn a_spell_counts_for_the_part_it_falls_into() {
        let start = Instant::now();
        let after = |s: u64| start + Duration::from_secs(s);
        let mut spells = Spells {
            since: None,
            past: vec![(after(1), after(3))],
        };
        assert_eq!(spells.within(after(0), after(2)), 1.);
        assert_eq!(spells.within(after(3), after(9)), 0.);
        // One that lasts reaches to the end.
        spells.since = Some(after(5));
        assert_eq!(spells.within(after(0), after(9)), 6.);
        assert_eq!(spells.within(after(3), after(4)), 0.);
        assert_eq!(spells.count(), 2);
        spells.turn(false);
        spells.turn(false);
        assert_eq!((spells.count(), spells.since), (2, None));
    }

    /// Frames a refresh apart that show an even motion are not off it, and
    /// one that comes late is off by the way of the time it was late.
    #[test]
    fn an_even_motion_has_even_steps() {
        let start = Instant::now();
        let after = |ms: u64| start + Duration::from_millis(ms);
        let mut pacing = Pacing {
            start,
            ready: Default::default(),
            asked: 0,
            covered: Spells::default(),
            away: Spells::default(),
            parts: vec![(Part::Touchpad, start)],
            begun: vec![],
            frames: vec![],
            reports: 0,
            taken: vec![],
            took: Duration::ZERO,
            refresh: Duration::from_millis(20),
            rooms: Rooms::new(),
            by_hand: false,
            #[cfg(target_os = "macos")]
            active: true,
            #[cfg(target_os = "macos")]
            display: None,
        };
        for n in 1..=20 {
            pacing.frames.push(Frame {
                at: after(n * 20),
                waited: Duration::ZERO,
                worked: Duration::from_millis(1),
                spent: [Duration::ZERO; 4],
                took: Duration::ZERO,
                uploaded: 0,
                given: after(n * 20 + 5),
                number: 0,
                shown: None,
                y: -way(Part::Touchpad, n as f64 * 0.02),
                reports: 2,
            });
        }
        let lines = |pacing: &Pacing| {
            let lines = pacing.lines(Part::Touchpad, start, &pacing.frames, false);
            lines.join("\n")
        };
        let even = lines(&pacing);
        assert!(even.contains("over 1.5 refreshes: 0"), "{even}");
        assert!(even.contains("90 % within 0.0"), "{even}");
        let steps = "steps off the even ones, px: p50=0.0 p95=0.0 p99=0.0 most=0.0";
        assert!(even.contains(steps), "{even}");
        assert!(even.contains("two 20"), "{even}");
        // The tenth frame is shown 19 ms late, right before the eleventh.
        pacing.frames[9].given = after(224);
        let late = lines(&pacing);
        assert!(late.contains("over 1.5 refreshes: 1"), "{late}");
        assert!(late.contains("p99=17.1 most=17.1"), "{late}");
    }
}
