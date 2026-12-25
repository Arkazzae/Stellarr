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
                self.shell.share_warning = true
            }
            ShareAudio if self.shell.share_warning && self.shell.media_open => {
                v.toggle_share_audio()
            }
            ShareTarget if self.shell.share_warning && self.shell.media_open => v.cycle_share(),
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
            if matches!(c, ShareAudio | ShareTarget) {
                self.shell.media_focus = Some(c);
            }
            self.stage_keyboard(c, had);
        }
    }
    pub(super) fn media_rect(&self) -> Rect {
        let g = &self.geometry;
        let w = g.w.saturating_sub(20).min(484);
        let h = g.h.saturating_sub(20).min(224);
        Rect::new(((g.w - w) / 2) as i32, ((g.h - h) / 2) as i32, w, h)
    }
    pub(crate) fn media_buttons(&self) -> Vec<(Control, Rect, &'static str)> {
        let Some(v) = self.voice.as_ref() else {
            return vec![];
        };
        let r = self.media_rect();
        let bottom = r.y + r.height as i32 - 12;
        let w = r.width.saturating_sub(32) / 2;
        let mut buttons = vec![];
        let mut add = |c, name, row, right| {
            buttons.push((
                c,
                Rect::new(
                    r.x + 12 + if right { w as i32 + 8 } else { 0 },
                    bottom - 34 - row * 40,
                    w,
                    34,
                ),
                name,
            ))
        };
        if self.shell.share_warning {
            add(Media, web!("friends.cancel"), 0, false);
            let go = if v.share_kept() {
                tr!("Otwórz ustawienia", "Open settings", "Einstellungen öffnen")
            } else {
                tr!("Udostępnij", "Share", "Teilen")
            };
            add(ConfirmShare, go, 0, true);
            if v.can_share_audio() {
                add(
                    ShareAudio,
                    if v.sharing_audio() {
                        tr!("Usuń dźwięk", "Remove audio", "Ton entfernen")
                    } else {
                        tr!("Dodaj dźwięk", "Add audio", "Mit Ton")
                    },
                    1,
                    true,
                );
            }
            if v.share_choices() > 1 {
                add(
                    ShareTarget,
                    tr!("Zmień źródło  ›", "Change source  ›", "Quelle wechseln  ›"),
                    1,
                    false,
                );
            }
        } else {
            return self.stage_buttons(v);
        }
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
        s.fill(
            Rect::new(0, 0, self.geometry.w, self.geometry.h),
            self.appearance.tones.scrim_strong,
        );
        s.rounded(r, 15, PANEL);
        s.border(r, 15, 1, LINE);
        label(s, x, r.y + 13, end, v.share_warning(), 18, INK);
        label(s, x, r.y + 44, end, &v.share_label(), 14, LILAC);
        for (i, line) in share_risks(v).iter().enumerate() {
            label(s, x, r.y + 68 + i as i32 * 21, end, line, 13, BODY);
        }
        for (c, b, name) in self.media_buttons() {
            let bg = match c {
                Hangup | StopVideo | ConfirmShare => rgb(151, 46, 54),
                _ => ROOM,
            };
            s.rounded(b, 8, bg);
            if self.share_question_hit() == Some(c) || self.shell.media_focus == Some(c) {
                s.border(b, 8, 1, LILAC);
            }
            let offset = b.width.saturating_sub(width(name, 13)) / 2;
            label(
                s,
                b.x + offset as i32,
                LineBox::centred(13, b.y, b.height),
                b.x + b.width as i32,
                name,
                13,
                INK,
            );
        }
    }
}

/// What the question before a share warns of, on three lines at most, or
/// how to let the app record the screen, on four.
pub(super) fn share_risks(v: &stellarr_client::voice::Controller) -> Vec<&'static str> {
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
    // Only the Mac's own capture leaves out what this app plays.
    lines.extend(match (v.sharing_audio(), cfg!(target_os = "macos")) {
        (true, false) => vec![
            tr!(
                "Słychać domyślne wyjście systemu,",
                "Shares default system output,",
                "Teilt die Standardausgabe,"
            ),
            tr!(
                "także inne aplikacje i tę rozmowę.",
                "including other apps and this call.",
                "auch andere Apps und diesen Anruf."
            ),
        ],
        (true, true) => vec![
            tr!(
                "Słychać dźwięk systemu, także inne aplikacje,",
                "Shares system sound, including other apps,",
                "Teilt den Systemton, auch andere Apps,"
            ),
            tr!(
                "ale nie Stellarr ani tę rozmowę.",
                "but not Stellarr or this call.",
                "aber weder Stellarr noch diesen Anruf."
            ),
        ],
        (false, _) => vec![tr!(
            "Dźwięk systemu pozostanie wyłączony.",
            "System audio stays off.",
            "Systemton bleibt aus."
        )],
    });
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
        for _ in 0..200 {
            scene.event(Event::Tab { reverse: false }, 0);
            if scene.shell.media_focus.or(scene.focus.focused) == Some(control) {
                scene.event(Event::Key(Key::Enter), 0);
                return;
            }
        }
        panic!("missing {control:?}");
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
        assert!(!scene.voice.as_ref().unwrap().sharing_audio());
        enter(&mut scene, ShareAudio);
        assert!(scene.voice.as_ref().unwrap().sharing_audio());
        enter(&mut scene, ShareTarget);
        assert!(!scene.voice.as_ref().unwrap().sharing_audio());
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
        enter(&mut scene, ShareAudio);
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
        assert!(!scene.voice.as_ref().unwrap().sharing_audio());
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
            let steps = share_risks(scene.voice.as_ref().unwrap());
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
