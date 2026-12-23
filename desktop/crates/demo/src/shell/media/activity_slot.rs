//! Where the activity you are inside meets the call's stage. The activities
//! view puts the activity on the stage by setting `StageView::activity`; the
//! stage decides where it sits and tells it through `activity_slot`, in plain
//! numbers, and hands it the input meant for it through
//! `stage_activity_input`, already translated into the slot. Nothing here
//! names a type of the window system or of the drawing engine, so the
//! content may draw itself however it likes.
//!
//! The rules the two sides agree on:
//!
//! - Placement. `activity_slot` is current on every call: after a resize, a
//!   new layout, cinema or full screen. Coordinates are logical pixels from
//!   the window's top left, the scene's own units; `scale` turns them into
//!   device pixels.
//! - Hidden. When nothing of the activity shows, `hidden` is set: the stage
//!   is closed, the window is hidden or minimised, or a screen has the
//!   stage. The activity keeps running out of sight; it stops drawing and
//!   takes no input until `hidden` clears.
//! - Pointer. A move over the slot arrives as `Move`, relative to the slot's
//!   top left. The first move off it arrives as `Leave`. A press the
//!   activity takes holds the pointer for it until the release, which
//!   arrives even outside the slot.
//! - Keyboard. The slot is one stop in the stage's Tab order. A press the
//!   activity takes, or Enter on that stop, gives the activity the keyboard:
//!   text, keys and Tab go to it. Tab and Shift+Tab ask the activity to move
//!   within itself; false means it was at its last (or first) stop, and the
//!   stage moves on. Escape never reaches the activity: it gives the
//!   keyboard back to the stage, on the slot's stop, so an activity can
//!   always be left. The call's own shortcuts stay the call's.
//! - Full screen. An activity asks for it with `activity_full_screen`; it is
//!   the stage's full screen, which the window follows. While the activity
//!   has the stage, full screen shows the activity alone with its dock, as
//!   the web's call bar asks it of the activity's panel. Cinema is
//!   `StageActivity::cinema`, toggled from the call bar's right end, or
//!   from More at 920 px and below.
//!
//! The activities view draws the session's body into the slot and takes the
//! input given to it (`chat_ops::activities::stage`). Without a session, as
//! in this module's own tests, the slot shows the activity's mark and name.
use super::*;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::input::RawKey;

/// The activity's part of the stage, as the activity needs it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ActivitySlot {
    /// Logical pixels from the window's top left.
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Device pixels per logical pixel.
    pub scale: f32,
    /// Nothing of the activity shows; see the module's rules.
    pub hidden: bool,
    /// The stage, and with it the window, is full screen.
    pub full: bool,
    /// The activity alone, edge to edge, nobody under it.
    pub cinema: bool,
}

/// Where the activity's own controls stand: in the call's bar beside the
/// call's controls, as the web's, or at 920 px and below in a row of their
/// own over the bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ActivityBar {
    /// The row, from the stage's left edge to its right.
    pub row: Rect,
    /// The call's controls in the row, left and right, which the activity's
    /// keep clear of; none in a row of their own.
    pub call: Option<(i32, i32)>,
    /// The stage's width, by which the web drops words.
    pub width: u32,
}

/// Input for the activity. Positions are logical pixels from the slot's
/// top left, and may lie outside it while a press is held.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SlotInput {
    Move {
        x: i32,
        y: i32,
    },
    /// The pointer left the slot.
    Leave,
    Press {
        x: i32,
        y: i32,
    },
    Release {
        x: i32,
        y: i32,
    },
    /// The secondary button.
    Secondary {
        x: i32,
        y: i32,
    },
    /// Positive lines scroll down.
    Scroll {
        x: i32,
        y: i32,
        lines: i64,
    },
    Text(String),
    /// What the person pastes, for an activity that takes keys raw.
    Paste(String),
    /// Text an input method is still composing.
    Preedit(String),
    Key(SlotKey),
    /// A key as it is, for an activity that takes keys so.
    Raw(RawKey),
    /// The activity answers true when it moved within itself.
    Tab {
        reverse: bool,
    },
}

