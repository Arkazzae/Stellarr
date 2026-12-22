use super::*;
use crate::controls::{Button, Look, Place, State};
use crate::dialog::VIEW_IN;
use std::borrow::Cow;
use stellarr_client::chat_ops::admin::assets::Picture;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::Pose;
use stellarr_ui::text::{Face, centred, centred_in};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Rail,
    Nav(Page),
    Launch(Link),
    Logout,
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
    /// Display name, pronouns or bio on the profile pane.
    Field(u8),
    /// Bold, italic or link in the bio toolbar.
    Format(u8),
    Picture(Picture),
    Unpicture(Picture),
    Revert,
    Commit,
    Reload,
    /// An account preference by its key.
    Switch(&'static str),
    Giphy,
    Startup,
    /// The n-th person on the blocked list.
    Unblock(u16),
    /// A control of the voice and the sounds panes.
    Voice(super::voice::Knob),
    /// A voice shortcut by its place in the call's bindings.
    Shortcut(u8),
    /// A switch in the notifications table, by row and column.
    Cell(u8),
    /// A fixed rule in the notifications table, which says why.
    Fact(u8),
    /// Plays the message sound once.
    Sound,
    /// Shows a system notification now.
    TestPopup,
    /// A control of a pane drawn in its own file: see `security.rs` and
    /// `encryption.rs`. The number is the pane's to give out.
    Slot(Page, u16),
}
pub(super) struct Item {
    pub rect: Rect,
    pub target: Target,
    pub scrolling: bool,
    pub label: &'static str,
    pub icon: &'static str,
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
/// What a pane shows besides its controls. It scrolls with them.
pub(super) enum Decor {
    /// A lifted box holding one section's rows.
    Group(Rect),
    Rule(Rect),
    /// One line clipped at `end`: x, y, end, text, face, colour.
    Text(i32, i32, i32, Cow<'static, str>, Face, Color),
    /// A paragraph wrapped to the rectangle's width: face, line height.
    Wrap(Rect, Cow<'static, str>, Face, u32, Color),
    /// A text box drawn behind the controls inside it.
    Input(Rect),
    /// An icon: x, y, size, name, colour.
    Icon(i32, i32, u32, &'static str, Color),
    /// An icon in a quiet disc, where a person's avatar would be.
    Glyph(Rect, &'static str),
    /// The default avatar of an example person.
    Face(Rect, &'static str),
    /// The face of a blocked person, by their place in the list.
    Blocked(Rect, u16),
    /// The bio editor's box showing the bio as the card will.
    Bio(Rect),
    /// The bio on the profile card, with its formatting and emoji.
    Card(Rect),
    /// What the voice and the sounds panes draw besides their controls.
    Voice(Rect, super::voice::Part),
}
/// A part of a pane that stays in view beside the rest as it scrolls.
pub(super) struct Pinned {
    pub items: std::ops::Range<usize>,
    pub decor: std::ops::Range<usize>,
    pub top: i32,
    /// How far down it may go: the pane's end.
    pub room: i32,
}
/// Stacks a pane's sections down the scrolling column, the way the web
/// stacks `.sc` sections: a heading on the sheet, then a box of rows.
pub(super) struct Pane {
    pub x: i32,
    pub width: u32,
    pub y: i32,
    pub items: Vec<Item>,
    pub decor: Vec<Decor>,
    pub pinned: Option<Pinned>,
    group: Option<usize>,
}
impl Pane {
    pub fn new(x: i32, y: i32, width: u32) -> Self {
        Self {
            x,
            width,
            y,
            items: vec![],
            decor: vec![],
            pinned: None,
            group: None,
        }
    }
    pub fn end(&self) -> i32 {
        self.x + self.width as i32
    }
    /// A section's `.sc-h`, 14 px at 600.
    pub fn heading(&mut self, text: &'static str) {
        let end = self.end();
        self.decor.push(Decor::Text(
            self.x + 4,
            self.y + 6,
            end,
            text.into(),
            Face::new(14, 600),
            INK,
        ));
        self.y += 38;
    }
    pub fn open(&mut self) {
        self.group = Some(self.decor.len());
        self.decor
            .push(Decor::Group(Rect::new(self.x, self.y, self.width, 0)));
    }
    pub fn close(&mut self) {
        let y = self.y;
        if let Some(Decor::Group(r)) = self.group.take().and_then(|i| self.decor.get_mut(i)) {
            r.height = (y - r.y).max(0) as u32;
        }
        self.y += 30;
    }
    /// A hairline between two rows of a group.
    pub fn rule(&mut self) {
        self.decor.push(Decor::Rule(Rect::new(
            self.x + 20,
            self.y,
            self.width.saturating_sub(40),
            1,
        )));
    }
    pub fn item(&mut self, rect: Rect, target: Target, label: &'static str) {
        self.items.push(Item {
            rect,
            target,
            scrolling: true,
            label,
            icon: "",
        });
    }
    pub fn row(&mut self, target: Target, label: &'static str, height: u32) -> Rect {
        let rect = Rect::new(self.x, self.y, self.width, height);
        self.item(rect, target, label);
        self.y += height as i32;
        rect
    }
    /// Faint text under a section, wrapped to the column.
    pub fn note(&mut self, text: impl Into<Cow<'static, str>>) {
        let text = text.into();
        let width = self.width.saturating_sub(8);
        let lines = wrap(&text, 13, width).count().max(1) as u32;
        let r = Rect::new(self.x + 4, self.y, width, lines * 19);
        self.decor
            .push(Decor::Wrap(r, text, Face::regular(13), 19, DIM));
        self.y += r.height as i32;
    }
}
/// A launch row's name, as `.frm-lab` sets a setting's.
pub(super) const LAUNCH: Face = Face::new(14, 500);
/// The text column of a launch row, between its padding and the caret.
pub(super) fn launch_text(row: u32) -> u32 {
    row.saturating_sub(68)
}
/// A launch row is as tall as its name and sentence once they wrap.
pub(super) fn launch_height(label: &str, detail: &str, row: u32) -> u32 {
    let w = launch_text(row);
    let names = LAUNCH.wrap(label, w).count().max(1) as u32;
    let lines = wrap(detail, 13, w).count().max(1) as u32;
    64 + (names - 1) * 20 + (lines - 1) * 19
}
pub(super) struct Layout {
    pub dialog: Rect,
    pub nav: Rect,
    pub nav_max: i32,
    pub nav_offset: i32,
    pub rail: u32,
    pub title: i32,
    pub body: Rect,
    pub items: Vec<Item>,
    pub decor: Vec<Decor>,
    pub max: i32,
    pub offset: i32,
    /// The profile's save bar under the pane column.
    pub bar: Option<Rect>,
    /// The decorations that stay in view, and how far down they moved.
    pinned: Option<(std::ops::Range<usize>, i32)>,
    sample: i32,
    titles: Vec<(&'static str, i32, Face)>,
    captions: Vec<(&'static str, i32)>,
}
impl Layout {
    pub fn clip(&self, i: &Item) -> Rect {
        if i.scrolling {
            self.body
        } else if matches!(i.target, Target::Nav(_)) {
            self.nav
        } else {
            self.dialog
        }
    }
    /// How far up a decoration is drawn from where it was laid out.
    pub fn lift(&self, i: usize) -> i32 {
        let pinned = self.pinned.as_ref().filter(|(kept, _)| kept.contains(&i));
        self.offset - pinned.map_or(0, |(_, down)| *down)
    }
    pub fn reveal(&self, r: Rect) -> i32 {
        let (start, end) = if self.rail == 0 {
            (
                r.x - self.nav.x,
                r.x - self.nav.x + r.width as i32 - self.nav.width as i32,
            )
        } else {
            (
                r.y - self.nav.y,
                r.y - self.nav.y + r.height as i32 - self.nav.height as i32,
            )
        };
        (self.nav_offset + start.min(0) + end.max(0)).clamp(0, self.nav_max)
    }
    /// The scroll offset that brings a scrolling item fully into view.
    pub fn bring(&self, r: Rect) -> i32 {
        let top = self.body.y;
        let end = top + self.body.height as i32;
        let dy = (r.y - top).min(0) + (r.y + r.height as i32 - end).max(0);
        (self.offset + dy).clamp(0, self.max)
    }
}
/// `text` centred in `r`; `size` is the face's, for the line box.
fn center(s: &mut Surface, r: Rect, text: &str, size: u32, face: Face, c: Color) {
    let w = face.width(text);
    face.draw(
        s,
        r.x + r.width.saturating_sub(w) as i32 / 2,
        r.y + centred(size, r.height),
        text,
        c,
    )
}
fn native_name(i: usize) -> &'static str {
    [
        tr!("polski", "Polish", "Polnisch"),
        tr!("angielski", "English", "Englisch"),
        tr!("niemiecki", "German", "Deutsch"),
    ][i]
}
impl ChatScene {
    /// A neutral overlay, like the web's `color-mix` of text into the sheet.
    pub(super) fn tint(&self, alpha: u8) -> Color {
        if self.appearance.light() {
            Color::rgba(0, 0, 0, alpha)
        } else {
            Color::rgba(255, 255, 255, alpha)
        }
    }
    pub(super) fn settings_layout(&self) -> Layout {
        use Target::*;
        let g = &self.geometry;
        let a = &self.appearance;
        let live = self.live.is_some();
        let inset = self.voice_inset();
        // The web's three frames: a full-window sheet with tabs below 768 px,
        // a 220 px rail below 1024 px and the 1120 × 800 dialog above.
        let narrow = g.w < 768 || g.h < 396;
        let medium = !narrow && g.w < 1024;
        let margin = if narrow {
            0
        } else if medium {
            32
        } else {
            48
        };
        let w = g.w.saturating_sub(margin).min(1120);
        let h = g.h.saturating_sub(inset + margin);
        let h = if narrow || medium { h } else { h.min(800) };
        let r = Rect::new(
            ((g.w - w) / 2) as i32,
            ((g.h.saturating_sub(h) + inset) / 2) as i32,
            w,
            h,
        );
        let rail = if narrow {
            0
        } else if a.collapsed {
            62
        } else if medium {
            220
        } else {
            252
        };
        let padding = if narrow {
            16
        } else if medium {
            24
        } else {
            40
        };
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
        let out = if live { 57 } else { 0 };
        let nav = if narrow {
            Rect::new(r.x, r.y + 68, w.saturating_sub(out), 57)
        } else {
            Rect::new(
                r.x + 12,
                r.y + 64,
                rail - 24,
                h.saturating_sub(if live { 119 } else { 76 }),
            )
        };
        if !narrow {
            add(Rect::new(r.x + 20, r.y + 20, 36, 36), Rail, "", "sidebar");
        }
        let mut pos = if narrow { 8 } else { 0 };
        let mut tabs = vec![];
        let mut captions = vec![];
        for (account, pages) in Page::GROUPS {
            let pages: Vec<_> = pages.iter().filter(|p| live || p.offline()).collect();
            if pages.is_empty() {
                continue;
            }
            if !narrow {
                pos += if captions.is_empty() { 10 } else { 18 };
                captions.push((Page::caption(account), pos));
                pos += 22;
            }
            for &page in pages {
                let (title, _, icon) = page.labels();
                let rect = if narrow {
                    // `.sv-item` is 13 px here, 550 on the open pane.
                    let weight = if page == a.page { 550 } else { 450 };
                    let len = Face::new(13, weight).width(title) + 52;
                    let tab = Rect::new(nav.x + pos, nav.y + 5, len, 44);
                    pos += len as i32 + 4;
                    tab
                } else {
                    let row = Rect::new(nav.x, nav.y + pos, nav.width, 34);
                    pos += 34;
                    row
                };
                tabs.push((rect, page, title, icon));
            }
        }
        let end = if narrow { pos + 4 } else { pos + 16 };
        let nav_max = (end - if narrow { nav.width } else { nav.height } as i32).max(0);
        let nav_offset = a.nav_scroll.clamp(0, nav_max);
        for (mut rect, page, title, icon) in tabs {
            if narrow {
                rect.x -= nav_offset
            } else {
                rect.y -= nav_offset
            }
            add(
                rect,
                Nav(page),
                if !narrow && rail < 100 { "" } else { title },
                icon,
            )
        }
        for c in &mut captions {
            c.1 -= nav_offset;
        }
        if live {
            add(
                if narrow {
                    Rect::new(r.x + w as i32 - 52, nav.y + 5, 44, 44)
                } else {
                    Rect::new(nav.x, r.y + h as i32 - 46, nav.width, 34)
                },
                Logout,
                if rail > 100 {
                    web!("settings.logout")
                } else {
                    ""
                },
                "signout",
            );
        }
        add(
            if narrow {
                Rect::new(r.x + w as i32 - 52, r.y + 12, 44, 44)
            } else {
                Rect::new(r.x + w as i32 - 54, r.y + 16, 36, 36)
            },
            Close,
            "",
            "x",
        );
        let title = if narrow {
            r.x + 16
        } else {
            r.x + rail as i32 + 40
        };
        let top = if narrow { 126 } else { 90 };
        let bar = self.save_bar(r, x, content, narrow);
        let foot = match bar {
            _ if a.page == Page::Appearance => 64,
            Some(b) => (r.y + h as i32 - b.y) as u32 + 8,
            None => 0,
        };
        let body = Rect::new(x, r.y + top as i32, content, h.saturating_sub(top + foot));
        let lead = if narrow {
            18
        } else if medium {
            20
        } else {
            6
        };
        let tail = if narrow {
            36
        } else if medium {
            48
        } else {
            56
        };
        let mut layout = Layout {
            dialog: r,
            rail,
            title,
            body,
            items,
            decor: vec![],
            nav,
            nav_offset,
            nav_max,
            max: 0,
            offset: 0,
            bar,
            pinned: None,
            sample: 0,
            titles: vec![],
            captions,
        };
        if a.page == Page::Appearance {
            self.appearance_pane(&mut layout);
            return layout;
        }
        let mut pane = Pane::new(x, body.y + lead, content);
        match a.page {
            Page::Account => self.profile_pane(&mut pane, narrow),
            Page::Security => self.security_pane(&mut pane, narrow),
            Page::Sessions => self.sessions_pane(&mut pane, narrow),
            Page::Encryption => self.encryption_pane(&mut pane, narrow),
            Page::Privacy => self.privacy_pane(&mut pane),
            Page::Language => self.language_pane(&mut pane),
            Page::Notifications => self.notifications_pane(&mut pane),
            Page::Sounds => self.sounds_pane(&mut pane),
            Page::Voice => self.voice_pane(&mut pane),
            Page::Shortcuts => self.shortcuts_pane(&mut pane),
            Page::Advanced => self.advanced_pane(&mut pane),
            Page::Appearance => {}
        }
        layout.max = (pane.y + tail - body.y - body.height as i32).max(0);
        layout.offset = a.scroll.clamp(0, layout.max);
        if let Some(pin) = pane.pinned {
            let down = (layout.offset + body.y + 6 - pin.top).clamp(0, pin.room);
            for item in &mut pane.items[pin.items] {
                item.rect.y += down;
            }
            layout.pinned = Some((pin.decor, down));
        }
        for item in &mut pane.items {
            item.rect.y -= layout.offset;
        }
        layout.items.append(&mut pane.items);
        layout.decor = pane.decor;
        if let Some(bar) = bar {
            layout.items.extend(self.bar_items(bar, narrow));
        }
        layout
    }
    fn language_pane(&self, p: &mut Pane) {
        p.heading(web!("language.interface.title"));
        p.open();
        for (i, locale) in language::Locale::ALL.into_iter().enumerate() {
            if i > 0 {
                p.rule();
            }
            p.row(Target::Language(i), locale.name(), 56);
        }
        p.close();
        p.y -= 20;
        p.note(web!("language.interface.description"));
    }
    fn appearance_pane(&self, l: &mut Layout) {
        use Target::*;
        let a = &self.appearance;
        let r = l.dialog;
        let (x, content, body) = (l.body.x, l.body.width, l.body);
        let items = &mut l.items;
        let y = r.y + r.height as i32 - 51;
        for (rect, target, label) in [
            (
                Rect::new(x, y, 108, 36),
                Reset,
                tr!("Domyślne", "Defaults", "Standard"),
            ),
            (
                Rect::new(x + content as i32 - 116, y, 116, 36),
                Save,
                tr!("Zapisz", "Save", "Speichern"),
            ),
        ] {
            items.push(Item {
                rect,
                target,
                label,
                icon: "",
                scrolling: false,
            })
        }
        let mut titles = vec![];
        let mut y = body.y + 10;
        let mut group =
            |name, labels: &[&'static str], n: u32, height: u32, kind: fn(usize) -> Target| {
                // The web's palette and wallpaper are `.sc-h` sections, the
                // colours a 13/550 summary, their groups 12/600 `h3`s and the
                // rest `.frm-lab` rows.
                let face = match kind(0) {
                    Target::Preset(_) | Target::Picture(_) | Target::Unpicture(_) => {
                        Face::new(14, 600)
                    }
                    Target::Edit => Face::new(13, 550),
                    Target::Role(_) => Face::new(12, 600),
                    _ => Face::new(14, 500),
                };
                titles.push((name, y, face));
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
        // The account's wallpaper picture sits with its shade, as on the web.
        if let Some(account) = a.profile.account.as_ref().filter(|_| self.live.is_some()) {
            let pick = |i: usize| {
                if i == 0 {
                    Target::Picture(stellarr_client::chat_ops::admin::assets::Picture::Wallpaper)
                } else {
                    Target::Unpicture(stellarr_client::chat_ops::admin::assets::Picture::Wallpaper)
                }
            };
            if stellarr_client::chat_ops::admin::assets::Picture::Wallpaper
                .url(account)
                .is_some()
            {
                group(
                    web!("theme.wallpaper.title"),
                    &[
                        web!("theme.wallpaper.change"),
                        web!("theme.wallpaper.remove"),
                    ],
                    2,
                    36,
                    pick,
                );
            } else {
                group(
                    web!("theme.wallpaper.title"),
                    &[web!("theme.wallpaper.choose")],
                    1,
                    36,
                    pick,
                );
            }
        }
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
        // The account's reduced motion closes the web's readability section.
        if self.live.is_some() && a.profile.account.is_some() {
            let target = Switch("reducedMotion");
            let mut p = Pane::new(x, y, content);
            p.open();
            let detail = format!(
                "{} {}",
                web!("preference.reducedMotionDetail"),
                web!("preference.reducedMotionNote")
            );
            let row = p.described(
                web!("preference.reducedMotion"),
                detail.into(),
                self.failed(target),
                60,
            );
            p.item(
                super::switches::switch_hit(row),
                target,
                web!("preference.reducedMotion"),
            );
            p.close();
            items.append(&mut p.items);
            l.decor.append(&mut p.decor);
            y = p.y - 20;
        }
        let max = (y + 102 - body.y - body.height as i32).max(0);
        let offset = a.scroll.clamp(0, max);
        for i in items.iter_mut() {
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
        l.sample = y;
        l.max = max;
        l.offset = offset;
        l.titles = titles;
    }
    /// The account's settings over the window, coming in as the web's.
    pub(crate) fn paint_account_settings(&self, s: &mut Surface) {
        let scrim = self.appearance.tones.scrim_strong;
        let sheet = || self.settings_layout().dialog;
        crate::dialog::settings(s, "account", scrim, sheet, |s| self.draw_appearance(s));
    }
    pub(crate) fn draw_appearance(&self, s: &mut Surface) {
        let l = self.settings_layout();
        let r = l.dialog;
        let b = l.body;
        let a = &self.appearance;
        let narrow = l.rail == 0;
        let nav = l.nav;
        let live = self.live.is_some();
        if narrow {
            s.fill(r, PANEL);
            s.fill(Rect::new(r.x, nav.y + 57, r.width, 1), LINE);
            if live {
                s.fill(Rect::new(nav.x + nav.width as i32, nav.y, 1, 57), LINE);
            }
        } else {
            s.rounded(r, 18, PANEL);
            // The web mixes the canvas into the sheet for a deeper nav column.
            let side = Rect::new(r.x, r.y, l.rail, r.height);
            s.with_clip(side, |s| {
                s.rounded(
                    Rect::new(r.x, r.y, l.rail + 18, r.height),
                    18,
                    Color::rgba(0, 0, 0, if a.light() { 14 } else { 85 }),
                )
            });
            s.fill(Rect::new(r.x + l.rail as i32 - 1, r.y, 1, r.height), LINE);
            if l.rail > 100 {
                let name = self.live.as_ref().map_or("", |live| live.me.as_str());
                view::label_face(
                    s,
                    r.x + 66,
                    r.y + 19,
                    r.x + l.rail as i32 - 12,
                    name,
                    Face::new(15, 600),
                    INK,
                );
                draw(
                    s,
                    r.x + 66,
                    r.y + 40,
                    web!("settings.userSettings"),
                    12,
                    DIM,
                );
                s.with_clip(nav, |s| {
                    for &(caption, y) in &l.captions {
                        Face::new(12, 600).draw(s, nav.x + 10, nav.y + y, caption, DIM);
                    }
                });
            }
            if live {
                s.fill(
                    Rect::new(r.x, r.y + r.height as i32 - 55, l.rail - 1, 1),
                    LINE,
                );
            }
            s.border(r, 18, 1, LINE);
        }
        let (title, detail, _) = a.page.labels();
        let end = r.x + r.width as i32 - if narrow { 60 } else { 64 };
        view::label(
            s,
            l.title,
            r.y + if narrow { 14 } else { 27 },
            end,
            title,
            if narrow { 18 } else { 20 },
            INK,
        );
        view::label(
            s,
            l.title,
            r.y + if narrow { 39 } else { 54 },
            end,
            detail,
            if narrow { 12 } else { 13 },
            DIM,
        );
        if !narrow && l.offset > 0 {
            let x = r.x + l.rail as i32;
            s.fill(
                Rect::new(x, b.y - 1, (r.x + r.width as i32 - x) as u32, 1),
                LINE,
            );
        }
        let pane = s.play("account pane", a.page as u8, &VIEW_IN);
        s.group_in(b, pane, |s| {
            self.paint_decor(s, &l);
            if a.page == Page::Appearance {
                self.paint_sample(s, &l);
            }
        });
        self.paint_save_bar(s, &l);
        for item in &l.items {
            let pose = if item.scrolling { pane } else { Pose::REST };
            s.group_in(l.clip(item), pose, |s| self.paint_item(s, &l, item));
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
            center(s, err, error, 13, Face::regular(13), RED)
        }
        self.draw_bio_emoji(s);
        self.draw_voice_layers(s, &l);
        self.paint_palette_question(s);
    }
    fn paint_decor(&self, s: &mut Surface, l: &Layout) {
        for (i, d) in l.decor.iter().enumerate() {
            let dy = l.lift(i);
            match d {
                Decor::Group(r) => {
                    let r = Rect::new(r.x, r.y - dy, r.width, r.height);
                    s.rounded(r, 12, ROOM);
                    s.border(r, 12, 1, LINE);
                }
                Decor::Rule(r) => s.fill(Rect::new(r.x, r.y - dy, r.width, r.height), LINE),
                Decor::Text(x, y, end, text, face, color) => {
                    view::label_face(s, *x, y - dy, *end, text, *face, *color)
                }
                Decor::Wrap(r, text, face, line, color) => {
                    let top = r.y - dy + centred_in(face.size(), 100 * line, *line);
                    for (i, row) in face.wrap(text, r.width).enumerate() {
                        face.draw(s, r.x, top + (*line * i as u32) as i32, row, *color);
                    }
                }
                Decor::Input(r) => s.rounded(Rect::new(r.x, r.y - dy, r.width, r.height), 8, FIELD),
                Decor::Icon(x, y, size, name, color) => icon(s, name, *x, y - dy, *size, *color),
                Decor::Glyph(r, name) => {
                    s.rounded(
                        Rect::new(r.x, r.y - dy, r.width, r.height),
                        r.width / 2,
                        self.appearance.tones.surface_hover,
                    );
                    let side = r.width / 2;
                    let (x, y) = (
                        r.x + (r.width - side) as i32 / 2,
                        r.y - dy + (r.height - side) as i32 / 2,
                    );
                    icon(s, name, x, y, side, BODY)
                }
                Decor::Face(r, id) => view::avatar(self, s, r.x, r.y - dy, r.width, id, None),
                Decor::Blocked(r, i) => {
                    self.paint_blocked_face(s, Rect::new(r.x, r.y - dy, r.width, r.height), *i)
                }
                Decor::Bio(r) => {
                    self.paint_bio_preview(s, Rect::new(r.x, r.y - dy, r.width, r.height))
                }
                Decor::Card(r) => {
                    self.paint_card_bio(s, Rect::new(r.x, r.y - dy, r.width, r.height))
                }
                Decor::Voice(r, part) => {
                    self.paint_voice_part(s, Rect::new(r.x, r.y - dy, r.width, r.height), part)
                }
            }
        }
    }
    fn paint_sample(&self, s: &mut Surface, l: &Layout) {
        use Target::*;
        let a = &self.appearance;
        let t = &a.current;
        let b = l.body;
        let y = l.sample - l.offset;
        s.rounded(Rect::new(b.x, y, b.width, 88), 12, PANEL);
        self.wallpaper(s, Rect::new(b.x + 3, y + 3, b.width - 6, 82));
        let x = b.x + 56;
        stellarr_ui::icons::avatar(s, 3, b.x + 10, y + 12, 36);
        // `.msg-head`: the name, then the time on its baseline 8 px after it.
        stellarr_ui::text::draw_author(s, x, y + 11, "Alicja", LILAC);
        Face::new(12, 400).tabular().draw(
            s,
            x + stellarr_ui::text::author_width("Alicja") as i32 + 8,
            y + 11 + stellarr_ui::text::baseline(15) - stellarr_ui::text::baseline(12),
            "18:45",
            DIM,
        );
        draw(
            s,
            x,
            y + 33,
            tr!("Cześć! Co słychać?", "Hi! How are you?", "Hi! Wie geht’s?"),
            a.style.size,
            INK,
        );
        draw(
            s,
            x,
            y + 33 + a.style.leading as i32,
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
            center(s, area, &text, 13, Face::regular(13).tabular(), BODY);
        }
        for &(name, y, face) in &l.titles {
            face.draw(s, b.x, y - l.offset, name, BODY)
        }
    }
    /// The button an item is, and whether it cannot be used now. What is
    /// not one of the web's plain buttons is painted on its own.
    fn setting_button(&self, item: &Item) -> Option<(Button<'static>, bool)> {
        use Target::*;
        use stellarr_client::chat_ops::admin::assets::Picture as Kind;
        let p = &self.appearance.profile;
        let button = |look| Button::new(look, item.label);
        let sheet = match item.target {
            Commit => {
                let label = if p.saving {
                    web!("common.saving")
                } else {
                    item.label
                };
                return Some((Button::new(Look::Primary, label), p.saving));
            }
            Revert => return Some((button(Look::Quiet), p.saving)),
            Slot(Page::Encryption, id) => return self.encryption_button(id, item.label),
            Slot(Page::Notifications, _) => button(Look::Plain),
            TestPopup => return Some((self.popup_button(item.label), false)),
            Save | Apply => button(Look::Primary),
            Reset => button(Look::Quiet),
            Sound => button(Look::Quiet).icon("play", 15),
            Unpicture(kind) if kind != Kind::Wallpaper => button(Look::Plain),
            Reload | Unblock(_) | Import | Export | Edit | Undo => button(Look::Plain),
            _ => return None,
        };
        Some((sheet.small(), false))
    }
    fn paint_slot_item(&self, s: &mut Surface, item: &Item, state: State) -> bool {
        match item.target {
            Target::Slot(Page::Encryption, _) => self.paint_encryption_item(s, item, state.hot),
            Target::Slot(..) => self.paint_security_item(s, item, state),
            _ => false,
        }
    }
    /// Whether a choice is the current one: the open pane, the language,
    /// the mode, the palette and the like.
    pub(super) fn setting_active(&self, target: Target) -> bool {
        use Target::*;
        let a = &self.appearance;
        let t = &a.current;
        match target {
            Nav(page) => page == a.page,
            Language(i) => language::current() == language::Locale::ALL[i],
            Scheme(i) => i == if t.system { 2 } else { u8::from(t.light) },
            Size(i) => t.size == i,
            Density(compact) => t.compact == compact,
            Own => t.own,
            Contrast => t.high,
            Preset(i) => !t.own && t.preset == i,
            _ => false,
        }
    }
    fn paint_item(&self, s: &mut Surface, l: &Layout, item: &Item) {
        use Target::*;
        let a = &self.appearance;
        let t = &a.current;
        let rect = item.rect;
        let (x, y) = (rect.x, rect.y);
        let narrow = l.rail == 0;
        let focus = a.focus == Some(item.target);
        let hover = |rect: Rect| self.pointer.is_some_and(|(x, y)| rect.contains(x, y));
        let hot = hover(rect) && hover(l.clip(item));
        let active = self.setting_active(item.target);
        let fill = if active {
            SOFT
        } else if hot {
            OVER
        } else {
            FIELD
        };
        let state = State {
            hot,
            down: hot && a.pressed == Some(item.target),
            focus: self.keyed(focus),
            off: false,
        };
        if let Some((button, off)) = self.setting_button(item) {
            let ground = match item.target {
                Commit | Revert => a.tones.surface_pop,
                _ => ROOM,
            };
            let kit = self.kit(Place::Sheet, ground);
            kit.button(s, rect, &button, State { off, ..state });
            return;
        }
        if item.target == Close {
            return self.kit(Place::Sheet, PANEL).cross(s, rect, state);
        }
        if self.paint_profile_item(s, item, hot)
            || self.paint_switch_item(s, item, hot)
            || self.paint_slot_item(s, item, state)
            || self.paint_voice_item(s, item, state)
            || self.paint_notification_item(s, item, hot)
        {
            return;
        }
        match item.target {
            Rail | Nav(_) | Logout => {
                if active {
                    s.rounded(rect, 8, self.tint(23));
                } else if hot {
                    s.rounded(rect, 8, self.tint(13));
                }
                let danger = item.target == Logout && (hot || focus);
                let lead = if narrow && matches!(item.target, Nav(_)) {
                    13
                } else if item.label.is_empty() {
                    (rect.width as i32 - 18) / 2
                } else {
                    10
                };
                let iy = y + (rect.height as i32 - 18) / 2;
                if item.target == Rail && l.rail > 100 && !hot {
                    view::avatar(self, s, x, y, 36, &self.shell.me_id, None);
                } else {
                    icon(
                        s,
                        item.icon,
                        x + lead,
                        iy,
                        18,
                        if danger {
                            RED
                        } else if active {
                            LILAC
                        } else {
                            DIM
                        },
                    );
                }
                if !item.label.is_empty() {
                    // `.sv-item`: 14 px at 450, 13 px narrow, 550 when open.
                    let face =
                        Face::new(if narrow { 13 } else { 14 }, if active { 550 } else { 450 });
                    view::label_face(
                        s,
                        x + 39,
                        y + centred(face.size(), rect.height),
                        x + rect.width as i32 - 4,
                        item.label,
                        face,
                        if danger {
                            RED
                        } else if active || hot {
                            INK
                        } else {
                            BODY
                        },
                    )
                }
            }
            Launch(link) => {
                if hot {
                    s.rounded(
                        Rect::new(x + 1, y + 1, rect.width - 2, rect.height - 2),
                        11,
                        self.tint(13),
                    );
                }
                // The same column `launch_height` measured, so nothing is cut.
                let w = launch_text(rect.width);
                let mut top = y + 14;
                for row in LAUNCH.wrap(item.label, w) {
                    LAUNCH.draw(s, x + 20, top, row, INK);
                    top += 20;
                }
                top += 2;
                for row in wrap(link.detail_in(self.voice.is_some()), 13, w) {
                    draw(s, x + 20, top, row, 13, DIM);
                    top += 19;
                }
                icon(
                    s,
                    "caretR",
                    x + rect.width as i32 - 38,
                    y + (rect.height as i32 - 18) / 2,
                    18,
                    DIM,
                );
            }
            Language(i) => {
                if hot {
                    s.rounded(
                        Rect::new(x + 1, y + 1, rect.width - 2, rect.height - 2),
                        11,
                        self.tint(13),
                    );
                }
                let end = x + rect.width as i32 - 58;
                let other = native_name(i);
                let name = Face::new(14, 600);
                if other.to_lowercase() == item.label.to_lowercase() {
                    let ny = y + centred(14, rect.height);
                    view::label_face(s, x + 20, ny, end, item.label, name, INK);
                } else {
                    view::label_face(s, x + 20, y + 10, end, item.label, name, INK);
                    view::label(s, x + 20, y + 31, end, other, 13, DIM);
                }
                let mark = Rect::new(x + rect.width as i32 - 42, y + 17, 22, 22);
                if active {
                    s.rounded(mark, 11, BRAND);
                    icon(s, "tick", mark.x + 4, mark.y + 4, 14, ON_BRAND);
                } else {
                    s.border(mark, 11, 2, LINE);
                }
            }
            Preset(i) => {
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
                Face::new(13, 550).draw(s, x + 10, y + 35, item.label, color(ramp[4]));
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
            }
            Name | Css => {
                s.rounded(rect, 8, FIELD);
                let d = if item.target == Name {
                    &a.board.name
                } else {
                    &a.board.css
                };
                self.paint_draft(s, item.input(), d, "", focus, None);
            }
            Role(i) => {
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
                    draw(s, x + 42, y + 6, role_label(i), 12, BODY);
                    let code = Face::new(11, 400).tabular();
                    code.draw(s, x + 42, y + 25, &format!("#{shown}"), INK);
                }
            }
            Own => {
                if let Some(c) = &t.custom {
                    s.rounded(rect, 8, fill);
                    s.rounded(Rect::new(x + 9, y + 8, 20, 20), 6, color(c.accent));
                    s.with_clip(rect, |s| {
                        Face::new(13, 550).draw(
                            s,
                            x + 39,
                            y + centred(13, rect.height),
                            if c.name.is_empty() {
                                tr!("Własna", "Custom", "Eigene")
                            } else {
                                &c.name
                            },
                            INK,
                        )
                    });
                    if active {
                        s.border(rect, 8, 1, LILAC);
                    }
                }
            }
            Hex => {
                s.rounded(rect, 8, FIELD);
                s.rounded(Rect::new(x + 9, y + 8, 20, 20), 6, a.colors[7]);
                let ty = y + centred(14, rect.height);
                draw(s, x + 37, ty, &format!("#{}", a.hex), 14, INK);
            }
            _ => {
                s.rounded(rect, 8, fill);
                if active {
                    s.border(rect, 8, 1, LILAC);
                }
                // The sizes show themselves and contrast is a switch row on
                // the web; the mode and spacing are its 12/600 pill items.
                let (size, face) = match item.target {
                    Size(i) => ((15 + i) as u32, Face::regular((15 + i) as u32)),
                    Contrast => (14, Face::regular(14)),
                    Scheme(_) | Density(_) => (12, Face::new(12, 600)),
                    _ => (13, Face::new(13, 550)),
                };
                let ink = if active { LILAC } else { INK };
                center(s, rect, item.label, size, face, ink);
            }
        }
        if state.focus {
            self.kit(Place::Sheet, ROOM).ring(s, rect, 8);
        }
    }
}
#[test]
fn actions_fit_the_panel_and_keyboard_navigation_scrolls() {
    for (w, h) in [
        (320, 300),
        (320, 660),
        (696, 450),
        (900, 700),
        (1280, 300),
        (1280, 800),
    ] {
        let mut scene =
            ChatScene::connected(w, h, "test".into(), "me".into(), vec!["general".into()]);
        scene.set_wallpaper(Some(stellarr_client::images::Wallpaper::new(Vec::new())));
        scene.open_settings(Some(Page::Appearance));
        scene.take_action();
        let me = stellarr_client::chat_ops::admin::Account::fixture("me", "Me", "me", "", "")
            .with_picture(Picture::Wallpaper, Some("/assets/wall"));
        scene.chat_result(
            0,
            stellarr_client::chat_ops::ResultView::Admin(
                stellarr_client::chat_ops::admin::Panel::Account(me),
            ),
        );
        assert!(
            scene
                .settings_layout()
                .items
                .iter()
                .any(|i| i.target == Target::Unpicture(Picture::Wallpaper))
        );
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
                // A switch names itself for the keyboard but draws no text.
                if !i.label.is_empty()
                    && !matches!(
                        i.target,
                        Target::Nav(_) | Target::Switch(_) | Target::Cell(_) | Target::Fact(_)
                    )
                {
                    assert!(
                        width(i.label, size) + lead <= i.rect.width,
                        "{} at {}",
                        i.label,
                        w
                    )
                }
                if !i.scrolling && !matches!(i.target, Target::Nav(_)) {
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
                if matches!(i.target, Target::Nav(_)) {
                    assert_eq!(i.rect.intersection(layout.nav), Some(i.rect));
                }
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

pub(super) fn role_label(i: usize) -> &'static str {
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
