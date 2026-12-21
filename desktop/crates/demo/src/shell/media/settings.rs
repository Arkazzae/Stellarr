use super::*;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::centred;

fn tabs() -> [&'static str; 3] {
    [
        web!("voiceBar.micDrawerTitle"),
        tr!("Odsłuch", "Playback", "Wiedergabe"),
        tr!("Jakość i obraz", "Quality and video", "Qualität und Video"),
    ]
}
fn help() -> [&'static str; 3] {
    [
        tr!(
            "Ustaw sposób nadawania i oczyszczanie sygnału mikrofonu.",
            "Choose how to transmit and filter microphone audio.",
            "Übertragung und Mikrofonfilter festlegen."
        ),
        tr!(
            "Korektor i kompresja zmieniają tylko głosy rozmówców.",
            "EQ and compression only affect incoming voices.",
            "EQ und Kompression ändern nur eingehende Stimmen."
        ),
        tr!(
            "Liczby przy rozdzielczości oznaczają liczbę klatek na sekundę.",
            "The number after each resolution shows frames per second.",
            "Die Zahl nach der Auflösung zeigt Bilder pro Sekunde."
        ),
    ]
}
const FIELDS: [&[u8]; 3] = [
    &[19, 2, 0, 4, 5, 6, 7, 8],
    &[20, 1, 9, 10, 12, 13, 14, 15],
    &[21, 3, 11, 16],
];
fn names() -> [&'static str; 17] {
    [
        tr!("Wzmocnienie", "Gain", "Verstärkung"),
        tr!("Głośność", "Volume", "Lautstärke"),
        web!("voice.inputMode"),
        "Opus",
        web!("voice.noiseReduction"),
        web!("voice.echoCancellation"),
        tr!("Auto. poziom", "Auto gain", "Auto-Pegel"),
        tr!("Bramka mowy", "Voice gate", "Sprachfilter"),
        tr!("Czułość", "Sensitivity", "Empfindlichkeit"),
        tr!("Profil głosu", "Voice profile", "Stimmprofil"),
        web!("voice.eq.compression"),
        web!("voiceBar.cameraDrawerTitle"),
        tr!("Ciepło · 160 Hz", "Warmth · 160 Hz", "Wärme · 160 Hz"),
        tr!("Dół · 360 Hz", "Low · 360 Hz", "Tiefen · 360 Hz"),
        tr!(
            "Wyrazistość · 3,1 kHz",
            "Clarity · 3.1 kHz",
            "Klarheit · 3,1 kHz"
        ),
        tr!("Góra · 8 kHz", "High · 8 kHz", "Höhen · 8 kHz"),
        tr!("Udostępnianie", "Sharing", "Freigabe"),
    ]
}
const DEVICE: [DeviceKind; 3] = [
    DeviceKind::Microphone,
    DeviceKind::Speaker,
    DeviceKind::Camera,
];