/// The keys an activity is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SlotKey {
    Enter,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
}

impl SlotKey {
    fn of(key: Key) -> Option<Self> {
        Some(match key.near() {
            Key::Enter | Key::Submit => Self::Enter,
            Key::Backspace => Self::Backspace,
            Key::Delete => Self::Delete,
            Key::Left => Self::Left,
            Key::Right => Self::Right,
            Key::Up => Self::Up,
            Key::Down => Self::Down,
            Key::Home => Self::Home,
            Key::End => Self::End,
            Key::PageUp => Self::PageUp,
            Key::PageDown => Self::PageDown,
            _ => return None,
        })
    }
}

/// What the stage keeps of the activity's pointer and keyboard, and what
/// the window says about itself.
#[derive(Default)]
pub(crate) struct SlotState {
    /// The activity has the keyboard.
    pub keys: bool,
    /// The pointer was over the slot at its last move.
    over: bool,
    /// A press the activity took is held.
    held: bool,
    /// Logical to device pixels; zero until the window says.
    pub scale: f32,
    /// The window is hidden or minimised.
    pub window_hidden: bool,
    /// What a test's stand-in activity was given, and whether it takes it.
    #[cfg(test)]
    pub given: Vec<SlotInput>,
    #[cfg(test)]
    pub takes: bool,
}

impl ChatScene {
    /// Where the activity is now, or None without one on the stage.
    pub(crate) fn activity_slot(&self) -> Option<ActivitySlot> {
        self.shell.stage.activity.as_ref()?;
        let st = &self.shell.stage.slot;
        let r = self.activity_rect();
        let at = r.unwrap_or_default();
        Some(ActivitySlot {
            x: at.x,
            y: at.y,
            width: at.width,
            height: at.height,
            scale: if st.scale > 0. { st.scale } else { 1. },
            hidden: r.is_none() || st.window_hidden,
            full: self.stage_shown() && self.shell.stage_full,
            cinema: self.cinema(),
        })
    }

    /// The activity asks for full screen, or to leave it: the stage's.
    pub(crate) fn activity_full_screen(&mut self, full: bool) {
        if self.activity_rect().is_some() {
            self.shell.stage_full = full;
        }
    }

    /// Where the activity's controls stand while it has the stage and its
    /// session put it there.
    pub(crate) fn activity_bar(&self) -> Option<ActivityBar> {
        let v = self.voice.as_ref()?;
        let own = self.activity_row(v);
        if !self.activity_has_controls(v) {
            return None;
        }
        let r = self.stage_rect();
        let line = self.bar_line(r);
        if own > 0 {
            let row = Rect::new(line.x, line.y - own as i32, line.width, own - 8);
            return Some(ActivityBar {
                row,
                call: None,
                width: r.width,
            });
        }
        let (list, pills, _) = self.bar_layout(v, r);
        let rects = list.iter().map(|b| b.1).chain(pills);
        let left = rects.clone().map(|b| b.x).min().unwrap_or(r.x);
        let right = rects.map(|b| b.x + b.width as i32).max().unwrap_or(r.x);
        Some(ActivityBar {
            row: line,
            call: Some((left, right)),
            width: r.width,
        })
    }

    /// The activity has the stage, nothing in front of it, and its own
    /// controls with it.
    fn activity_has_controls(&self, v: &stellarr_client::voice::Controller) -> bool {
        self.shell.stage.activity.is_some()
            && self.activity_staged()
            && self.stage_shown()
            && !self.screen_full()
            && self.stage_focus(v).is_none()
    }

    /// What the activity's own row takes over the call's bar: none beside
    /// the call's controls, its 50 px and 8 under them below 920 px.
    pub(super) fn activity_row(&self, v: &stellarr_client::voice::Controller) -> u32 {
        if self.activity_has_controls(v) && self.stage_rect().width <= 920 {
            58
        } else {
            0
        }
    }

    /// The pointer went onto something drawn over the slot: the activity
    /// hears it left.
    pub(crate) fn slot_pointer_left(&mut self) {
        if std::mem::take(&mut self.shell.stage.slot.over) {
            self.stage_activity_input(SlotInput::Leave);
        }
    }

