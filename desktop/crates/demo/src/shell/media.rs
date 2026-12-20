use super::*;
mod settings;
use crate::view::label;
use stellarr_client::voice::{DeviceKind, Source};

const PAGES: [&str; 6] = [
    "Poziomy i głos",
    "Przetwarzanie",
    "Odsłuch i jakość",
    "Korektor głosu",
    "Obraz i zapis",
    "Urządzenia",
];
const PARAMS: [&str; 17] = [
    "Mikrofon",
    "Głośność",
    "Mówienie",
    "Opus",
    "Odszumianie",
    "Echo · AEC3",
    "Auto · AGC2",
    "Bramka",
    "Czułość",
    "Profil",
    "Kompresja",
    "Kamera",
    "Bas · 160 Hz",
    "Dół · 360 Hz",
    "3,1 kHz",
    "Góra · 8 kHz",
    "Ekran",
];
impl ChatScene {
    pub(super) fn media_action(&mut self, c: Control) {
        if let Tune(n @ (24 | 25), _) = c {
            self.sound_menu(n == 25);
            return;
        }
        let wide = self.wide_audio();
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
                    19 => v.cycle_device(DeviceKind::Microphone),
                    20 => v.cycle_device(DeviceKind::Speaker),
                    21 => v.cycle_device(DeviceKind::Camera),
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
                self.shell.media_open = false;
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
                self.shell.media_open = !self.shell.media_open;
                v.monitor(self.shell.media_open);
                if !self.shell.media_open {
                    v.watch(None);
                }
            }
            Devices if self.shell.media_open && v.source().is_none() => {
                self.shell.devices_open = true;
                v.discover();
            }
            InputRoute => v.cycle_device(DeviceKind::Microphone),
            OutputRoute => v.cycle_device(DeviceKind::Speaker),
            CameraRoute => v.cycle_device(DeviceKind::Camera),
            VideoQuality => v.cycle_quality(),
            StopVideo => {
                self.shell.share_warning = false;
                v.capture(None);
            }
            Share
                if self.shell.media_open
                    && v.source().is_none()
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
                    && v.source().is_none()
                    && !self.social.private_fields() =>
            {
                v.capture(Some(Source::Screen));
                self.shell.share_warning = false;
            }
            Camera if self.shell.media_open => v.preview_camera(),
            PublishCamera if self.shell.media_open => v.publish_camera(),
            Watch if self.shell.media_open => v.next_stream(),
            ListenShare if self.shell.media_open => v.toggle_screen_sound(),
            MicToggle => v.mute(),
            SoundToggle => v.deafen(),
            _ => {}
        }
    }
    fn media_rect(&self) -> Rect {
        let g = &self.geometry;
        let watching = self.shell.sound_page.is_none()
            && !self.shell.devices_open
            && self
                .voice
                .as_ref()
                .is_some_and(|v| v.watching().is_some() || v.source() == Some(Source::Camera));
        let w = g.w.saturating_sub(20).min(if watching { 984 } else { 484 });
        let h =
            g.h.saturating_sub(20)
                .min(if self.shell.sound_page.is_some() {
                    264
                } else if self.shell.share_warning {
                    224
                } else if watching {
                    224 + w * 9 / 16
                } else {
                    224
                });
        Rect::new(((g.w - w) / 2) as i32, ((g.h - h) / 2) as i32, w, h)
    }
    pub(super) fn media_buttons(&self) -> Vec<(Control, Rect, &'static str)> {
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
            add(Media, "Wróć", 0, false);
            add(AudioPage, "Następna  ›", 0, true);
            if page == 5 {
                for (i, name) in ["Mikrofon  ›", "Głośniki  ›", "Kamera  ›"]
                    .into_iter()
                    .enumerate()
                {
                    add(Tune(19 + i as u8, true), name, 4 - i as i32, false);
                }
                if v.current.is_none() {
                    add(Tune(22, true), "Test mikrofonu", 1, false);
                    add(Tune(22, false), "Test głośników", 1, true);
                }
                return buttons;
            }
            if page == 4 {
                add(Tune(24, true), "Dźwięki", 2, false);
                add(Tune(25, true), "Skróty", 2, true);
                add(Tune(17, true), "Zapisz lokalnie", 1, true);
                add(Tune(18, true), "Domyślne", 1, false);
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
            add(Media, "Wróć", 0, false);
            add(AudioPage, "Dźwięk  ›", 0, true);
            add(InputRoute, "Mikrofon  ›", 3, false);
            add(OutputRoute, "Głośniki  ›", 2, false);
            add(CameraRoute, "Kamera  ›", 1, false);
        } else if self.shell.share_warning {
            add(Media, "Anuluj", 0, false);
            add(ConfirmShare, "Udostępnij", 0, true);
            if v.can_share_audio() {
                add(
                    ShareAudio,
                    if v.sharing_audio() {
                        "Usuń dźwięk"
                    } else {
                        "Dodaj dźwięk"
                    },
                    1,
                    true,
                );
            }
            if v.share_choices() > 1 {
                add(ShareTarget, "Zmień źródło  ›", 1, false);
            }
        } else {
            add(Media, "Zamknij", 0, false);
            add(Hangup, "Rozłącz", 0, true);
            if !v.deaf && !v.push_to_talk() {
                add(
                    MicToggle,
                    if v.muted {
                        "Włącz mikrofon"
                    } else {
                        "Wycisz mikrofon"
                    },
                    3,
                    false,
                );
            }
            add(
                SoundToggle,
                if v.deaf {
                    "Włącz dźwięk"
                } else {
                    "Wyłącz dźwięk"
                },
                3,
                true,
            );
            let screen = v.watching().is_some_and(|t| t.source == Source::Screen);
            if screen {
                add(
                    ListenShare,
                    if v.listening() {
                        "Wycisz ekran"
                    } else {
                        "Dźwięk ekranu"
                    },
                    1,
                    false,
                );
            }
            if v.source().is_none() {
                if !screen {
                    add(Devices, "Urządzenia", 1, false);
                }
                add(Camera, "Podgląd kamery", 2, false);
                if v.can_share_screen() && !self.social.private_fields() {
                    add(Share, "Pokaż ekran…", 2, true);
                }
            } else {
                if v.preview_only() && v.preview.is_some() {
                    add(PublishCamera, "Nadaj obraz", 2, true);
                }
                add(
                    StopVideo,
                    if v.source() == Some(Source::Screen) {
                        "Zatrzymaj ekran"
                    } else {
                        "Wyłącz kamerę"
                    },
                    2,
                    false,
                );
            }
            if v.sources.is_empty() && v.source().is_none() {
                if v.direct().is_none() && self.live.is_some() && !self.social.open {
                    add(Tune(24, true), "Dźwięki", 1, true);
                } else {
                    add(VideoQuality, v.quality(), 1, true);
                }
            }
            if !v.sources.is_empty() {
                add(
                    Watch,
                    if v.watching().is_none() {
                        "Oglądaj"
                    } else if v.watching() == v.sources.last() {
                        "Zakończ podgląd"
                    } else {
                        "Następny obraz"
                    },
                    1,
                    true,
                );
            }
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
        s.rounded(r, 15, PANEL);
        s.border(r, 15, 1, LINE);
        let title = if let Some(p) = self.shell.sound_page {
            PAGES[(p % 6) as usize]
        } else if self.shell.devices_open {
            "Urządzenia"
        } else if self.shell.share_warning {
            v.share_warning()
        } else if v.preview_only() {
            "Kamera · tylko dla Ciebie"
        } else if let Some(track) = v.watching() {
            v.current
                .and_then(|i| v.members.get(&v.rooms[i].id))
                .and_then(|ms| ms.iter().find(|m| m.user_id == track.user))
                .map_or("Podgląd", |m| m.display_name.as_str())
        } else if v.encrypted() {
            "Dźwięk i obraz · E2EE"
        } else {
            "Dźwięk i obraz"
        };
        if self.shell.sound_page == Some(5) && v.current.is_none() {
            label(s, x, r.y + 13, end - 46, &v.probe_status(), 13, MINT);
        } else {
            label(s, x, r.y + 12, end, title, 18, INK);
        }
        if let Some(page) = self.shell.sound_page.map(|p| p % 6) {
            label(
                s,
                end - 43,
                r.y + 15,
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
                        bottom - 198 + i as i32 * 40,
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
                        bottom - 78,
                        end,
                        "Testy dostępne poza rozmową.",
                        13,
                        DIM,
                    );
                }
            } else if page == 4 {
                let message = if v.save_notice.is_empty() {
                    "Zapis obejmuje nazwy urządzeń."
                } else {
                    v.save_notice
                };
                label(s, x, bottom - 158, end, message, 13, MINT);
            }
            for row in 0..match page {
                4 => 1,
                5 => 0,
                _ => 4,
            } {
                let id = page * 4 + row;
                let top = bottom - 198 + row as i32 * 40;
                let value = v.parameter(id);
                let vx = end - 42 - width(&value, 13) as i32;
                label(s, x + 42, top, vx - 3, PARAMS[id as usize], 13, BODY);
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
                    bottom - 158 + 40 * i as i32,
                    end,
                    v.device(kind),
                    13,
                    BODY,
                );
            }
        } else if self.shell.share_warning {
            label(s, x, r.y + 43, end, &v.share_label(), 14, LILAC);
            let warning = if v.sharing_audio() {
                [
                    "Uwaga na prywatne czaty i alerty.",
                    "Słychać domyślne wyjście systemu,",
                    "także inne aplikacje i tę rozmowę.",
                ]
            } else {
                [
                    "Uwaga na prywatne czaty i alerty.",
                    "Dźwięk systemu pozostanie wyłączony.",
                    "",
                ]
            };
            for (i, line) in warning.iter().enumerate() {
                label(s, x, r.y + 67 + i as i32 * 21, end, line, 13, BODY);
            }
        } else {
            let w = r
                .width
                .saturating_sub(24)
                .min(r.height.saturating_sub(222) * 16 / 9);
            if w >= 16 {
                let x = r.x + ((r.width - w) / 2) as i32;
                let y = r.y + 40;
                if let Some(pixels) = &v.picture {
                    s.bitmap(Rect::new(x, y, w, w * 9 / 16), 960, 540, pixels, false);
                }
                if let Some(pixels) = &v.preview {
                    let inset = v.picture.is_some();
                    let width = if inset { (w / 4).clamp(16, 190) } else { w };
                    let at = Rect::new(x + (w - width) as i32, y, width, width * 9 / 16);
                    s.bitmap(at, 960, 540, pixels, false);
                    if inset {
                        s.border(at, 0, 1, LILAC);
                    }
                }
            }
            let info = if let Some(track) = v.watching() {
                if track.source == Source::Screen {
                    "Podgląd ekranu"
                } else {
                    "Podgląd kamery"
                }
            } else if v.sources.is_empty() {
                "Nikt inny nie udostępnia obrazu"
            } else {
                "Dostępny obraz"
            };
            let mid = r.x + r.width as i32 / 2;
            if v.source().is_some() && v.watching().is_none_or(|t| t.source != Source::Screen) {
                label(
                    s,
                    x,
                    bottom - 78,
                    if v.sources.is_empty() { end } else { mid },
                    info,
                    13,
                    DIM,
                );
            }
            if v.push_to_talk() && !v.deaf {
                let talk = format!("Mów · {}", v.keys.label(4));
                label(
                    s,
                    x,
                    bottom - 158,
                    mid,
                    if v.muted { &talk } else { "● Nadajesz" },
                    13,
                    MINT,
                );
            }
            if v.source().is_none() && !v.can_share_screen() {
                label(
                    s,
                    mid + 4,
                    bottom - 118,
                    end,
                    "Brak obsługi ekranu",
                    13,
                    DIM,
                );
            }
            if let Some(src) = v.source()
                && !(v.preview_only() && v.preview.is_some())
            {
                label(
                    s,
                    mid + 4,
                    bottom - 118,
                    end,
                    if src == Source::Screen && v.sharing_audio() {
                        "● Ekran + dźwięk"
                    } else if src == Source::Screen {
                        v.share_kind()
                    } else if v.preview_only() {
                        "Uruchamianie…"
                    } else {
                        "● Kamera"
                    },
                    13,
                    MINT,
                );
            }
        }
        for (c, b, name) in self.media_buttons() {
            let bg = match c {
                Hangup | StopVideo | ConfirmShare | PublishCamera => rgb(151, 46, 54),
                Watch => BRAND,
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
                b.y + 8,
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
        enter(&mut scene, Tune(11, true));
        assert_eq!(scene.voice.as_ref().unwrap().parameter(11), "720p/15");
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
    fn voice_consent_keyboard_and_stop() {
        let mut scene = call(320, 300);
        enter(&mut scene, Media);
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
        scene.shell.drawer = true;
        let bar = scene.voice_overlay().unwrap();
        let stop = scene
            .voice_safety_buttons(bar)
            .find(|b| b.0 == StopVideo)
            .unwrap()
            .1;
        assert!(stop.x >= 0);
        for event in [Event::Move(stop.x + 2, stop.y + 2), Event::Down, Event::Up] {
            scene.event(event, 0);
        }
        assert!(scene.voice.as_ref().unwrap().source().is_none());
        assert!(!scene.voice.as_ref().unwrap().sharing_audio());
        scene.shell.drawer = false;
        enter(&mut scene, Media);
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
        enter(&mut scene, Media);
        enter(&mut scene, Camera);
        scene.voice.as_mut().unwrap().preview = Some(vec![0; 960 * 540 * 4]);
        enter(&mut scene, PublishCamera);
        assert!(!scene.voice.as_ref().unwrap().preview_only());
        assert!(scene.voice.as_ref().unwrap().preview.is_none());
        scene.event(Event::Key(Key::VoiceLeave), 0);
        let voice = scene.voice.as_ref().unwrap();
        assert!(voice.current.is_none() && voice.source().is_none() && voice.picture.is_none());
        assert!(!scene.shell.media_open);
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
