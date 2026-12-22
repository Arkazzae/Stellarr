//! The panels the call's carets open, in the bar and in the dock, as the web's
//! `MicMenu` and `QualityMenu`: what is in force under a title, one group of
//! choices each with a line about the one chosen, and the way out to the full
//! settings. On a narrow bar, More holds what the bar leaves out.
use super::*;
use stellarr_client::voice::{Controller, Source, profile};
use stellarr_ui::{
    icons::draw as icon,
    text::{Face, LineBox, centred, centred_in, line_count},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Menu {
    Mic,
    Camera,
    Screen,
    More,
    /// The soundboard, which lays itself out (`chat_ops::board::pads`): over
    /// the dock, at the bar's button or as More's second view.
    Board,
}
/// Which panel is open and how far it is scrolled.
#[derive(Default)]
pub(crate) struct Pop {
    pub(crate) menu: Option<Menu>,
    scroll: u32,
    /// The problem notice's diagnostics went to the clipboard.
    pub(crate) copied: bool,
    /// The panel hangs from the bar in the stage's own window.
    pub(crate) popout: bool,
}
impl Pop {
    pub(crate) fn open(&mut self, menu: Menu, popout: bool) {
        *self = Self {
            menu: Some(menu),
            copied: self.copied,
            popout,
            ..Self::default()
        }
    }
}
impl Menu {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Menu::Mic => web!("voiceBar.micQualityMenu"),
            Menu::Camera => web!("voiceBar.cameraQualityMenu"),
            Menu::Screen => web!("voiceBar.screenQuality"),
            Menu::More => web!("voiceBar.moreCallOptions"),
            Menu::Board => web!("voice.soundboard"),
        }
    }
}

enum Row {
    Head(&'static str, String),
    Caption(&'static str),
    /// A choice: its id, label, detail and whether it is in force.
    Pick(u8, String, String, bool),
    Hint(String),
    Sep,
    Footer(&'static str),
    /// One of More's actions: id, icon, label, pressed.
    Action(u8, &'static str, &'static str, bool),
}
pub(super) struct Laid {
    panel: Rect,
    inner: Rect,
    rows: Vec<(Row, Rect)>,
    content: u32,
    anchor: Rect,
}

/// Where an open panel hangs: at its trigger, by its left edge, its width
/// and its bottom.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Hung {
    pub anchor: Rect,
    pub x: i32,
    pub width: u32,
    pub bottom: i32,
    /// The soundboard stands in More's place, as its second view.
    pub inside: bool,
}

/// A choice's parameter and value: tens pick the list, units the entry.
pub(crate) fn pick(id: u8) -> (u8, u8) {
    ([3, 4, 11, 16][(id / 10).min(3) as usize], id % 10)
}
const OPUS: [&str; 6] = [
    "Opus",
    "≈32 kb/s",
    "≈64 kb/s",
    "≈96 kb/s",
    "128 kb/s",
    "256 kb/s",
];
fn opus_label(i: u8) -> &'static str {
    match i {
        0 => web!("voice.profile.auto"),
        1 => web!("voice.profile.economy"),
        2 => web!("voice.profile.balanced"),
        3 => web!("voice.profile.clarity"),
        4 => web!("voice.profile.premium"),
        _ => web!("voice.profile.studio"),
    }
}
/// The web's names of the noise modes, in its order: the built-in
/// suppressor first, raw sound last.
pub(crate) fn noise_label(i: u8) -> &'static str {
    match i {
        0 => web!("voice.noise.browser"),
        1 => web!("voice.noise.rnnoise"),
        2 => web!("voice.noise.gtcrn"),
        3 => web!("voice.noise.speex"),
        _ => web!("voice.noise.off"),
    }
}
/// The line about the chosen mode, under the list and in the settings.
pub(crate) fn noise_hint(i: u8) -> &'static str {
    match i {
        0 => web!("voice.noise.browserHint"),
        1 => web!("voice.noise.rnnoiseHint"),
        2 => web!("voice.noise.gtcrnHint"),
        3 => web!("voice.noise.speexHint"),
        _ => web!("voice.noise.offHint"),
    }
}
/// How the head names the mode after the quality, as in "Premium, Speex".
fn noise_summary(i: u8) -> &'static str {
    match i {
        0 => web!("voice.noise.activeBrowser"),
        4 => web!("voice.noise.summaryOff"),
        _ => noise_label(i),
    }
}
fn source(screen: bool) -> Source {
    if screen {
        Source::Screen
    } else {
        Source::Camera
    }
}
/// The stored presets of a source, lightest to heaviest, as the web's lists
/// run: economy, balanced, sharp and, for screens, ultra.
fn video_order(screen: bool) -> impl Iterator<Item = u8> {
    let count = profile::presets(source(screen)).len();
    profile::ORDER
        .into_iter()
        .filter(move |&i| usize::from(i) < count)
}
/// The web's names for the presets, by stored index: balanced, economy,
/// sharp, ultra.
fn video_name(screen: bool, i: u8) -> &'static str {
    match (screen, i) {
        (false, 1) => web!("voice.cameraQuality.economy"),
        (false, 2) => web!("voice.cameraQuality.sharp"),
        (false, _) => web!("voice.cameraQuality.balanced"),
        (true, 1) => web!("voice.screen.economy"),
        (true, 2) => web!("voice.screen.sharp"),
        (true, 3) => web!("voice.screen.ultra"),
        (true, _) => web!("voice.screen.balanced"),
    }
}
fn video_detail(screen: bool, i: u8) -> String {
    let p = profile::preset(source(screen), i);
    tr_fmt!(
        "{}p · {} kl./s",
        "{}p · {} fps",
        "{}p · {} fps",
        p.height,
        p.fps
    )
}
pub(crate) fn pick_label(id: u8) -> &'static str {
    let i = id % 10;
    match id / 10 {
        0 => opus_label(i),
        1 => noise_label(i),
        n => video_name(n == 3, i),
    }
}
pub(crate) fn action_label(id: u8) -> &'static str {
    match id {
        0 => web!("voice.soundboard"),
        1 => web!("voiceBar.fullscreen"),
        2 => web!("voice.microphone"),
        4 => web!("voiceBar.cinema"),
        5 => web!("voiceBar.invitePerson"),
        _ => web!("voice.camera"),
    }
}

