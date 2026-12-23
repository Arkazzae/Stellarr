//! Scrolling eased as Chrome eases it on the web client's systems: a mouse
//! wheel's notch or a scrolling key moves along Chromium's curve, see
//! [ScrollCurve], and the next notch while it runs moves the target and
//! keeps the speed. A touchpad's pixels scroll at once, as in the browser,
//! and so does everything under reduced motion, or where the host draws no
//! frames between inputs, as the tests and the scripted runs do not.
//!
//! The way back to the newest message and a jump glide as the web's
//! `scrollTo({ behavior: "smooth" })` does, after a place that may move
//! while they travel (`useTranscriptScroll.ts`).
use super::*;
use std::cell::Cell;
use stellarr_ui::animation::{FlingCurve, ScrollCurve, ScrollDuration};
use stellarr_ui::motion::{self, Timing};

thread_local! {
    /// Set by a host that draws frames while something moves; per thread,
    /// so a test that turns it on leaves the others alone.
    static SMOOTH: Cell<bool> = const { Cell::new(false) };
}

/// Turns eased scrolling on or off for scenes on this thread.
pub fn smooth_scrolling(on: bool) {
    SMOOTH.set(on);
}

/// Whether this thread's scenes ease their scrolling.
pub(crate) fn eased() -> bool {
    SMOOTH.get()
}

/// `cc::kPixelsPerLineStep`: an arrow key's scroll.
pub(crate) const LINE_STEP: i64 = 40;

/// `cc::ScrollUtils::CalculatePageStep`: seven eighths of the view, which
/// on macOS keeps at most 40 px of the last page in view.
pub(crate) fn page_step(view: u32) -> i64 {
    let fraction = (f64::from(view) * 0.875) as i64;
    let overlap = if cfg!(target_os = "macos") {
        i64::from(view) - 40
    } else {
        i64::MIN
    };
    fraction.max(overlap).max(1)
}

/// How far `key` scrolls a pane `view` high, once no control in it takes the
/// key.
pub(crate) fn key_step(key: Key, view: u32) -> Option<i64> {
    Some(match key {
        Key::Up => -LINE_STEP,
        Key::Down => LINE_STEP,
        Key::PageUp => -page_step(view),
        Key::PageDown => page_step(view),
        Key::Home => i64::MIN,
        Key::End => i64::MAX,
        _ => return None,
    })
}

/// For a list that moves by whole rows: what was scrolled on toward the next
/// one, since a scroll comes in many small parts.
#[derive(Default)]
pub(crate) struct Steps(i64);
impl Steps {
    /// How many rows of `row` pixels `delta` brings.
    pub(crate) fn by(&mut self, delta: i64, row: i64) -> isize {
        if self.0.signum() == -delta.signum() {
            self.0 = 0;
        }
        let rest = self.0.saturating_add(delta);
        self.0 = rest % row;
        (rest / row) as isize
    }
}

/// How Chrome scrolls a list `px` pixels for a script that asks for
/// `behavior: "smooth"`, for [stellarr_ui::paint::Surface::ease] on its offset:
/// `kDeltaBased` in cc/animation/scroll_offset_animation_curve.cc, with the
/// curve and the longest time of `kProgrammaticScrollAnimationOverride`.
pub(crate) fn scripted(px: i32) -> Timing {
    let ms = f64::from(px.unsigned_abs()).sqrt() / 60.0 * 1000.0;
    let curve = motion::Curve::Bezier([0.4, 0.0, 0.0, 1.0]);
    Timing::new(ms.min(1500.0) as u32, curve)
}

/// What is on its way in one window.
#[derive(Default)]
pub(crate) struct Smooth {
    run: Option<Run>,
    glide: Option<Glide>,
}
impl Smooth {
    pub(crate) fn runs(&self) -> bool {
        self.run.is_some()
    }
}

