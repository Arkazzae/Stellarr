use super::*;
use stellarr_ui::icons::draw as icon;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Rail,
    Nav(usize),
    Close,
    Language(usize),
    Scheme(u8),
    Preset(usize),
    Own,
    Edit,
    Import,
    Export,
    Name,
    Role(usize),
    Css,
    Apply,
    Undo,
    Hex,
    Contrast,
    Shade(i8),
    Blur(i8),
    Size(i8),
    Density(bool),
    Reset,
    Save,
}
pub(super) struct Item {
    pub rect: Rect,
    pub target: Target,
    pub scrolling: bool,
    label: &'static str,
    icon: &'static str,
}
impl Item {
    pub fn input(&self) -> Rect {
        let r = self.rect;
        Rect::new(
            r.x + 8,
            r.y + 7,
            r.width.saturating_sub(16),
            r.height.saturating_sub(14),
        )
    }
}
pub(super) struct Layout {
    dialog: Rect,
    rail: u32,
    pub body: Rect,
    pub items: Vec<Item>,
    pub max: i32,
    pub offset: i32,
    sample: i32,
    titles: Vec<(&'static str, i32)>,
}
fn center(s: &mut Surface, r: Rect, text: &str, size: u32, c: Color) {
    let w = width(text, size);
    draw(
        s,
        r.x + r.width.saturating_sub(w) as i32 / 2,
        r.y + (r.height.saturating_sub(size + 3) / 2) as i32,
        text,
        size,
        c,
    )
}
impl ChatScene {
    pub(super) fn settings_layout(&self) -> Layout {
        use Target::*;
        let g = &self.geometry;
        let a = &self.appearance;
        let inset = self.voice_inset();
        let w = g.w.saturating_sub(16).min(904);
        let h = g.h.saturating_sub(inset + 16).min(734);
        let r = Rect::new(
            ((g.w - w) / 2) as i32,
            ((g.h.saturating_sub(h) + inset) / 2) as i32,
            w,
            h,
        );
        let narrow = w < 680 || h < 396;
        let rail = if narrow {
            0
        } else if a.collapsed {
            62
        } else {
            208
        };
        let padding = if narrow { 14 } else { 24 };
        let x = r.x + (rail + padding) as i32;
        let content = w.saturating_sub(rail + 2 * padding);
        let mut items = vec![];
        let mut add = |rect, target, label, icon| {
            items.push(Item {
                rect,
                target,
                label,
                icon,
                scrolling: false,
            })
        };
        if !narrow {
            add(Rect::new(r.x + 12, r.y + 12, 36, 36), Rail, "", "sidebar")
        }
        if self.live.is_some() {
            for (i, (label, icon)) in [
                (tr!("Konto", "Account", "Konto"), "at"),
                (tr!("Bezpieczeństwo", "Security", "Sicherheit"), "lock"),
                (
                    tr!("Powiadomienia", "Notifications", "Mitteilungen"),
                    "bell",
                ),
                (tr!("Serwer", "Server", "Server"), "server"),
                (
                    tr!("Głos i obraz", "Voice and video", "Sprach- und Videochat"),
                    "mic",
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let rect = if narrow {
                    Rect::new(r.x + 10 + i as i32 * 42, r.y + 50, 38, 34)
                } else {
                    Rect::new(r.x + 12, r.y + [84, 126, 262, 304, 346][i], rail - 24, 38)
                };
                add(rect, Nav(i), if rail > 100 { label } else { "" }, icon)
            }
        }
        add(
            Rect::new(r.x + w as i32 - 46, r.y + 8, 36, 36),
            Close,
            "",
            "x",
        );
        let top = if narrow && self.live.is_some() {
            90
        } else {
            56
        };
        let body = Rect::new(x, r.y + top as i32, content, h.saturating_sub(top + 64));
        let y = r.y + h as i32 - 51;
        add(
            Rect::new(x, y, 108, 36),
            Reset,
            tr!("Domyślne", "Defaults", "Standard"),
            "",
        );
        add(
            Rect::new(x + content as i32 - 116, y, 116, 36),
            Save,
            tr!("Zapisz", "Save", "Speichern"),
            "",
        );
        let mut titles = vec![];
        let mut y = body.y + 10;
        let mut group =
            |name, labels: &[&'static str], n: u32, height: u32, kind: fn(usize) -> Target| {
                titles.push((name, y));
                y += 26;
                let width = (content.saturating_sub((n - 1) * 8)) / n;
                for (i, label) in labels.iter().enumerate() {
                    let rect = Rect::new(
                        x + ((i as u32 % n) * (width + 8)) as i32,
                        y + ((i as u32 / n) * (height + 8)) as i32,
                        width,
                        height,
                    );
                    items.push(Item {
                        rect,
                        target: kind(i),
                        scrolling: true,
                        label,
                        icon: "",
                    });
                }
                y += ((labels.len() as u32).div_ceil(n) * (height + 8)) as i32 + 10;
            };
        group(
            tr!("Język", "Language", "Sprache"),
            &language::Locale::ALL.map(language::Locale::name),
            3,
            34,
            Language,
        );
        group(
            tr!("Tryb", "Mode", "Modus"),
            &[
                tr!("Ciemny", "Dark", "Dunkel"),
                tr!("Jasny", "Light", "Hell"),
                "System",
            ],
            3,
            34,
            |i| Scheme(i as u8),
        );
        group(
            tr!("Paleta", "Palette", "Palette"),
            &PRESETS.each_ref().map(|p| p.label),
            if content < 400 { 2 } else { 3 },
            60,
            Preset,
        );
        group(
            tr!(
                "Akcent i kontrast",
                "Accent and contrast",
                "Akzent und Kontrast"
            ),
            &[
                "",
                tr!("Wysoki kontrast", "High contrast", "Hoher Kontrast"),
            ],
            2,
            36,
            |i| {
                if i == 0 { Hex } else { Contrast }
            },
        );
        if a.current.custom.is_some() {
            group(
                tr!("Moja paleta", "My palette", "Meine Palette"),
                &[""],
                1,
                36,
                |_| Own,
            );
        }
        group(
            tr!("Kolory", "Colors", "Farben"),
            &[
                if a.board.open {
                    tr!("Zwiń", "Collapse", "Zuklappen")
                } else if a.current.own {
                    tr!("Edytuj", "Edit", "Bearbeiten")
                } else {
                    tr!("Kopiuj", "Fork", "Kopieren")
                },
                tr!("Import", "Import", "Import"),
                tr!("Eksport", "Export", "Export"),
            ],
            3,
            36,
            |i| [Edit, Import, Export][i],
        );
        if a.board.open {
            group(
                tr!("Nazwa palety", "Palette name", "Palettenname"),
                &[""],
                1,
                38,
                |_| Name,
            );
            let cols = if content < 400 { 2 } else { 3 };
            group(
                tr!("Tło", "Backgrounds", "Hintergründe"),
                &[""; 8],
                cols,
                52,
                Role,
            );
            group(tr!("Tekst", "Text", "Text"), &[""; 3], cols, 52, |i| {
                Role(i + 8)
            });
            group(
                tr!("Obramowania", "Borders", "Rahmen"),
                &[""; 3],
                cols,
                52,
                |i| Role(i + 11),
            );
            group(tr!("Stan", "Status", "Status"), &[""; 4], cols, 52, |i| {
                Role(i + 14)
            });
            group(
                tr!(
                    "Kolory CSS · :root",
                    "CSS colors · :root",
                    "CSS-Farben · :root"
                ),
                &[""],
                1,
                if body.height < 190 { 104 } else { 188 },
                |_| Css,
            );
            group(
                tr!("Deklaracje", "Declarations", "Deklarationen"),
                &[
                    tr!("Zastosuj", "Apply", "Anwenden"),
                    tr!("Cofnij", "Undo", "Verwerfen"),
                ],
                2,
                36,
                |i| if i == 0 { Apply } else { Undo },
            );
        }
        group(
            tr!("Tekst wiadomości", "Message text", "Nachrichtentext"),
            &[
                tr!("Mały", "Small", "Klein"),
                tr!("Średni", "Medium", "Mittel"),
                tr!("Duży", "Large", "Groß"),
            ],
            3,
            36,
            |i| Size(i as i8 - 1),
        );
        group(
            tr!("Odstępy", "Spacing", "Abstände"),
            &[
                tr!("Wygodne", "Cozy", "Locker"),
                tr!("Zwarte", "Compact", "Kompakt"),
            ],
            2,
            36,
            |i| Density(i == 1),
        );
        if self.images.wallpaper.is_some() || a.board.preview.is_some() || a.board.local.is_some() {
            group(
                if a.board.preview.is_some() || a.board.local.is_some() {
                    tr!("Tapeta sesji", "Session wallpaper", "Sitzungshintergrund")
                } else {
                    tr!("Tapeta konta", "Account wallpaper", "Kontohintergrund")
                },
                &["−", "+", "−", "+"],
                if content < 500 { 2 } else { 4 },
                36,
                |i| [Shade(-5), Shade(5), Blur(-4), Blur(4)][i],
            );
        }
        let sample = y;
        let max = (y + 102 - body.y - body.height as i32).max(0);
        let offset = a.scroll.clamp(0, max);
        for i in &mut items {
            if i.scrolling {
                i.rect.y -= offset;
                if let Shade(d) | Blur(d) = i.target {
                    if d > 0 {
                        i.rect.x += i.rect.width.saturating_sub(38) as i32;
                    }
                    i.rect.width = 38;
                }
            }
        }
        Layout {
            dialog: r,
            rail,
            body,
            items,
            max,
            offset,
            sample,
            titles,
        }
    }
    pub(crate) fn draw_appearance(&self, s: &mut Surface) {
        use Target::*;
        let l = self.settings_layout();
        let r = l.dialog;
        let b = l.body;
        let a = &self.appearance;
        let t = &a.current;
        let hover = |rect: Rect| self.pointer.is_some_and(|(x, y)| rect.contains(x, y));
        s.fill(
            Rect::new(0, 0, self.geometry.w, self.geometry.h),
            Color::rgba(0, 0, 0, 164),
        );
        s.rounded(r, 16, ROOM);
        if l.rail > 0 {
            s.rounded(Rect::new(r.x, r.y, l.rail, r.height), 16, PANEL);
            s.fill(
                Rect::new(r.x + l.rail as i32 - 16, r.y, 16, r.height),
                PANEL,
            );
            if l.rail > 100 {
                draw(
                    s,
                    r.x + 54,
                    r.y + 20,
                    tr!("Ustawienia", "Settings", "Einstellungen"),
                    16,
                    INK,
                );
                if self.live.is_some() {
                    draw(
                        s,
                        r.x + 22,
                        r.y + 62,
                        tr!("MOJE KONTO", "MY ACCOUNT", "MEIN KONTO"),
                        12,
                        DIM,
                    );
                }
                draw(
                    s,
                    r.x + 22,
                    r.y + 193,
                    tr!("APLIKACJA", "APP", "APP"),
                    12,
                    DIM,
                );
            }
            let row = Rect::new(r.x + 12, r.y + 220, l.rail - 24, 38);
            s.rounded(row, 8, SOFT);
            icon(s, "palette", row.x + 10, row.y + 10, 18, LILAC);
            if l.rail > 100 {
                draw(
                    s,
                    row.x + 39,
                    row.y + 9,
                    tr!("Wygląd", "Appearance", "Darstellung"),
                    15,
                    LILAC,
                );
            }
        }
        s.border(r, 16, 1, LINE);
        draw(
            s,
            b.x,
            r.y + 14,
            tr!("Wygląd", "Appearance", "Darstellung"),
            19,
            INK,
        );
        s.fill(Rect::new(b.x, b.y - 1, b.width, 1), LINE);
        s.fill(Rect::new(b.x, b.y + b.height as i32, b.width, 1), LINE);
        s.with_clip(b, |s| {
            let y = l.sample - l.offset;
            s.rounded(Rect::new(b.x, y, b.width, 88), 12, PANEL);
            self.wallpaper(s, Rect::new(b.x + 3, y + 3, b.width - 6, 82));
            let x = b.x + 56;
            stellarr_ui::icons::avatar(s, 3, b.x + 10, y + 12, 36);
            draw(s, x, y + 10, "Alicja", 15, LILAC);
            draw(s, x + 62, y + 12, "18:45", 12, DIM);
            draw(
                s,
                x,
                y + 32,
                tr!("Cześć! Co słychać?", "Hi! How are you?", "Hi! Wie geht’s?"),
                a.style.size,
                INK,
            );
            draw(
                s,
                x,
                y + 32 + a.style.leading as i32,
                tr!("Widzimy się jutro?", "See you tomorrow?", "Bis morgen?"),
                a.style.size,
                INK,
            );
            for pair in l.items.windows(2) {
                let text = match (pair[0].target, pair[1].target) {
                    (Shade(_), Shade(_)) => format!(
                        "{} {}%",
                        tr!("Cień", "Shade", "Schatten"),
                        t.wallpaper.shade
                    ),
                    (Blur(_), Blur(_)) => format!(
                        "{} {}",
                        tr!("Rozmycie", "Blur", "Unschärfe"),
                        t.wallpaper.blur
                    ),
                    _ => continue,
                };
                let left = pair[0].rect;
                let start = left.x + left.width as i32;
                let area = Rect::new(
                    start,
                    left.y,
                    (pair[1].rect.x - start).max(0) as u32,
                    left.height,
                );
                center(s, area, &text, 14, BODY);
            }
            for &(name, y) in &l.titles {
                draw(s, b.x, y - l.offset, name, 14, BODY)
            }
        });
        for item in &l.items {
            let rect = item.rect;
            let x = rect.x;
            let y = rect.y;
            let focus = a.focus == Some(item.target);
            let hot = hover(rect) && (!item.scrolling || hover(b));
            s.with_clip(if item.scrolling { b } else { r }, |s| {
                let active = match item.target {
                    Language(i) => language::current() == language::Locale::ALL[i],
                    Scheme(i) => i == if t.system { 2 } else { u8::from(t.light) },
                    Size(i) => t.size == i,
                    Density(compact) => t.compact == compact,
                    Own => t.own,
                    Contrast => t.high,
                    Preset(i) => !t.own && t.preset == i,
                    _ => false,
                };
                let fill = if active {
                    SOFT
                } else if hot {
                    OVER
                } else {
                    FIELD
                };
                if !item.icon.is_empty() {
                    if hot {
                        s.rounded(rect, 8, OVER);
                    }
                    icon(
                        s,
                        item.icon,
                        x + 10,
                        y + 9,
                        18,
                        if hot { INK } else { BODY },
                    );
                    if !item.label.is_empty() {
                        draw(s, x + 39, y + 9, item.label, 15, BODY)
                    }
                } else if let Preset(i) = item.target {
                    let p = &PRESETS[i];
                    let ramp = if a.light() { p.light } else { p.dark };
                    s.rounded(rect, 9, color(ramp[0]));
                    s.rounded(Rect::new(x + 10, y + 9, 20, 20), 10, color(p.accent));
                    s.rounded(
                        Rect::new(x + 36, y + 11, rect.width / 3, 5),
                        2,
                        color(ramp[4]),
                    );
                    s.rounded(
                        Rect::new(x + 36, y + 21, rect.width / 2, 4),
                        2,
                        color(ramp[6]),
                    );
                    draw(s, x + 10, y + 34, item.label, 14, color(ramp[4]));
                    if active {
                        icon(
                            s,
                            "check",
                            x + rect.width as i32 - 26,
                            y + 34,
                            16,
                            color(ramp[4]),
                        );
                    }
                    s.border(
                        rect,
                        9,
                        if active { 2 } else { 1 },
                        if active || hot { LILAC } else { LINE },
                    );
                } else if matches!(item.target, Name | Css) {
                    s.rounded(rect, 8, FIELD);
                    let d = if item.target == Name {
                        &a.board.name
                    } else {
                        &a.board.css
                    };
                    let area = item.input();
                    self.paint_draft(s, area, d, "", focus, None);
                } else if let Role(i) = item.target {
                    if let Some(c) = t.selected() {
                        let value = c.hex(i);
                        let shown = a
                            .board
                            .role
                            .as_ref()
                            .filter(|(j, _)| *j == i)
                            .map_or(&value, |(_, s)| s);
                        s.rounded(rect, 8, fill);
                        let chip = Rect::new(x + 8, y + 10, 26, 32);
                        s.rounded(
                            chip,
                            6,
                            color(u32::from_str_radix(&value[..6], 16).unwrap()),
                        );
                        s.border(chip, 6, 1, LINE);
                        draw(s, x + 42, y + 5, role_label(i), 12, BODY);
                        draw(s, x + 42, y + 24, &format!("#{shown}"), 13, INK);
                    }
                } else if item.target == Own {
                    if let Some(c) = &t.custom {
                        s.rounded(rect, 8, fill);
                        s.rounded(Rect::new(x + 9, y + 8, 20, 20), 6, color(c.accent));
                        s.with_clip(rect, |s| {
                            draw(
                                s,
                                x + 39,
                                y + 8,
                                if c.name.is_empty() {
                                    tr!("Własna", "Custom", "Eigene")
                                } else {
                                    &c.name
                                },
                                14,
                                INK,
                            )
                        });
                        if active {
                            s.border(rect, 8, 1, LILAC);
                        }
                    }
                } else if item.target == Hex {
                    s.rounded(rect, 8, FIELD);
                    s.rounded(Rect::new(x + 9, y + 8, 20, 20), 6, a.colors[7]);
                    draw(s, x + 37, y + 9, &format!("#{}", a.hex), 14, INK);
                } else {
                    let save = item.target == Save;
                    s.rounded(rect, 8, if save { BRAND } else { fill });
                    if active {
                        s.border(rect, 8, 1, LILAC);
                    }
                    center(
                        s,
                        rect,
                        item.label,
                        if let Size(i) = item.target {
                            (15 + i) as u32
                        } else {
                            14
                        },
                        if save {
                            ON_BRAND
                        } else if active {
                            LILAC
                        } else {
                            INK
                        },
                    );
                }
                if focus {
                    s.border(rect, 8, 2, INK);
                }
            });
        }
        if l.max > 0 {
            let h = b.height as i32;
            let track = (h * h / (h + l.max)).max(12);
            s.rounded(
                Rect::new(
                    b.x + b.width as i32 + 5,
                    b.y + l.offset * (h - track) / l.max,
                    3,
                    track as u32,
                ),
                1,
                DIM,
            );
        }
        if let Some(error) = if a.board.loading() {
            Some(tr!("Plik…", "File…", "Datei…"))
        } else {
            a.error
        } {
            let err = Rect::new(b.x, b.y + b.height as i32 - 28, b.width, 28);
            s.rounded(err, 6, PANEL);
            center(s, err, error, 13, RED)
        }
    }
}
#[test]
fn actions_fit_the_panel_and_keyboard_navigation_scrolls() {
    for (w, h) in [(320, 300), (320, 660), (696, 450), (1280, 300), (1280, 800)] {
        let mut scene =
            ChatScene::connected(w, h, "test".into(), "me".into(), vec!["general".into()]);
        scene.set_wallpaper(Some(stellarr_client::images::Wallpaper {
            layers: Vec::new(),
        }));
        scene.open_appearance();
        for _ in 0..2 {
            let l = scene.settings_layout();
            for i in &l.items {
                let size = if let Target::Size(index) = i.target {
                    (15 + index) as u32
                } else if !i.icon.is_empty() {
                    15
                } else {
                    14
                };
                let lead = if i.icon.is_empty() { 10 } else { 39 };
                if !i.label.is_empty() {
                    assert!(
                        width(i.label, size) + lead <= i.rect.width,
                        "{} at {}",
                        i.label,
                        w
                    )
                }
                if !i.scrolling {
                    assert_eq!(i.rect.intersection(l.dialog), Some(i.rect))
                }
            }
            for _ in 0..l.items.len() {
                scene.event(Event::Tab { reverse: false }, 0);
                let layout = scene.settings_layout();
                let i = layout
                    .items
                    .iter()
                    .find(|i| Some(i.target) == scene.appearance.focus)
                    .unwrap();
                if i.scrolling {
                    assert_eq!(i.rect.intersection(layout.body), Some(i.rect));
                }
            }
            let mut recorder = Surface::recorder(w, h);
            scene.draw(&mut recorder);
            assert!(!recorder.commands().is_empty());
            scene.activate_setting(Target::Rail);
        }
    }
}

fn role_label(i: usize) -> &'static str {
    [
        tr!("Najciemniejsze", "Darkest", "Dunkelste"),
        tr!("Ciemne", "Dark", "Dunkel"),
        tr!("Główne", "Primary", "Primär"),
        tr!("Drugie", "Secondary", "Sekundär"),
        tr!("Trzecie", "Tertiary", "Tertiär"),
        tr!("Wskazanie", "Hover", "Hover"),
        tr!("Aktywne", "Active", "Aktiv"),
        tr!("Pływające", "Floating", "Schwebend"),
        tr!("Zwykły", "Normal", "Normal"),
        tr!("Wyciszony", "Muted", "Gedämpft"),
        tr!("Blady", "Faint", "Blass"),
        tr!("Subtelne", "Subtle", "Dezent"),
        tr!("Domyślne", "Default", "Standard"),
        tr!("Silne", "Strong", "Stark"),
        tr!("Sukces", "Success", "Erfolg"),
        tr!("Ostrzeżenie", "Warning", "Warnung"),
        tr!("Błąd", "Danger", "Gefahr"),
        "Info",
    ][i]
}