    /// A press the activity took holds the pointer.
    pub(crate) fn slot_held(&self) -> bool {
        self.shell.stage.slot.held
    }

    /// Over the activity's page on the stage, with nothing over the stage.
    pub(crate) fn stage_page_at(&self, x: i32, y: i32) -> bool {
        self.shell.stage.activity.is_some()
            && !self.call_covered()
            && !self.pop_covers(x, y)
            && !self.own_over((x, y))
            && self.activity_rect().is_some_and(|r| r.contains(x, y))
    }
    /// The slot while the activity shows on the stage.
    pub(crate) fn activity_rect(&self) -> Option<Rect> {
        let v = self.voice.as_ref()?;
        if !self.stage_shown() {
            return None;
        }
        self.stage_layout(v, self.stage_area(v)).activity
    }

    /// Paints the activity into `r`, its part of the stage: the session's
    /// body, or without one its mark and name.
    pub(crate) fn paint_stage_activity(&self, s: &mut Surface, r: Rect) {
        let Some(StageActivity { name, .. }) = &self.shell.stage.activity else {
            return;
        };
        if self.paint_slot_body(s, r) {
            if self.shell.media_focus == Some(Slot) {
                s.border(r, self.slot_radius(), 2, LILAC);
            }
            return;
        }
        s.rounded(r, 14, ROOM);
        s.border(r, 14, 1, LINE);
        let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
        icon(s, "apps", x - 16, y - 28, 32, LILAC);
        let text = super::stage::fit(name, 14, r.width.saturating_sub(32));
        let tx = x - width(&text, 14) as i32 / 2;
        label(s, tx, y + 13, r.x + r.width as i32, &text, 14, INK);
        if self.shell.media_focus == Some(Slot) {
            s.border(r, 14, 2, LILAC);
        }
    }

    /// Input for the activity, already in its slot. True when it took it.
    pub(crate) fn stage_activity_input(&mut self, input: SlotInput) -> bool {
        match self.slot_body_input(&input) {
            Some(taken) => taken,
            None => self.slot_stand_in(input),
        }
    }
    /// The activity let the keyboard go past its last (or first) stop
    /// later than its Tab answer, as a page in the engine does: the stage
    /// moves on as it does for a false answer. False when it had no keys.
    pub(crate) fn slot_left(&mut self, next: bool) -> bool {
        if !self.shell.stage.slot.keys {
            return false;
        }
        self.shell.stage.slot.keys = false;
        self.shell.media_focus = Some(Slot);
        self.stage_tab(!next);
        true
    }
    #[cfg(not(test))]
    fn slot_stand_in(&mut self, _input: SlotInput) -> bool {
        false
    }
    /// This module's tests have no session: what the slot is given is kept.
    #[cfg(test)]
    fn slot_stand_in(&mut self, input: SlotInput) -> bool {
        let st = &mut self.shell.stage.slot;
        st.given.push(input);
        st.takes
    }