/// Where a glide takes the reader.
pub(crate) enum Goal {
    End,
    /// The middle of the block with this message, last seen in this row.
    Message(String, usize),
    /// The end of the open thread.
    Thread,
}

struct Glide {
    goal: Goal,
    room: usize,
    /// Its curve and the whole pixels already scrolled along it, from the
    /// first frame on.
    run: Option<(ScrollCurve, i64)>,
}

struct Run {
    curve: Curve,
    /// Whole pixels already scrolled along the curve.
    done: i64,
    by: By,
    /// What the scroll moves through; a change of room or pane ends it.
    context: Context,
}

enum Curve {
    Eased(ScrollCurve),
    Flung(FlingCurve),
}
impl Curve {
    fn value(&self, now: u64) -> f64 {
        match self {
            Self::Eased(curve) => curve.value(now),
            Self::Flung(curve) => curve.value(now),
        }
    }
    fn done(&self, now: u64) -> bool {
        match self {
            Self::Eased(curve) => curve.done(now),
            Self::Flung(curve) => curve.done(now),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum By {
    /// A wheel scrolls what was under the pointer at its notch, as the
    /// browser keeps a wheel on the box it began over.
    Wheel {
        at: Option<(i32, i32)>,
        across: bool,
    },
    /// A finger let go of what was under it.
    Finger((i32, i32)),
    /// Keys scroll the open room's messages.
    Keys,
    /// Keys scroll the open conversation's.
    Talk,
    /// Keys scroll the code that has the keyboard.
    Code { across: bool },
}

type Context = (usize, [bool; 6], Option<shell::CallMenu>);

impl ChatScene {
    fn scroll_context(&self) -> Context {
        let open = [
            self.social.open,
            self.appearance.open,
            self.sheet.open,
            self.tools.is_open(),
            self.stage_shown(),
            self.shell.drawer,
        ];
        (self.active, open, self.shell.pop.menu)
    }

    fn eased(&self) -> bool {
        eased() && !self.images.still()
    }

    /// Takes the open room to `goal`, smoothly where scrolls are eased.
    pub(crate) fn glide_to(&mut self, mut goal: Goal) {
        self.smooth = Smooth::default();
        let way = self.way_to(&mut goal);
        if self.eased() && way.abs() > 1 {
            self.smooth.glide = Some(Glide {
                goal,
                room: self.active,
                run: None,
            });
        } else {
            self.glide_by(&goal, way);
        }
    }
    /// Scrolls the messages `goal` is among.
    fn glide_by(&mut self, goal: &Goal, way: i64) {
        match goal {
            Goal::Thread => self.scroll_thread(way),
            Goal::End | Goal::Message(..) => self.scroll_by(way),
        }
    }

    /// Leaves the room where a glide has got to, for a reader who takes the
    /// scroll over.
    pub(crate) fn stop_glide(&mut self) {
        self.smooth.glide = None;
    }

    /// How far its messages are from `goal`, as far as they can scroll. A
    /// message that is gone leaves it where it is.
    fn way_to(&self, goal: &mut Goal) -> i64 {
        if matches!(goal, Goal::Thread) {
            return self.thread_below();
        }
        let Room {
            messages, timeline, ..
        } = self.room();
        let (from, max) = (timeline.offset() as i64, timeline.max_offset() as i64);
        let Goal::Message(id, at) = goal else {
            return max - from;
        };
        let there = |i: usize| {
            let meta = messages.get(i).and_then(|row| row.remote.as_ref());
            meta.is_some_and(|m| m.id == *id)
        };
        if !there(*at) {
            let Some(i) = reading::find(messages, id) else {
                return 0;
            };
            *at = i;
        }
        let style = self.appearance.style;
        let rows = reading::block(messages, *at);
        let first = &messages[rows.start];
        let top = first.origin(timeline, rows.start, style) + i64::from(first.day_inset(style));
        // The block's last padding is the next row's to draw.
        let height = timeline.row_y(rows.end) + i64::from(style.block) - top;
        let view = i64::from(self.geometry.viewport.height);
        (from + top - (view - height) / 2).clamp(0, max) - from
    }

    /// Moves a glide on to `now`; true while it has further to go.
    fn glide_tick(&mut self, now: u64) -> bool {
        let Some(mut glide) = self.smooth.glide.take() else {
            return false;
        };
        if glide.room != self.active {
            return false;
        }
        // Rows that change height on the way move the place it goes to. It
        // sets off anew from here then, as the web scrolls anew.
        let way = self.way_to(&mut glide.goal);
        let left = |(curve, done): &(ScrollCurve, i64)| curve.target() as i64 - done;
        if glide.run.as_ref().map(left) != Some(way) {
            let curve = ScrollCurve::new(ScrollDuration::Script, 0.0, way as f64, now);
            glide.run = Some((curve, 0));
        }
        let Some((curve, done)) = &mut glide.run else {
            return false;
        };
        let at = curve.value(now).round() as i64;
        let step = at - std::mem::replace(done, at);
        let landed = curve.done(now);
        if step != 0 {
            self.glide_by(&glide.goal, step);
            self.refresh();
        }
        if !landed {
            self.smooth.glide = Some(glide);
        }
        !landed
    }

    /// A wheel's `delta` pixels toward newer messages or, `across`, to the
    /// right.
    pub(crate) fn wheel(&mut self, delta: i64, across: bool, now: u64) -> bool {
        let at = self.pointer;
        let by = By::Wheel { at, across };
        if !self.eased() {
            return self.scroll_step(by, delta, now);
        }
        let context = self.scroll_context();
        if let Some(run) = &mut self.smooth.run
            && matches!(run.by, By::Wheel { across: way, .. } if way == across)
            && run.context == context
            && let Curve::Eased(curve) = &mut run.curve
        {
            curve.retarget(now, curve.target() + delta as f64);
            return true;
        }
        self.finish_scroll(now);
        self.smooth.run = Some(Run {
            curve: Curve::Eased(ScrollCurve::new(
                ScrollDuration::Wheel,
                0.0,
                delta as f64,
                now,
            )),
            done: 0,
            by,
            context,
        });
        true
    }

    /// A notch of the wheel where one is a screen: so many `pages` of what is
    /// under the pointer, as Chrome counts them. A small list that does not
    /// say how high it is goes by the usual three lines.
    pub(crate) fn wheel_page(&mut self, pages: f64, now: u64) -> bool {
        let view = if self.in_popout() {
            self.pointed_view()
        } else if self.tools.is_open() {
            // A dialog of the room's, over whatever else is open.
            None
        } else {
            let side = || self.side_pointed().filter(|_| self.social.open);
            (self.settings_view())
                .or_else(|| self.sheet_view())
                .or_else(|| self.pick_view())
                .or_else(|| side().map(|(_, bar)| bar.view))
                .or_else(|| self.over_people().then(|| self.roster_view()))
                .or_else(|| self.pointed_view())
        };
        let page = view.map_or(100, |view| page_step(view.height));
        self.wheel((pages * page as f64).round() as i64, false, now)
    }

    /// What a finger scrolled runs on after it let go at `velocity` pixels a
    /// second. As in Chrome less motion does not stop it: the hand sent it.
    pub(crate) fn fling(&mut self, at: (i32, i32), velocity: f64, now: u64) -> bool {
        self.smooth.run = (SMOOTH.get() && velocity != 0.0).then(|| Run {
            curve: Curve::Flung(FlingCurve::new(velocity, f64::from(self.geometry.h), now)),
            done: 0,
            by: By::Finger(at),
            context: self.scroll_context(),
        });
        self.smooth.run.is_some()
    }

    /// Whether what a finger let go of still runs.
    pub fn flung(&self) -> bool {
        let run = self.smooth.run.as_ref();
        run.is_some_and(|run| matches!(run.by, By::Finger(_)))
    }

    /// A scrolling key's `delta` pixels in the open room, kept within its
    /// history as Chromium keeps a key's target within the page.
    pub(crate) fn key_scroll(&mut self, delta: i64, now: u64) {
        self.stop_glide();
        let timeline = &self.room().timeline;
        let place = (timeline.offset() as f64, timeline.max_offset() as f64);
        self.key_run(By::Keys, place, delta, now);
    }

    /// The same in the open conversation.
    pub(crate) fn key_scroll_talk(&mut self, delta: i64, now: u64) {
        self.key_run(By::Talk, self.talk_way(), delta, now);
    }

    /// The same in the pane of an open window, which stands at `offset` of
    /// `max` and has the point `over` inside it.
    pub(crate) fn key_scroll_over(
        &mut self,
        over: (i32, i32),
        (offset, max): (i32, i32),
        delta: i64,
        now: u64,
    ) {
        let by = By::Wheel {
            at: Some(over),
            across: false,
        };
        self.key_run(by, (offset.into(), max.into()), delta, now);
    }

    /// The same in the code that has the keyboard, scrolled to `at` of
    /// `most` pixels.
    pub(crate) fn key_scroll_code(
        &mut self,
        across: bool,
        (at, most): (i32, i32),
        delta: i64,
        now: u64,
    ) {
        self.key_run(By::Code { across }, (at.into(), most.into()), delta, now);
    }

    fn key_run(&mut self, by: By, (offset, max): (f64, f64), delta: i64, now: u64) {
        if !self.eased() {
            let to = (offset + delta as f64).clamp(0.0, max) - offset;
            self.scroll_step(by, to as i64, now);
            return;
        }
        let context = self.scroll_context();
        if let Some(run) = &mut self.smooth.run
            && run.by == by
            && run.context == context
            && let Curve::Eased(curve) = &mut run.curve
        {
            // Where the scroll began, and its target from there.
            let start = offset - run.done as f64;
            let to = (start + curve.target() + delta as f64).clamp(0.0, max) - start;
            curve.retarget(now, to);
            return;
        }
        self.finish_scroll(now);
        let to = (offset + delta as f64).clamp(0.0, max) - offset;
        if to.abs() < 1.0 {
            return;
        }
        self.smooth.run = Some(Run {
            curve: Curve::Eased(ScrollCurve::new(ScrollDuration::Keyboard, 0.0, to, now)),
            done: 0,
            by,
            context,
        });
    }

    /// Moves what scrolls on to `now`; true while it has further to go.
    pub(crate) fn smooth_tick(&mut self, now: u64) -> bool {
        self.run_tick(now) | self.glide_tick(now)
    }

    fn run_tick(&mut self, now: u64) -> bool {
        let context = self.scroll_context();
        let Some(run) = &mut self.smooth.run else {
            return false;
        };
        if run.context != context {
            self.smooth.run = None;
            return false;
        }
        let at = run.curve.value(now).round() as i64;
        let step = at - run.done;
        run.done = at;
        let (by, finished) = (run.by, run.curve.done(now));
        if finished {
            self.smooth.run = None;
        }
        // At an end nothing moves, and the rest of the curve would not.
        if step != 0 && !self.scroll_step(by, step, now) {
            self.smooth.run = None;
            return false;
        }
        !finished
    }

    /// Lands a scroll still under way at its target at once, before another
    /// kind of scroll starts. One that a finger let go of stops where it is.
    fn finish_scroll(&mut self, now: u64) {
        let Some(run) = self.smooth.run.take() else {
            return;
        };
        let Curve::Eased(curve) = &run.curve else {
            return;
        };
        let rest = curve.target().round() as i64 - run.done;
        if run.context == self.scroll_context() && rest != 0 {
            self.scroll_step(run.by, rest, now);
        }
    }

    /// Hands the event to the window whose scroll this is.
    fn scroll_event(&mut self, event: Event, now: u64) -> bool {
        if self.in_popout() {
            self.popout_input(event, now)
        } else {
            self.handle_event(event, now)
        }
    }
    /// Scrolls `step` pixels; true if anything moved.
    fn scroll_step(&mut self, by: By, step: i64, now: u64) -> bool {
        match by {
            By::Keys => {
                let before = self.room().timeline.offset();
                self.scroll_by(step);
                before != self.room().timeline.offset()
            }
            By::Talk => {
                let before = self.talk_way();
                self.scroll_talk(step);
                before != self.talk_way()
            }
            // The finger is gone, so there is a pointer for the scroll alone.
            By::Finger((x, y)) => {
                let here = self.pointer;
                self.scroll_event(Event::Move(x, y), now);
                let moved = self.scroll_event(Event::Scroll(step), now);
                self.scroll_event(
                    match here {
                        Some((x, y)) => Event::Move(x, y),
                        None => Event::Leave,
                    },
                    now,
                );
                moved
            }
            By::Code { across } => self.step_code(across, step),
            By::Wheel { at, across } => {
                let here = self.pointer;
                if at.is_some() {
                    self.pointer = at;
                }
                let event = match across {
                    true => Event::Aside(step),
                    false => Event::Scroll(step),
                };
                let moved = self.scroll_event(event, now);
                if !self.in_popout() {
                    self.wheel_turned(now)
                }
                if self.pointer == at {
                    self.pointer = here;
                }
                // The hover follows the pointer where it is now.
                if here != at && !self.in_popout() {
                    self.refresh();
                }
                moved
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eased_scene() -> ChatScene {
        smooth_scrolling(true);
        let mut scene = ChatScene::new(1280, 800, 1000);
        let (x, y) = (
            scene.geometry.viewport.x + 200,
            scene.geometry.viewport.y + 200,
        );
        scene.event(Event::Move(x, y), 0);
        scene
    }

    fn offset(scene: &ChatScene) -> u64 {
        scene.room().timeline.offset()
    }

    #[test]
    fn a_notch_eases_over_chromes_curve() {
        let mut scene = eased_scene();
        let start = offset(&scene);
        assert!(scene.event(Event::Wheel(-120), 1000));
        // Nothing moves until a frame; then 200 ms of ease-in-out.
        assert_eq!(offset(&scene), start);
        assert!(scene.smooth_tick(1050));
        let quarter = start - offset(&scene);
        assert!(scene.smooth_tick(1100));
        assert_eq!(start - offset(&scene), 60);
        assert!(scene.smooth_tick(1150));
        let three = start - offset(&scene);
        assert!(quarter < 30 && three > 90, "{quarter} {three}");
        assert!(!scene.smooth_tick(1200));
        assert_eq!(start - offset(&scene), 120);
        assert!(!scene.smooth_tick(1300));
        assert_eq!(start - offset(&scene), 120);
    }

    #[test]
    fn notches_in_a_row_add_up_without_a_jump() {
        let mut scene = eased_scene();
        let start = offset(&scene);
        scene.event(Event::Wheel(-120), 0);
        scene.smooth_tick(100);
        let mid = start - offset(&scene);
        scene.event(Event::Wheel(-120), 100);
        scene.smooth_tick(116);
        let next = start - offset(&scene);
        assert!(next > mid && next - mid < 30, "{mid} {next}");
        for t in (132..600).step_by(16) {
            scene.smooth_tick(t);
        }
        assert_eq!(start - offset(&scene), 240);
    }

    #[test]
    fn reduced_motion_and_touchpads_scroll_at_once() {
        let mut scene = eased_scene();
        let start = offset(&scene);
        scene.event(Event::Scroll(-50), 0);
        assert_eq!(start - offset(&scene), 50);
        scene.images.reduce = true;
        scene.event(Event::Wheel(-120), 0);
        assert_eq!(start - offset(&scene), 170);
        assert!(!scene.smooth_tick(500));
        smooth_scrolling(false);
        scene.images.reduce = false;
        scene.event(Event::Wheel(-120), 0);
        assert_eq!(start - offset(&scene), 290);
    }

    #[test]
    fn a_notch_of_one_screen_is_a_page_of_what_is_under_it() {
        let mut scene = eased_scene();
        smooth_scrolling(false);
        let start = offset(&scene);
        let page = page_step(scene.geometry.viewport.height);
        scene.event(Event::WheelPage(-1.0), 0);
        assert_eq!((start - offset(&scene)) as i64, page);
        // Over the servers it leaves the messages where they are.
        scene.event(Event::Move(20, 200), 0);
        scene.event(Event::WheelPage(-1.0), 0);
        assert_eq!((start - offset(&scene)) as i64, page);
    }

    #[test]
    fn keys_ease_in_nine_frames_and_stop_at_the_ends() {
        let mut scene = eased_scene();
        let view = scene.geometry.viewport.height;
        let start = offset(&scene);
        scene.event(Event::Key(Key::PageUp), 0);
        assert_eq!(offset(&scene), start);
        assert!(scene.smooth_tick(75));
        assert!(!scene.smooth_tick(150));
        assert_eq!((start - offset(&scene)) as i64, page_step(view));
        scene.event(Event::Key(Key::Up), 200);
        scene.smooth_tick(400);
        assert_eq!((start - offset(&scene)) as i64, page_step(view) + LINE_STEP);
        // End eases to the newest message and no further.
        scene.event(Event::Key(Key::End), 500);
        assert!(scene.smooth_tick(575));
        assert!(!scene.smooth_tick(650));
        assert_eq!(offset(&scene), start);
        scene.event(Event::Key(Key::Down), 700);
        assert!(!scene.smooth_tick(716));
        assert_eq!(offset(&scene), start);
    }

    #[test]
    fn a_wheel_stays_on_what_it_began_over() {
        let mut scene = eased_scene();
        let start = offset(&scene);
        scene.event(Event::Wheel(-120), 0);
        // The pointer leaves for the member list mid-scroll.
        let x = scene.geometry.end() + 20;
        scene.event(Event::Move(x, 300), 50);
        for t in (66..400).step_by(16) {
            scene.smooth_tick(t);
        }
        assert_eq!(start - offset(&scene), 120);
        assert_eq!(scene.pointer, Some((x, 300)));
    }

    #[test]
    fn a_list_of_whole_rows_moves_once_a_rows_length() {
        let mut steps = Steps::default();
        let moved: isize = (0..12).map(|_| steps.by(10, 40)).sum();
        assert_eq!(moved, 3);
        // Turning back starts from the row it is on.
        steps.by(39, 40);
        assert_eq!([steps.by(-39, 40), steps.by(-1, 40)], [0, -1]);
        assert_eq!(steps.by(-120, 40), -3);
    }

    #[test]
    fn page_steps_follow_chromium() {
        let step = page_step(800);
        if cfg!(target_os = "macos") {
            assert_eq!(step, 760);
        } else {
            assert_eq!(step, 700);
        }
        assert_eq!(page_step(0), 1);
    }

    #[test]
    fn frames_run_until_a_scroll_lands_and_then_stop() {
        // The first quiet frame, ticking as the window would.
        let quiet = |scene: &mut ChatScene, from: u64| {
            (from..from + 2000).step_by(16).find(|&t| !scene.tick(t))
        };
        let mut scene = eased_scene();
        let start = offset(&scene);
        scene.event(Event::Wheel(-120), 1000);
        let end = quiet(&mut scene, 1000).expect("the wheel kept frames coming");
        assert!(end >= 1200, "{end}");
        assert_eq!(start - offset(&scene), 120);
        scene.event(Event::Key(Key::Down), 3000);
        let end = quiet(&mut scene, 3000).expect("the keys kept frames coming");
        assert!(end >= 3150, "{end}");
        assert_eq!(start - offset(&scene), (120 - LINE_STEP) as u64);
    }
}
