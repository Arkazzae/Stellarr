use super::*;
mod access;
mod activity_slot;
mod bar;
mod call;
mod dock;
mod menus;
mod popout;
mod problem;
mod settings;
mod stage;
mod tiles;
use crate::view::label;
pub(crate) use activity_slot::{ActivityBar, SlotInput, SlotKey};
pub(crate) use dock::{Call, Clock, ellipsize, ellipsize_face};
pub(crate) use menus::{Menu, Pop};
pub use popout::{Edge, PIP_SIZE, POPOUT_SIZE, PipInput, Windows};
pub(crate) use popout::{PipView, Popout};
use stellarr_client::voice::Picture;
use stellarr_client::voice::{DeviceKind, Source};
use stellarr_ui::paint::{Fit, Yuv};
use stellarr_ui::text::centred;
pub(crate) use tiles::{StageActivity, StageView};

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

fn pages() -> [&'static str; 6] {
    [
        tr!("Poziomy i głos", "Levels and voice", "Pegel und Stimme"),
        tr!("Przetwarzanie", "Processing", "Verarbeitung"),
        tr!(
            "Odsłuch i jakość",
            "Playback and quality",
            "Wiedergabe und Qualität"
        ),
        tr!("Korektor głosu", "Voice EQ", "Sprach-EQ"),
        tr!("Obraz i zapis", "Video and saving", "Video und Speichern"),
        tr!("Urządzenia", "Devices", "Geräte"),
    ]
}
fn params() -> [&'static str; 17] {
    [
        web!("voiceBar.micDrawerTitle"),
        tr!("Głośność", "Volume", "Lautstärke"),
        tr!("Mówienie", "Input mode", "Sprechen"),
        "Opus",
        web!("voice.noiseReduction"),
        "Echo · AEC3",
        "Auto · AGC2",
        tr!("Bramka", "Gate", "Gate"),
        tr!("Czułość", "Sensitivity", "Empfindlichkeit"),
        web!("srv.profile"),
        web!("voice.eq.compression"),
        web!("voiceBar.cameraDrawerTitle"),
        tr!("Bas · 160 Hz", "Bass · 160 Hz", "Bass · 160 Hz"),
        tr!("Dół · 360 Hz", "Low · 360 Hz", "Tiefen · 360 Hz"),
        tr!("3,1 kHz", "3.1 kHz", "3,1 kHz"),
        tr!("Góra · 8 kHz", "High · 8 kHz", "Höhen · 8 kHz"),
        tr!("Ekran", "Screen", "Bildschirm"),
    ]
}
impl ChatScene {
    pub(crate) fn media_action(&mut self, c: Control) {
        if let Control::Call(c) = c {
            return self.call_action(c);
        }
        if c == PopOut {
            return self.pop_out();
        }
        self.shell.pop.menu = None;
        if let Act(part) = c {
            self.press_activity_part(part);
            return;
        }
        if c == Cinema {
            if let Some(a) = self.shell.stage.activity.as_mut() {
                a.cinema = !a.cinema;
            }
            self.sync_stage_tiles();
            return;
        }
        if c == Tune(26, true) && self.stage_panel() {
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
        if let Tune(n @ (24 | 25), _) = c {
            self.sound_menu(n == 25);
            return;
        }
        let wide = self.wide_audio();
        let had = self.stage_had();
        let keyboard = self.shell.media_focus == Some(c);
        let Some(v) = self.voice.as_mut() else { return };
        v.stop_probe();
        v.save_notice = "";
        self.shell.media_focus = None;
        match c {
            AudioPage if self.shell.media_open => {
                self.shell.sound_page = Some(self.shell.sound_page.map_or(0, |p| (p + 1) % 6));
                if self.shell.sound_page == Some(5) {
                    if v.connected {
                        v.discover()
                    } else {
                        v.scan_local()
                    }
                }
                return;
            }
            Tune(i, up) if self.shell.sound_page.is_some() => {
                match i {
                    17 => v.save_voice_settings(),
                    18 => v.reset_voice_settings(),
                    19..=21 => {
                        v.cycle_device(
                            [
                                DeviceKind::Microphone,
                                DeviceKind::Speaker,
                                DeviceKind::Camera,
                            ][(i - 19) as usize],
                        );
                        v.save_choices()
                    }
                    22 => v.test_device(up),
                    30..=32 => self.shell.sound_page = Some(6 + i - 30),
                    40..=55 => {
                        if let Some((x, _)) = self.pointer
                            && let Some(p) = wide.and_then(|w| w.position(i - 40, x))
                        {
                            v.set_position(i - 40, p);
                        }
                    }
                    _ => {
                        v.tune(i, up);
                        self.shell.media_focus = Some(c);
                    }
                }
                return;
            }
            Media if self.shell.sound_page.is_some_and(|p| p >= 6) => {
                self.shell.sound_page = None;
                // The stage's own window goes back to the stage.
                self.shell.media_open = self.shell.popout.as_ref().is_some_and(|p| p.active);
                return;
            }
            Media if self.shell.sound_page.take().is_some() && v.connected => return,
            Media if !v.connected => {
                self.shell.media_open = !self.shell.media_open;
                self.shell.sound_page = self.shell.media_open.then_some(0);
                return;
            }
            _ if !v.connected => return,
            _ => {}
        }
        match c {
            Media => {
                if self.shell.devices_open {
                    self.shell.devices_open = false;
                    return;
                }
                if self.shell.share_warning {
                    v.cancel_share();
                    self.shell.share_warning = false;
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
                self.shell.media_open = !self.shell.media_open;
                self.shell.stage_full = false;
                if self.shell.media_open {
                    v.open_stage(&self.shell.me_id)
                } else {
                    v.monitor(false)
                }
            }
            Devices if self.shell.media_open && !v.sharing() => {
                self.shell.devices_open = true;
                v.discover();
            }
            InputRoute | OutputRoute | CameraRoute | VideoQuality => {
                match c {
                    InputRoute => v.cycle_device(DeviceKind::Microphone),
                    OutputRoute => v.cycle_device(DeviceKind::Speaker),
                    CameraRoute => v.cycle_device(DeviceKind::Camera),
                    _ => v.cycle_quality(),
                }
                // Quick choices keep at once, as on the web.
                v.save_choices()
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
            self.stage_keyboard(c, had);
        }
    }
    fn media_rect(&self) -> Rect {
        let g = &self.geometry;
        let w = g.w.saturating_sub(20).min(484);
        let h = g.h.saturating_sub(20).min(
            if self.shell.sound_page.is_some() || self.shell.devices_open {
                264
            } else {
                224
            },
        );
        Rect::new(((g.w - w) / 2) as i32, ((g.h - h) / 2) as i32, w, h)
    }
    pub(crate) fn media_buttons(&self) -> Vec<(Control, Rect, &'static str)> {
        let Some(v) = self.voice.as_ref() else {
            return vec![];
        };
        if let Some(panel) = self.wide_audio() {
            return panel.buttons(v.current.is_some());
        }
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
        if let Some(page) = self.shell.sound_page.map(|p| p % 6) {
            add(Media, web!("activities.back"), 0, false);
            add(
                AudioPage,
                tr!("Następna  ›", "Next  ›", "Weiter  ›"),
                0,
                true,
            );
            if page == 5 {
                for (i, name) in [
                    tr!("Mikrofon  ›", "Mic  ›", "Mikrofon  ›"),
                    tr!("Głośniki  ›", "Speakers  ›", "Lautsprecher  ›"),
                    tr!("Kamera  ›", "Camera  ›", "Kamera  ›"),
                ]
                .into_iter()
                .enumerate()
                {
                    add(Tune(19 + i as u8, true), name, 4 - i as i32, false);
                }
                if v.current.is_none() {
                    add(
                        Tune(22, true),
                        tr!("Test mikrofonu", "Test mic", "Mikrofontest"),
                        1,
                        false,
                    );
                    add(
                        Tune(22, false),
                        tr!("Test głośników", "Test speakers", "Tontest"),
                        1,
                        true,
                    );
                }
                return buttons;
            }
            if page == 4 {
                add(Tune(24, true), web!("srv.sounds.title"), 2, false);
                add(
                    Tune(25, true),
                    tr!("Skróty", "Shortcuts", "Tasten"),
                    2,
                    true,
                );
                add(
                    Tune(17, true),
                    tr!("Zapisz lokalnie", "Save locally", "Lokal speichern"),
                    1,
                    true,
                );
                add(
                    Tune(18, true),
                    tr!("Domyślne", "Defaults", "Standard"),
                    1,
                    false,
                );
            }
            for row in 0..if page == 4 { 1 } else { 4 } {
                for up in [false, true] {
                    let left = bottom - 34 - (4 - row) * 40;
                    let x = if up {
                        r.x + r.width as i32 - 46
                    } else {
                        r.x + 12
                    };
                    buttons.push((
                        Tune(page * 4 + row as u8, up),
                        Rect::new(x, left, 34, 34),
                        if up { "+" } else { "−" },
                    ));
                }
            }
        } else if self.shell.devices_open {
            add(Media, web!("activities.back"), 0, false);
            add(AudioPage, tr!("Dźwięk  ›", "Audio  ›", "Ton  ›"), 0, true);
            add(VideoQuality, v.quality(), 4, false);
            add(
                InputRoute,
                tr!("Mikrofon  ›", "Mic  ›", "Mikrofon  ›"),
                3,
                false,
            );
            add(
                OutputRoute,
                tr!("Głośniki  ›", "Speakers  ›", "Lautsprecher  ›"),
                2,
                false,
            );
            add(
                CameraRoute,
                tr!("Kamera  ›", "Camera  ›", "Kamera  ›"),
                1,
                false,
            );
        } else if self.shell.share_warning {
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
    pub(crate) fn paint_media(&self, s: &mut Surface) {
        let Some(v) = self.voice.as_ref() else { return };
        let r = self.media_rect();
        let x = r.x + 12;
        let end = r.x + r.width as i32 - 12;
        let bottom = r.y + r.height as i32;
        s.fill(
            Rect::new(0, 0, self.geometry.w, self.geometry.h),
            Color::rgba(0, 0, 0, 165),
        );
        if let Some(panel) = self.wide_audio() {
            panel.paint(self, s);
            return;
        }
        if self.stage_panel() {
            self.paint_stage(s, v);
            return;
        }
        s.rounded(r, 15, PANEL);
        s.border(r, 15, 1, LINE);
        let title = if let Some(p) = self.shell.sound_page {
            pages()[(p % 6) as usize]
        } else if self.shell.devices_open {
            tr!("Urządzenia", "Devices", "Geräte")
        } else {
            v.share_warning()
        };
        if self.shell.sound_page == Some(5) && v.current.is_none() {
            label(s, x, r.y + 14, end - 46, &v.probe_status(), 13, MINT);
        } else {
            label(s, x, r.y + 13, end, title, 18, INK);
        }
        // The lines beside the buttons stand on the words in them.
        let beside = centred(13, 34);
        if let Some(page) = self.shell.sound_page.map(|p| p % 6) {
            label(
                s,
                end - 43,
                r.y + 16,
                end,
                &format!("{} / 6", page + 1),
                13,
                DIM,
            );
            if page == 5 {
                for (i, kind) in [
                    DeviceKind::Microphone,
                    DeviceKind::Speaker,
                    DeviceKind::Camera,
                ]
                .into_iter()
                .enumerate()
                {
                    label(
                        s,
                        r.x + r.width as i32 / 2 + 4,
                        bottom - 206 + beside + i as i32 * 40,
                        end,
                        v.device(kind),
                        13,
                        BODY,
                    );
                }
                if v.current.is_some() {
                    label(
                        s,
                        x,
                        bottom - 86 + beside,
                        end,
                        tr!(
                            "Testy dostępne poza rozmową.",
                            "Leave the call to test.",
                            "Zum Testen auflegen."
                        ),
                        13,
                        DIM,
                    );
                }
            } else if page == 4 {
                let message = if v.save_notice.is_empty() {
                    tr!(
                        "Zapis obejmuje nazwy urządzeń.",
                        "Device names are saved too.",
                        "Gerätenamen werden gespeichert."
                    )
                } else {
                    v.save_notice
                };
                label(s, x, bottom - 166 + beside, end, message, 13, MINT);
            }
            for row in 0..match page {
                4 => 1,
                5 => 0,
                _ => 4,
            } {
                let id = page * 4 + row;
                let top = bottom - 206 + beside + row as i32 * 40;
                let value = if id == 4 {
                    menus::noise_label(v.choice(4)).into()
                } else {
                    v.parameter(id)
                };
                let vx = end - 42 - width(&value, 13) as i32;
                label(s, x + 42, top, vx - 3, params()[id as usize], 13, BODY);
                label(s, vx, top, end - 40, &value, 13, LILAC);
            }
        } else if self.shell.devices_open {
            let mid = r.x + r.width as i32 / 2;
            for (i, kind) in [
                DeviceKind::Microphone,
                DeviceKind::Speaker,
                DeviceKind::Camera,
            ]
            .into_iter()
            .enumerate()
            {
                label(
                    s,
                    mid + 4,
                    bottom - 166 + beside + 40 * i as i32,
                    end,
                    v.device(kind),
                    13,
                    BODY,
                );
            }
        } else if self.shell.share_warning {
            label(s, x, r.y + 44, end, &v.share_label(), 14, LILAC);
            let warning = if v.sharing_audio() {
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
            };
            for (i, line) in warning.iter().enumerate() {
                label(s, x, r.y + 68 + i as i32 * 21, end, line, 13, BODY);
            }
        }
        for (c, b, name) in self.media_buttons() {
            let bg = match c {
                Hangup | StopVideo | ConfirmShare | PublishCamera => rgb(151, 46, 54),

                _ => ROOM,
            };
            s.rounded(b, 8, bg);
            if self.voice_overlay_hit() == Some(c) || self.shell.media_focus == Some(c) {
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
        for _ in 0..50 {
            scene.event(Event::Tab { reverse: false }, 0);
            let focused = if scene.shell.media_open {
                scene.shell.media_focus
            } else {
                scene.focus.focused
            };
            if focused == Some(control) {
                scene.event(Event::Key(Key::Enter), 0);
                return;
            }
        }
        panic!("missing {control:?}");
    }
    #[test]
    fn voice_settings_before_call_never_select_a_seat() {
        let mut scene = call(320, 300);
        scene.leave_voice();
        scene.event(Event::Key(Key::VoicePanel), 0);
        assert!(scene.shell.media_open);
        enter(&mut scene, Tune(1, false));
        assert_eq!(scene.voice.as_ref().unwrap().parameter(1), "95%");
        for page in 1..=5 {
            enter(&mut scene, AudioPage);
            assert_eq!(scene.shell.sound_page, Some(page));
        }
        scene.event(Event::Key(Key::Escape), 0);
        let v = scene.voice.as_ref().unwrap();
        assert!(!scene.shell.media_open && v.muted && v.current.is_none());
    }
    #[test]
    fn voice_account_tabs_and_slider_do_not_join_or_test_devices() {
        let mut scene = call(1100, 680);
        scene.leave_voice();
        scene.setting_request(4);
        assert!(scene.wide_audio().is_some());
        enter(&mut scene, Tune(31, true));
        let (_, track, _) = scene
            .media_buttons()
            .into_iter()
            .find(|b| b.0 == Tune(41, true))
            .unwrap();
        for event in [
            Event::Move(track.x + (track.width as i32 + 1) / 2, track.y + 2),
            Event::Down,
            Event::Up,
        ] {
            scene.event(event, 0);
        }
        assert_eq!(scene.voice.as_ref().unwrap().parameter(1), "50%");
        enter(&mut scene, Tune(1, false));
        assert_eq!(scene.voice.as_ref().unwrap().parameter(1), "45%");
        enter(&mut scene, Tune(32, true));
        // Up from balanced is the sharper camera preset.
        enter(&mut scene, Tune(11, true));
        assert_eq!(scene.voice.as_ref().unwrap().parameter(11), "1080p/30");
        scene.event(Event::Key(Key::Escape), 0);
        assert!(!scene.shell.media_open);
        assert!(scene.voice.as_ref().unwrap().current.is_none());
    }
    #[test]
    fn voice_talk_releases_on_blur() {
        let mut scene = call(320, 300);
        scene.voice.as_mut().unwrap().toggle_talk_mode();
        scene.event(Event::Key(Key::Talk(true)), 0);
        assert!(!scene.voice.as_ref().unwrap().muted);
        scene.event(Event::Blur, 1);
        let v = scene.voice.as_mut().unwrap();
        v.mute();
        assert!(v.muted);
        v.deafen();
        v.talk(true);
        assert!(v.muted);
    }
    #[test]
    fn voice_single_talk_key_leaves_text_fields_alone() {
        let mut scene = call(1280, 800);
        scene.focus.focused = None;
        assert!(!scene.typing());
        // The composer takes plain keys as text, and so do the sheets.
        scene.focus.focused = Some(Input);
        assert!(scene.typing());
        scene.focus.focused = None;
        scene.sound_menu(true);
        assert!(scene.typing());
        // No talk key until the person picks one, as on the web.
        let v = scene.voice.as_ref().unwrap();
        assert_eq!(super::dock::talk_key(v), web!("keybinds.unassigned"));
    }
    #[test]
    fn voice_consent_keyboard_and_stop() {
        let mut scene = call(320, 300);
        scene.activate(Menu);
        enter(&mut scene, Control::Call(Call::Status));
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
        scene.event(Event::Key(Key::Escape), 0);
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
        scene.activate(Menu);
        enter(&mut scene, Control::Call(Call::Status));
        enter(&mut scene, Share);
        assert!(!scene.voice.as_ref().unwrap().sharing_audio());
        scene.event(Event::Key(Key::Escape), 0);
        enter(&mut scene, Camera);
        assert_eq!(scene.voice.as_ref().unwrap().source(), Some(Source::Camera));
        assert!(scene.voice.as_ref().unwrap().preview_only());
        scene.media_action(PublishCamera);
        assert!(scene.voice.as_ref().unwrap().preview_only());
        scene.event(Event::Key(Key::Escape), 0);
        assert!(scene.voice.as_ref().unwrap().source().is_none());
        enter(&mut scene, Control::Call(Call::Status));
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
                ("devices", Devices),
                ("levels", AudioPage),
                ("processing", AudioPage),
                ("playback", AudioPage),
                ("equalizer", AudioPage),
                ("save", AudioPage),
                ("routes", AudioPage),
                ("return", Media),
                ("back", Media),
                ("warning", Share),
                ("sharing", ConfirmShare),
                ("status", Media),
                ("stopped", StopVideo),
                ("wide-mic", Tune(30, true)),
                ("wide-playback", Tune(31, true)),
                ("wide-video", Tune(32, true)),
            ] {
                if name == "wide-mic" {
                    scene.leave_voice();
                    scene.setting_request(4);
                }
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
