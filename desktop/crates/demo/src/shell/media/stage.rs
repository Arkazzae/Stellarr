use super::tiles::StageLayout;
use super::*;
use std::borrow::Cow;
use stellarr_client::voice::Controller;
use stellarr_ui::text::Face;

pub(super) type Button = (Control, Rect, &'static str);

pub(super) fn fit(text: &str, size: u32, space: u32) -> String {
    fit_face(text, Face::regular(size), space)
}
/// `fit` measured in another weight.
pub(super) fn fit_face(text: &str, face: Face, space: u32) -> String {
    if face.width(text) <= space {
        return text.into();
    }
    if space < face.width("…") {
        return String::new();
    }
    let end = face.cut(text, i64::from(space) << 6);
    format!("{}…", &text[..end])
}
impl ChatScene {
    /// What the window says each frame: whether it is hidden, and its
    /// device pixels per logical pixel, which the activity's slot passes on.
    /// In its own window the stage follows that window instead. The slot
    /// is the main window's, as an activity keeps the stage there.
    pub fn stage_visibility(&mut self, hidden: bool, scale: f64) {
        if hidden && !self.in_popout() {
            self.hide_voice_pane();
        }
        if self.parked() {
            return;
        }
        if !self.in_popout() {
            // A private call may have begun without an input here.
            self.settle_call_view();
            let slot = &self.shell.stage.slot;
            let changed = slot.window_hidden != hidden || slot.scale != scale as f32;
            self.shell.stage.slot.window_hidden = hidden;
            self.shell.stage.slot.scale = scale as f32;
            if changed {
                self.place_activity();
            }
        }
        let obscured = hidden || !self.stage_shown();
        if let Some(v) = &mut self.voice {
            v.stage_hidden(obscured)
        }
    }
    /// A window draws at `now`. True when the stage, in whichever window it
    /// is, has other pictures of the call from then on.
    pub fn turn_stage_pictures(&mut self, now: std::time::Instant) -> bool {
        self.voice.as_mut().is_some_and(|v| v.turn_pictures(now))
    }
    /// When the next picture of the call is to be seen.
    pub fn stage_picture_due(&self) -> Option<std::time::Instant> {
        self.voice.as_ref()?.next_picture()
    }
    /// The stage is on screen with nothing asked over it.
    pub(crate) fn stage_panel(&self) -> bool {
        self.stage_shown() && !self.shell.share_warning
    }
    /// The tiles' part of the stage, inside its padding. A screen in full
    /// screen has the whole window.
    pub(super) fn stage_area(&self, v: &Controller) -> Rect {
        if self.screen_full() {
            return Rect::new(0, 0, self.geometry.w, self.geometry.h);
        }
        let r = self.stage_port(v);
        // The stage's padding. An activity keeps its margins and its row of
        // people their own; a private call pads what it has in the middle.
        let (top, side, bottom) = if v.direct().is_some() || self.edge_to_edge(v) {
            (0, 0, 0)
        } else if self.shell.stage.activity.is_some() && self.stage_focus(v).is_none() {
            (12, 16, 0)
        } else {
            (16, 20, 4)
        };
        Rect::new(
            r.x + side as i32,
            r.y + top as i32,
            r.width.saturating_sub(2 * side),
            r.height.saturating_sub(top + bottom),
        )
    }
    /// What the stage has of the room, padding included, which is where its
    /// tiles scroll: under a notice and over the bar.
    pub(crate) fn stage_port(&self, v: &Controller) -> Rect {
        if self.screen_full() {
            return Rect::new(0, 0, self.geometry.w, self.geometry.h);
        }
        let r = self.stage_rect();
        let above = self.stage_inset(v);
        Rect::new(
            r.x,
            r.y + above as i32,
            r.width,
            r.height.saturating_sub(above + self.bar_space(v, r)),
        )
    }
    /// Where the call's tiles scroll, how tall they are and how far down it
    /// is. None for the row under an activity, which goes across, and in
    /// cinema.
    pub(crate) fn stage_scrolled(&self) -> Option<(Rect, i32, i32)> {
        if self.parked() || !self.stage_panel() {
            return None;
        }
        let v = self.voice.as_ref()?;
        if self.edge_to_edge(v) {
            return None;
        }
        let l = self.stage_layout(v, self.stage_area(v));
        let at = self.shell.stage.scroll.clamp(0, l.max_scroll);
        l.activity
            .is_none()
            .then_some((l.port, l.port.height as i32 + l.max_scroll, at))
    }
    pub(crate) fn scroll_stage(&mut self, at: i32) {
        self.shell.stage.scroll = at;
        self.sync_stage_tiles();
    }
    /// The pointer is on the stage, not on a panel over it.
    pub(crate) fn stage_pointed(&self) -> bool {
        self.stage_pointer()
            .is_some_and(|(x, y)| !self.pop_covers(x, y))
    }
    /// The keyboard is on a tile or on a control over one.
    pub(crate) fn stage_tiles_keyed(&self) -> bool {
        self.shell.media_focus.is_some_and(super::tiles::on_tiles)
    }
    pub(super) fn stage_buttons(&self, v: &Controller) -> Vec<Button> {
        self.stage_buttons_in(v, &self.stage_layout(v, self.stage_area(v)))
    }
    fn stage_buttons_in(&self, v: &Controller, layout: &StageLayout) -> Vec<Button> {
        let mut buttons = self.stage_controls(v, layout);
        if self.screen_full() {
            return buttons;
        }
        let r = self.stage_rect();
        let (panel, bar) = self.call_bar(v, r);
        if let Some(n) = self.room_problem(v) {
            let fixes = n.buttons.into_iter();
            buttons.splice(
                0..0,
                fixes.map(|(f, r, words)| (Control::Call(Call::Fix(f)), r, words)),
            );
        }
        buttons.splice(0..0, panel);
        // The activity's own controls, in the bar's order on the web: what
        // it is and its tools before the call's, the way out after them.
        let (first, last) = self.activity_stops();
        buttons.extend(first);
        buttons.extend(bar);
        // The view's controls at the bar's right end, before the
        // activity's way out there, in the web's order. The web's corner of
        // a private call lies over them; here they stand beside it where
        // there is room.
        let line = self.bar_line(r);
        let mid = line.y + line.height as i32 / 2;
        let crosses = |b: Rect| b.y <= mid && mid < b.y + b.height as i32;
        let corner = layout.tiles.iter().filter(|_| layout.direct);
        let corner = corner.filter(|t| Some(t.0) != layout.focused);
        let end = last
            .iter()
            .filter(|b| crosses(b.1))
            .map(|b| b.1.x - 4)
            .chain(corner.filter(|t| crosses(t.1)).map(|t| t.1.x - 12))
            .min()
            .unwrap_or(line.x + line.width as i32);
        let mut side = self.bar_side(r, end);
        let taken = buttons.iter().filter(|b| crosses(b.1));
        let taken = taken.map(|b| b.1.x + b.1.width as i32).max();
        if layout.direct && side.first().is_some_and(|b| Some(b.1.x) < taken) {
            side.clear()
        }
        buttons.append(&mut side);
        buttons.extend(last);
        buttons
    }
    pub(super) fn paint_stage(&self, s: &mut Surface, v: &Controller) {
        let layout = self.stage_layout(v, self.stage_area(v));
        let buttons = self.stage_buttons_in(v, &layout);
        if self.screen_full() {
            s.clear(CANVAS);
            self.paint_tiles(s, v, &layout, &buttons);
            return;
        }
        let r = self.stage_rect();
        // The room's own ground, as the web's stage has none.
        if !self.wallpapered() {
            s.fill(r, ROOM);
        }
        let hover = self
            .stage_pointer()
            .and_then(|(x, y)| {
                buttons
                    .iter()
                    .find(|(_, b, _)| b.contains(x, y))
                    .map(|b| b.0)
            })
            .or(self.shell.media_focus);
        self.paint_tiles(s, v, &layout, &buttons);
        self.paint_scroll_bar(s, Scrolled::Stage);
        // The tiles, the bar and the activity paint their own controls.
        for &(c, b, _) in &buttons {
            if matches!(c, Cinema | FullStage | PopOut | Control::Call(Call::Invite)) {
                self.paint_side(s, c, b, hover == Some(c));
            }
        }
        self.paint_call_bar(s, v);
        if let (Some(p), Some(n)) = (&v.problem, self.room_problem(v)) {
            self.paint_problem(s, p, &n, hover, self.shell.media_focus);
        }
        self.paint_stage_ended(s, v);
        if let Some((at, title)) = self.stage_title(v, &layout, &buttons) {
            self.title_note(s, ("stage", &title), at, &title)
        }
    }
    /// The words of that title, before any of it is painted.
    pub(crate) fn stage_told(&self) -> Option<String> {
        let shown = self.stage_shown() && !self.screen_full();
        let v = self.voice.as_ref().filter(|_| shown)?;
        let layout = self.stage_layout(v, self.stage_area(v));
        let buttons = self.stage_buttons_in(v, &layout);
        let (_, words) = self.stage_title(v, &layout, &buttons)?;
        Some(words.into_owned())
    }
    /// What the control under the pointer says, as the web's `title`. A
    /// chip that has the words on it needs none.
    fn stage_title(
        &self,
        v: &Controller,
        layout: &StageLayout,
        buttons: &[Button],
    ) -> Option<(Rect, Cow<'static, str>)> {
        let (x, y) = self.stage_pointer()?;
        if self.pop_covers(x, y) {
            return None;
        }
        let viewers = self.stage_viewers(v, layout, buttons);
        if let Some(w) = viewers.iter().find(|w| w.chip.contains(x, y)) {
            return Some((w.chip, Self::viewers_words(&w.people).into()));
        }
        let &(c, b, title) = buttons.iter().find(|b| b.1.contains(x, y))?;
        if c == Tune(26, true)
            && let Some((_, title)) = self.stage_join_names()
        {
            return Some((b, title.into()));
        }
        // The microphone's adds the key that opens it, as the dock's.
        if c == MicToggle {
            return Some((b, Call::Mic.title(v)?.into()));
        }
        let bare = !super::tiles::on_tiles(c) || b.width <= 44;
        (bare && !title.is_empty()).then_some((b, title.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::voice::{Update, fixture};
    fn stage(w: u32, h: u32) -> ChatScene {
        let mut scene = ChatScene::new(w, h, 12);
        scene.voice = Some(fixture());
        scene.activate(Voice(0));
        scene.voice_update(Update::Connected(1));
        scene.voice.as_mut().unwrap().fixture_tracks();
        scene.media_action(Media);
        scene.voice_update(Update::Speakers(1, vec!["Mira Lis".into()]));
        scene
    }
    #[test]
    fn voice_compact_captions_keep_ellipsis_within_badge() {
        for n in 0..180 {
            let text = fit("Zażółć gęślą jaźń", 12, n);
            assert!(width(&text, 12) <= n);
            if !text.is_empty() && n < width("Zażółć gęślą jaźń", 12) {
                assert!(text.ends_with('…'))
            }
        }
    }
    /// What a control does stands over it while the pointer rests there,
    /// with no line of its own under the tiles.
    #[test]
    fn voice_controls_say_what_they_do_under_the_pointer() {
        let mut scene = stage(1280, 800);
        let mut says = |c: Control| {
            let all = scene.media_buttons();
            let b = all.iter().find(|b| b.0 == c).unwrap().1;
            scene.event(Event::Move(b.x + 2, b.y + b.height as i32 / 2), 0);
            let v = scene.voice.as_ref().unwrap();
            let layout = scene.stage_layout(v, scene.stage_area(v));
            let title = scene.stage_title(v, &layout, &scene.media_buttons());
            title.map(|t| t.1.into_owned())
        };
        assert_eq!(says(MicToggle).as_deref(), Some(web!("voiceBar.mute")));
        assert_eq!(says(Camera).as_deref(), Some(web!("voiceBar.cameraStart")));
        assert_eq!(says(Share).as_deref(), Some(web!("voiceBar.shareScreen")));
        assert_eq!(says(Hangup).as_deref(), Some(web!("voiceBar.disconnect")));
        // A tile's click has no words.
        assert_eq!(says(Tile(0)), None);
        // The tiles have the room to the bar, inside the web's padding.
        let v = scene.voice.as_ref().unwrap();
        let (r, area) = (scene.stage_rect(), scene.stage_area(v));
        let foot = r.y + r.height as i32 - scene.bar_space(v, r) as i32;
        assert_eq!((area.x, area.y), (r.x + 20, r.y + 16));
        assert_eq!(area.y + area.height as i32, foot - 4);
        assert_eq!(area.width, r.width - 40);
    }
    #[test]
    fn voice_grid_focus_keyboard_and_capture() {
        for (w, h) in [(320, 300), (680, 680), (1440, 900)] {
            let mut scene = stage(w, h);
            for c in [
                Tile(0),
                ShareVolume,
                FullStage,
                Grid,
                Camera,
                Share,
                ConfirmShare,
                StopScreen,
                Camera,
            ] {
                let was = scene.voice.as_ref().unwrap().camera();
                let buttons = scene.media_buttons();
                // Controls over a tile lie on it; nothing else overlaps.
                for (i, (c, rect, _)) in buttons.iter().enumerate() {
                    assert!(
                        rect.x >= 0
                            && rect.y >= 0
                            && rect.x as u32 + rect.width <= w
                            && rect.y as u32 + rect.height <= h
                    );
                    assert!(buttons[..i].iter().all(|(other, r, _)| {
                        matches!(c, Tile(_)) != matches!(other, Tile(_))
                            || r.intersection(*rect).is_none()
                    }));
                }
                // At 920 px and below full screen waits in More, as on the web.
                if c == FullStage && scene.stage_rect().width <= 920 {
                    assert!(buttons.iter().all(|b| b.0 != c));
                    scene.media_action(Control::Call(Call::Menu(Menu::More)));
                    scene.media_action(Control::Call(Call::More(1)));
                } else {
                    assert!(buttons.iter().any(|b| b.0 == c));
                    scene.media_action(c);
                }
                let v = scene.voice.as_ref().unwrap();
                match c {
                    ShareVolume => assert!(v.listening()),
                    FullStage => assert!(scene.stage_fullscreen()),
                    Grid => {
                        assert!(v.listening() && v.watching().is_some() && v.focused().is_none())
                    }
                    ConfirmShare => assert!(v.camera() && v.sharing()),
                    StopScreen => assert!(v.camera() && !v.sharing()),
                    Camera => assert_eq!(v.camera(), !was),
                    _ => {}
                }
            }
            if w == 680 {
                scene.leave_fullscreen();
            } else {
                scene.event(Event::Key(Key::Escape), 0);
            }
            assert!(!scene.stage_fullscreen() && scene.stage_panel());
            scene.event(Event::Key(Key::Escape), 0);
            assert!(scene.stage_panel(), "nothing left to close");
        }
    }

    /// Layout is `media_buttons`, paint is `paint_call_view` into a recorder.
    /// Every camera and the screen receive a synthetic frame first.
    #[test]
    #[ignore = "records stage layout and paint costs"]
    fn voice_stage_bench() {
        use std::time::Instant;
        let frame = fixture_picture(1920, 1080, |frame| {
            frame.clear(rgb(22, 31, 53));
            frame.rounded(Rect::new(240, 180, 1440, 720), 48, LILAC);
        });
        let p = |v: &[u128], q: usize| v[q * v.len() / 100];
        for (w, h) in [(320, 600), (680, 680), (1280, 800), (1920, 1080)] {
            for people in [1, 2, 4, 7, 12, 16] {
                for focus in [false, true] {
                    let mut scene = ChatScene::new(w, h, 12);
                    scene.voice = Some(fixture());
                    scene.activate(Voice(0));
                    scene.voice_update(Update::Connected(1));
                    scene
                        .voice
                        .as_mut()
                        .unwrap()
                        .fixture_crowd(people, people.min(8));
                    scene.media_action(Media);
                    if focus {
                        scene.media_action(Tile(0));
                    }
                    for track in scene.voice.as_ref().unwrap().sources.clone() {
                        scene.voice_update(Update::Picture(1, track, frame.clone()));
                    }
                    let (mut layout, mut paint) = (vec![], vec![]);
                    let mut rec = Surface::recorder(w, h);
                    for n in 0..110 {
                        let t = Instant::now();
                        std::hint::black_box(scene.media_buttons());
                        let laid = t.elapsed().as_nanos();
                        rec.reset();
                        let t = Instant::now();
                        scene.paint_call_view(&mut rec);
                        let painted = t.elapsed().as_nanos();
                        if n >= 10 {
                            layout.push(laid);
                            paint.push(painted);
                        }
                    }
                    layout.sort();
                    paint.sort();
                    println!(
                        "stage w={w} people={people} focus={focus} commands={} layout_ns p50={} p95={} paint_ns p50={} p95={}",
                        rec.commands().len(),
                        p(&layout, 50),
                        p(&layout, 95),
                        p(&paint, 50),
                        p(&paint, 95)
                    );
                }
            }
        }
    }
}
