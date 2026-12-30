use super::*;
mod access;
mod activity_slot;
mod bar;
mod call;
mod dock;
mod live_slot;
mod menus;
mod popout;
mod problem;
mod room;
mod stage;
mod tiles;
use crate::view::label;
pub(crate) use activity_slot::{ActivityBar, SlotInput, SlotKey};
pub(crate) use dock::{Call, Clock, ellipsize, ellipsize_face, link_words, mic_action};
pub(crate) use menus::{
    Hung, Menu, POP_RISE, Pop, noise_hint, noise_label, opus_ceiling, opus_hint, opus_label,
};
pub use popout::{Edge, PIP_LEAST, PIP_SIZE, POPOUT_SIZE, PipInput, Windows};
pub(crate) use popout::{PipView, Popout};
pub(crate) use problem::Told;
pub(super) use room::ring_step;
use stellarr_client::voice::{Matrix, Picture, Source};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::paint::{self, Fit, Yuv};
use stellarr_ui::text::LineBox;
pub(crate) use tiles::{StageActivity, StageView, VEIL, VEIL_HOT};

/// Draws a picture of a call or a film at its own size, straight from the
/// decoder's planes: the renderer keeps them until it uploads them, once.
pub(crate) fn video(s: &mut Surface, r: Rect, picture: &Picture, fit: Fit, radius: u32) {
    let colours = picture.colours();
    let matrix = match colours.matrix {
        Matrix::Bt601 => paint::Matrix::Bt601,
        Matrix::Bt709 => paint::Matrix::Bt709,
        Matrix::Bt2020 => paint::Matrix::Bt2020,
    };
    let frame = Yuv {
        width: picture.width(),
        height: picture.height(),
        stream: picture.stream(),
        serial: picture.serial(),
        colours: paint::Colours {
            matrix,
            full: colours.full,
        },
        data: picture.data().clone(),
    };
    s.video(r, &frame, fit, radius);
}

/// A picture drawn by `paint` on a `width` × `height` canvas, as a
/// camera would send it, for tests and the stage benchmark.
#[cfg(any(test, feature = "fixtures"))]
pub(crate) fn fixture_picture(
    width: u32,
    height: u32,
    paint: impl FnOnce(&mut Surface),
) -> std::sync::Arc<Picture> {
    let mut frame = Surface::new(width, height);
    paint(&mut frame);
    let stream = Picture::stream_id();
    std::sync::Arc::new(Picture::from_rgba(width, height, frame.pixels(), stream).unwrap())
}