impl ChatScene {
    fn menu_rows(&self, v: &Controller, menu: Menu) -> Vec<Row> {
        let mut rows = vec![];
        let video = |rows: &mut Vec<Row>, screen: bool| {
            let (index, base) = if screen { (16, 30) } else { (11, 20) };
            let now = v.choice(index);
            let detail = video_detail(screen, now);
            rows.push(Row::Head(
                if screen {
                    web!("voiceBar.screenQuality")
                } else {
                    web!("voiceBar.cameraDrawerTitle")
                },
                format!("{} · {detail}", video_name(screen, now)),
            ));
            rows.push(Row::Caption(if screen {
                web!("voiceBar.screenProfile")
            } else {
                web!("voiceBar.cameraQuality")
            }));
            for i in video_order(screen) {
                rows.push(Row::Pick(
                    base + i,
                    video_name(screen, i).into(),
                    video_detail(screen, i),
                    i == now,
                ));
            }
        };
        match menu {
            Menu::Mic => {
                let (opus, noise) = (v.choice(3).min(5), v.choice(4).min(4));
                rows.push(Row::Head(
                    web!("voiceBar.micDrawerTitle"),
                    format!("{}, {}", opus_label(opus), noise_summary(noise)),
                ));
                rows.push(Row::Caption(web!("voiceBar.audioQuality")));
                for i in 0..6 {
                    rows.push(Row::Pick(
                        i,
                        opus_label(i).into(),
                        OPUS[i as usize].into(),
                        i == opus,
                    ));
                }
                rows.push(Row::Hint(if opus == 0 {
                    tr!(
                        "Koder Opus sam dobiera przepływność do łącza.",
                        "The Opus encoder fits the bitrate to the connection.",
                        "Der Opus-Encoder passt die Bitrate an die Verbindung an."
                    )
                    .into()
                } else {
                    tr_fmt!(
                        "Stała przepływność {}.",
                        "A fixed bitrate of {}.",
                        "Feste Bitrate von {}.",
                        OPUS[opus as usize].trim_start_matches('≈')
                    )
                }));
                rows.push(Row::Sep);
                rows.push(Row::Caption(web!("voice.noiseReduction")));
                for i in 0..5 {
                    rows.push(Row::Pick(
                        10 + i,
                        noise_label(i).into(),
                        String::new(),
                        i == noise,
                    ));
                }
                rows.push(Row::Hint(noise_hint(noise).into()));
                rows.push(Row::Sep);
                rows.push(Row::Footer(web!("voiceBar.moreSoundSettings")));
            }
            Menu::Camera => {
                video(&mut rows, false);
                rows.push(Row::Sep);
                rows.push(Row::Footer(web!("voiceBar.moreVideoSettings")));
            }
            Menu::Screen => video(&mut rows, true),
            Menu::More => {
                rows.push(Row::Head(
                    web!("voiceBar.moreCallOptions"),
                    web!("voiceBar.lessOften").into(),
                ));
                if v.direct().is_none() && self.live.is_some() && !self.social.open {
                    rows.push(Row::Action(0, "board", action_label(0), false));
                }
                // The invite's own words here, as the web's compact menu.
                if self.call_invites() {
                    rows.push(Row::Action(5, "userAdd", action_label(5), false));
                }
                let on = self.cinema();
                rows.push(Row::Action(
                    4,
                    if on { "cinemaOff" } else { "cinema" },
                    if on {
                        web!("voiceBar.cinemaOff")
                    } else {
                        web!("voiceBar.cinema")
                    },
                    on,
                ));
                let full = self.shell.stage_full;
                rows.push(Row::Action(
                    1,
                    if full { "collapse" } else { "expand" },
                    if full {
                        web!("voiceBar.leaveFullscreen")
                    } else {
                        web!("voiceBar.fullscreen")
                    },
                    full,
                ));
                rows.push(Row::Action(2, "mic", action_label(2), false));
                rows.push(Row::Action(3, "camera", action_label(3), false));
            }
            Menu::Board => {}
        }
        rows
    }
    /// Where the open panel's trigger is: the bar's while the call's view is
    /// up, else the dock's.
    fn pop_anchor(&self, menu: Menu) -> Option<(Rect, bool)> {
        let v = self.live_call()?;
        let trigger = match menu {
            // A narrow bar keeps the soundboard in More.
            Menu::Board if self.stage_rect().width > super::bar::COMPACT => Tune(24, true),
            Menu::Board => Control::Call(Call::Menu(Menu::More)),
            _ => Control::Call(Call::Menu(menu)),
        };
        if self.stage_panel() {
            let (bar, _, _) = self.bar_layout(v, self.stage_rect());
            return bar
                .into_iter()
                .find(|b| b.0 == trigger)
                .map(|b| (b.1, false));
        }
        if self.stage_shown() {
            return None;
        }
        let trigger = match menu {
            Menu::Board => Call::Board,
            _ => Call::Menu(menu),
        };
        self.dock_layout()
            .0
            .into_iter()
            .find(|b| b.0 == trigger)
            .map(|b| (b.1, true))
    }
    /// Where the open panel hangs, in the window it opened in.
    pub(crate) fn pop_hung(&self) -> Option<Hung> {
        let menu = self.shell.pop.menu?;
        // A panel is drawn and pointed at in the window it opened in.
        if self.shell.pop.popout != self.in_popout() {
            return None;
        }
        let (anchor, dock) = self.pop_anchor(menu)?;
        let r = self.stage_rect();
        let inside = menu == Menu::Board && !dock && r.width <= super::bar::COMPACT;
        let (x, width, bottom) = if dock {
            let d = self.dock_rect();
            (d.x, d.width, d.y + 6)
        } else if menu == Menu::More || inside {
            let w = r.width.saturating_sub(24).min(420);
            (r.x + (r.width - w) as i32 / 2, w, anchor.y - 25)
        } else {
            let w = match menu {
                Menu::Mic => 300,
                Menu::Board => 288,
                _ => 256,
            }
            .min(r.width.saturating_sub(16));
            let centre = anchor.x
                + match menu {
                    Menu::Board => anchor.width as i32 / 2,
                    // Of the button and its caret together.
                    _ => anchor.width as i32 - 33,
                };
            let end = r.x + (r.width - w) as i32 - 8;
            let x = (centre - w as i32 / 2).clamp(r.x + 8, end);
            // Clear of the hint line between the tiles and the bar.
            (x, w, anchor.y - 25)
        };
        Some(Hung {
            anchor,
            x,
            width,
            bottom,
            inside,
        })
    }
    pub(super) fn pop_layout(&self) -> Option<Laid> {
        let menu = self.shell.pop.menu?;
        let Hung {
            anchor,
            x,
            width,
            bottom,
            ..
        } = self.pop_hung()?;
        if menu == Menu::Board {
            let panel = self.board_panel()?;
            return Some(Laid {
                panel,
                inner: panel,
                rows: vec![],
                content: 0,
                anchor,
            });
        }
        let v = self.live_call()?;
        let coarse = self.shell.coarse;
        let inner_w = width.saturating_sub(8);
        let tall = if coarse { 44 } else { 34 };
        let mut rows = vec![];
        let (mut y, mut column) = (0u32, 0);
        for row in self.menu_rows(v, menu) {
            let h = match &row {
                Row::Head(..) => 44,
                Row::Caption(_) => 25,
                Row::Pick(..) | Row::Footer(_) => tall,
                Row::Hint(text) => line_count(text, 12, inner_w.saturating_sub(16)) * 16 + 10,
                Row::Sep => 9,
                Row::Action(..) => {
                    // Two to a line, as the web's grid of actions.
                    let half = (inner_w - 4) / 2;
                    let at = Rect::new(column * (half as i32 + 4), y as i32, half, tall + 6);
                    rows.push((row, at));
                    column = 1 - column;
                    if column == 0 {
                        y += tall + 10;
                    }
                    continue;
                }
            };
            if column == 1 {
                (column, y) = (0, y + tall + 10);
            }
            rows.push((row, Rect::new(0, y as i32, inner_w, h)));
            y += h;
        }
        if column == 1 {
            y += tall + 10;
        }
        let room = (bottom - 8).max(64) as u32;
        let height = (y + 8).min(room);
        let panel = Rect::new(x, bottom - height as i32, width, height);
        let inner = Rect::new(x + 4, panel.y + 4, inner_w, height - 8);
        let scroll = self.shell.pop.scroll.min(y.saturating_sub(inner.height)) as i32;
        for (_, r) in &mut rows {
            r.x += inner.x;
            r.y += inner.y - scroll;
        }
        Some(Laid {
            panel,
            inner,
            rows,
            content: y,
            anchor,
        })
    }
    /// The open panel's controls, then its background, which takes any other click.
    pub(crate) fn pop_buttons(&self) -> Vec<(Control, Rect, &'static str)> {
        let Some(l) = self.pop_layout() else {
            return vec![];
        };
        let mut list: Vec<_> = l
            .rows
            .iter()
            .filter_map(|(row, r)| {
                let (c, title) = match row {
                    Row::Pick(id, ..) => (Call::Pick(*id), pick_label(*id)),
                    Row::Footer(t) => (Call::Footer, *t),
                    Row::Action(id, _, t, _) => (Call::More(*id), *t),
                    _ => return None,
                };
                Some((Control::Call(c), r.intersection(l.inner)?, title))
            })
            .collect();
        list.push((Control::Call(Call::Pop), l.panel, ""));
        list
    }
    /// True while the pointer is over the open panel or its trigger, which
    /// toggles the panel itself.
    pub(crate) fn pop_holds_pointer(&self) -> bool {
        let Some((x, y)) = self.pointer else {
            return false;
        };
        self.pop_layout()
            .is_some_and(|l| l.panel.contains(x, y) || l.anchor.contains(x, y))
    }
    pub(crate) fn pop_covers_pointer(&self) -> bool {
        self.pointer.is_some_and(|(x, y)| self.pop_covers(x, y))
    }
    pub(crate) fn pop_covers(&self, x: i32, y: i32) -> bool {
        self.pop_layout().is_some_and(|l| l.panel.contains(x, y))
    }
    pub(crate) fn pop_scroll(&mut self, delta: i64) -> bool {
        let Some(l) = self.pop_layout() else {
            return false;
        };
        if !self.pointer.is_some_and(|(x, y)| l.panel.contains(x, y)) {
            return false;
        }
        let most = l.content.saturating_sub(l.inner.height) as i64;
        let pop = &mut self.shell.pop;
        pop.scroll = (pop.scroll as i64 + delta).clamp(0, most) as u32;
        true
    }
    pub(crate) fn menu_action(&mut self, c: Call) {
        match c {
            Call::More(0) => self.open_board(),
            Call::More(1) => self.shell.stage_full = !self.shell.stage_full,
            Call::More(4) => self.media_action(Cinema),
            Call::More(5) => self.invite_from_call(),
            Call::Footer | Call::More(_) => self.more_settings(),
            _ => {}
        }
    }
    /// The account's voice settings, in the main window, over the stage.
    pub(crate) fn more_settings(&mut self) {
        if let Some(p) = self.shell.popout.as_mut().filter(|p| p.active) {
            p.settings = true;
            return;
        }
        if std::mem::take(&mut self.shell.share_warning)
            && let Some(v) = self.voice.as_mut()
        {
            v.cancel_share();
        }
        self.leave_full_screen();
        self.open_voice_settings();
    }
    /// The ground of the call's panels, More's with the soundboard in it too.
    pub(crate) fn paint_pop_frame(&self, s: &mut Surface, p: Rect) {
        s.rounded(
            Rect::new(p.x - 2, p.y + 6, p.width + 4, p.height + 4),
            14,
            Color::rgba(0, 0, 0, 90),
        );
        s.rounded(p, 12, ROOM);
        s.border(p, 12, 1, LINE);
    }
    pub(crate) fn paint_pop(&self, s: &mut Surface) {
        if self.shell.pop.menu == Some(Menu::Board) {
            return self.paint_board(s);
        }
        let Some(l) = self.pop_layout() else { return };
        let p = l.panel;
        self.paint_pop_frame(s, p);
        let pointer = self.pointer;
        // `.qm-head b` is 13 px at 600, More's `.vc-mobile-menu-head b` 14.
        let head = Face::new(
            if self.shell.pop.menu == Some(Menu::More) {
                14
            } else {
                13
            },
            600,
        );
        let focused = |c: Call| {
            let c = Some(Control::Call(c));
            self.shell.media_focus == c || !self.stage_shown() && self.shell_focus() == c
        };
        s.with_clip(l.inner, |s| {
            for (row, r) in &l.rows {
                let r = *r;
                let hot = pointer.is_some_and(|(x, y)| r.contains(x, y) && l.inner.contains(x, y));
                let mid = |size: u32| r.y + (r.height as i32 - size as i32) / 2;
                let end = r.x + r.width as i32;
                match row {
                    Row::Head(title, summary) => {
                        let (above, under) = if head.size() == 14 { (7, 26) } else { (8, 28) };
                        let y = r.y + above;
                        crate::view::label_face(s, r.x + 8, y, end - 8, title, head, INK);
                        let summary = super::dock::ellipsize(summary, 12, r.width - 16);
                        label(s, r.x + 8, r.y + under, end - 8, &summary, 12, DIM);
                    }
                    Row::Caption(text) => {
                        let face = Face::new(11, 600);
                        crate::view::label_face(s, r.x + 8, r.y + 9, end - 8, text, face, DIM)
                    }
                    Row::Hint(text) => {
                        for (i, line) in wrap(text, 12, r.width.saturating_sub(16)).enumerate() {
                            label(s, r.x + 8, r.y + 4 + i as i32 * 16, end - 8, line, 12, DIM);
                        }
                    }
                    Row::Sep => s.fill(Rect::new(r.x + 2, r.y + 4, r.width - 4, 1), LINE),
                    Row::Pick(id, text, detail, on) => {
                        if hot {
                            s.rounded(r, 8, LINE);
                        }
                        let ink = if *on {
                            LILAC
                        } else if hot {
                            INK
                        } else {
                            BODY
                        };
                        let detail_w = width(detail, 11);
                        // `.qm-label` takes 550 on the choice in force.
                        crate::view::label_face(
                            s,
                            r.x + 8,
                            r.y + centred(13, r.height),
                            end - 34 - detail_w as i32,
                            text,
                            Face::new(13, if *on { 550 } else { 400 }),
                            ink,
                        );
                        label(
                            s,
                            end - 30 - detail_w as i32,
                            LineBox::centred(11, r.y, r.height),
                            end - 26,
                            detail,
                            11,
                            if *on { LILAC } else { DIM },
                        );
                        if *on {
                            icon(s, "check", end - 23, mid(14), 14, LILAC);
                        }
                        if focused(Call::Pick(*id)) {
                            s.border(r, 8, 1, LILAC);
                        }
                    }
                    Row::Footer(text) => {
                        if hot {
                            s.rounded(r, 8, LINE);
                        }
                        icon(s, "sliders", r.x + 8, mid(16), 16, DIM);
                        label(
                            s,
                            r.x + 33,
                            r.y + centred(13, r.height),
                            end - 8,
                            text,
                            13,
                            if hot { INK } else { BODY },
                        );
                        if focused(Call::Footer) {
                            s.border(r, 8, 1, LILAC);
                        }
                    }
                    Row::Action(id, glyph, text, on) => {
                        s.rounded(r, 10, if hot || *on { LINE } else { FIELD });
                        let ink = if *on { LILAC } else { INK };
                        icon(s, glyph, r.x + 12, mid(18), 18, ink);
                        // `.vc-mobile-action` is 12 px.
                        let text = super::dock::ellipsize(text, 12, r.width.saturating_sub(48));
                        let y = r.y + centred_in(12, 12 * 125, r.height);
                        label(s, r.x + 40, y, end - 8, &text, 12, ink);
                        if focused(Call::More(*id)) {
                            s.border(r, 10, 1, LILAC);
                        }
                    }
                }
            }
        });
        if l.content > l.inner.height {
            let track = l.inner.height;
            let knob = (track * track / l.content).max(18);
            let top = (l.inner.y - l.rows.first().map_or(l.inner.y, |r| r.1.y)) as u32;
            let at = top * (track - knob) / (l.content - track).max(1);
            s.rounded(
                Rect::new(p.x + p.width as i32 - 5, l.inner.y + at as i32, 3, knob),
                2,
                LINE,
            );
        }
    }
}