    /// Before the stage's own handling: what the activity is given, by the
    /// module's rules. True when the event is spent.
    pub(super) fn slot_event(&mut self, event: &Event, slot: Option<Rect>) -> bool {
        let Some(r) = slot else {
            let st = &mut self.shell.stage.slot;
            (st.keys, st.over, st.held) = (false, false, false);
            return false;
        };
        let local = |(x, y): (i32, i32)| (x - r.x, y - r.y);
        let (held, keys) = (self.shell.stage.slot.held, self.shell.stage.slot.keys);
        let at = match event {
            Event::Move(x, y) => Some((*x, *y)),
            _ => self.pointer,
        };
        let over = at.is_some_and(|(x, y)| r.contains(x, y));
        let (x, y) = local(at.unwrap_or_default());
        match event {
            Event::Move(px, py) if over || held => {
                self.shell.stage.slot.over = over;
                let taken = self.stage_activity_input(SlotInput::Move { x, y });
                if taken {
                    self.pointer = Some((*px, *py));
                }
                taken
            }
            Event::Move(..) | Event::Leave => {
                if std::mem::take(&mut self.shell.stage.slot.over) {
                    self.stage_activity_input(SlotInput::Leave);
                }
                false
            }
            Event::Down if over => {
                let taken = self.stage_activity_input(SlotInput::Press { x, y });
                if taken {
                    let st = &mut self.shell.stage.slot;
                    (st.held, st.keys) = (true, true);
                    self.shell.media_focus = None;
                }
                taken
            }
            // A press anywhere else takes the keyboard back.
            Event::Down => {
                self.shell.stage.slot.keys = false;
                false
            }
            Event::Up if held => {
                self.shell.stage.slot.held = false;
                self.stage_activity_input(SlotInput::Release { x, y });
                true
            }
            Event::Secondary if over => self.stage_activity_input(SlotInput::Secondary { x, y }),
            Event::Scroll(lines) if over => {
                let lines = *lines;
                self.stage_activity_input(SlotInput::Scroll { x, y, lines })
            }
            _ if !keys => false,
            Event::Key(Key::Escape) => {
                self.shell.stage.slot.keys = false;
                self.shell.media_focus = Some(Slot);
                true
            }
            Event::Tab { reverse } => {
                let reverse = *reverse;
                if !self.stage_activity_input(SlotInput::Tab { reverse }) {
                    self.shell.stage.slot.keys = false;
                    self.shell.media_focus = Some(Slot);
                    self.stage_tab(reverse);
                }
                true
            }
            Event::Text(t) => {
                self.stage_activity_input(SlotInput::Text(t.clone()));
                true
            }
            Event::Paste(t) => {
                self.stage_activity_input(SlotInput::Paste(t.clone()));
                true
            }
            Event::Preedit(t) => {
                self.stage_activity_input(SlotInput::Preedit(t.clone()));
                true
            }
            Event::Raw(key) => {
                self.stage_activity_input(SlotInput::Raw(key.clone()));
                true
            }
            Event::Key(k) => match SlotKey::of(*k) {
                Some(key) => {
                    self.stage_activity_input(SlotInput::Key(key));
                    true
                }
                None => false,
            },
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::voice::{Update, fixture};

    fn inside(w: u32, h: u32) -> ChatScene {
        let mut scene = ChatScene::new(w, h, 12);
        scene.voice = Some(fixture());
        scene.activate(Voice(0));
        scene.voice_update(Update::Connected(1));
        scene.voice.as_mut().unwrap().fixture_crowd(3, 0);
        scene.media_action(Media);
        scene.shell.stage.activity = Some(StageActivity {
            key: "quiz-1".into(),
            install: "quiz".into(),
            name: "Quiz".into(),
        });
        scene.sync_stage_tiles();
        scene
    }
    fn rect(slot: ActivitySlot) -> Rect {
        Rect::new(slot.x, slot.y, slot.width, slot.height)
    }
    fn given(scene: &mut ChatScene) -> Vec<SlotInput> {
        std::mem::take(&mut scene.shell.stage.slot.given)
    }

    /// The slot follows the layout, scales with the window and says when
    /// nothing of it shows.
    #[test]
    fn voice_activity_slot_places_scales_and_hides() {
        let mut scene = inside(1280, 800);
        assert!(scene.activity_slot().is_some_and(|s| s.scale == 1.));
        scene.stage_visibility(false, 2.);
        let v = scene.voice.as_ref().unwrap();
        let area = scene.stage_area(v);
        let slot = scene.activity_slot().unwrap();
        assert_eq!(Some(rect(slot)), scene.stage_layout(v, area).activity);
        assert!(slot.scale == 2. && !slot.hidden && !slot.full && !slot.cinema);
        assert_eq!(rect(slot).width, area.width);
        // A screen takes the stage: the activity runs on out of sight.
        scene.media_action(Tile(0));
        assert!(scene.activity_slot().unwrap().hidden);
        let n = scene.voice.as_ref().unwrap().tiles().len();
        scene.media_action(Tile(n));
        assert!(!scene.activity_slot().unwrap().hidden);
        scene.stage_visibility(true, 2.);
        assert!(scene.activity_slot().unwrap().hidden);
        scene.stage_visibility(false, 1.5);
        // Cinema gives it the room from edge to edge, over the bar; full
        // screen is the stage's.
        scene.media_action(Cinema);
        let slot = scene.activity_slot().unwrap();
        assert!(slot.cinema && slot.scale == 1.5);
        let room = scene.stage_rect();
        assert_eq!((slot.x, slot.y, slot.width), (room.x, room.y, room.width));
        assert!(room.y == 0 && slot.height > area.height);
        scene.activity_full_screen(true);
        assert!(scene.stage_fullscreen() && scene.activity_slot().unwrap().full);
        scene.activity_full_screen(false);
        assert!(!scene.stage_fullscreen());
        scene.leave_call_view();
        let slot = scene.activity_slot().unwrap();
        assert!(slot.hidden && !slot.full);
        scene.activity_full_screen(true);
        assert!(!scene.shell.stage_full);
    }

    /// Pointer input arrives in the slot's own coordinates, the keyboard
    /// once the activity has it, and Escape always takes it back.
    #[test]
    fn voice_activity_slot_gets_input_in_its_own_place() {
        let mut scene = inside(1280, 800);
        scene.shell.stage.slot.takes = true;
        let r = rect(scene.activity_slot().unwrap());
        let (x, y) = (r.x + 40, r.y + 30);
        assert!(scene.event(Event::Move(x, y), 0));
        assert_eq!(given(&mut scene), [SlotInput::Move { x: 40, y: 30 }]);
        scene.event(Event::Scroll(3), 0);
        scene.event(Event::Down, 0);
        assert!(scene.shell.stage.slot.keys);
        // The press holds the pointer for the activity off the slot.
        scene.event(Event::Move(r.x - 10, y), 0);
        scene.event(Event::Up, 0);
        scene.event(Event::Text("a".into()), 0);
        scene.event(Event::Key(Key::Left), 0);
        assert_eq!(
            given(&mut scene),
            [
                SlotInput::Scroll {
                    x: 40,
                    y: 30,
                    lines: 3
                },
                SlotInput::Press { x: 40, y: 30 },
                SlotInput::Move { x: -10, y: 30 },
                SlotInput::Release { x: -10, y: 30 },
                SlotInput::Text("a".into()),
                SlotInput::Key(SlotKey::Left),
            ]
        );
        // Off the slot with nothing held: one Leave, then nothing.
        scene.event(Event::Move(x, y), 0);
        scene.event(Event::Move(r.x - 10, y), 0);
        scene.event(Event::Move(r.x - 20, y), 0);
        assert_eq!(
            given(&mut scene),
            [SlotInput::Move { x: 40, y: 30 }, SlotInput::Leave]
        );
        // Tab stays inside while the activity moves within itself.
        scene.event(Event::Tab { reverse: false }, 0);
        assert!(scene.shell.stage.slot.keys && scene.shell.media_focus.is_none());
        // At its end the stage moves on to its next stop.
        scene.shell.stage.slot.takes = false;
        scene.event(Event::Tab { reverse: false }, 0);
        assert!(!scene.shell.stage.slot.keys);
        assert!(!matches!(scene.shell.media_focus, None | Some(Slot)));
        assert_eq!(
            given(&mut scene),
            [
                SlotInput::Tab { reverse: false },
                SlotInput::Tab { reverse: false }
            ]
        );
        // Enter on the slot's stop gives the activity the keyboard again;
        // Escape never reaches it.
        scene.shell.media_focus = Some(Slot);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(scene.shell.stage.slot.keys);
        scene.event(Event::Key(Key::Escape), 0);
        assert!(!scene.shell.stage.slot.keys && scene.shell.media_focus == Some(Slot));
        assert!(given(&mut scene).is_empty() && scene.stage_panel());
        // Without the stage the activity is given nothing.
        scene.media_action(Tile(0));
        scene.event(Event::Move(x, y), 0);
        assert!(given(&mut scene).is_empty());
    }
}
