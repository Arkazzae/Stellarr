//! Shared transcript metrics and scene-scoped colours, rebuilt only on change.
use super::*;
use crate::controls::{Button, Look, Place, Screen, State};
use crate::editor::tab_field;
use crate::settings_frame::{Dragged, Grip, Scroller, SettingsShell};
mod access;
use std::sync::Arc;
use stellarr_client::chat_ops::appearance::color::{mixed, neutral};
use stellarr_client::chat_ops::appearance::{Change, Custom, Refusal, Theme};
mod looks;
mod presets;
use presets::PRESETS;
mod tones;
mod typing;
pub(crate) use tones::Tones;
mod device;
pub use device::DeviceTheme;
mod encryption;
mod languages;
mod logs;
pub use logs::describe_app;
mod notifications;
pub use notifications::{PopupAsk, Popups};
mod pages;
mod pane;
mod profile;
mod question;
pub(crate) mod rows;
mod saving;
mod security;
mod switches;
mod version;
mod voice;
pub use voice::shortcut_name;
pub(crate) mod wall;
mod wallpaper;
use pages::Page;
use pane::Target;

/// What stands in place of a code to write down while the screen is shared.
pub(crate) fn code_hidden() -> &'static str {
    tr!(
        "Ukryto podczas udostępniania ekranu.",
        "Hidden while sharing your screen.",
        "Während der Bildschirmfreigabe verborgen."
    )
}

