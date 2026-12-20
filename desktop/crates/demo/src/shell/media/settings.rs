use super::*;
use stellarr_ui::icons::draw as icon;

const TABS: [&str; 3] = ["Mikrofon", "Odsłuch", "Jakość i obraz"];
const HELP: [&str; 3] = [
    "Ustaw sposób nadawania i oczyszczanie sygnału mikrofonu.",
    "Korektor i kompresja zmieniają tylko głosy rozmówców.",
    "Liczby przy rozdzielczości oznaczają liczbę klatek na sekundę.",
];
const FIELDS: [&[u8]; 3] = [
    &[19, 2, 0, 4, 5, 6, 7, 8],
    &[20, 1, 9, 10, 12, 13, 14, 15],
    &[21, 3, 11, 16],
];
const NAMES: [&str; 17] = [
    "Wzmocnienie",
    "Głośność",
    "Tryb mikrofonu",
    "Opus",
    "Odszumianie",
    "Usuwanie echa",
    "Auto. poziom",
    "Bramka mowy",
    "Czułość",
    "Profil głosu",
    "Kompresja",
    "Kamera",
    "Ciepło · 160 Hz",
    "Dół · 360 Hz",
    "Wyrazistość · 3,1 kHz",
    "Góra · 8 kHz",
    "Udostępnianie",
];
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
        for (i, name) in TABS.into_iter().enumerate() {
            b.push((
                Tune(30 + i as u8, true),
                Rect::new(self.rect.x + 12, self.rect.y + 86 + 46 * i as i32, 176, 40),
                name,
            ));
        }
        for (i, name) in ["Tablica dźwięków", "Skróty głosowe"]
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
                    "Zmień  ›",
                )),
                5..=7 => b.push((
                    Tune(id, true),
                    Rect::new(self.right() - 96, y, 96, 34),
                    "Przełącz",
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
                    "Test mikrofonu · 5 s"
                } else {
                    "Test głośników"
                },
            ));
        }
        b.push((
            Tune(18, true),
            Rect::new(self.left(), self.bottom() - 52, 106, 36),
            "Domyślne",
        ));
        b.push((
            Tune(17, true),
            Rect::new(self.right() - 144, self.bottom() - 52, 144, 36),
            "Zapisz lokalnie",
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
        draw(s, r.x + 22, r.y + 24, "Głos i obraz", 19, INK);
        draw(s, r.x + 22, r.y + 62, "USTAWIENIA", 12, DIM);
        draw(s, x, r.y + 18, TABS[self.tab], 23, INK);
        label(s, x, r.y + 53, right - 40, HELP[self.tab], 14, DIM);
        s.fill(Rect::new(x, r.y + 80, (right - x) as u32, 1), LINE);
        for (i, &id) in FIELDS[self.tab].iter().enumerate() {
            let y = self.row(i) + 7;
            if id >= 19 {
                draw(s, x, y, "Urządzenie", 14, BODY);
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
                draw(s, x, y, NAMES[id as usize], 14, BODY);
                let mut value = v.parameter(id);
                match id {
                    2 => {
                        value = if v.push_to_talk() {
                            format!("Przytrzymaj {}", v.keys.label(4))
                        } else {
                            "Otwarty mikrofon".into()
                        }
                    }
                    4 => value = format!("WebRTC · {value}"),
                    5 => value = format!("AEC3 · {value}"),
                    6 => value = format!("AGC2 · {value}"),
                    7 if v.push_to_talk() => value = "Pomijana przy PTT".into(),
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
                    self.row(8) + 8,
                    right,
                    &v.probe_status(),
                    13,
                    MINT,
                );
            } else {
                draw(
                    s,
                    x,
                    self.row(8) + 8,
                    "Testy urządzeń są dostępne poza rozmową.",
                    13,
                    DIM,
                );
            }
        } else {
            for (i, line) in [
                "Jakość wideo obowiązuje przy następnym uruchomieniu.",
                "Opus Auto dobiera przepływność w koderze.",
                "Dźwięk ekranu włączasz osobno przy udostępnianiu.",
            ]
            .iter()
            .enumerate()
            {
                label(s, x, self.row(5) + i as i32 * 23, right, line, 14, DIM);
            }
        }
        let bottom = self.bottom();
        draw(s, r.x + 22, bottom - 89, "Ten komputer", 14, BODY);
        draw(s, r.x + 22, bottom - 65, "Ustawienia i nazwy", 13, DIM);
        draw(s, r.x + 22, bottom - 45, "urządzeń", 13, DIM);
        s.fill(Rect::new(x, bottom - 68, (right - x) as u32, 1), LINE);
        label(
            s,
            x + 127,
            bottom - 44,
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
                draw(s, b.x + 39, b.y + 10, name, 15, color);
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
                b.y + 8,
                name,
                14,
                if primary { ON_BRAND } else { INK },
            );
        }
    }
}
