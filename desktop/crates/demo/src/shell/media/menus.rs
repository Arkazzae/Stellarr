//! The panels the call's carets open, in the bar and in the dock, as the web's
//! `MicMenu` and `QualityMenu`: what is in force under a title, one group of
//! choices each with a line about the one chosen, and the way out to the full
//! settings. On a narrow bar, More holds what the bar leaves out.
mod access;

use super::*;
use crate::view::label_face;
use stellarr_client::voice::{Controller, Source, profile};
use stellarr_ui::{
    icons::draw as icon,
    motion::{Calm, FAST, Keyframes, Pose, STANDARD},
    text::{Face, LineBox},
};

/// `popRise 120ms var(--ease-standard)`.
pub(crate) const POP_RISE: Keyframes<Pose> = Keyframes::new(
    120,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).moved(0., 4.)), (1., Pose::REST)],
)
.calm(Calm::None);
/// `msgIn 140ms var(--ease-standard)`, which More keeps.
const MORE_RISE: Keyframes<Pose> = Keyframes::new(
    140,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).moved(0., 8.)), (1., Pose::REST)],
);
/// `0 16px 40px oklch(0 0 0 / 0.55)`, the same in every theme.
const MORE_SHADOW: Color = Color::rgba(0, 0, 0, 140);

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
    scroll: i32,
    held: Option<Held>,
    /// The problem notice's diagnostics went to the clipboard.
    pub(crate) copied: bool,
    /// The panel hangs from the bar in the stage's own window.
    pub(crate) popout: bool,
}
/// What a press on the panel holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    /// A row or the ground between them.
    On(Option<Call>),
    /// The scrollbar's thumb, this far below its top.
    Thumb(i32),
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
impl Row {
    /// What pressing the row does.
    fn call(&self) -> Option<Call> {
        match self {
            Row::Pick(id, ..) => Some(Call::Pick(*id)),
            Row::Footer(_) => Some(Call::Footer),
            Row::Action(id, ..) => Some(Call::More(*id)),
            _ => None,
        }
    }
}
/// A row with its box, and its top and height in tenths of a pixel: the
/// web's lines of text add up to fractions.
struct Placed {
    row: Row,
    rect: Rect,
    top: i32,
    tall: i32,
    /// What the row's words have across, where they wrap.
    room: u32,
}
pub(super) struct Laid {
    panel: Rect,
    /// The panel inside its border, where the rows scroll.
    view: Rect,
    rows: Vec<Placed>,
    scroll: i32,
    /// How far the rows can scroll.
    most: i32,
    bar: Option<Bar>,
    anchor: Rect,
}
impl Laid {
    /// What the row under a point does.
    fn at(&self, at: Option<(i32, i32)>) -> Option<Call> {
        let (x, y) = at.filter(|&(x, y)| self.view.contains(x, y))?;
        let mut rows = self.rows.iter().filter(|p| p.rect.contains(x, y));
        rows.find_map(|p| p.row.call())
    }
}
/// The pixel an edge at so many tenths is painted on.
fn px(tenths: i32) -> i32 {
    (tenths + 5).div_euclid(10)
}
/// A line of text with its top at so many tenths of a pixel.
fn line(size: u32, hundredths: u32, top: i32) -> LineBox {
    LineBox::below(
        size,
        hundredths,
        top.div_euclid(10),
        10 * top.rem_euclid(10),
    )
}
/// The words of More's actions: 12 px in lines of 15.
const ACTION: Face = Face::new(12, 400);
/// The height of More's head, in tenths: 5 px, a line of 22.4, 2, one of
/// 19.2 and 10.
const MORE_HEAD: i32 = 586;
/// What an action's words have of a cell this wide: `side` px of padding,
/// the 34 px box of its icon and the gap of 9.
fn action_room(cell: u32, side: i32) -> u32 {
    cell.saturating_sub(2 * side as u32 + 43)
}
/// Where the rows stand from the first one's corner, as x, y, width and
/// height in tenths of a pixel, and how tall they are together.
fn stack(rows: &[Row], menu: Menu, width: u32, side: i32, coarse: bool) -> (Vec<[i32; 4]>, i32) {
    let all = 10 * width as i32;
    let press = |tall| if coarse { 440 } else { tall };
    let (mut at, mut y) = (Vec::with_capacity(rows.len()), 0);
    while let Some(row) = rows.get(at.len()) {
        let tall = match row {
            Row::Head(..) if menu == Menu::More => MORE_HEAD,
            // 8 px, a line of 16.9, 1, one of 19.2 and 4.
            Row::Head(..) => 491,
            Row::Caption(_) => 296,
            // The microphone's many rows have no padding above and below.
            Row::Pick(..) => press(if menu == Menu::Mic { 340 } else { 368 }),
            Row::Footer(_) => press(368),
            Row::Hint(text) => {
                let lines = Face::new(12, 400).line_count(text, width.saturating_sub(16));
                100 + 168 * lines as i32
            }
            // Its 4 px above fall within the hint's 6 below.
            Row::Sep => match rows[..at.len()].last() {
                Some(Row::Hint(_)) => 50,
                _ => 90,
            },
            // Two to a line, 4 px apart, both as tall as the taller.
            Row::Action(..) => {
                let cell = (all - 40) / 2;
                let room = action_room(cell as u32 / 10, side);
                let pair = &rows[at.len()..rows.len().min(at.len() + 2)];
                let lines = pair.iter().map(|r| match r {
                    Row::Action(_, _, text, _) => ACTION.line_count(text, room) as i32,
                    _ => 0,
                });
                let tall = (150 * lines.max().unwrap_or(0) + 120).max(520);
                at.extend((0..pair.len() as i32).map(|i| [i * (cell + 40), y, cell, tall]));
                y += tall + if at.len() < rows.len() { 40 } else { 0 };
                continue;
            }
        };
        at.push([0, y, all, tall]);
        y += tall;
    }
    (at, y)
}

