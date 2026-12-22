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
pub(crate) use dock::{Call, Clock, ellipsize, ellipsize_face, link_words};
pub(crate) use menus::{
    Hung, Menu, POP_RISE, Pop, noise_hint, noise_label, opus_ceiling, opus_hint, opus_label,
};
pub use popout::{Edge, PIP_SIZE, POPOUT_SIZE, PipInput, Windows};
pub(crate) use popout::{PipView, Popout};
pub(super) use room::ring_step;
use stellarr_client::voice::Picture;
use stellarr_client::voice::Source;
use stellarr_ui::paint::{Fit, Yuv};
use stellarr_ui::text::centred;
pub(crate) use tiles::{StageActivity, StageView, VEIL, VEIL_HOT};

/// Draws a call's picture at its own size, straight from the decoder's
/// planes: the renderer keeps them until it uploads them, once.
pub(crate) fn video(s: &mut Surface, r: Rect, picture: &Picture, fit: Fit, radius: u32) {
    let frame = Yuv {
        width: picture.width(),
        height: picture.height(),
        stream: picture.stream(),
        serial: picture.serial(),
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
        self.shell.pop.menu = None;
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
        // Muting answers from the moment you join; the rest waits for the
        // call to come up.
        if !v.connected && !matches!(c, Media | MicToggle | SoundToggle) {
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
                v.capture(Some(Source::Screen));
                self.shell.share_warning = false;
            }
            Camera if self.shell.media_open => v.preview_camera(),
            PublishCamera if self.shell.media_open => v.publish_camera(),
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
            StopCamera => v.stop(Source::Camera),
            StopScreen | ShareStop => v.stop(Source::Screen),
            SharePreview => v.hide_share_preview(!v.share_preview_hidden()),
            MicToggle => v.mute(),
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
            add(ConfirmShare, tr!("Udostępnij", "Share", "Teilen"), 0, true);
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
                Hangup | StopVideo | ConfirmShare | PublishCamera => rgb(151, 46, 54),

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
                b.y + centred(13, b.height),
                b.x + b.width as i32,
                name,
                13,
                INK,
            );
        }
    }
}

/// What the question before a share warns of, on three lines at most.
pub(super) fn share_risks(v: &stellarr_client::voice::Controller) -> [&'static str; 3] {
    if v.sharing_audio() {
        [
            tr!(
                "Uwaga na prywatne czaty i alerty.",
                "Check private chats and alerts.",
                "Achte auf private Chats und Hinweise."
            ),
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
        ]
    } else {
        [
            tr!(
                "Uwaga na prywatne czaty i alerty.",
                "Check private chats and alerts.",
                "Achte auf private Chats und Hinweise."
            ),
            tr!(
                "Dźwięk systemu pozostanie wyłączony.",
                "System audio stays off.",
                "Systemton bleibt aus."
            ),
            "",
        ]
    }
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
        // The button mutes in push to talk too, and the key leaves it be.
        v.mute();
        v.talk(true);
        assert!(v.muted);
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
        assert_eq!(scene.voice.as_ref().unwrap().source(), Some(Source::Camera));
        assert!(scene.voice.as_ref().unwrap().preview_only());
        scene.media_action(PublishCamera);
        assert!(scene.voice.as_ref().unwrap().preview_only());
        scene.leave_call_view();
        assert!(scene.voice.as_ref().unwrap().source().is_none());
        scene.media_action(Media);
        enter(&mut scene, Camera);
        scene.voice.as_mut().unwrap().preview = Some(fixture_picture(64, 36, |_| {}));
        enter(&mut scene, PublishCamera);
        assert!(!scene.voice.as_ref().unwrap().preview_only());
        assert!(scene.voice.as_ref().unwrap().preview.is_none());
        scene.event(Event::Key(Key::VoiceLeave), 0);
        let voice = scene.voice.as_ref().unwrap();
        assert!(voice.current.is_none() && voice.source().is_none() && voice.sources.is_empty());
        assert!(!scene.shell.media_open);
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