impl ChatScene {
    pub(crate) fn media_action(&mut self, c: Control) {
        if let Control::Call(c) = c {
            return self.call_action(c);
        }
        if c == PopOut {
            return self.pop_out();
        }
        let board = self.board_open();
        self.shut_pop();
        if let Act(part) = c {
            self.press_activity_part(part);
            return;
        }
        if c == Cinema {
            return self.toggle_cinema();
        }
        if c == Tune(26, true) && self.stage_panel() {
            // One press goes into what runs here already.
            if self.live_activity().is_some() {
                return self.join_live_activity();
            }
            self.stage_activities();
            // An activity draws in the main window, so the stage goes back
            // there with the list.
            if self.activity.picking()
                && let Some(p) = self.shell.popout.as_mut().filter(|p| p.active)
            {
                p.closing = true;
            }
            return;
        }
        if let Tune(24, _) = c {
            // Pressed again, its button puts the soundboard away.
            if !board {
                self.open_board();
            }
            return;
        }
        let Some(v) = self.voice.as_ref() else {
            return;
        };
        if c == Media && v.current.is_none() && !self.stage_shown() {
            return self.more_settings();
        }
        let had = self.stage_had();
        let on = self.shell.media_focus;
        let keyboard = on == Some(c);
        if let TileMore(at) = c {
            // The keyboard waits on the button while the menu is open.
            self.shell.media_focus = keyboard.then_some(c);
            return self.open_tile_more(at);
        }
        let Some(v) = self.voice.as_mut() else { return };
        self.shell.media_focus = None;
        // Everything answers from the moment you join, as on the web. A
        // screen asked for early is shown once the call is up.
        if v.current.is_none() && !matches!(c, Media | MicToggle | SoundToggle | Camera) {
            return;
        }
        match c {
            Media => {
                if self.shell.share_warning {
                    v.cancel_share();
                    self.shell.share_warning = false;
                    // Back to the button that asked.
                    self.shell.media_focus = on.map(|_| Share);
                    return;
                }
                // In its own window the stage's close gives it back; from
                // here, the stage is that window, which comes to the front.
                if let Some(p) = self.shell.popout.as_mut() {
                    if p.active {
                        p.closing = true
                    } else {
                        p.raise = true
                    }
                    return;
                }
                self.open_call_view()
            }
            StopVideo => {
                self.shell.share_warning = false;
                v.capture(None);
            }
            Share
                if self.shell.media_open
                    && !v.sharing()
                    && v.can_share_screen()
                    && !self.social.private_fields() =>
            {
                v.prepare_share();
                if v.share_asked_by_system() {
                    v.capture(Some(Source::Screen))
                } else if v.share_choices() > 0 {
                    self.shell.share_scroll = 0;
                    self.shell.share_warning = true
                }
            }
            ShareAudio if self.shell.share_warning && self.shell.media_open => {
                v.choose(17, 1 - v.choice(17))
            }
            ShareTarget(i) if self.shell.share_warning && self.shell.media_open => {
                v.pick_share(i.into())
            }
            ConfirmShare
                if self.shell.share_warning
                    && self.shell.media_open
                    && v.share_choices() > 0
                    && !v.sharing()
                    && !self.social.private_fields() =>
            {
                if v.share_kept() {
                    v.open_share_settings();
                    v.cancel_share();
                    self.shell.media_focus = on.map(|_| Share);
                } else {
                    v.capture(Some(Source::Screen));
                }
                self.shell.share_warning = false;
            }
            Camera => v.toggle_camera(),
            Grid => v.show_grid(),
            Slot => self.shell.stage.slot.keys = true,
            FullStage => self.shell.stage_full = !self.shell.stage_full,
            Strip => v.hide_strip(!v.strip_hidden()),
            ScreenFull => self.shell.stage.screen_full = !self.shell.stage.screen_full,
            // The focused screen goes into a window of its own, or back.
            Pip => {
                if let Some(t) = v.focused().cloned() {
                    let on = v.pinned() == Some(&t);
                    v.pin((!on).then_some(t))
                }
            }
            Unwatch => v.stop_watching(),
            // The activity waiting in the strip takes the stage back.
            Tile(i) if i == v.tiles().len() => v.show_grid(),
            Tile(i) => v.focus_tile(i),
            StopScreen | ShareStop => v.stop(Source::Screen),
            SharePreview => v.hide_share_preview(!v.share_preview_hidden()),
            MicToggle => v.press_microphone(),
            SoundToggle => v.deafen(),
            _ => {}
        }
        self.sync_stage_tiles();
        if keyboard {
            // A choice in the question before a share keeps the keyboard.
            if matches!(c, ShareAudio | ShareTarget(_)) {
                self.shell.media_focus = Some(c);
            }
            self.stage_keyboard(c, had);
        }
    }
    /// What the question lists, but not where all it can do is lead to the
    /// system's settings.
    fn share_list(&self) -> usize {
        let listed = self.voice.as_ref().filter(|v| !v.share_kept());
        listed.map_or(0, |v| v.share_choices())
    }
    pub(super) fn media_rect(&self) -> Rect {
        let g = &self.geometry;
        let w = g.w.saturating_sub(20).min(484);
        let rows = self.share_list().clamp(1, 7) as u32;
        let most = g.h.saturating_sub(20);
        let h = match self.share_list() {
            0 => 224,
            _ => SHARE_REST + rows * SHARE_ROW,
        };
        let h = h.min(most);
        Rect::new(((g.w - w) / 2) as i32, ((g.h - h) / 2) as i32, w, h)
    }
    /// Where the list stands, whole rows of it.
    fn share_view(&self) -> Rect {
        let r = self.media_rect();
        let rows = r.height.saturating_sub(SHARE_REST) / SHARE_ROW;
        let rows = rows.clamp(1, self.share_list().max(1) as u32);
        Rect::new(
            r.x + 12,
            r.y + 46,
            r.width.saturating_sub(24),
            rows * SHARE_ROW,
        )
    }
    /// The first row in sight.
    fn share_top(&self) -> usize {
        let seen = (self.share_view().height / SHARE_ROW) as usize;
        let last = self.share_list().saturating_sub(seen);
        ((self.shell.share_scroll / i64::from(SHARE_ROW)).max(0) as usize).min(last)
    }
    /// The wheel over the question scrolls its list, and nothing behind it.
    pub(crate) fn share_wheel(&mut self, event: &Event) -> bool {
        let Event::Wheel(delta) = event else {
            return false;
        };
        if self.shell.share_warning {
            let seen = i64::from(self.share_view().height);
            let most = self.share_list() as i64 * i64::from(SHARE_ROW) - seen;
            let to = self.shell.share_scroll + delta;
            self.shell.share_scroll = to.clamp(0, most.max(0));
        }
        self.shell.share_warning
    }
    /// An arrow picks the row before or after, which comes into sight.
    pub(crate) fn share_step(&mut self, back: bool) {
        let count = self.share_list();
        let Some(v) = self.voice.as_mut().filter(|_| count > 0) else {
            return;
        };
        let at = v.share_picked().unwrap_or(0);
        let to = if back {
            at.saturating_sub(1)
        } else {
            (at + 1).min(count - 1)
        };
        v.pick_share(to);
        if matches!(self.shell.media_focus, Some(ShareTarget(_))) {
            self.shell.media_focus = Some(ShareTarget(to as u8));
        }
        let row = i64::from(SHARE_ROW);
        let seen = i64::from(self.share_view().height);
        let y = to as i64 * row;
        self.shell.share_scroll = (self.share_top() as i64 * row).clamp(y + row - seen, y);
    }
    pub(crate) fn media_buttons(&self) -> Vec<(Control, Rect, &'static str)> {
        let Some(v) = self.voice.as_ref() else {
            return vec![];
        };
        if !self.shell.share_warning {
            return self.stage_buttons(v);
        }
        let r = self.media_rect();
        let bottom = r.y + r.height as i32 - 12;
        let half = r.width.saturating_sub(32) / 2;
        let left = Rect::new(r.x + 12, bottom - 34, half, 34);
        let right = Rect::new(left.x + half as i32 + 8, left.y, half, 34);
        let kept = v.share_kept();
        let mut buttons = vec![];
        if !kept {
            let view = self.share_view();
            let top = self.share_top();
            // Their names are the windows' own; see `share_name`.
            for n in 0..(view.height / SHARE_ROW) as usize {
                let y = view.y + (n as u32 * SHARE_ROW) as i32;
                let row = Rect::new(view.x, y, view.width, SHARE_ROW - 2);
                buttons.push((ShareTarget((top + n) as u8), row, ""));
            }
            if v.can_share_audio() {
                let sound = Rect::new(r.x + 12, bottom - 76, view.width, 34);
                buttons.push((ShareAudio, sound, share_sound_label()));
            }
        }
        buttons.push((Media, left, web!("friends.cancel")));
        let go = if kept {
            tr!("Otwórz ustawienia", "Open settings", "Einstellungen öffnen")
        } else {
            tr!("Udostępnij", "Share", "Teilen")
        };
        buttons.push((ConfirmShare, right, go));
        buttons
    }
    /// The question before a share, over the whole window.
    pub(crate) fn paint_share_question(&self, s: &mut Surface) {
        let Some(v) = self.voice.as_ref().filter(|_| self.shell.share_warning) else {
            return;
        };
        let r = self.media_rect();
        let x = r.x + 12;
        let end = r.x + r.width as i32 - 12;
        let tones = &self.appearance.tones;
        s.fill(
            Rect::new(0, 0, self.geometry.w, self.geometry.h),
            tones.scrim_strong,
        );
        s.rounded(r, 15, PANEL);
        s.border(r, 15, 1, LINE);
        label(s, x, r.y + 13, end, v.share_title(), 18, INK);
        let notes = if v.share_kept() {
            label(s, x, r.y + 44, end, v.share_name(0), 14, LILAC);
            r.y + 68
        } else {
            let view = self.share_view();
            view.y + view.height as i32 + 6
        };
        for (i, line) in share_notes(v).iter().enumerate() {
            label(s, x, notes + i as i32 * 21, end, line, 13, BODY);
        }
        for (c, b, name) in self.media_buttons() {
            let hot = self.share_question_hit() == Some(c);
            let on = match c {
                ShareTarget(i) => v.share_picked() == Some(i.into()),
                ShareAudio => v.shares_audio(),
                _ => false,
            };
            let listed = matches!(c, ShareTarget(_) | ShareAudio);
            let (bg, ink) = match c {
                ShareTarget(_) if on => (tones.accent_soft, LILAC),
                ShareTarget(_) if hot => (OVER, INK),
                ShareTarget(_) => (PANEL, BODY),
                ConfirmShare => (BRAND, ON_BRAND),
                _ => (ROOM, INK),
            };
            s.rounded(b, 8, bg);
            if self.shell.media_focus == Some(c) || hot && !listed {
                s.border(b, 8, 1, LILAC);
            }
            let line = LineBox::centred(13, b.y, b.height);
            let right = b.x + b.width as i32;
            if listed {
                let name = match c {
                    ShareTarget(i) => v.share_name(i.into()),
                    _ => name,
                };
                label(s, b.x + 10, line, right - 34, name, 13, ink);
                if c == ShareAudio {
                    let mark = Rect::new(right - 28, b.y + 8, 18, 18);
                    s.rounded(mark, 5, if on { BRAND } else { PANEL });
                    s.border(mark, 5, 1, if on { BRAND } else { DIM });
                    if on {
                        icon(s, "check", mark.x + 2, mark.y + 2, 14, ON_BRAND);
                    }
                } else if on {
                    icon(s, "check", right - 26, b.y + 10, 14, LILAC);
                }
            } else {
                let offset = b.width.saturating_sub(width(name, 13)) / 2;
                label(s, b.x + offset as i32, line, right, name, 13, ink);
            }
        }
    }
}
/// A row of the question's list, and all of the card but the list.
const SHARE_ROW: u32 = 36;
const SHARE_REST: u32 = 46 + 6 + 2 * 21 + 6 + 34 + 8 + 34 + 12;