/// Where an open panel hangs: at its trigger, by its left edge, its width
/// and its bottom.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Hung {
    pub anchor: Rect,
    pub x: i32,
    pub width: u32,
    pub bottom: i32,
    /// How tall it may be before it scrolls.
    pub most: u32,
    /// The soundboard stands in More's place, as its second view.
    pub inside: bool,
}

/// A choice's parameter and value: tens pick the list, units the entry.
pub(crate) fn pick(id: u8) -> (u8, u8) {
    ([3, 4, 11, 16, 17][(id / 10).min(4) as usize], id % 10)
}
/// What each quality aims for, as the web's menu prints it.
fn opus_detail(i: u8) -> &'static str {
    match i {
        0 => opus_ceiling(),
        1 => "≈32 kb/s",
        2 => "≈64 kb/s",
        3 => "≈96 kb/s",
        4 => "128 kb/s",
        _ => "256 kb/s",
    }
}
/// What the quality left to the connection stays under.
pub(crate) fn opus_ceiling() -> &'static str {
    tr!("do 128 kb/s", "up to 128 kb/s", "bis zu 128 kbit/s")
}
/// The line about the chosen quality, under the list and in the settings.
pub(crate) fn opus_hint(i: u8) -> &'static str {
    match i {
        0 => tr!(
            "Dobiera się do łącza, od 128 kb/s w dół.",
            "Follows your connection, from 128 kb/s down.",
            "Folgen Sie Ihrer Verbindung, von 128 kb/s nach unten."
        ),
        1 => web!("voice.profile.economyHint"),
        2 => web!("voice.profile.balancedHint"),
        3 => web!("voice.profile.clarityHint"),
        4 => web!("voice.profile.premiumHint"),
        _ => web!("voice.profile.studioHint"),
    }
}
pub(crate) fn opus_label(i: u8) -> &'static str {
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
        4 => share_sound(i),
        n => video_name(n == 3, i),
    }
}
/// Whether a share has sound, as the screen's panel offers it.
fn share_sound(i: u8) -> &'static str {
    if i == 0 {
        web!("share.noAudio")
    } else {
        tr!("Z dźwiękiem", "With sound", "Mit Ton")
    }
}
pub(crate) fn action_label(id: u8) -> &'static str {
    match id {
        0 => web!("voice.soundboard"),
        1 => web!("voiceBar.fullscreen"),
        2 => web!("voice.microphone"),
        4 => web!("voiceBar.cinema"),
        5 => web!("voiceBar.invitePerson"),
        6 => tr!("Dźwięk ekranu", "Screen sound", "Bildschirmton"),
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
                        opus_detail(i).into(),
                        i == opus,
                    ));
                }
                rows.push(Row::Hint(opus_hint(opus).into()));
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
                if v.camera_supported() {
                    video(&mut rows, false);
                } else {
                    // The web's `voiceBar.cameraUnavailable` speaks of the
                    // browser.
                    let none = tr!(
                        "Niedostępna w tym systemie",
                        "Unavailable on this system",
                        "Nicht verfügbar auf diesem System"
                    );
                    rows.push(Row::Head(web!("voiceBar.cameraDrawerTitle"), none.into()));
                    rows.push(Row::Hint(super::dock::no_camera().into()));
                }
                rows.push(Row::Sep);
                rows.push(Row::Footer(web!("voiceBar.moreVideoSettings")));
            }
            Menu::Screen => {
                video(&mut rows, true);
                if v.can_share_audio() {
                    let now = v.choice(17);
                    rows.push(Row::Sep);
                    rows.push(Row::Caption(tr!("Dźwięk", "Sound", "Ton")));
                    for i in 0..2 {
                        rows.push(Row::Pick(
                            40 + i,
                            share_sound(i).into(),
                            String::new(),
                            i == now,
                        ));
                    }
                    let hint = if v.sharing() && v.sharing_audio() != (now == 1) {
                        tr!(
                            "Zadziała przy następnym udostępnieniu.",
                            "Takes effect the next time you share.",
                            "Gilt ab der nächsten Freigabe."
                        )
                    } else if now == 1 {
                        super::share_sound_note()
                    } else {
                        tr!(
                            "Inni zobaczą sam obraz.",
                            "Others only see the picture.",
                            "Andere sehen nur das Bild."
                        )
                    };
                    rows.push(Row::Hint(hint.into()));
                }
            }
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
                // A narrow bar has no panel of the screen's.
                if v.can_share_audio() {
                    let on = v.shares_audio();
                    rows.push(Row::Action(6, "screencast", action_label(6), on));
                }
            }
            Menu::Board => {}
        }
        rows
    }
    /// The control an open panel hangs from: the bar's while the call's view
    /// is up, else the dock's.
    fn pop_trigger(&self, menu: Menu) -> Control {
        match menu {
            Menu::Board if !self.stage_panel() => Control::Call(Call::Board),
            // A narrow bar keeps the soundboard in More.
            Menu::Board if self.stage_rect().width > super::bar::COMPACT => Tune(24, true),
            Menu::Board => Control::Call(Call::Menu(Menu::More)),
            _ => Control::Call(Call::Menu(menu)),
        }
    }
    /// The panel open in the window in use. It is drawn and pointed at there
    /// and has the keyboard there; to the other window it is not open.
    pub(crate) fn pop_here(&self) -> Option<Menu> {
        let pop = &self.shell.pop;
        pop.menu.filter(|_| pop.popout == self.in_popout())
    }
    /// Puts it away and says which it was. The other window keeps its own.
    pub(crate) fn shut_pop(&mut self) -> Option<Menu> {
        let open = self.pop_here()?;
        self.shell.pop.menu = None;
        Some(open)
    }
    /// Where the open panel hangs, in the window it opened in.
    pub(crate) fn pop_hung(&self) -> Option<Hung> {
        let menu = self.pop_here()?;
        let v = self.kept_call()?;
        let trigger = self.pop_trigger(menu);
        let window = self.geometry.h as i32;
        // The web's limit, and never past the window's top.
        let most = |limit: i32, bottom: i32| limit.min(bottom - 8).max(64) as u32;
        if !self.stage_panel() {
            if self.stage_shown() {
                return None;
            }
            let (list, _) = self.dock_layout();
            let (_, anchor) = list.into_iter().find(|b| Control::Call(b.0) == trigger)?;
            // As wide as the rail inside its edge, which the drawer does not
            // have, and 6 px over the line the dock begins with.
            let d = self.dock_rect();
            let edge = u32::from(self.geometry.w >= 768);
            let under = if self.shell.coarse { 280 } else { 200 };
            return Some(Hung {
                anchor,
                x: d.x,
                width: d.width.saturating_sub(edge),
                bottom: d.y + 7,
                most: match menu {
                    Menu::Mic => most(window - under, d.y + 7),
                    _ => most(window, d.y + 7),
                },
                inside: false,
            });
        }
        let r = self.stage_rect();
        let (bar, pills, _) = self.bar_layout(v, r);
        let at = bar.iter().position(|b| b.0 == trigger)?;
        let anchor = bar[at].1;
        if trigger == Control::Call(Call::Menu(Menu::More)) {
            // As wide as the bar, 2 px over it.
            let side = if r.width <= 400 { 8 } else { 12 };
            let bottom = pills.first()?.y - 8 - self.activity_row(v) as i32 - 2;
            return Some(Hung {
                anchor,
                x: r.x + side,
                width: r.width.saturating_sub(2 * side as u32),
                bottom,
                most: most((window - 148).min(440), bottom),
                inside: menu == Menu::Board,
            });
        }
        // In the middle of the control, a caret together with its button, and
        // 8 px over the box of its group. The soundboard's has no group.
        let (width, first) = match menu {
            Menu::Board => (288, anchor),
            Menu::Mic => (300, bar[at.checked_sub(1)?].1),
            _ => (256, bar[at.checked_sub(1)?].1),
        };
        let middle = first.x + anchor.x + anchor.width as i32;
        let group = pills.iter().find(|p| p.contains(anchor.x, anchor.y));
        let bottom = group.map_or(anchor.y - 9, |p| p.y - 8);
        Some(Hung {
            anchor,
            x: (middle - width as i32).div_euclid(2),
            width,
            bottom,
            most: match menu {
                Menu::Mic => most(window - 200, bottom),
                _ => most(window, bottom),
            },
            inside: false,
        })
    }
    pub(super) fn pop_layout(&self) -> Option<Laid> {
        let menu = self.shell.pop.menu?;
        let hung = self.pop_hung()?;
        if menu == Menu::Board {
            let panel = self.board_panel()?;
            return Some(Laid {
                panel,
                view: panel,
                rows: vec![],
                scroll: 0,
                most: 0,
                bar: None,
                anchor: hung.anchor,
            });
        }
        let coarse = self.shell.coarse;
        let rows = self.menu_rows(self.kept_call()?, menu);
        // More has a border and 8 px inside it, the others 4 px and no border.
        let edge = u32::from(menu == Menu::More);
        let pad = if menu == Menu::More { 9 } else { 4 };
        let side = self.action_side();
        let mut width = hung.width.saturating_sub(2 * pad);
        let around = 20 * pad as i32;
        let limit = 10 * hung.most as i32;
        let (mut at, mut tall) = stack(&rows, menu, width, side, coarse);
        // The scrollbar takes its 8 px from the rows. A finger needs none.
        if tall + around > limit && !coarse {
            width = width.saturating_sub(8);
            (at, tall) = stack(&rows, menu, width, side, coarse);
        }
        let height = (tall + around).min(limit);
        let top = 10 * hung.bottom - height;
        let high = (hung.bottom - px(top)).max(0) as u32;
        let panel = Rect::new(hung.x, px(top), hung.width, high);
        let view = Rect::new(
            panel.x + edge as i32,
            panel.y + edge as i32,
            panel.width.saturating_sub(2 * edge),
            panel.height.saturating_sub(2 * edge),
        );
        let most = (tall + around - height + 9) / 10;
        let scroll = self.shell.pop.scroll.clamp(0, most);
        let (left, first) = (10 * (hung.x + pad as i32), top + 10 * (pad as i32 - scroll));
        let placed = |(row, [x, y, wide, tall]): (Row, [i32; 4])| {
            let (x, y) = (left + x, first + y);
            let (w, h) = (px(x + wide) - px(x), px(y + tall) - px(y));
            let wide = wide as u32 / 10;
            Placed {
                room: match row {
                    Row::Action(..) => action_room(wide, side),
                    _ => wide.saturating_sub(16),
                },
                row,
                rect: Rect::new(px(x), px(y), w as u32, h as u32),
                top: y,
                tall,
            }
        };
        Some(Laid {
            panel,
            view,
            rows: rows.into_iter().zip(at).map(placed).collect(),
            scroll,
            most,
            bar: (most > 0 && !coarse).then(|| Bar {
                view,
                tall: view.height as i32 + most,
                at: scroll,
            }),
            anchor: hung.anchor,
        })
    }
    /// The padding at the sides of More's actions.
    fn action_side(&self) -> i32 {
        if self.stage_rect().width <= 400 { 6 } else { 8 }
    }
    /// The open panel's controls, then its background, which takes any other click.
    pub(crate) fn pop_buttons(&self) -> Vec<(Control, Rect, &'static str)> {
        let Some(l) = self.pop_layout() else {
            return vec![];
        };
        let mut list: Vec<_> = l
            .rows
            .iter()
            .filter_map(|p| {
                let title = match &p.row {
                    Row::Pick(id, ..) => pick_label(*id),
                    Row::Footer(t) | Row::Action(_, _, t, _) => *t,
                    _ => return None,
                };
                let seen = p.rect.intersection(l.view)?;
                Some((Control::Call(p.row.call()?), seen, title))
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
    /// An arrow over an open panel's ground and a hand on what it offers.
    pub(crate) fn pop_cursor(&self) -> Option<Cursor> {
        if self.shell.pop.menu == Some(Menu::Board) {
            return self.board_cursor();
        }
        let l = self.pop_layout()?;
        if matches!(self.shell.pop.held, Some(Held::Thumb(_))) {
            return Some(Cursor::Default);
        }
        self.pop_covers_pointer().then(|| match l.at(self.pointer) {
            Some(_) => Cursor::Pointer,
            None => Cursor::Default,
        })
    }
    /// Input while a panel is open, before anything under it. False leaves
    /// it to the rest of the window.
    pub(crate) fn pop_event(&mut self, e: &Event) -> bool {
        if self.soundboard_event(e) {
            return true;
        }
        match e {
            Event::Key(Key::Escape) => {
                self.close_pop();
                true
            }
            // A press elsewhere closes it and still counts where it landed,
            // as on the web.
            Event::Down if !self.pop_holds_pointer() => {
                self.shell.pop.menu = None;
                false
            }
            _ => match self.pop_layout() {
                Some(l) if !l.rows.is_empty() => self.pop_input(&l, e),
                _ => false,
            },
        }
    }
    fn pop_input(&mut self, l: &Laid, e: &Event) -> bool {
        let under = self.pointer.is_some_and(|(x, y)| l.panel.contains(x, y));
        match e {
            Event::Move(x, y) => return self.pop_moved(l, *x, *y),
            Event::Down if under => self.pop_pressed(l),
            Event::Up => {
                let held = self.shell.pop.held.take();
                if let Some(Held::On(Some(c))) = held
                    && l.at(self.pointer) == Some(c)
                {
                    self.call_action(c)
                }
                return held.is_some();
            }
            Event::Secondary => return under,
            Event::Scroll(by) if under => {
                let to = l.scroll + (*by).clamp(-9999, 9999) as i32;
                self.shell.pop.scroll = to.clamp(0, l.most);
            }
            Event::Blur | Event::Leave => {
                self.shell.pop.held = None;
                return false;
            }
            Event::Key(Key::Down | Key::Right) => return self.pop_arrow(l, false),
            Event::Key(Key::Up | Key::Left) => return self.pop_arrow(l, true),
            _ => return false,
        }
        true
    }
    fn pop_pressed(&mut self, l: &Laid) {
        let Some((x, y)) = self.pointer else { return };
        let bar = l.bar.filter(|b| b.track().contains(x, y));
        let row = l.at(self.pointer).filter(|_| bar.is_none());
        self.pop_take_keys(row.map(Control::Call));
        let pop = &mut self.shell.pop;
        pop.scroll = l.scroll;
        pop.held = Some(Held::On(row));
        if let Some(bar) = bar {
            let thumb = bar.thumb();
            if thumb.contains(x, y) {
                pop.held = Some(Held::Thumb(y - thumb.y));
            } else {
                pop.scroll = bar.paged(y);
            }
        }
    }
    /// The pointer moved with something held. Nothing held leaves the move
    /// to what lights up under it.
    fn pop_moved(&mut self, l: &Laid, x: i32, y: i32) -> bool {
        let pop = &mut self.shell.pop;
        let Some(Held::Thumb(grab)) = pop.held else {
            return false;
        };
        pop.scroll = l.bar.map_or(l.scroll, |bar| bar.under(y - grab));
        self.pointer = Some((x, y));
        true
    }
    /// The next choice of the group the keyboard is in comes into force, as
    /// in the browser's groups of radio buttons. The first arrow comes in at
    /// the panel's first choice in force, unless a field has the keyboard.
    fn pop_arrow(&mut self, l: &Laid, back: bool) -> bool {
        let at = self.pop_focus();
        let of_panel = |c: Call| l.rows.iter().any(|p| p.row.call() == Some(c));
        let Some(Control::Call(Call::Pick(id))) = at else {
            if self.typing() || matches!(at, Some(Control::Call(c)) if of_panel(c)) {
                return false;
            }
            let mut chosen = l.rows.iter().filter_map(|p| match p.row {
                Row::Pick(.., true) => p.row.call(),
                _ => None,
            });
            let first = chosen.next();
            if let Some(c) = first {
                self.pop_reach(Control::Call(c))
            }
            return first.is_some();
        };
        let group = l.rows.iter().filter_map(|p| match p.row {
            Row::Pick(i, ..) if i / 10 == id / 10 => Some(Control::Call(Call::Pick(i))),
            _ => None,
        });
        if let Some(Control::Call(c)) = ring_step(group.collect(), at, back) {
            self.call_action(c);
            self.pop_reach(Control::Call(c));
        }
        true
    }
    /// The control of the call the keyboard is on, in the bar or the dock.
    fn pop_focus(&self) -> Option<Control> {
        if self.stage_panel() {
            self.shell.media_focus
        } else {
            self.shell_focus()
        }
    }
    /// The keyboard leaves everything else, for a control of the call or for
    /// nothing.
    fn pop_take_keys(&mut self, c: Option<Control>) {
        self.board_take_keys();
        match c {
            Some(c) if self.stage_panel() => self.focus_stage(c),
            Some(c) => self.set_rail_focus(Some(c)),
            None => {}
        }
    }
    /// Puts the keyboard on a row and scrolls it into sight.
    fn pop_reach(&mut self, c: Control) {
        self.pop_take_keys(Some(c));
        let Some(l) = self.pop_layout() else { return };
        let mut rows = l.rows.iter();
        let Some(p) = rows.find(|p| p.row.call().map(Control::Call) == Some(c)) else {
            return;
        };
        // With 4 px to spare for the ring around it.
        let over = l.view.y + 4 - p.rect.y;
        let end = p.rect.y + p.rect.height as i32 + 4;
        let below = end - l.view.y - l.view.height as i32;
        let by = if over > 0 { -over } else { below.max(0) };
        self.shell.pop.scroll = (l.scroll + by).clamp(0, l.most);
    }
    /// Escape gives the keyboard back to the control that opened the panel,
    /// unless a field beside it has it.
    fn close_pop(&mut self) {
        let hangs = self.pop_hung().is_some();
        let Some(menu) = self.shell.pop.menu.take() else {
            return;
        };
        let taken = self.typing() || self.tools.is_open() || self.account_sheet_in_front();
        if hangs && (self.in_popout() || !taken) {
            self.pop_take_keys(Some(self.pop_trigger(menu)))
        }
    }
    pub(crate) fn menu_action(&mut self, c: Call) {
        match c {
            Call::More(0) => self.open_board(),
            Call::More(1) => self.shell.stage_full = !self.shell.stage_full,
            Call::More(4) => self.media_action(Cinema),
            Call::More(5) => self.invite_from_call(),
            Call::More(6) => {
                if let Some(v) = self.voice.as_mut() {
                    v.choose(17, 1 - v.choice(17))
                }
            }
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
    /// More's panel with what stands in it: its actions or the soundboard.
    pub(crate) fn paint_more(&self, s: &mut Surface, p: Rect, inside: impl FnOnce(&mut Surface)) {
        let pose = s.play("call.more", (), &MORE_RISE);
        s.group(pose, p, |s| {
            s.shadow(p, 14, 16, 40, MORE_SHADOW);
            s.rounded(p, 14, PANEL);
            s.border(p, 14, 1, LINE);
            inside(s)
        });
    }
    pub(crate) fn paint_pop(&self, s: &mut Surface) {
        let Some(menu) = self.shell.pop.menu else {
            return;
        };
        if menu == Menu::Board {
            return self.paint_board(s);
        }
        let Some(l) = self.pop_layout() else { return };
        if menu == Menu::More {
            return self.paint_more(s, l.panel, |s| self.paint_pop_rows(s, &l));
        }
        let pose = s.play("call.menu", menu, &POP_RISE);
        s.group(pose, l.panel, |s| {
            s.shadow(l.panel, 14, 8, 24, self.appearance.tones.elev_drawer);
            s.rounded(l.panel, 14, PANEL);
            self.paint_pop_rows(s, &l);
        });
    }
    fn paint_pop_rows(&self, s: &mut Surface, l: &Laid) {
        let tones = &self.appearance.tones;
        s.with_clip(l.view, |s| {
            for p in &l.rows {
                let (r, y) = (p.rect, p.top);
                let (left, end) = (r.x + 8, r.x + r.width as i32 - 8);
                match &p.row {
                    Row::Head(title, below) if p.tall == MORE_HEAD => {
                        let (left, end, face) = (left - 2, end + 2, Face::new(14, 600));
                        label_face(s, left, line(14, 2240, y + 50), end, title, face, INK);
                        label(s, left, line(12, 1920, y + 294), end, below, 12, DIM);
                    }
                    Row::Head(title, below) => {
                        let face = Face::new(13, 600);
                        label_face(s, left, line(13, 1690, y + 80), end, title, face, INK);
                        label(s, left, line(12, 1920, y + 259), end, below, 12, DIM);
                    }
                    Row::Caption(text) => {
                        let face = Face::new(11, 600);
                        label_face(s, left, line(11, 1760, y + 80), end, text, face, DIM)
                    }
                    Row::Hint(text) => {
                        for (i, text) in Face::new(12, 400).wrap(text, p.room).enumerate() {
                            let at = line(12, 1680, y + 40 + 168 * i as i32);
                            label(s, left, at, end, text, 12, DIM);
                        }
                    }
                    Row::Sep => {
                        // 1 px, then 4 px to the next row.
                        let at = px(y + p.tall - 50);
                        let wide = r.width.saturating_sub(12);
                        s.border_start(Rect::new(r.x + 6, at, wide, 1), tones.line_subtle);
                    }
                    Row::Pick(..) | Row::Footer(_) | Row::Action(..) => self.paint_pop_row(s, l, p),
                }
            }
            if let Some(bar) = &l.bar {
                let held = matches!(self.shell.pop.held, Some(Held::Thumb(_)));
                let on = |(x, y)| bar.thumb().contains(x, y);
                let hot = held || self.pointer.is_some_and(on);
                s.fill(bar.mark(), if hot { tones.line_strong } else { LINE });
            }
        });
    }
    /// A row that takes a press: a choice, the way to the settings or one of
    /// More's actions.
    fn paint_pop_row(&self, s: &mut Surface, l: &Laid, p: &Placed) {
        let (Some(c), r) = (p.row.call(), p.rect) else {
            return;
        };
        let hot = l.at(self.pointer) == Some(c);
        let lit = s.ease("call.menu.lit", c, if hot { 1f32 } else { 0. }, FAST);
        self.rail_wash(s, r, 10, OVER, (lit * 255.).round() as u8);
        let ink = match p.row {
            Row::Pick(.., true) | Row::Action(.., true) => LILAC,
            _ if hot => INK,
            _ => BODY,
        };
        let ink = s.ease("call.menu.ink", c, ink, FAST);
        // The top of what stands in the row's middle, in tenths as it is.
        let mid = |tall: i32| p.top + (p.tall - tall) / 2;
        let end = r.x + r.width as i32;
        match &p.row {
            Row::Pick(_, text, detail, on) => {
                let mut stop = end - 33;
                if !detail.is_empty() {
                    let x = stop - width(detail, 11) as i32;
                    let ink = if *on { LILAC } else { DIM };
                    label(s, x, line(11, 1760, mid(176)), stop, detail, 11, ink);
                    stop = x - 9;
                }
                let face = Face::new(13, if *on { 550 } else { 400 });
                label_face(s, r.x + 8, line(13, 2080, mid(208)), stop, text, face, ink);
                if *on {
                    icon(s, "check", end - 23, px(mid(140)), 14, LILAC);
                }
            }
            Row::Footer(text) => {
                icon(s, "sliders", r.x + 8, px(mid(160)), 16, DIM);
                let at = line(13, 2080, mid(208));
                label(s, r.x + 33, at, end - 8, text, 13, ink);
            }
            Row::Action(_, glyph, text, on) => {
                if *on {
                    s.rounded(r, 10, self.appearance.tones.accent_soft);
                }
                let side = self.action_side();
                let tile = Rect::new(r.x + side, px(mid(340)), 34, 34);
                s.rounded(tile, 10, OVER);
                let size = if *glyph == "cinemaOff" { 21 } else { 18 };
                let inset = (34 - size as i32) / 2;
                icon(s, glyph, tile.x + inset, tile.y + inset, size, ink);
                let lines = ACTION.line_count(text, p.room) as i32;
                for (i, text) in ACTION.wrap(text, p.room).enumerate() {
                    let at = line(12, 1500, mid(150 * lines) + 150 * i as i32);
                    label(s, tile.x + 43, at, end, text, 12, ink);
                }
            }
            _ => {}
        }
        if self.keyed(self.pop_focus() == Some(Control::Call(c))) {
            let out = if matches!(p.row, Row::Pick(..)) { 1 } else { 2 };
            self.rail_ring(s, r, 10, out, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::dock::tests::call;
    use super::*;

    fn stage(w: u32, h: u32) -> ChatScene {
        let mut scene = call(w, h);
        scene.media_action(Media);
        scene
    }
    fn open(scene: &mut ChatScene, menu: Menu) -> Laid {
        scene.shell.pop.open(menu, false);
        scene.pop_layout().unwrap()
    }
    fn key(scene: &mut ChatScene, key: Key) {
        scene.event(Event::Key(key), 0);
    }
    fn chosen(scene: &ChatScene, index: u8) -> u8 {
        scene.voice.as_ref().unwrap().choice(index)
    }
    const fn menu(m: Menu) -> Control {
        Control::Call(Call::Menu(m))
    }
    const fn row(id: u8) -> Control {
        Control::Call(Call::Pick(id))
    }

    #[test]
    fn panels_hang_over_their_group_and_more_over_the_bar() {
        let mut s = stage(1600, 900);
        for (m, wide) in [(Menu::Mic, 300), (Menu::Camera, 256), (Menu::Screen, 256)] {
            let l = open(&mut s, m);
            let v = s.voice.as_ref().unwrap();
            let (bar, pills, _) = s.bar_layout(v, s.stage_rect());
            let at = bar.iter().position(|b| b.0 == menu(m)).unwrap();
            // The button and its caret, whose middle the panel has.
            let (from, to) = (bar[at - 1].1.x, bar[at].1.x + bar[at].1.width as i32);
            assert_eq!(l.panel.width, wide);
            assert_eq!(
                l.panel.x + wide as i32 / 2,
                (from + to).div_euclid(2),
                "{m:?}"
            );
            assert_eq!(l.panel.y + l.panel.height as i32, pills[0].y - 8);
        }
        for (w, side) in [(860, 12), (400, 8), (320, 8)] {
            let mut s = stage(w, 800);
            let l = open(&mut s, Menu::More);
            let r = s.stage_rect();
            let (_, pills, _) = s.bar_layout(s.voice.as_ref().unwrap(), r);
            assert_eq!(l.panel.x, r.x + side);
            assert_eq!(l.panel.width, r.width - 2 * side as u32);
            assert_eq!(l.panel.y + l.panel.height as i32, pills[0].y - 10);
        }
        // Over the dock, as wide as the rail inside its edge.
        let mut s = call(1280, 800);
        let l = open(&mut s, Menu::Mic);
        let (d, rail) = (s.dock_rect(), s.geometry.rail);
        assert_eq!((l.panel.x, l.panel.width), (rail.x, rail.width - 1));
        assert_eq!(l.panel.y + l.panel.height as i32, d.y + 7);
    }

    #[test]
    fn rows_are_as_tall_as_the_webs() {
        let mut s = stage(1600, 900);
        let l = open(&mut s, Menu::Camera);
        // 4 + 49.1 + 29.6 + 3 * 36.8 + 9 + 36.8 + 4.
        assert_eq!(l.panel.height, 243);
        let tall: Vec<_> = l.rows.iter().map(|p| p.tall).collect();
        assert_eq!(tall, [491, 296, 368, 368, 368, 90, 368]);
        let l = open(&mut s, Menu::Mic);
        let picks = l.rows.iter().filter(|p| matches!(p.row, Row::Pick(..)));
        assert!(picks.map(|p| p.tall).eq([340; 11]));
        // The rule after a sentence: its margin is within the sentence's.
        let rules = l.rows.iter().filter(|p| matches!(p.row, Row::Sep));
        assert!(rules.map(|p| p.tall).eq([50, 50]));
        s.shell.coarse = true;
        let l = open(&mut s, Menu::Mic);
        let press = l.rows.iter().filter(|p| p.row.call().is_some());
        assert!(press.map(|p| p.rect.height).eq([44; 12]));
    }

    #[test]
    fn actions_stand_two_to_a_line_and_wrap_their_words() {
        let mut s = stage(680, 680);
        let l = open(&mut s, Menu::More);
        let cells: Vec<_> = l.rows.iter().skip(1).map(|p| p.rect).collect();
        assert!(cells.iter().all(|r| r.height == 52), "{cells:?}");
        assert_eq!(cells[0].x, l.panel.x + 9);
        assert_eq!(cells[1].x - cells[0].x - cells[0].width as i32, 4);
        assert_eq!(
            cells[1].x + cells[1].width as i32,
            l.panel.x + l.panel.width as i32 - 9
        );
        assert_eq!(cells[0].y, cells[1].y);
        assert_eq!(cells[2].y, cells[0].y + 56);
        // Words too long for their cell make both cells of the line taller.
        let long = "Vier lange Wörter untereinander";
        let rows = [
            Row::Action(1, "expand", long, false),
            Row::Action(2, "mic", "Mikrofon", false),
        ];
        let (at, tall) = stack(&rows, Menu::More, 286, 6, false);
        let lines = ACTION.line_count(long, action_room(141, 6)) as i32;
        assert!(lines > 2);
        assert_eq!(
            (at[0][3], at[1][3], tall),
            (120 + 150 * lines, at[0][3], at[0][3])
        );
    }

    #[test]
    fn a_panel_keeps_to_the_webs_height_and_scrolls_inside_it() {
        // The microphone's leaves 200 px of the window, 280 for a finger in
        // the dock; More takes 440 at most and leaves 148.
        let mut s = stage(1600, 420);
        assert_eq!(open(&mut s, Menu::Mic).panel.height, 220);
        let mut s = stage(680, 300);
        assert_eq!(open(&mut s, Menu::More).panel.height, 152);
        let mut s = call(1280, 600);
        s.shell.coarse = true;
        s.relayout();
        let l = open(&mut s, Menu::Mic);
        assert_eq!(l.panel.height, 320);
        // A finger, which has no scrollbar, moves the rows.
        assert!(l.bar.is_none());
        s.event(Event::Move(l.panel.x + 60, l.panel.y + 200), 0);
        s.event(Event::Scroll(90), 0);
        assert_eq!(s.shell.pop.scroll, 90);

        // A mouse has the scrollbar: its thumb and a page at a time.
        let mut s = stage(1600, 420);
        let l = open(&mut s, Menu::Mic);
        let bar = l.bar.unwrap();
        assert_eq!(l.rows[0].rect.width, 300 - 8 - 8);
        let (x, y) = (bar.thumb().x + 4, bar.thumb().y + 4);
        for e in [
            Event::Move(x, y),
            Event::Down,
            Event::Move(x - 400, y + 900),
            Event::Up,
        ] {
            s.event(e, 0);
        }
        assert_eq!(s.shell.pop.scroll, l.most);
        assert_eq!(s.shell.pop.menu, Some(Menu::Mic));
        s.event(Event::Move(x, l.view.y + 2), 0);
        s.event(Event::Down, 0);
        s.event(Event::Up, 0);
        assert_eq!(
            s.shell.pop.scroll,
            (l.most - l.view.height as i32 * 7 / 8).max(0)
        );
    }

    #[test]
    fn the_keyboard_goes_through_the_panel_and_back_to_its_caret() {
        // The same in the bar and in the dock.
        for mut s in [stage(1600, 420), call(1280, 420)] {
            s.call_action(Call::Pick(0));
            open(&mut s, Menu::Mic);
            // Tab does not come in; an arrow does, at the choice in force.
            let out = s.pop_focus();
            s.event(Event::Tab { reverse: false }, 0);
            assert_eq!(s.pop_focus(), out);
            key(&mut s, Key::Down);
            assert_eq!((s.pop_focus(), chosen(&s, 3)), (Some(row(0)), 0));
            // An arrow puts the next choice into force, round the ends too.
            key(&mut s, Key::Up);
            assert_eq!((s.pop_focus(), chosen(&s, 3)), (Some(row(5)), 5));
            key(&mut s, Key::Down);
            key(&mut s, Key::Down);
            assert_eq!((s.pop_focus(), chosen(&s, 3)), (Some(row(1)), 1));
            // The last row is the way to the settings, which comes into sight
            // for a reader. An arrow does nothing there.
            assert!(s.focus_pop(Call::Footer));
            key(&mut s, Key::Down);
            assert_eq!(s.pop_focus(), Some(Control::Call(Call::Footer)));
            let l = s.pop_layout().unwrap();
            let last = l.rows.last().unwrap().rect;
            assert!(last.y + last.height as i32 <= l.view.y + l.view.height as i32);
            key(&mut s, Key::Escape);
            assert_eq!(s.shell.pop.menu, None);
            assert_eq!(s.pop_focus(), Some(menu(Menu::Mic)));
        }
    }

    #[test]
    fn the_microphones_words_are_the_webs() {
        let mut s = stage(1600, 900);
        let words = |s: &mut ChatScene, quality: u8| {
            s.call_action(Call::Pick(quality));
            let v = s.voice.as_ref().unwrap();
            let rows = s.menu_rows(v, Menu::Mic);
            let hint = rows.iter().find_map(|r| match r {
                Row::Hint(text) => Some(text.clone()),
                _ => None,
            });
            let detail = rows.into_iter().find_map(|r| match r {
                Row::Pick(id, _, detail, _) if id == quality => Some(detail),
                _ => None,
            });
            (detail.unwrap(), hint.unwrap())
        };
        let (detail, hint) = words(&mut s, 0);
        assert_eq!(detail, opus_ceiling());
        assert_eq!(hint, opus_hint(0));
        let (detail, hint) = words(&mut s, 4);
        assert_eq!(detail, "128 kb/s");
        assert_eq!(hint, web!("voice.profile.premiumHint"));
    }

    #[test]
    fn a_panel_rises_in_and_then_asks_for_no_more_frames() {
        use stellarr_ui::motion::Reduce;
        for (w, m) in [(1600, Menu::Mic), (680, Menu::More)] {
            let mut scene = stage(w, 800);
            let l = open(&mut scene, m);
            let mut s = Surface::new(w, 800);
            let mut at = |now, reduce| {
                s.clear(CANVAS);
                s.frame(now, reduce);
                scene.paint_pop(&mut s);
                let (x, y) = (l.panel.x as usize + 40, l.panel.y as usize + 2);
                let i = 4 * (y * w as usize + x);
                (s.pixels()[i..i + 3].to_vec(), s.next_frame())
            };
            let (first, next) = at(1000, Reduce::Off);
            let (last, end) = at(1200, Reduce::Off);
            assert_ne!(first, last, "{m:?}");
            assert!(next.is_some() && end.is_none(), "{m:?} {next:?} {end:?}");
        }
    }
}
