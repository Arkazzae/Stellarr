//! Shared transcript metrics and scene-scoped colours, rebuilt only on change.
use super::*;
use crate::controls::{Button, Look, Place, State};
mod access;
mod board;
use std::sync::Arc;
use stellarr_client::chat_ops::appearance::Custom;
use stellarr_client::chat_ops::appearance::color::{mixed, neutral};
use stellarr_client::chat_ops::appearance::{Change, Theme};
mod presets;
use presets::PRESETS;
mod tones;
pub(crate) use tones::Tones;
mod encryption;
mod notifications;
pub use notifications::{PopupAsk, Popups};
mod pages;
mod pane;
mod profile;
mod question;
pub(crate) mod rows;
mod security;
mod switches;
mod voice;
use pages::{Link, Page};
use pane::Target;
pub use switches::describe_app;
pub(crate) use voice::{modifier_alone, refusal};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Type {
    pub size: u32,
    pub leading: u32,
    /// `.msg-entry`'s padding under a message.
    pub pad: u32,
    /// `--msg-pad-y`: a block's padding above and below it.
    pub block: u32,
    /// `--msg-line-gap`: between the head and each message of a block.
    pub gap: u32,
    /// A window at most 767 px wide, where the web's phone rules hold.
    pub narrow: bool,
}
impl Default for Type {
    fn default() -> Self {
        Self::from(Theme::default())
    }
}
impl From<Theme> for Type {
    fn from(t: Theme) -> Self {
        // 14 and 16 stand for the web's 13.5 and 16.5 px, see [Type::face].
        let size = (15 + t.size.clamp(-1, 1)) as u32;
        Self {
            size,
            leading: (size * if t.compact { 145 } else { 160 } + 50) / 100,
            pad: 2,
            block: if t.compact { 4 } else { 9 },
            gap: if t.compact { 0 } else { 2 },
            narrow: false,
        }
    }
}
impl Type {
    /// `--msg-size` in px and the share of it a line takes, as the web has
    /// them, before either is rounded to what is drawn.
    pub fn measure(self) -> (f64, f64) {
        let size = f64::from(self.size) + (f64::from(self.size) - 15.) / 2.;
        (size, if self.block == 4 { 1.45 } else { 1.6 })
    }
    /// The web's `--msg-size` at weight 400: 13.5, 15 and 16.5 px.
    pub fn face(self) -> stellarr_ui::text::Face {
        let face = |size| stellarr_ui::text::Face::new(size, 400);
        match self.size {
            14 => face(13).and_a_half(),
            16 => face(16).and_a_half(),
            size => face(size),
        }
    }
    /// How far below the top of its line a message's text is drawn, as
    /// Chrome sets it in the line. The half sizes measure a pixel taller
    /// there than the size they are drawn on the baseline of.
    pub fn text(self) -> i32 {
        let leading = self.leading as i32;
        match self.size {
            14 => (leading - 18) / 2,
            16 => (leading - 21) / 2 + 1,
            size => stellarr_ui::text::centred_in(size, 100 * self.leading, self.leading),
        }
    }
}
/// The width of a pane's secondary button, the web's `size="sm"`.
fn sheet_button(label: &str) -> u32 {
    Place::Sheet.width(&Button::new(Look::Plain, label).small())
}
fn color(n: u32) -> Color {
    rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)
}
fn mix(a: Color, b: Color, p: u32) -> Color {
    let f = |x: u8, y: u8| ((x as u32 * (100 - p) + y as u32 * p + 50) / 100) as u8;
    rgb(f(a.r, b.r), f(a.g, b.g), f(a.b, b.b))
}
fn luminance(c: Color) -> f32 {
    let f = |x: u8| {
        let v = f32::from(x) / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
}
fn contrast(a: Color, b: Color) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}
/// `a` and `b` mixed as the browser does, `share` out of 100 of `a`.
pub(crate) fn blend(a: Color, share: u8, b: Color) -> Color {
    let pack = |c: Color| u32::from_be_bytes([0, c.r, c.g, c.b]);
    color(mixed(pack(a), share, pack(b)))
}
/// The web's `readableTextOn`: black or white, whichever stands out more.
fn readable(on: Color) -> Color {
    let black = rgb(0, 0, 0);
    if contrast(on, black) >= contrast(on, WHITE) {
        black
    } else {
        WHITE
    }
}
/// The sixteen roles as `styles/themes/recipe.css` derives them. An accent
/// or a palette of a person's own can leave the lettering unreadable there;
/// only then is it drawn towards black or white until it reads.
fn palette(theme: Theme, light: bool) -> [Color; 16] {
    let p = &PRESETS[theme.preset];
    let custom = theme.selected();
    let ramp = custom.map(|c| c.ramp(light));
    let mut base = if light { p.light } else { p.dark };
    if let Some(r) = ramp {
        base.copy_from_slice(&r[..9]);
    }
    let [
        room,
        panel,
        field,
        mut line,
        mut ink,
        mut body,
        mut dim,
        over,
        canvas,
    ] = base.map(color);
    let black = rgb(0, 0, 0);
    // What the lettering leans on: `--palette-on-background` under colours
    // of one's own, which may be pale under the dark scheme too.
    let target = match (light, custom) {
        (true, _) => black,
        (false, None) => WHITE,
        (false, Some(_)) => readable(room),
    };
    if theme.high {
        let hue = custom.map_or(p.hue, |c| c.hue());
        let grey = |l, ch| color(neutral(hue, l, ch));
        (ink, body, dim, line) = match (light, custom) {
            (true, _) => (grey(140, 0), grey(300, 12), grey(360, 14), grey(660, 14)),
            (false, None) => (WHITE, grey(900, 6), grey(855, 8), grey(480, 18)),
            (false, Some(_)) => (
                target,
                blend(target, 90, room),
                blend(target, 85, room),
                blend(target, 44, room),
            ),
        };
    }
    let raw = color(
        theme
            .accent
            .unwrap_or_else(|| custom.map_or(p.accent, |c| c.accent)),
    );
    let chosen = custom.is_some() || theme.accent.is_some();
    let accent = if light { blend(raw, 76, black) } else { raw };
    let on = if light && (!chosen || contrast(accent, WHITE) >= 4.5) {
        WHITE
    } else {
        readable(accent)
    };
    let soft = mix(room, raw, if light { 12 } else { 14 });
    let text = |c| {
        let least = match (chosen, theme.high) {
            (false, _) => return c,
            (true, false) => 4.5,
            (true, true) => 7.,
        };
        let reads = |t| {
            [room, panel, field, over, soft]
                .iter()
                .all(|bg| contrast(t, *bg) >= least)
        };
        (0..20)
            .map(|i| mix(c, target, 5 * i))
            .find(|t| reads(*t))
            .unwrap_or(target)
    };
    // The shares of the accent's, the success's and the danger's lettering.
    let [spoken, live, danger] = match (light, custom, theme.high) {
        (true, _, false) => [56, 72, 72],
        (true, _, true) => [48, 58, 62],
        (false, None, false) => [38, 64, 58],
        (false, None, true) => [22, 30, 32],
        (false, Some(_), false) => [55, 72, 72],
        (false, Some(_), true) => [30, 40, 40],
    };
    let success = color(ramp.map_or(p.success, |r| r[9]));
    let refusal = color(ramp.map_or(p.danger, |r| r[10]));
    [
        room,
        panel,
        field,
        line,
        text(ink),
        text(body),
        text(dim),
        accent,
        text(blend(raw, spoken, target)),
        text(blend(success, live, target)),
        over,
        soft,
        text(blend(refusal, danger, target)),
        canvas,
        on,
        target,
    ]
}
/// The default theme in its dark scheme.
pub(crate) fn first() -> &'static ([Color; 16], Tones) {
    static FIRST: std::sync::OnceLock<([Color; 16], Tones)> = std::sync::OnceLock::new();
    let theme = Theme::default;
    FIRST.get_or_init(|| (palette(theme(), false), Tones::of(&theme(), false)))
}
#[derive(Default)]
pub(super) struct Appearance {
    pub open: bool,
    pub colors: [Color; 16],
    pub tones: Tones,
    pub style: Type,
    current: Theme,
    board: board::Board,
    saved: Theme,
    deferred: Option<Theme>,
    system_light: bool,
    collapsed: bool,
    page: Page,
    nav_scroll: i32,
    focus: Option<Target>,
    pressed: Option<Target>,
    scroll: i32,
    hex: String,
    reset: bool,
    error: Option<&'static str>,
    profile: profile::Profile,
    switches: switches::Switches,
    popups: notifications::System,
    encryption: encryption::Encryption,
    voice: voice::Voice,
}
impl Appearance {
    pub fn initial() -> Self {
        let &(colors, tones) = first();
        Self {
            colors,
            tones,
            ..Self::default()
        }
    }
    pub fn light(&self) -> bool {
        if self.current.system {
            self.system_light
        } else {
            self.current.light
        }
    }
    pub fn cursor(&self) -> Cursor {
        if matches!(
            self.focus,
            Some(Target::Hex | Target::Role(_) | Target::Css | Target::Name | Target::Field(_))
        ) {
            Cursor::Text
        } else {
            Cursor::Pointer
        }
    }
    fn dirty(&self) -> bool {
        self.reset
            || self.board.invalid()
            || self.board.preview.is_some()
            || self.current != self.saved
    }
}
impl ChatScene {
    fn apply_theme(&mut self, theme: Theme) {
        let a = &mut self.appearance;
        a.current = theme.clone();
        a.colors = palette(theme.clone(), a.light());
        a.tones = Tones::of(&theme, a.light());
        let style = Type {
            narrow: a.style.narrow,
            ..Type::from(theme)
        };
        if style != a.style {
            a.style = style;
            for room in &mut self.rooms {
                let heights: Vec<_> = room
                    .messages
                    .iter()
                    .map(|m| m.height(self.geometry.column(), style))
                    .collect();
                room.timeline
                    .reflow(&heights, self.geometry.viewport.height);
            }
        }
    }
    pub fn system_scheme(&mut self, light: bool) {
        self.appearance.system_light = light;
        if self.appearance.current.system {
            self.apply_theme(self.appearance.current.clone())
        }
    }
    pub(super) fn receive_theme(&mut self, theme: Option<Theme>) {
        let Some(theme) = theme else {
            self.appearance.error = Some(tr!(
                "Nie pobrano wyglądu",
                "Could not load appearance",
                "Darstellung nicht geladen"
            ));
            return;
        };
        if self.appearance.open && (self.appearance.dirty() || self.appearance.hex.len() != 6) {
            self.appearance.deferred = Some(theme);
            return;
        }
        let a = &mut self.appearance;
        if let Some((custom, wall)) = a.board.awaiting.take()
            && theme.selected() == Some(custom.as_ref())
        {
            a.board.local = Some((custom, wall));
        }
        a.board.sync(&theme);
        self.appearance.deferred = None;
        self.appearance.saved = theme.clone();
        self.apply_theme(theme);
        self.sync_hex();
    }
    fn revert_preview(&mut self) {
        if let Some(latest) = self.appearance.deferred.take() {
            self.appearance.saved = latest
        }
        self.apply_theme(self.appearance.saved.clone());
    }
    fn sync_hex(&mut self) {
        let t = self.appearance.current.clone();
        self.appearance.hex = format!(
            "{:06x}",
            t.accent
                .unwrap_or_else(|| t.selected().map_or(PRESETS[t.preset].accent, |c| c.accent))
        );
    }
    /// The gear beside the account opens the pane the web opens: the
    /// profile, or the appearance where there is no account.
    pub(super) fn open_user_settings(&mut self) {
        self.open_settings(None)
    }
    fn open_settings(&mut self, page: Option<Page>) {
        let live = self.live.is_some();
        let a = &mut self.appearance;
        a.board.cancel();
        a.open = true;
        a.page = page.unwrap_or(if live {
            Page::Account
        } else {
            Page::Appearance
        });
        a.profile.open(&self.shell.me_id);
        a.switches.open();
        a.voice.stage = false;
        a.popups.open();
        a.encryption.open();
        // The sheet covers the composer, so its grid does not wait underneath.
        self.emoji.close();
        let a = &mut self.appearance;
        a.nav_scroll = 0;
        a.scroll = 0;
        a.focus = None;
        a.pressed = None;
        a.reset = false;
        a.error = None;
        self.sync_hex();
        self.load_profile();
        // A narrow strip starts scrolled to the selected tab.
        let l = self.settings_layout();
        if let Some(tab) = l
            .items
            .iter()
            .find(|i| i.target == Target::Nav(self.appearance.page))
        {
            self.appearance.nav_scroll = l.reveal(tab.rect);
        }
        self.entered_page();
    }
    /// Closing cancels an unsaved appearance preview, as Escape always has.
    pub(super) fn close_settings(&mut self) {
        self.close_bio_emoji();
        self.appearance.board.cancel();
        self.appearance.profile.close();
        self.encryption_left();
        self.appearance.open = false;
        self.revert_preview();
    }
    fn activate_setting(&mut self, target: Target) {
        use Target::*;
        let mut t = self.appearance.current.clone();
        let a = &mut self.appearance;
        if a.board.loading() && !matches!(target, Close) {
            return;
        }
        if a.board.invalid()
            && !matches!(
                target,
                Close | Reset | Apply | Undo | Css | Role(_) | Name | Rail | Nav(_)
            )
        {
            a.error = Some(tr!(
                "Dokończ lub cofnij zmianę",
                "Finish or undo your edit",
                "Änderung abschließen"
            ));
            return;
        }
        // Typed profile changes hold the sheet, as the web's save bar does,
        // until they are saved or put back.
        let leaving =
            matches!(target, Close | Logout | Launch(_)) || matches!(target, Nav(p) if p != a.page);
        if leaving && a.profile.dirty() {
            a.profile.blocked = true;
            return;
        }
        if leaving && (self.security_dirty() || self.encryption_dirty()) {
            return;
        }
        let a = &mut self.appearance;
        match target {
            Field(_) => return,
            Format(_) | Target::Picture(_) | Unpicture(_) | Revert | Commit | Reload => {
                self.profile_action(target);
                return;
            }
            Switch(_) | Giphy | Startup | Unblock(_) | Shortcut(_) => {
                a.error = None;
                self.switch_action(target);
                return;
            }
            Voice(knob) => {
                a.error = None;
                self.voice_action(knob);
                return;
            }
            Cell(_) | Fact(_) | Sound | TestPopup => {
                a.error = None;
                self.notification_action(target);
                return;
            }
            Slot(Page::Encryption, id) => {
                self.encryption_action(id);
                return;
            }
            Slot(Page::Notifications, id) => {
                a.error = None;
                self.notification_slot(id);
                return;
            }
            Slot(page, id) => {
                self.security_action(page, id);
                return;
            }
            Import => {
                self.action = Some(Action::ImportTheme);
                return;
            }
            Export => {
                self.action = Some(Action::ExportTheme);
                return;
            }
            Own => {
                t.own = true;
                t.preset = 0;
                t.accent = None;
                a.board.sync(&t);
            }
            // A ready palette is changed as a copy, which becomes one's own.
            Edit if !t.own => {
                self.ask_to_replace(question::Replacement::Copy(t.preset));
                return;
            }
            Edit => {
                a.board.open = !a.board.open;
                a.board.sync(&t);
                self.apply_theme(t);
                self.sync_hex();
                self.scroll_to_board();
                return;
            }
            Apply => {
                let Some(c) = t
                    .selected()
                    .and_then(|c| c.from_declarations(&a.board.css.body))
                else {
                    a.error = Some(tr!(
                        "Sprawdź kolory i składnię CSS",
                        "Check colors and CSS syntax",
                        "CSS und Farben prüfen"
                    ));
                    return;
                };
                t.custom = Some(c.into());
                t.accent = None;
                t.system = false;
                t.light = false;
                a.board.sync(&t);
            }
            Undo => {
                a.board.sync(&t);
            }
            Name | Role(_) | Css => return,
            Nav(page) if a.page == page => return,
            // An unsaved preview keeps the pane until it is saved, or until
            // Escape throws it away together with the sheet.
            Nav(_) | Logout | Launch(_) if a.dirty() || a.hex.len() != 6 => {
                a.error = Some(tr!(
                    "Najpierw zapisz albo naciśnij Esc",
                    "Save first or press Escape",
                    "Erst speichern oder Esc drücken"
                ));
                return;
            }
            Launch(link) => {
                a.error = None;
                self.open_link(link);
                return;
            }
            Nav(page) => {
                a.board.cancel();
                a.page = page;
                a.focus = Some(target);
                a.pressed = None;
                a.scroll = 0;
                a.error = None;
                self.entered_page();
                return;
            }
            Close => {
                self.close_settings();
                return;
            }
            Logout => {
                self.close_settings();
                self.action = Some(Action::Logout);
                return;
            }
            Language(i) => {
                self.pick_locale(language::Locale::ALL[i]);
                return;
            }
            Rail => {
                self.appearance.collapsed = !self.appearance.collapsed;
                return;
            }
            Save => {
                if self.appearance.hex.len() != 6 {
                    self.appearance.error = Some(tr!(
                        "Wpisz 6 cyfr szesnastkowych",
                        "Enter six hex digits",
                        "Sechs Hex-Ziffern eingeben"
                    ));
                    return;
                }
                self.appearance.open = false;
                if let (Some(wall), Some(custom)) =
                    (self.appearance.board.preview.take(), t.custom.clone())
                {
                    if self.live.is_some() && self.appearance.dirty() {
                        self.appearance.board.awaiting = Some((custom, wall));
                    } else {
                        self.appearance.board.local = Some((custom, wall));
                    }
                }
                if self.appearance.dirty() && self.live.is_some() {
                    let change = Change {
                        before: self.appearance.saved.clone(),
                        after: t,
                        reset: self.appearance.reset,
                    };
                    self.revert_preview();
                    self.save_theme(change);
                } else if self.appearance.deferred.is_some() {
                    self.revert_preview();
                } else {
                    self.appearance.saved = t;
                }
                return;
            }
            Preset(i) => {
                a.board.cancel();
                t.own = false;
                t.preset = i;
                t.accent = None
            }
            Scheme(i) => {
                t.system = i == 2;
                t.light = i == 1
            }
            Contrast => t.high = !t.high,
            Shade(delta) => {
                t.wallpaper.shade = t.wallpaper.shade.saturating_add_signed(delta).min(100)
            }
            Blur(delta) => t.wallpaper.blur = t.wallpaper.blur.saturating_add_signed(delta).min(24),
            Size(i) => t.size = i,
            Density(compact) => t.compact = compact,
            Reset => {
                self.appearance.board.cancel();
                self.appearance.reset = true;
                t = Theme {
                    custom: t.custom,
                    ..Default::default()
                }
            }
            Hex => return,
        }
        self.appearance.error = None;
        self.apply_theme(t);
        self.sync_hex();
    }
    pub(super) fn appearance_event(&mut self, e: Event) {
        if self.question_event(&e) {
            return;
        }
        if self.appearance.board.loading()
            && !matches!(
                e,
                Event::Key(Key::Escape) | Event::Move(..) | Event::Up | Event::Down
            )
        {
            return;
        }
        if self.appearance.board.pending
            && matches!(self.appearance.focus, Some(Target::Role(_) | Target::Hex))
            && matches!(
                e,
                Event::Text(_) | Event::Key(Key::Delete | Key::Backspace | Key::SelectAll)
            )
        {
            self.appearance.error = Some(tr!(
                "Zastosuj lub cofnij CSS",
                "Apply or undo CSS",
                "CSS anwenden oder verwerfen"
            ));
            return;
        }
        if matches!(e, Event::Move(..)) {
            self.settings_follow_up();
        }
        if self.bio_emoji_event(&e)
            || self.board_key(&e)
            || self.profile_key(&e)
            || self.security_key(&e)
            || self.encryption_key(&e)
        {
            return;
        }
        let layout = self.settings_layout();
        let items = &layout.items;
        let hit = |pos: Option<(i32, i32)>| {
            pos.and_then(|(x, y)| {
                items
                    .iter()
                    .find(|it| it.rect.contains(x, y) && layout.clip(it).contains(x, y))
                    .map(|it| it.target)
            })
        };
        let a = &mut self.appearance;
        let mut activate = None;
        match e {
            Event::Move(x, y) => self.pointer = Some((x, y)),
            Event::Blur | Event::Leave => {
                self.pointer = None;
                a.pressed = None
            }
            Event::Down => {
                a.pressed = hit(self.pointer);
                a.focus = a.pressed;
                if let Some(target @ (Target::Css | Target::Name)) = a.focus
                    && let Some(item) = items.iter().find(|it| it.target == target)
                    && let Some((x, y)) = self.pointer
                {
                    let draft = if target == Target::Name {
                        &mut a.board.name
                    } else {
                        &mut a.board.css
                    };
                    draft.point_draft(item.input(), x, y);
                }
                if let Some(Target::Field(_)) = a.focus
                    && let Some(item) = items.iter().find(|it| Some(it.target) == a.focus)
                    && let Some((x, y)) = self.pointer
                {
                    self.point_field(item, x, y);
                }
            }
            Event::Up => activate = a.pressed.take().filter(|v| Some(*v) == hit(self.pointer)),
            Event::Key(Key::Escape) => activate = Some(Target::Close),
            Event::Key(Key::Submit) if a.focus == Some(Target::Css) => {
                activate = Some(Target::Apply)
            }
            Event::Key(Key::Enter) => activate = a.focus,
            Event::Scroll(delta) => {
                if self.pointer.is_some_and(|(x, y)| layout.nav.contains(x, y)) {
                    a.nav_scroll = i64::from(layout.nav_offset)
                        .saturating_add(delta)
                        .clamp(0, layout.nav_max as i64) as i32;
                    a.pressed = None;
                    return;
                }
                a.scroll = (i64::from(layout.offset).saturating_add(delta))
                    .clamp(0, layout.max as i64) as i32;
                a.pressed = None
            }
            Event::Tab { .. } | Event::Key(Key::Up | Key::Down | Key::Left | Key::Right) => {
                let prev = matches!(
                    e,
                    Event::Tab { reverse: true } | Event::Key(Key::Left | Key::Up)
                );
                let n = items.len();
                let i = items
                    .iter()
                    .position(|it| Some(it.target) == a.focus)
                    .map_or(if prev { n - 1 } else { 0 }, |i| {
                        if prev { (i + n - 1) % n } else { (i + 1) % n }
                    });
                let item = &items[i];
                a.focus = Some(item.target);
                if matches!(item.target, Target::Nav(_)) {
                    a.nav_scroll = layout.reveal(item.rect);
                }
                if item.scrolling {
                    a.scroll = layout.bring(item.rect)
                }
            }
            Event::Text(_) | Event::Key(Key::Backspace | Key::Delete | Key::SelectAll)
                if a.focus == Some(Target::Hex) =>
            {
                if let Event::Text(value) = e {
                    let s = value.trim().trim_start_matches('#');
                    if s.len() > 6 || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
                        return;
                    }
                    if a.hex.len() == 6 || s.len() == 6 {
                        a.hex.clear()
                    }
                    if a.hex.len() + s.len() <= 6 {
                        a.hex.push_str(s)
                    }
                } else if matches!(e, Event::Key(Key::Backspace)) {
                    a.hex.pop();
                } else {
                    a.hex.clear()
                }
                if a.hex.len() == 6
                    && let Ok(value) = u32::from_str_radix(&a.hex, 16)
                {
                    a.error = None;
                    let mut t = a.current.clone();
                    t.accent = Some(value);
                    if t.own {
                        a.board.sync(&t);
                    }
                    self.apply_theme(t);
                }
            }
            _ => {}
        }
        if let Some(target) = activate {
            self.activate_setting(target)
        }
    }
}
impl ChatScene {
    #[cfg(test)]
    pub(crate) fn open_appearance(&mut self) {
        self.open_settings(Some(Page::Appearance))
    }
    #[cfg(test)]
    pub(crate) fn wallpaper_controls_preview(&mut self) {
        self.appearance.scroll = self.settings_layout().max.saturating_sub(42);
        self.appearance.current.wallpaper.shade = 25;
    }
    pub fn set_wallpaper(&mut self, wall: Option<stellarr_client::images::Wallpaper>) {
        self.images.wallpaper = wall;
    }
    pub(crate) fn wallpaper(&self, s: &mut Surface, area: Rect) {
        let a = &self.appearance;
        let local = a
            .board
            .local
            .as_ref()
            .filter(|(custom, _)| a.current.selected() == Some(custom.as_ref()))
            .map(|(_, wall)| wall);
        let Some(wall) = a
            .board
            .preview
            .as_ref()
            .or(local)
            .or(self.images.wallpaper.as_ref())
        else {
            return;
        };
        let theme = &self.appearance.current;
        if theme.high
            || theme.wallpaper.shade == 100
            || area.width == 0
            || area.height == 0
            || self
                .voice
                .as_ref()
                .is_some_and(|v| v.source() == Some(stellarr_client::voice::Source::Screen))
        {
            return;
        }
        let layer = theme.wallpaper.blur.div_ceil(4) as usize;
        let Some(f) = wall.layers().get(layer) else {
            return;
        };
        if f.width == 0 || f.height == 0 {
            return;
        }
        let scale = (area.width as f64 / f.width as f64).max(area.height as f64 / f.height as f64);
        let w = (f.width as f64 * scale).ceil() as u32;
        let h = (f.height as f64 * scale).ceil() as u32;
        let r = Rect::new(
            area.x - (w - area.width) as i32 / 2,
            area.y - (h - area.height) as i32 / 2,
            w,
            h,
        );
        let base = self.appearance.colors[0];
        // Layer the shade over a translucent reading surface, like the web view.
        let alpha = 168 + (87 * u32::from(theme.wallpaper.shade) / 100) as u8;
        s.with_clip(area, |s| {
            let picture = stellarr_ui::paint::Picture {
                id: crate::images::picture_id("wallpaper", (wall.serial(), layer)),
                version: wall.serial(),
                width: f.width,
                height: f.height,
                rgba: &f.rgba,
            };
            if s.kept_bitmap(r, picture, false) {
                s.fill(area, Color::rgba(base.r, base.g, base.b, alpha))
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::chat_ops::{
        Op, ResultView,
        admin::{Account, Panel, Request},
    };
    /// Opens a pane and answers the account request the sheet sends.
    pub(super) fn open(c: &mut ChatScene, page: Option<Page>) {
        c.open_settings(page);
        if c.action == Some(Action::Chat(c.active, Op::Admin(Request::Account))) {
            c.take_action();
            let me = Account::fixture("me", "Piotr", "piotr", "", "");
            c.chat_result(c.active, ResultView::Admin(Panel::Account(me)));
        }
    }
    pub(super) fn scene(w: u32, h: u32) -> ChatScene {
        let mut chat = ChatScene::connected(
            w,
            h,
            "Fotografia".into(),
            "Piotr".into(),
            vec!["ogólny".into()],
        );
        chat.activate(Control::Admin);
        assert_eq!(chat.appearance.page, Page::Account);
        chat.close_settings();
        // The answer to the first request arrives after closing and is kept.
        assert!(chat.take_action().is_some());
        let me = Account::fixture("me", "Piotr", "piotr", "", "");
        chat.chat_result(0, ResultView::Admin(Panel::Account(me)));
        assert!(chat.appearance.profile.account.is_some());
        open(&mut chat, Some(Page::Appearance));
        chat
    }
    #[test]
    fn contrast_presets_and_arbitrary_accent() {
        for preset in 0..6 {
            for light in [false, true] {
                for high in [false, true] {
                    for accent in [0, 0xffffff, 0x808080].map(Some) {
                        let p = palette(
                            Theme {
                                preset,
                                accent,
                                high,
                                ..Default::default()
                            },
                            light,
                        );
                        for bg in [0, 1, 2, 10, 11] {
                            for fg in [4, 5, 6, 8, 9, 12] {
                                assert!(contrast(p[bg], p[fg]) >= 4.5, "{preset} {bg} {fg}")
                            }
                        }
                        assert!(contrast(p[7], p[14]) >= 4.5);
                    }
                }
            }
        }
    }
    #[test]
    fn cancel_or_save_custom_accent_and_type() {
        let mut c = scene(1280, 800);
        let rect = c
            .settings_layout()
            .items
            .into_iter()
            .find(|it| it.target == Target::Hex)
            .unwrap()
            .rect;
        for e in [
            Event::Move(rect.x + 4, rect.y + 4),
            Event::Down,
            Event::Up,
            Event::Text("#17AFA0".into()),
        ] {
            c.event(e, 0);
        }
        assert_eq!(c.appearance.current.accent, Some(0x17afa0));
        c.event(Event::Key(Key::Escape), 0);
        assert_eq!(c.appearance.current, Theme::default());
        assert!(c.take_action().is_none());
        open(&mut c, Some(Page::Appearance));
        c.activate_setting(Target::Preset(4));
        c.activate_setting(Target::Size(1));
        c.activate_setting(Target::Density(true));
        c.activate_setting(Target::Save);
        assert!(
            matches!(c.take_action(),Some(Action::Chat(0,Op::Appearance(Some(change)))) if change.after.preset==4&&change.after.compact&&change.after.size==1)
        );
    }
    #[test]
    fn delayed_load_does_not_replace_preview_and_cancel_restores_latest() {
        let mut c = scene(800, 600);
        c.activate_setting(Target::Preset(4));
        let theme = Theme {
            own: true,
            custom: Some(stellarr_client::chat_ops::appearance::Custom::fork(3).into()),
            ..Default::default()
        };
        c.receive_theme(Some(theme.clone()));
        assert_eq!(c.appearance.current.preset, 4);
        c.activate_setting(Target::Close);
        assert_eq!(c.appearance.current, theme);
        assert_eq!(c.appearance.colors[0], color(0x1b2838));
        assert_eq!(c.appearance.colors[6], color(0xc0c6ca));
    }
    #[test]
    fn import_is_a_preview_and_late_files_do_not_cross_dialogs() {
        let path = std::env::temp_dir().join(format!(
            "{}.stellarr-theme.json",
            stellarr_client::new_message_id()
        ));
        Theme {
            preset: 4,
            ..Default::default()
        }
        .export(&path)
        .unwrap();
        let mut c = scene(800, 600);
        for cancel in [true, false] {
            let (tx, rx) = std::sync::mpsc::channel();
            c.theme_file(path.clone(), false, move || tx.send(()).unwrap());
            rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
            if cancel {
                c.activate_setting(Target::Close);
                open(&mut c, Some(Page::Appearance));
                assert!(!c.receive_theme_file());
                assert_eq!(c.appearance.current, Theme::default());
            } else {
                assert!(c.receive_theme_file());
                assert_eq!(c.appearance.current.selected().unwrap().name, "Amethyst");
                assert!(c.take_action().is_none());
                c.activate_setting(Target::Close);
                assert_eq!(c.appearance.current, Theme::default());
            }
        }
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn edit_roles_apply_tokens_save_and_reset() {
        for (w, h) in [(320, 320), (320, 620), (1280, 800)] {
            let mut c = scene(w, h);
            c.activate_setting(Target::Edit);
            assert_eq!(c.appearance.focus, Some(Target::Name));
            c.event(Event::Key(Key::SelectAll), 0);
            c.event(Event::Text("Laguna".into()), 0);
            for _ in 0..3 {
                c.event(Event::Tab { reverse: false }, 0);
            }
            assert_eq!(c.appearance.focus, Some(Target::Role(2)));
            c.event(Event::Text("#124256".into()), 0);
            assert_eq!(c.appearance.colors[0], color(0x124256));
            for _ in 0..16 {
                c.event(Event::Tab { reverse: false }, 0);
            }
            assert_eq!(c.appearance.focus, Some(Target::Css));
            c.event(Event::Key(Key::SelectAll), 0);
            c.event(Event::Text(":root { --palette-danger: red; }".into()), 0);
            c.activate_setting(Target::Apply);
            c.activate_setting(Target::Save);
            assert!(c.appearance.open && c.take_action().is_none());
            c.event(Event::Key(Key::SelectAll), 0);
            c.event(
                Event::Text(":root { --palette-background-primary: #124; }".into()),
                0,
            );
            c.activate_setting(Target::Apply);
            assert_eq!(c.appearance.colors[0], color(0x112244));
            c.activate_setting(Target::Reset);
            assert!(!c.appearance.current.own);
            c.activate_setting(Target::Own);
            c.activate_setting(Target::Save);
            assert!(
                matches!(c.take_action(),Some(Action::Chat(_,Op::Appearance(Some(change)))) if change.reset&&change.after.selected().unwrap().name=="Laguna")
            );
        }
    }
    #[test]
    #[ignore = "paired synthetic CPU recording benchmark"]
    fn measure_appearance() {
        let mut scene = ChatScene::new(1280, 800, 1000);
        let mut surface = Surface::recorder(1280, 800);
        let custom = Theme {
            own: true,
            custom: Some(Custom::fork(3).into()),
            ..Default::default()
        };
        for i in 0..11 {
            let mut ns = [0; 2];
            for index in [i % 2, 1 - i % 2] {
                scene.receive_theme(Some(if index == 0 {
                    Theme::default()
                } else {
                    custom.clone()
                }));
                let start = std::time::Instant::now();
                for _ in 0..100 {
                    surface.reset();
                    scene.draw(&mut surface);
                    std::hint::black_box(surface.commands());
                }
                ns[index] = start.elapsed().as_nanos() / 100;
            }
            println!("preset/custom ns {ns:?}");
        }
    }
    #[test]
    fn live_scheme_changes_reflow_only_when_needed() {
        let mut c = ChatScene::new(1280, 800, 250);
        c.receive_theme(Some(Theme {
            system: true,
            size: 1,
            compact: true,
            ..Default::default()
        }));
        c.system_scheme(true);
        assert!(c.appearance.light());
        for (w, h) in [(320, 460), (1280, 800)] {
            c.resize(w, h);
            let mut s = Surface::new(w, h);
            c.draw(&mut s);
            c.scroll_and_draw(&mut s, -54);
            let mut full = Surface::new(w, h);
            c.draw(&mut full);
            assert!(s.pixels() == full.pixels());
            for (i, row) in c.room().messages.iter().enumerate() {
                assert_eq!(
                    row.height(c.geometry.column(), c.appearance.style),
                    c.room().timeline.height(i)
                )
            }
        }
    }
    fn navs(c: &ChatScene) -> Vec<Page> {
        c.settings_layout()
            .items
            .iter()
            .filter_map(|i| match i.target {
                Target::Nav(p) => Some(p),
                _ => None,
            })
            .collect()
    }
    #[test]
    fn settings_follow_the_web_groups_and_frames() {
        let order: Vec<_> = Page::GROUPS
            .iter()
            .flat_map(|g| g.1.iter().copied())
            .collect();
        assert_eq!(order.len(), 12);
        for (w, h, rail) in [
            (320, 700, 0),
            (680, 680, 0),
            (900, 700, 220),
            (1280, 800, 252),
        ] {
            let mut c = scene(w, h);
            assert_eq!(navs(&c), order);
            let l = c.settings_layout();
            assert_eq!(l.rail, rail);
            assert!(l.items.iter().any(|i| i.target == Target::Logout));
            match w {
                1280 => assert_eq!((l.dialog.width, l.dialog.height), (1120, 752)),
                900 => assert_eq!((l.dialog.width, l.dialog.height), (868, 668)),
                _ => assert_eq!(l.dialog, Rect::new(0, 0, w, h)),
            }
            for page in order.iter().copied() {
                c.activate_setting(Target::Nav(page));
                assert_eq!(c.appearance.page, page);
                let l = c.settings_layout();
                let tab = l
                    .items
                    .iter()
                    .find(|i| i.target == Target::Nav(page))
                    .unwrap();
                c.appearance.nav_scroll = l.reveal(tab.rect);
                let l = c.settings_layout();
                let tab = l
                    .items
                    .iter()
                    .find(|i| i.target == Target::Nav(page))
                    .unwrap();
                assert_eq!(
                    tab.rect.intersection(l.nav),
                    Some(tab.rect),
                    "{page:?} at {w}"
                );
                let mut s = Surface::recorder(w, h);
                c.draw(&mut s);
            }
            c.activate_setting(Target::Close);
            open(&mut c, Some(Page::Shortcuts));
            let l = c.settings_layout();
            let tab = l
                .items
                .iter()
                .find(|i| i.target == Target::Nav(Page::Shortcuts))
                .unwrap();
            assert_eq!(tab.rect.intersection(l.nav), Some(tab.rect));
        }
        let mut demo = ChatScene::new(1280, 800, 10);
        demo.open_settings(None);
        assert_eq!(navs(&demo), [Page::Appearance, Page::Language]);
        assert!(
            !demo
                .settings_layout()
                .items
                .iter()
                .any(|i| i.target == Target::Logout)
        );
    }
    #[test]
    fn unsaved_appearance_holds_navigation_and_logout_until_escape() {
        let mut c = scene(1280, 800);
        c.activate_setting(Target::Preset(4));
        for target in [Target::Nav(Page::Language), Target::Logout] {
            c.activate_setting(target);
            assert_eq!(c.appearance.page, Page::Appearance);
            assert!(c.appearance.open && c.appearance.error.is_some());
            assert!(c.take_action().is_none());
        }
        c.event(Event::Key(Key::Escape), 0);
        assert!(!c.appearance.open);
        assert_eq!(c.appearance.current, Theme::default());
        open(&mut c, Some(Page::Appearance));
        c.activate_setting(Target::Nav(Page::Language));
        assert_eq!(c.appearance.page, Page::Language);
        c.activate_setting(Target::Logout);
        assert!(!c.appearance.open);
        assert_eq!(c.take_action(), Some(Action::Logout));
    }
    #[test]
    fn language_pane_picks_by_pointer_and_keyboard() {
        let mut c = scene(680, 680);
        c.activate_setting(Target::Nav(Page::Language));
        let l = c.settings_layout();
        let row = l
            .items
            .iter()
            .find(|i| i.target == Target::Language(1))
            .unwrap()
            .rect;
        for e in [Event::Move(row.x + 30, row.y + 20), Event::Down, Event::Up] {
            c.event(e, 0);
        }
        assert_eq!(language::current(), language::Locale::En);
        assert!(matches!(
            c.take_action(),
            Some(Action::Language(language::Locale::En))
        ));
        c.appearance.focus = Some(Target::Language(1));
        c.event(Event::Key(Key::Down), 0);
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(language::current(), language::Locale::De);
        c.event(Event::Key(Key::Up), 0);
        c.event(Event::Key(Key::Up), 0);
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(language::current(), language::Locale::Pl);
    }
    #[test]
    fn launched_dialogs_sit_above_the_sheet() {
        let mut c = scene(1280, 800);
        c.activate_setting(Target::Nav(Page::Notifications));
        c.setting_request(2);
        assert!(c.tools.is_open() && c.appearance.open);
        assert!(matches!(c.take_action(), Some(Action::Chat(..))));
        c.chat_result(c.active, stellarr_client::chat_ops::ResultView::Error("x"));
        // The dialog takes the keys while it is open, and Escape returns.
        c.event(Event::Key(Key::Escape), 0);
        assert!(!c.tools.is_open() && c.appearance.open);
    }
    /// Writes the panes beside the web captures (320 × 700, 680 × 680, 1280 × 800).
    #[test]
    #[ignore = "writes synthetic settings previews to STELLARR_PREVIEW_DIR"]
    fn preview_settings() {
        use std::io::Write;
        let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
        for (w, h) in [(320, 700), (680, 680), (900, 700), (1280, 800)] {
            for page in Page::GROUPS.iter().flat_map(|g| g.1.iter().copied()) {
                let mut c = ChatScene::connected(
                    w,
                    h,
                    "Klub Nocny".into(),
                    "Ada Nowak".into(),
                    vec!["ogólny".into()],
                );
                c.open_settings(Some(page));
                c.take_action();
                let ada = Account::fixture(
                    "me",
                    "Ada Nowak",
                    "ada",
                    "on/jego",
                    "Lubię fotografię i nocne spacery.",
                )
                .with_preferences(&[
                    "allowDirectMessages",
                    "showPresence",
                    "callRingtone",
                    "messageSound",
                    "mentionsOnly",
                    "mentionPopups",
                    "joinLeaveSound",
                ]);
                c.chat_result(0, ResultView::Admin(Panel::Account(ada)));
                c.appearance.switches.startup = Some(true);
                c.social.list.blocked.push(stellarr_client::social::User {
                    id: "nils".into(),
                    username: "nils".into(),
                    display_name: "Nils".into(),
                    ..Default::default()
                });
                let mut shots = vec![(format!("{page:?}"), c.picture(w, h))];
                if matches!(page, Page::Voice | Page::Sounds | Page::Shortcuts) {
                    c.voice = Some(stellarr_client::voice::fixture());
                    shots.push((format!("{page:?}-call"), c.picture(w, h)));
                }
                if page == Page::Notifications {
                    // The rest of the pane: the sound, the system row and its test.
                    c.voice = Some(stellarr_client::voice::fixture());
                    c.appearance.scroll = 520;
                    shots.push(("notifications-end".into(), c.picture(w, h)));
                    c.set_popups(Popups::Missing);
                    c.appearance.scroll = 0;
                    shots.push(("notifications-missing".into(), c.picture(w, h)));
                    c.appearance.scroll = 520;
                    shots.push(("notifications-missing-end".into(), c.picture(w, h)));
                }
                if page == Page::Account {
                    c.appearance.focus = Some(Target::Field(2));
                    c.event(Event::Text(" Też góry.".into()), 0);
                    shots.push(("account-edit".into(), c.picture(w, h)));
                    c.event(Event::Key(Key::Escape), 0);
                    shots.push(("account-blocked".into(), c.picture(w, h)));
                    c.activate_setting(Target::Format(3));
                    shots.push(("account-emoji".into(), c.picture(w, h)));
                    c.event(Event::Key(Key::Escape), 0);
                    c.activate_setting(Target::Format(1));
                    c.activate_setting(Target::Format(4));
                    shots.push(("account-preview".into(), c.picture(w, h)));
                }
                for (name, s) in shots {
                    let path = dir.join(format!("settings-{name}-{w}.ppm").to_lowercase());
                    let mut out = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
                    write!(out, "P6\n{w} {h}\n255\n").unwrap();
                    for p in s.pixels().as_chunks::<4>().0 {
                        out.write_all(&p[..3]).unwrap()
                    }
                    out.flush().unwrap()
                }
            }
        }
    }
    impl ChatScene {
        fn picture(&self, w: u32, h: u32) -> Surface {
            let mut s = Surface::new(w, h);
            self.draw(&mut s);
            s
        }
    }
    #[test]
    #[ignore = "writes synthetic appearance previews to STELLARR_PREVIEW_DIR"]
    fn preview_appearance() {
        use std::io::Write;
        let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
        for (w, h, light, preset, settings) in [
            (320, 680, false, 1, true),
            (1280, 800, false, 1, true),
            (320, 680, true, 3, true),
            (1280, 800, false, 4, true),
            (1280, 800, true, 3, false),
            (320, 620, false, 5, false),
        ] {
            let mut c = if settings {
                scene(w, h)
            } else {
                ChatScene::new(w, h, 100)
            };
            c.receive_theme(Some(Theme {
                light,
                preset,
                ..Default::default()
            }));
            let mut s = Surface::new(w, h);
            c.draw(&mut s);
            if preset == 1 {
                c.activate_setting(Target::Edit);
                c.event(Event::Key(Key::SelectAll), 0);
                c.event(Event::Text("Laguna".into()), 0);
                for (i, color) in [
                    (2, "152f39"),
                    (3, "10232b"),
                    (4, "0b1c21"),
                    (5, "24434d"),
                    (6, "285460"),
                ] {
                    c.appearance.focus = Some(Target::Role(i));
                    c.event(Event::Text(color.into()), 0);
                }
                c.appearance.focus = Some(Target::Role(2));
                c.draw(&mut s);
            }
            let path = dir.join(format!("appearance-{w}-{preset}.ppm"));
            let mut out = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
            write!(out, "P6\n{w} {h}\n255\n").unwrap();
            for p in s.pixels().as_chunks::<4>().0 {
                out.write_all(&p[..3]).unwrap()
            }
            out.flush().unwrap()
        }
    }
}