fn share_sound_label() -> &'static str {
    tr!("Udostępnij dźwięk", "Share sound", "Ton teilen")
}
/// Whose sound goes out with a share. Only Windows gives all of it alone.
pub(super) fn share_sound_note() -> &'static str {
    if cfg!(windows) {
        tr!(
            "Słychać cały system, także tę rozmowę.",
            "Shares all system sound, this call too.",
            "Teilt den ganzen Systemton, auch diesen Anruf."
        )
    } else {
        tr!(
            "Słychać wszystkie aplikacje oprócz Stellarr.",
            "Shares every app's sound but Stellarr's.",
            "Teilt den Ton aller Apps außer Stellarr."
        )
    }
}

/// What the question before a share warns of, on two lines at most, or
/// how to let the app record the screen, on four.
pub(super) fn share_notes(v: &stellarr_client::voice::Controller) -> Vec<&'static str> {
    if v.share_kept() {
        return vec![
            tr!(
                "Włącz Stellarr na liście, którą otworzy przycisk.",
                "Turn on Stellarr in the list the button opens.",
                "Schalte Stellarr in der Liste ein, die der Knopf öffnet."
            ),
            tr!(
                "Potem zakończ Stellarr i otwórz go ponownie.",
                "Then quit Stellarr and open it again.",
                "Beende Stellarr danach und öffne es erneut."
            ),
            tr!(
                "Jest już włączony, na przykład po aktualizacji?",
                "Is it on already, as after an update?",
                "Ist es schon eingeschaltet, etwa nach einem Update?"
            ),
            tr!(
                "Usuń go z listy i dodaj jeszcze raz.",
                "Remove it from the list and add it again.",
                "Entferne es aus der Liste und füge es wieder hinzu."
            ),
        ];
    }
    let mut lines = vec![tr!(
        "Uwaga na prywatne czaty i alerty.",
        "Check private chats and alerts.",
        "Achte auf private Chats und Hinweise."
    )];
    if v.shares_audio() {
        lines.push(share_sound_note());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::voice::{Update, fixture};
    fn call(w: u32, h: u32) -> ChatScene {
        let mut scene = ChatScene::new(w, h, 12);
        scene.voice = Some(fixture());
        scene.activate(Voice(0));
        scene.voice_update(Update::Connected(1));
        scene
    }
    fn enter(scene: &mut ChatScene, control: Control) {
        crate::accessibility::read_control(scene, control);
        scene.event(Event::Key(Key::Enter), 0);
    }
    #[test]
    fn voice_talk_releases_on_blur() {
        let mut scene = call(320, 300);
        scene.voice.as_mut().unwrap().toggle_talk_mode();
        scene.event(Event::Key(Key::Talk(true)), 0);
        assert!(scene.voice.as_ref().unwrap().held);
        scene.event(Event::Blur, 1);
        let v = scene.voice.as_mut().unwrap();
        assert!(!v.held && !v.muted);
        // The same under a page that hears the rest, a lost focus as well.
        for (event, kept) in [(Event::Blur, false), (Event::Key(Key::Talk(false)), true)] {
            assert!(scene.invite_call_key(&Event::Key(Key::Talk(true))));
            assert!(scene.voice.as_ref().unwrap().held);
            assert_eq!(scene.invite_call_key(&event), kept);
            assert!(!scene.voice.as_ref().unwrap().held);
        }
        let v = scene.voice.as_mut().unwrap();
        // The button mutes in push to talk too, and the key leaves it be.
        v.mute();
        v.talk(true);
        assert!(v.muted);
    }
    #[test]
    fn voice_keys_outside_the_window_talk_and_mute_a_call_alone() {
        use stellarr_client::voice::keys::TALK;
        let mut scene = call(320, 300);
        let v = |scene: &ChatScene| {
            let v = scene.voice.as_ref().unwrap();
            (v.held, v.muted, v.deaf)
        };
        scene.voice.as_mut().unwrap().toggle_talk_mode();
        assert!(scene.key_outside(TALK, true));
        assert_eq!(v(&scene), (true, false, false));
        // Heard outside as well, it outlives the window losing the keyboard.
        scene.voice.as_mut().unwrap().hear_outside(true);
        scene.event(Event::Blur, 1);
        assert_eq!(v(&scene), (true, false, false));
        assert!(scene.key_outside(TALK, false));
        for (action, down) in [(0, true), (0, false), (1, true), (1, false)] {
            assert_eq!(scene.key_outside(action, down), down);
        }
        assert_eq!(v(&scene), (false, true, true));
        // The camera and leaving are the window's alone.
        assert!(!scene.key_outside(2, true) && !scene.key_outside(3, true));
        assert!(scene.voice.as_ref().unwrap().current.is_some());
        scene.voice.as_mut().unwrap().select(None);
        scene.key_outside(TALK, true);
        scene.key_outside(0, true);
        assert_eq!(v(&scene), (false, false, false));
    }
    #[test]
    fn voice_single_talk_key_leaves_text_fields_alone() {
        let mut scene = call(1280, 800);
        scene.focus.focused = None;
        assert!(!scene.typing());
        // The composer takes plain keys as text. The settings over it do once
        // one of their fields has the keyboard.
        scene.focus.focused = Some(Input);
        assert!(scene.typing());
        scene.more_settings();
        assert!(!scene.typing());
        // No talk key until the person picks one, as on the web.
        let v = scene.voice.as_ref().unwrap();
        assert_eq!(super::dock::talk_key(v), web!("keybinds.unassigned"));
    }
    #[test]
    fn voice_consent_keyboard_and_stop() {
        let mut scene = call(320, 300);
        assert!(scene.stage_panel());
        enter(&mut scene, Share);
        assert!(scene.shell.share_warning);
        assert_eq!(scene.voice.as_ref().unwrap().share_kind(), "Cały pulpit");
        assert!(!scene.voice.as_ref().unwrap().shares_audio());
        enter(&mut scene, ShareAudio);
        assert!(scene.voice.as_ref().unwrap().shares_audio());
        // Another source keeps the sound, a window as well as a screen.
        enter(&mut scene, ShareTarget(1));
        assert!(scene.voice.as_ref().unwrap().shares_audio());
        assert_eq!(
            scene.voice.as_ref().unwrap().share_kind(),
            "Wybór systemowy"
        );
        assert!(scene.voice.as_ref().unwrap().source().is_none());
        scene.event(Event::Key(Key::Escape), 0);
        assert!(!scene.shell.share_warning);
        assert_eq!(scene.voice.as_ref().unwrap().share_choices(), 0);
        scene.media_action(ConfirmShare);
        assert!(scene.voice.as_ref().unwrap().source().is_none());
        enter(&mut scene, Share);
        assert_eq!(scene.voice.as_ref().unwrap().share_kind(), "Cały pulpit");
        // The sound is as it was left.
        enter(&mut scene, ConfirmShare);
        assert!(scene.voice.as_ref().unwrap().sharing_audio());
        assert_eq!(scene.voice.as_ref().unwrap().source(), Some(Source::Screen));
        scene.leave_call_view();
        // The line leads back to your screen in the call's view, over which
        // the drawer it is in stays until it is put away, as on the web.
        scene.activate(Menu);
        enter(&mut scene, Control::Call(Call::Status));
        assert!(scene.stage_panel() && scene.shell.drawer);
        scene.event(Event::Key(Key::Escape), 0);
        assert!(scene.stage_panel() && !scene.shell.drawer);
        scene.leave_call_view();
        // The drawer's dock stops the share, its system sound with it.
        scene.activate(Menu);
        let stop = scene
            .controls()
            .into_iter()
            .find(|b| b.0 == Control::Call(Call::Screen))
            .unwrap()
            .1;
        assert!(stop.x >= 0);
        for event in [Event::Move(stop.x + 2, stop.y + 2), Event::Down, Event::Up] {
            scene.event(event, 0);
        }
        assert!(scene.voice.as_ref().unwrap().source().is_none());
        assert!(!scene.voice.as_ref().unwrap().sharing_audio());
        scene.event(Event::Key(Key::Escape), 0);
        scene.open_call_view();
        enter(&mut scene, Share);
        let v = scene.voice.as_ref().unwrap();
        assert!(v.shares_audio() && !v.sharing_audio());
        scene.event(Event::Key(Key::Escape), 0);
        enter(&mut scene, Camera);
        // The camera asks nothing: it is on for everybody, and stays on
        // beside the call's room, until its button is pressed again.
        assert!(scene.voice.as_ref().unwrap().camera());
        scene.leave_call_view();
        assert!(scene.voice.as_ref().unwrap().camera());
        scene.media_action(Media);
        enter(&mut scene, Camera);
        assert!(scene.voice.as_ref().unwrap().source().is_none());
        enter(&mut scene, Camera);
        scene.event(Event::Key(Key::VoiceLeave), 0);
        let voice = scene.voice.as_ref().unwrap();
        assert!(voice.current.is_none() && voice.source().is_none() && voice.sources.is_empty());
        assert!(!scene.shell.media_open);
    }
    /// Asks with this many windows beside the whole desktop.
    fn asked(w: u32, h: u32, windows: usize) -> ChatScene {
        let mut scene = call(w, h);
        enter(&mut scene, Share);
        let names: Vec<_> = (1..=windows).map(|i| format!("Okno {i}")).collect();
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        scene.voice.as_mut().unwrap().fixture_share_windows(&names);
        scene
    }
    #[test]
    fn a_window_to_share_is_picked_from_a_list_and_may_have_sound() {
        for (w, h) in [(320, 300), (1100, 680)] {
            let mut scene = asked(w, h, 12);
            let rows = |scene: &ChatScene| -> Vec<u8> {
                let all = scene.media_buttons().into_iter();
                all.filter_map(|(c, ..)| match c {
                    ShareTarget(i) => Some(i),
                    _ => None,
                })
                .collect()
            };
            let picked = |scene: &ChatScene| scene.voice.as_ref().unwrap().share_picked();
            assert_eq!(rows(&scene)[0], 0);
            // Nothing lies over another, and all of it is on the card.
            let (card, all) = (scene.media_rect(), scene.media_buttons());
            for (i, (c, r, _)) in all.iter().enumerate() {
                assert_eq!(card.intersection(*r), Some(*r), "{c:?}");
                let over = |(_, o, _): &&(Control, Rect, &str)| r.intersection(*o).is_some();
                assert!(!all[i + 1..].iter().any(|b| over(&b)), "{c:?}");
            }
            let list = scene.share_view();
            let sound = all.iter().find(|b| b.0 == ShareAudio).unwrap().1;
            assert!(list.y + list.height as i32 + 6 + 2 * 21 <= sound.y);
            // The arrows pick and bring what they pick into sight.
            for _ in 0..20 {
                scene.event(Event::Key(Key::Down), 0);
                let at = picked(&scene).unwrap() as u8;
                assert!(rows(&scene).contains(&at));
            }
            assert_eq!(picked(&scene), Some(12));
            // The wheel goes back up without picking, and never past the end.
            scene.event(Event::Wheel(-9999), 0);
            assert_eq!((rows(&scene)[0], picked(&scene)), (0, Some(12)));
            scene.event(Event::Wheel(9999), 0);
            assert_eq!(rows(&scene).last(), Some(&12));
            let (c, r, _) = scene.media_buttons()[0];
            for event in [Event::Move(r.x + 5, r.y + 5), Event::Down, Event::Up] {
                scene.event(event, 0);
            }
            assert_eq!(c, ShareTarget(picked(&scene).unwrap() as u8));
            enter(&mut scene, ShareAudio);
            enter(&mut scene, ConfirmShare);
            assert!(scene.voice.as_ref().unwrap().sharing_audio());
        }
    }
    #[test]
    fn the_sound_of_a_share_is_chosen_beside_its_button() {
        let on = |scene: &ChatScene| scene.voice.as_ref().unwrap().shares_audio();
        let mut scene = call(1600, 900);
        scene.call_action(Call::Menu(super::Menu::Screen));
        for (id, sound) in [(41, true), (40, false), (41, true)] {
            let rows = scene.pop_buttons();
            assert!(rows.iter().any(|b| b.0 == Control::Call(Call::Pick(id))));
            scene.call_action(Call::Pick(id));
            assert_eq!(on(&scene), sound);
        }
        // More has it as well, for a bar too narrow for that panel.
        let mut scene = call(1100, 680);
        scene.call_action(Call::Menu(super::Menu::More));
        let rows = scene.pop_buttons();
        assert!(rows.iter().any(|b| b.0 == Control::Call(Call::More(6))));
        scene.call_action(Call::More(6));
        assert!(on(&scene) && !scene.appearance.open);
    }
    #[test]
    #[ignore = "writes the question before a share to STELLARR_PREVIEW_DIR"]
    fn share_question_previews() {
        for (w, h, windows) in [(1100, 680, 12), (1100, 680, 1), (320, 300, 12)] {
            let mut scene = asked(w, h, windows);
            enter(&mut scene, ShareAudio);
            let mut s = Surface::new(w, h);
            scene.draw(&mut s);
            crate::room_header::preview(&s, &format!("share-{w}-{windows}"));
        }
        for (w, menu) in [(1600, super::Menu::Screen), (1100, super::Menu::More)] {
            let mut scene = call(w, 680);
            scene.voice.as_mut().unwrap().choose(17, 1);
            scene.call_action(Call::Menu(menu));
            let mut s = Surface::new(w, 680);
            scene.draw(&mut s);
            crate::room_header::preview(&s, &format!("share-menu-{w}"));
        }
    }
    #[test]
    fn voice_share_kept_by_the_system_leads_to_its_settings() {
        for (w, h) in [(320, 300), (1100, 680)] {
            let mut scene = call(w, h);
            enter(&mut scene, Share);
            scene.voice.as_mut().unwrap().fixture_share_kept();
            let card = scene.media_rect();
            let end = card.x + card.width as i32;
            let buttons = scene.media_buttons();
            assert_eq!(
                buttons.iter().map(|b| (b.0, b.2)).collect::<Vec<_>>(),
                [(Media, "Anuluj"), (ConfirmShare, "Otwórz ustawienia")]
            );
            // The steps end above the buttons.
            let steps = share_notes(scene.voice.as_ref().unwrap());
            assert_eq!(steps.len(), 4);
            assert!(card.y + 68 + steps.len() as i32 * 21 <= buttons[0].1.y);
            if w == 1100 {
                let fits = |t: &&str| card.x + 12 + (width(t, 13) as i32) < end - 12;
                assert!(steps.iter().all(fits));
            }
            enter(&mut scene, ConfirmShare);
            let v = scene.voice.as_ref().unwrap();
            assert!(v.source().is_none() && !v.sharing() && v.share_choices() == 0);
            assert!(!scene.shell.share_warning);
            // Asked again, the question starts anew.
            enter(&mut scene, Share);
            assert!(!scene.voice.as_ref().unwrap().share_kept());
        }
    }
    #[test]
    #[ignore = "records CPU command costs of a connected call outside the stage"]
    fn voice_call_frame_cost() {
        use std::time::Instant;
        for (w, h) in [(1280, 800), (680, 680), (320, 700)] {
            let mut scene = call(w, h);
            scene.leave_call_view();
            scene.voice.as_mut().unwrap().mute();
            scene.voice_update(Update::Speakers(1, vec!["Mira Lis".into()]));
            let mut rec = Surface::recorder(w, h);
            let mut times = vec![];
            for n in 0..1010 {
                rec.reset();
                let t = Instant::now();
                scene.draw(&mut rec);
                if n >= 10 {
                    times.push(t.elapsed())
                }
            }
            times.sort();
            println!(
                "call-frame {w}x{h} p50={:?} p95={:?}",
                times[499], times[949]
            );
        }
    }
    #[test]
    #[ignore = "writes synthetic voice previews to STELLARR_PREVIEW_DIR"]
    fn voice_preview() {
        use std::io::Write;
        let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
        for (w, h) in [(320, 300), (1100, 680)] {
            let mut scene = call(w, h);
            for (name, action) in [
                ("panel", Media),
                ("warning", Share),
                ("sharing", ConfirmShare),
                ("stopped", StopVideo),
            ] {
                scene.media_action(action);
                let mut surface = Surface::new(w, h);
                scene.draw(&mut surface);
                let mut file = std::io::BufWriter::new(
                    std::fs::File::create(dir.join(format!("{name}-{w}.ppm"))).unwrap(),
                );
                write!(file, "P6\n{w} {h}\n255\n").unwrap();
                for pixel in surface.pixels().as_chunks::<4>().0 {
                    file.write_all(&pixel[..3]).unwrap()
                }
                file.flush().unwrap();
            }
        }
    }
}