#[derive(Clone, Copy)]
pub(super) struct Settings {
    rect: Rect,
    tab: usize,
}
impl ChatScene {
    pub(super) fn wide_audio(&self) -> Option<Settings> {
        let page = self.shell.sound_page?;
        let g = &self.geometry;
        if page < 6 || g.w < 808 || g.h < 624 {
            return None;
        }
        let w = g.w.saturating_sub(24).min(904);
        let h = g.h.saturating_sub(20).min(662);
        Some(Settings {
            rect: Rect::new(((g.w - w) / 2) as i32, ((g.h - h) / 2) as i32, w, h),
            tab: (page - 6) as usize,
        })
    }
}
impl Settings {
    fn left(self) -> i32 {
        self.rect.x + 228
    }
    fn right(self) -> i32 {
        self.rect.x + self.rect.width as i32 - 25
    }
    fn bottom(self) -> i32 {
        self.rect.y + self.rect.height as i32
    }
    fn row(self, i: usize) -> i32 {
        self.rect.y + 91 + i as i32 * 48
    }
    fn slider(self, i: usize) -> Rect {
        let x = self.left() + 176;
        Rect::new(x, self.row(i), (self.right() - x - 192) as u32, 34)
    }
    pub(super) fn position(self, id: u8, x: i32) -> Option<u8> {
        let i = FIELDS[self.tab].iter().position(|v| *v == id)?;
        let r = self.slider(i);
        Some(((x - r.x) * 100 / (r.width as i32)).clamp(0, 100) as u8)
    }
    pub(super) fn buttons(self, connected: bool) -> Vec<(Control, Rect, &'static str)> {
        let mut b = vec![(
            Media,
            Rect::new(self.right() - 34, self.rect.y + 21, 34, 34),
            "×",
        )];
        for (i, name) in tabs().into_iter().enumerate() {
            b.push((
                Tune(30 + i as u8, true),
                Rect::new(self.rect.x + 12, self.rect.y + 86 + 46 * i as i32, 176, 40),
                name,
            ));
        }
        for (i, name) in [
            tr!("Tablica dźwięków", "Soundboard", "Soundboard"),
            tr!("Skróty głosowe", "Voice shortcuts", "Sprachtasten"),
        ]
        .into_iter()
        .enumerate()
        {
            b.push((
                Tune(24 + i as u8, true),
                Rect::new(self.rect.x + 12, self.rect.y + 246 + 46 * i as i32, 176, 40),
                name,
            ));
        }
        for (i, &id) in FIELDS[self.tab].iter().enumerate() {
            let y = self.row(i);
            match id {
                19..=21 => b.push((
                    Tune(id, true),
                    Rect::new(self.right() - 96, y, 96, 34),
                    tr!("Zmień  ›", "Change  ›", "Ändern  ›"),
                )),
                5..=7 => b.push((
                    Tune(id, true),
                    Rect::new(self.right() - 96, y, 96, 34),
                    tr!("Przełącz", "Toggle", "Wechseln"),
                )),
                _ => {
                    if matches!(id, 0 | 1 | 8 | 10 | 12..=15) {
                        b.push((Tune(40 + id, true), self.slider(i), ""));
                    }
                    b.push((
                        Tune(id, false),
                        Rect::new(self.right() - 78, y, 34, 34),
                        "−",
                    ));
                    b.push((Tune(id, true), Rect::new(self.right() - 34, y, 34, 34), "+"));
                }
            }
        }
        if self.tab < 2 && !connected {
            b.push((
                Tune(22, self.tab == 0),
                Rect::new(self.left(), self.row(8), 163, 34),
                if self.tab == 0 {
                    tr!(
                        "Test mikrofonu · 5 s",
                        "Test mic · 5 s",
                        "Mikrofontest · 5 s"
                    )
                } else {
                    tr!("Test głośników", "Test speakers", "Tontest")
                },
            ));
        }
        b.push((
            Tune(18, true),
            Rect::new(self.left(), self.bottom() - 52, 106, 36),
            tr!("Domyślne", "Defaults", "Standard"),
        ));
        b.push((
            Tune(17, true),
            Rect::new(self.right() - 144, self.bottom() - 52, 144, 36),
            tr!("Zapisz lokalnie", "Save locally", "Lokal speichern"),
        ));
        b
    }
    pub(super) fn paint(self, scene: &ChatScene, s: &mut Surface) {
        let Some(v) = scene.voice.as_ref() else {
            return;
        };
        let r = self.rect;
        let x = self.left();
        let right = self.right();
        s.rounded(r, 16, ROOM);
        s.rounded(Rect::new(r.x, r.y, 200, r.height), 16, PANEL);
        s.fill(Rect::new(r.x + 184, r.y, 16, r.height), PANEL);
        s.border(r, 16, 1, LINE);
        draw(
            s,
            r.x + 22,
            r.y + 25,
            tr!("Głos i obraz", "Voice and video", "Sprache und Video"),
            19,
            INK,
        );
        draw(
            s,
            r.x + 22,
            r.y + 63,
            tr!("USTAWIENIA", "SETTINGS", "EINSTELLUNGEN"),
            12,
            DIM,
        );
        draw(s, x, r.y + 18, tabs()[self.tab], 23, INK);
        label(s, x, r.y + 54, right - 40, help()[self.tab], 14, DIM);
        s.fill(Rect::new(x, r.y + 80, (right - x) as u32, 1), LINE);
        for (i, &id) in FIELDS[self.tab].iter().enumerate() {
            let y = self.row(i) + centred(14, 34);
            if id >= 19 {
                draw(s, x, y, web!("voice.device"), 14, BODY);
                label(
                    s,
                    x + 125,
                    y,
                    right - 112,
                    v.device(DEVICE[(id - 19) as usize]),
                    14,
                    INK,
                );
            } else {
                draw(s, x, y, names()[id as usize], 14, BODY);
                let mut value = v.parameter(id);
                match id {
                    2 => {
                        value = if v.push_to_talk() {
                            tr_fmt!(
                                "Przytrzymaj {}",
                                "Hold {}",
                                "{} halten",
                                super::dock::talk_key(v)
                            )
                        } else {
                            tr!("Otwarty mikrofon", "Open mic", "Offenes Mikrofon").into()
                        }
                    }
                    4 => {
                        let mode = v.choice(4);
                        value = super::menus::noise_label(mode).into();
                        // One line under the name; the menu has room for all of it.
                        let space = (right - 84 - x).max(0) as u32;
                        let hint =
                            super::dock::ellipsize(super::menus::noise_hint(mode), 12, space);
                        draw(s, x, y + 22, &hint, 12, DIM);
                    }
                    5 => value = format!("AEC3 · {value}"),
                    6 => value = format!("AGC2 · {value}"),
                    7 if v.push_to_talk() => {
                        value =
                            tr!("Pomijana przy PTT", "Bypassed with PTT", "Bei PTT inaktiv").into()
                    }
                    _ => {}
                }
                let end = right - if matches!(id, 5..=7) { 112 } else { 96 };
                label(s, end - width(&value, 14) as i32, y, end, &value, 14, LILAC);
            }
        }
        if self.tab < 2 {
            if v.current.is_none() {
                label(
                    s,
                    x + 179,
                    self.row(8) + centred(13, 34),
                    right,
                    &v.probe_status(),
                    13,
                    MINT,
                );
            } else {
                draw(
                    s,
                    x,
                    self.row(8) + centred(13, 34),
                    tr!(
                        "Testy urządzeń są dostępne poza rozmową.",
                        "Leave the call to test devices.",
                        "Zum Gerätetest auflegen."
                    ),
                    13,
                    DIM,
                );
            }
        } else {
            for (i, line) in [
                tr!(
                    "Jakość wideo obowiązuje przy następnym uruchomieniu.",
                    "Video quality applies next time video starts.",
                    "Videoqualität gilt ab dem nächsten Start."
                ),
                tr!(
                    "Opus Auto dobiera przepływność w koderze.",
                    "Opus Auto lets the encoder choose the bitrate.",
                    "Bei Opus Auto wählt der Encoder die Bitrate."
                ),
                tr!(
                    "Dźwięk ekranu włączasz osobno przy udostępnianiu.",
                    "Enable audio separately when sharing a screen.",
                    "Ton bei der Bildschirmfreigabe separat aktivieren."
                ),
            ]
            .iter()
            .enumerate()
            {
                label(s, x, self.row(5) + 1 + i as i32 * 23, right, line, 14, DIM);
            }
        }
        let bottom = self.bottom();
        draw(
            s,
            r.x + 22,
            bottom - 88,
            tr!("Ten komputer", "This computer", "Dieser Computer"),
            14,
            BODY,
        );
        draw(
            s,
            r.x + 22,
            bottom - 64,
            tr!("Ustawienia i nazwy", "Settings and", "Einstellungen und"),
            13,
            DIM,
        );
        draw(
            s,
            r.x + 22,
            bottom - 44,
            tr!("urządzeń", "device names", "Gerätenamen"),
            13,
            DIM,
        );
        s.fill(Rect::new(x, bottom - 68, (right - x) as u32, 1), LINE);
        label(
            s,
            x + 127,
            bottom - 52 + centred(13, 36),
            right - 153,
            v.save_notice,
            13,
            MINT,
        );
        let hit = scene.voice_overlay_hit();
        for (c, b, name) in self.buttons(v.current.is_some()) {
            let hover = hit == Some(c) || scene.shell.media_focus == Some(c);
            if let Tune(n @ 40..=55, _) = c {
                let pos = v.position(n - 40) as u32;
                let fill = b.width * pos / 100;
                s.rounded(Rect::new(b.x, b.y + 14, b.width, 6), 3, LINE);
                if fill > 0 {
                    s.rounded(Rect::new(b.x, b.y + 14, fill, 6), 3, BRAND);
                }
                s.rounded(
                    Rect::new(b.x + fill as i32 - 7, b.y + 10, 14, 14),
                    7,
                    if hover { INK } else { LILAC },
                );
                continue;
            }
            if let Tune(n @ 30..=32, _) = c {
                let selected = usize::from(n - 30) == self.tab;
                let color = if selected { LILAC } else { BODY };
                if hover || selected {
                    s.rounded(b, 8, if selected { SOFT } else { OVER });
                }
                icon(
                    s,
                    ["mic", "speaker", "camera"][(n - 30) as usize],
                    b.x + 11,
                    b.y + 11,
                    18,
                    color,
                );
                draw(s, b.x + 39, b.y + centred(15, b.height), name, 15, color);
                continue;
            }
            let primary = matches!(c, Tune(17, _));
            s.rounded(b, 8, if primary { BRAND } else { PANEL });
            if hover {
                s.border(b, 8, 1, LILAC);
            }
            let offset = b.width.saturating_sub(width(name, 14)) / 2;
            draw(
                s,
                b.x + offset as i32,
                b.y + centred(14, b.height),
                name,
                14,
                if primary { ON_BRAND } else { INK },
            );
        }
    }
}