/// Where a key leads from one of `n` choices beside each other, after the
/// web's `useRovingRadio`.
fn rove(key: Key, from: usize, n: usize) -> Option<usize> {
    Some(match key {
        Key::Left | Key::Up => (from + n - 1) % n,
        Key::Right | Key::Down => (from + 1) % n,
        Key::Home => 0,
        Key::End => n - 1,
        _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Type {
    pub size: u32,
    /// `--msg-leading`: how tall a line is, in 1/64 px, see [Type::led].
    pub leading: u32,
    /// `.msg-entry`'s padding under a message.
    pub pad: u32,
    /// `--msg-pad-y`: a block's padding above and below it.
    pub block: u32,
    /// `--msg-line-gap`: between the head and each message of a block.
    pub gap: u32,
    /// A window at most 767 px wide, where the web's phone rules hold.
    pub narrow: bool,
    /// The pointer is a finger (`pointer: coarse`).
    pub coarse: bool,
    /// A window at most 520 px wide, where cards draw together.
    pub slim: bool,
    /// Controls a finger can hit, 44 px tall: a narrow window, or a pointer
    /// that is one.
    pub touch: bool,
    /// The most a video may be tall, `min(400px, 62dvh)`.
    pub video_tall: u32,
    /// The most a GIF from a link may be tall, `min(400px, 50vh)`.
    pub gif_tall: u32,
    /// The most an opened block of code may be tall, `min(70vh, 52em)` in
    /// its 13 px.
    pub code_tall: u32,
    /// See [`Screen::edge`].
    pub edge: i32,
    /// See [`Type::parts`].
    pub fine: bool,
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
        let style = Self {
            size,
            leading: 0,
            pad: 2,
            block: if t.compact { 4 } else { 9 },
            gap: if t.compact { 0 } else { 2 },
            narrow: false,
            coarse: false,
            slim: false,
            touch: false,
            video_tall: 400,
            gif_tall: 400,
            code_tall: 676,
            edge: 64,
            fine: false,
        };
        style.led()
    }
}
impl Type {
    /// With lines as tall as the web's at this size and density. The browser
    /// keeps them in 1/64 px and drops the rest.
    pub fn led(self) -> Self {
        let (size, share) = self.measure();
        Self {
            leading: (64. * size * share + 1e-6) as u32,
            ..self
        }
    }
    /// Where line `n` of a message starts under its first one, on the pixel
    /// it is drawn at.
    pub fn lines(self, n: u32) -> u32 {
        Tall::parts(n * self.leading).rounded()
    }
    /// The same letters under the rules of that window.
    pub fn within(self, screen: Screen) -> Self {
        let Screen {
            w,
            h,
            touch,
            edge,
            fine,
        } = screen;
        Self {
            narrow: w < 768,
            slim: w <= 520,
            coarse: touch,
            touch: screen.large(),
            edge,
            fine,
            video_tall: (h * 62 / 100).min(400),
            gif_tall: (h / 2).min(400),
            code_tall: (h * 70 / 100).min(676),
            ..self
        }
    }
    /// What a border of one pixel takes, in pixels.
    pub fn edge(self) -> f64 {
        f64::from(self.edge) / 64.
    }
    /// What a card is taller than its whole pixels, in 1/64 px. At 100 % it
    /// stands on those, where it was measured against the page's pixels; off
    /// it the page's fractions add up to whole ones.
    pub const fn parts(self, over: i32) -> i32 {
        if self.fine { over } else { 0 }
    }
    /// How much a box with a border all round is taller than its whole
    /// pixels, in 1/64 px: nothing, or less where a border is thinner than a
    /// pixel.
    pub const fn boxed(self) -> i32 {
        2 * (self.edge - 64)
    }
    /// `--msg-size` in px and the share of it a line takes, as the web has
    /// them, before either is rounded to what is drawn.
    pub fn measure(self) -> (f64, f64) {
        let size = f64::from(self.size) + (f64::from(self.size) - 15.) / 2.;
        (size, if self.block == 4 { 1.45 } else { 1.6 })
    }
    /// `--measure`: 72 zeros of the text as it is drawn.
    pub fn line(self) -> u32 {
        (72 * self.face().run_advance("0") / 64) as u32
    }
    /// The web's `--msg-size` at weight 400: 13.5, 15 and 16.5 px, and a
    /// cheer's 40 px with its `letter-spacing`.
    pub fn face(self) -> stellarr_ui::text::Face {
        self.weighing(400)
    }
    fn weighing(self, weight: u16) -> stellarr_ui::text::Face {
        let face = |size| stellarr_ui::text::Face::new(size, weight);
        match self.size {
            14 => face(13).and_a_half(),
            16 => face(16).and_a_half(),
            crate::transcript::jumbo::SIZE => face(self.size).tracking(20),
            size => face(size),
        }
    }
    /// How far below the top of its line a message's text is drawn, as
    /// Chrome sets it in the line. The half sizes measure a pixel taller
    /// there than the size they are drawn on the baseline of.
    pub fn text(self) -> i32 {
        let line = self.lines(1);
        let leading = line as i32;
        match self.size {
            14 => (leading - 18) / 2,
            16 => (leading - 21) / 2 + 1,
            size => stellarr_ui::text::centred_in(size, 100 * line, line),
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
/// Whether a window with this ground takes dark letters, and a light frame.
/// The scheme does not say it: the dark one may be pale under colours of
/// one's own.
fn pale(ground: Color) -> bool {
    readable(ground) != WHITE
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
    /// The colours changed since the windows were last asked to redraw.
    recoloured: bool,
    looks: looks::Looks,
    saving: saving::Saving,
    /// The account's picture on its way there, or off it.
    picture: Option<wallpaper::Task>,
    picture_sent: bool,
    system_light: bool,
    page: Page,
    nav_scroll: i32,
    /// The scrollbar the pointer holds.
    grip: Grip,
    focus: Option<Target>,
    pressed: Option<Target>,
    /// A press began beside the sheet, with nothing open over it.
    beside: bool,
    scroll: i32,
    /// How far a page key wants the pane moved, until its event ends.
    paged: Option<i64>,
    error: Option<&'static str>,
    profile: profile::Profile,
    switches: switches::Switches,
    popups: notifications::System,
    encryption: encryption::Encryption,
    voice: voice::Voice,
}
impl Appearance {
    /// Whether the page about languages is on screen.
    pub fn on_language(&self) -> bool {
        self.open && self.page == Page::Language
    }
    pub fn initial() -> Self {
        let &(colors, tones) = first();
        Self {
            colors,
            tones,
            ..Self::default()
        }
    }
    /// The chosen looks, as they show now.
    pub(crate) fn theme(&self) -> &Theme {
        &self.current
    }
    pub fn light(&self) -> bool {
        if self.current.system {
            self.system_light
        } else {
            self.current.light
        }
    }
    pub fn cursor(&self) -> Cursor {
        let typed = match self.focus {
            Some(Target::Field(_)) => true,
            Some(Target::Looks(knob)) => knob.typed(),
            _ => false,
        };
        if typed { Cursor::Text } else { Cursor::Pointer }
    }
}
impl ChatScene {
    fn apply_theme(&mut self, theme: Theme) {
        let screen = self.screen();
        let a = &mut self.appearance;
        a.recoloured = true;
        a.current = theme.clone();
        a.colors = palette(theme.clone(), a.light());
        a.tones = Tones::of(&theme, a.light());
        let style = Type::from(theme).within(screen);
        if style != a.style {
            a.style = style;
            self.geometry.measure = style.line();
            self.pad_rooms();
            self.measure_rooms();
            self.fit_room();
        }
    }
    /// Whether the colours changed since this was asked last: a slider or
    /// the colour card then changes every window while the pointer moves.
    pub fn recoloured(&mut self) -> bool {
        std::mem::take(&mut self.appearance.recoloured)
    }
    /// Whether a light frame goes with the app's windows.
    pub fn pale_frame(&self) -> bool {
        pale(self.appearance.colors[0])
    }
    pub fn system_scheme(&mut self, light: bool) {
        self.appearance.system_light = light;
        if self.appearance.current.system {
            self.apply_theme(self.appearance.current.clone())
        }
    }
    /// The gear beside the account opens the pane the web opens: the
    /// profile, or the appearance where there is no account.
    pub(super) fn open_user_settings(&mut self) {
        self.open_settings(None)
    }
    fn open_settings(&mut self, page: Option<Page>) {
        let live = self.live.is_some();
        self.leave_looks();
        self.clear_drawers();
        let a = &mut self.appearance;
        a.open = true;
        a.page = page.unwrap_or(if live {
            Page::Account
        } else {
            Page::Appearance
        });
        a.profile.open();
        a.switches.open();
        a.popups.open();
        a.encryption.open();
        // The sheet covers the composer, so its grid does not wait underneath.
        self.emoji.close();
        let a = &mut self.appearance;
        a.nav_scroll = 0;
        a.scroll = 0;
        a.grip = Grip::default();
        // The first control, as in the web's dialogs.
        a.focus = Some(Target::Close);
        a.pressed = None;
        a.error = None;
        self.load_profile();
        self.show_open_page();
        self.entered_page();
    }
    /// Scrolls the list of pages as little as shows the open one: a phone has
    /// them in a strip that hides some.
    fn show_open_page(&mut self) {
        let l = self.settings_layout();
        let open = Target::Nav(self.appearance.page);
        if let Some(tab) = l.items.iter().find(|i| i.target == open) {
            self.appearance.nav_scroll = l.reveal(tab.rect);
        }
    }
    pub(super) fn close_settings(&mut self) {
        self.close_bio_emoji();
        self.leave_looks();
        self.appearance.profile.close();
        self.encryption_left();
        self.appearance.open = false;
    }
    fn activate_setting(&mut self, target: Target) {
        use Target::*;
        let a = &mut self.appearance;
        // Typed profile changes hold the sheet, as the web's save bar does,
        // until they are saved or put back.
        let leaving = matches!(target, Close | Logout) || matches!(target, Nav(p) if p != a.page);
        if leaving && a.profile.dirty() {
            a.profile.blocked = true;
            a.profile.nudges += 1;
            return;
        }
        if leaving && (self.security_dirty() || self.encryption_dirty()) {
            return;
        }
        let a = &mut self.appearance;
        match target {
            Field(_) => {}
            Looks(knob) => self.looks_action(knob),
            Format(_) | Target::Picture(_) | Unpicture(_) | Revert | Commit | Reload => {
                self.profile_action(target)
            }
            Logs => {
                a.error = None;
                self.advanced_logs_pressed()
            }
            Update => {
                a.error = None;
                self.update_pressed()
            }
            Automatic => {
                a.error = None;
                self.update_switched()
            }
            Switch(_) | Giphy | Startup | Unblock(_) => {
                a.error = None;
                self.switch_action(target)
            }
            Voice(knob) => {
                a.error = None;
                self.voice_action(knob)
            }
            Cell(_) | Fact(_) | Sound | TestPopup => {
                a.error = None;
                self.notification_action(target)
            }
            Slot(Page::Encryption, id) => self.encryption_action(id),
            Slot(Page::Notifications, id) => {
                a.error = None;
                self.notification_slot(id)
            }
            Slot(page, id) => self.security_action(page, id),
            Nav(page) if a.page == page => {}
            Nav(page) => {
                self.leave_looks();
                let a = &mut self.appearance;
                a.page = page;
                a.focus = Some(target);
                a.pressed = None;
                a.scroll = 0;
                a.error = None;
                self.show_open_page();
                self.entered_page()
            }
            Close => self.close_settings(),
            Logout => {
                self.close_settings();
                self.action = Some(Action::Logout)
            }
            Language(i) => self.pick_locale(languages::ROWS[i]),
            Translation(knob) => {
                a.error = None;
                self.translation_action(knob)
            }
        }
    }
    /// Whether the arrows stop at a control: not at one that is off, and of
    /// choices beside each other only at one of them.
    fn arrow_stop(&self, items: &[pane::Item], target: Target) -> bool {
        match target {
            Target::Language(_) => self.setting_active(target),
            Target::Translation(knob) => self.translation_stop(knob),
            Target::Looks(knob) => self.look_stop(items, knob),
            Target::Voice(knob) => self.voice_stop(knob),
            // The bio's tools wait while it shows as the card will.
            Target::Format(k) => k == 4 || !self.appearance.profile.preview,
            Target::Slot(Page::Security | Page::Sessions, id) => {
                let control = crate::settings_security::Target::from_id(id);
                control.is_none_or(|t| !self.security_off(t))
            }
            _ => true,
        }
    }
    /// Gives a control of the open pane the keyboard and brings it into view.
    fn take_setting(&mut self, layout: &pane::Layout, target: Target) {
        let a = &mut self.appearance;
        a.focus = Some(target);
        let Some(item) = layout.items.iter().find(|i| i.target == target) else {
            return;
        };
        if matches!(target, Target::Nav(_)) {
            a.nav_scroll = layout.reveal(item.rect);
        }
        if item.scrolling {
            a.scroll = layout.bring(item.rect)
        }
    }
    /// Whether a press now begins beside the sheet, and is no other's: what
    /// lies open over it, a question, a list or a card, closes for that press
    /// alone.
    fn pressed_beside(&self) -> bool {
        let a = &self.appearance;
        let covered = a.encryption.asks()
            || a.profile.emoji
            || a.voice.listing()
            || self.looks_covered()
            || self.security_step_open();
        !covered && (self.pointer).is_some_and(|at| self.settings_layout().beside(at))
    }
    pub(super) fn appearance_event(&mut self, e: Event) {
        if self.theme_question_event(&e) || self.encryption_event(&e) || self.looks_event(&e) {
            return;
        }
        let before = self.appearance.focus;
        self.pane_event(e);
        self.look_moved(before);
    }
    /// Puts the caret of a field under the pointer, or selects as far.
    fn point_words(&mut self, item: &pane::Item, at: (i32, i32), extend: bool) {
        match item.target {
            Target::Field(_) => self.point_field(item, at, extend),
            Target::Slot(..) => self.security_point(item.rect, at, extend),
            _ => {}
        }
    }
    fn pane_event(&mut self, e: Event) {
        if matches!(e, Event::Move(..)) {
            self.settings_follow_up();
        }
        if self.bio_emoji_event(&e)
            || self.profile_key(&e)
            || self.security_key(&e)
            || self.language_event(&e)
        {
            return;
        }
        let layout = self.settings_layout();
        if self.bio_corner(&e, &layout) {
            return;
        }
        let a = &mut self.appearance;
        let dragged = a
            .grip
            .hear(&e, self.pointer, |what| layout.scroll_bar(what));
        if dragged != Dragged::No {
            match dragged {
                Dragged::To(Scroller::List, at) => a.nav_scroll = at,
                Dragged::To(Scroller::Pane, at) => a.scroll = at,
                Dragged::To(Scroller::Field, _) => {}
                _ => {}
            }
            if let Event::Move(x, y) = e {
                self.pointer = Some((x, y))
            }
            return;
        }
        let items = &layout.items;
        let hit = |pos: Option<(i32, i32)>| pos.and_then(|at| layout.under(at)).map(|i| i.target);
        let a = &mut self.appearance;
        let mut activate = None;
        match e {
            Event::Move(x, y) => {
                self.pointer = Some((x, y));
                if a.pressed.is_some()
                    && a.pressed == a.focus
                    && let Some(item) = items.iter().find(|i| Some(i.target) == a.focus)
                {
                    self.point_words(item, (x, y), true)
                }
            }
            Event::Blur | Event::Leave => {
                self.pointer = None;
                (a.pressed, a.beside) = (None, false)
            }
            Event::Down => {
                a.pressed = hit(self.pointer);
                a.focus = a.pressed;
                if let Some(item) = items.iter().find(|it| Some(it.target) == a.focus)
                    && let Some(at) = self.pointer
                {
                    self.point_words(item, at, false)
                }
            }
            Event::Up => {
                activate = a.pressed.take().filter(|v| Some(*v) == hit(self.pointer));
                let out = self.pointer.is_some_and(|at| layout.beside(at));
                if std::mem::take(&mut a.beside) && out {
                    activate = Some(Target::Close)
                }
            }
            Event::Key(Key::Escape) => activate = Some(Target::Close),
            Event::Key(Key::Enter) => activate = a.focus,
            // Presses a button as it does on the web. A field had it first.
            Event::Text(text) if text == " " => activate = a.focus,
            Event::Key(Key::PageUp) => a.paged = Some(-smooth::page_step(layout.view.height)),
            Event::Key(Key::PageDown) => a.paged = Some(smooth::page_step(layout.view.height)),
            Event::Key(Key::Home) => a.paged = Some(i64::MIN),
            Event::Key(Key::End) => a.paged = Some(i64::MAX),
            Event::Scroll(delta) => {
                let (nav, list) = (layout.shell.nav, &layout.list);
                if self.pointer.is_some_and(|(x, y)| nav.contains(x, y)) {
                    a.nav_scroll = i64::from(list.at)
                        .saturating_add(delta)
                        .clamp(0, i64::from(list.most)) as i32;
                    a.pressed = None;
                    return;
                }
                a.scroll = (i64::from(layout.offset).saturating_add(delta))
                    .clamp(0, layout.max as i64) as i32;
                a.pressed = None
            }
            Event::Tab { reverse } => {
                let order = items.iter().map(|i| i.target);
                let next = tab_field(order, |t| t.is_field(), a.focus.as_ref(), reverse);
                if let Some(next) = next {
                    self.take_setting(&layout, next)
                }
            }
            Event::Key(key @ (Key::Up | Key::Down | Key::Left | Key::Right)) => {
                let prev = matches!(key, Key::Left | Key::Up);
                let n = items.len();
                let next = |i: usize| if prev { (i + n - 1) % n } else { (i + 1) % n };
                let from = items.iter().position(|it| Some(it.target) == a.focus);
                let mut i = from.map_or(if prev { n - 1 } else { 0 }, next);
                while !self.arrow_stop(items, items[i].target) {
                    i = next(i)
                }
                self.take_setting(&layout, items[i].target)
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
        self.wallpaper_shaded(25);
    }
    #[cfg(test)]
    pub(crate) fn wallpaper_shaded(&mut self, shade: u8) {
        let shown = self.appearance.current.wallpaper.get_or_insert_default();
        shown.shade = shade;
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
    fn a_frame_goes_by_the_ground_and_not_by_the_scheme() {
        let mut c = ChatScene::new(1280, 800, 1);
        let mut frame = |theme: &Theme, system| {
            c.system_scheme(system);
            c.receive_theme(Some(theme.clone()));
            c.pale_frame()
        };
        // A scheme of one's own whatever the system's, or the system's.
        for preset in 0..PRESETS.len() {
            for (light, system) in [(false, false), (false, true), (true, false), (true, true)] {
                let own = Theme {
                    preset,
                    light,
                    ..Default::default()
                };
                assert_eq!(frame(&own, system), light, "{preset}");
                let follows = Theme {
                    system: true,
                    ..own
                };
                assert_eq!(frame(&follows, system), system, "{preset}");
            }
        }
        // The dark scheme takes a person's colours as they are.
        for (ground, pale) in [("14161c", false), ("f4f1ea", true)] {
            let mut mine = Custom::fork(3);
            for surface in [0, 2, 3] {
                assert!(mine.set_hex(surface, ground));
            }
            let theme = Theme {
                own: true,
                custom: Some(mine.into()),
                system: true,
                ..Default::default()
            };
            assert_eq!(frame(&theme, false), pale, "{ground}");
            assert!(frame(&theme, true), "{ground} in the light scheme");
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
                    c.room().timeline.tall(i)
                )
            }
        }
    }
    #[test]
    fn larger_message_text_has_a_wider_line() {
        let mut c = ChatScene::new(1440, 800, 30);
        let plain = c.geometry.column();
        c.receive_theme(Some(Theme {
            size: 1,
            ..Default::default()
        }));
        assert!(c.geometry.column() > plain);
        for (i, row) in c.room().messages.iter().enumerate() {
            assert_eq!(
                row.height(c.geometry.column(), c.appearance.style),
                c.room().timeline.tall(i)
            )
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
            assert_eq!(l.shell.side, rail);
            assert!(l.items.iter().any(|i| i.target == Target::Logout));
            match w {
                1280 => assert_eq!((l.dialog.width, l.dialog.height), (1120, 752)),
                900 => assert_eq!((l.dialog.width, l.dialog.height), (868, 668)),
                _ => assert_eq!(l.dialog, Rect::new(0, 0, w, h)),
            }
            for page in order.iter().copied() {
                c.activate_setting(Target::Nav(page));
                assert_eq!(c.appearance.page, page);
                // Its tab is brought into view with it.
                let l = c.settings_layout();
                let tab = l
                    .items
                    .iter()
                    .find(|i| i.target == Target::Nav(page))
                    .unwrap();
                assert_eq!(
                    tab.rect.intersection(l.shell.nav),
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
            assert_eq!(tab.rect.intersection(l.shell.nav), Some(tab.rect));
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
    fn the_page_keys_scroll_the_open_pane_and_stop_at_its_ends() {
        let mut c = scene(1280, 800);
        let l = c.settings_layout();
        let page = smooth::page_step(l.view.height) as i32;
        assert!(page < l.max);
        for (key, at) in [
            (Key::PageDown, page),
            (Key::End, l.max),
            (Key::PageUp, l.max - page),
            (Key::Home, 0),
        ] {
            c.event(Event::Key(key), 0);
            assert_eq!(c.settings_layout().offset, at, "{key:?}");
        }
        // Eased where the wheel is, whatever the pointer is over.
        smooth::smooth_scrolling(true);
        c.event(Event::Key(Key::PageDown), 0);
        assert!(c.smooth_tick(75));
        assert!((1..page).contains(&c.settings_layout().offset));
        assert!(!c.smooth_tick(150));
        smooth::smooth_scrolling(false);
        assert_eq!(c.settings_layout().offset, page);
    }
    #[test]
    fn the_languages_stand_between_two_pixels_as_in_the_browser() {
        let mut c = scene(1280, 800);
        open(&mut c, Some(Page::Language));
        let l = c.settings_layout();
        let rows = l.items.iter().filter_map(|i| match i.target {
            Target::Language(_) => Some((i.rect.y, i.rest)),
            _ => None,
        });
        // 152.94, 214.125 and 275.31 px.
        assert_eq!(rows.collect::<Vec<_>>(), [(153, -4), (214, 8), (275, 20)]);
    }
    #[test]
    fn language_pane_picks_by_pointer_and_keyboard() {
        let mut c = scene(680, 680);
        c.activate_setting(Target::Nav(Page::Language));
        let l = c.settings_layout();
        let row = l
            .items
            .iter()
            .find(|i| i.target == Target::Language(0))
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
        c.appearance.focus = Some(Target::Language(0));
        // The arrows choose, and Tab moves nothing where there is no field.
        c.event(Event::Key(Key::Down), 0);
        assert_eq!(language::current(), language::Locale::Pl);
        c.event(Event::Key(Key::Down), 0);
        assert_eq!(language::current(), language::Locale::De);
        c.event(Event::Tab { reverse: false }, 0);
        assert_eq!(c.appearance.focus, Some(Target::Language(2)));
        c.event(Event::Tab { reverse: true }, 0);
        assert_eq!(c.appearance.focus, Some(Target::Language(2)));
        c.event(Event::Key(Key::Home), 0);
        assert_eq!(language::current(), language::Locale::En);
    }
    #[test]
    fn a_press_beside_the_settings_closes_them() {
        let mut c = scene(1280, 800);
        open(&mut c, Some(Page::Account));
        assert_eq!(c.appearance.focus, Some(Target::Close));
        let d = c.settings_layout().dialog;
        let (out, within) = ((4, 4), (d.x + 4, d.y + 4));
        let drag = |c: &mut ChatScene, from: (i32, i32), to: (i32, i32)| {
            c.event(Event::Move(from.0, from.1), 0);
            c.event(Event::Down, 0);
            c.event(Event::Move(to.0, to.1), 0);
            c.event(Event::Up, 0);
        };
        // It begins and ends there.
        drag(&mut c, out, within);
        drag(&mut c, within, out);
        assert!(c.appearance.open);
        // What is not saved holds them, as it does for Escape.
        c.appearance.focus = Some(Target::Field(0));
        c.event(Event::Text("x".into()), 0);
        drag(&mut c, out, out);
        assert!(c.appearance.open && c.appearance.profile.blocked);
        c.activate_setting(Target::Revert);
        // A press that closes what lies over them closes nothing else.
        c.activate_setting(Target::Format(3));
        assert!(c.appearance.profile.emoji);
        drag(&mut c, out, out);
        assert!(c.appearance.open && !c.appearance.profile.emoji);
        drag(&mut c, out, out);
        assert!(!c.appearance.open);
    }
    #[test]
    fn launched_dialogs_sit_above_the_sheet() {
        let mut c = scene(1280, 800);
        c.activate_setting(Target::Nav(Page::Notifications));
        c.waiting_dialog();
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
                c.appearance.looks.open_board();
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
