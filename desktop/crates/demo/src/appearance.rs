//! Shared transcript metrics and scene-scoped colours, rebuilt only on change.
use super::*;
use crate::controls::{Button, Look, Place, State};
use crate::settings_frame::{Dragged, Grip, Scroller, SettingsShell};
mod access;
use std::sync::Arc;
use stellarr_client::chat_ops::appearance::color::{mixed, neutral};
use stellarr_client::chat_ops::appearance::{Change, Custom, Refusal, Theme};
mod looks;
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
mod saving;
mod security;
mod switches;
mod voice;
mod wallpaper;
use pages::Page;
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
            coarse: false,
            slim: false,
            touch: false,
            video_tall: 400,
            gif_tall: 400,
        }
    }
}
impl Type {
    /// The same letters under the rules of a `w` by `h` window.
    pub fn within(self, w: u32, h: u32, coarse: bool) -> Self {
        Self {
            narrow: w < 768,
            slim: w <= 520,
            coarse,
            touch: w < 768 || coarse,
            video_tall: (h * 62 / 100).min(400),
            gif_tall: (h / 2).min(400),
            ..self
        }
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
    /// The web's `--msg-size` at weight 400: 13.5, 15 and 16.5 px.
    pub fn face(self) -> stellarr_ui::text::Face {
        self.weighing(400)
    }
    fn weighing(self, weight: u16) -> stellarr_ui::text::Face {
        let face = |size| stellarr_ui::text::Face::new(size, weight);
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
    scroll: i32,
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
        let a = &mut self.appearance;
        a.recoloured = true;
        a.current = theme.clone();
        a.colors = palette(theme.clone(), a.light());
        a.tones = Tones::of(&theme, a.light());
        let (w, h) = (self.geometry.w, self.geometry.h);
        let style = Type::from(theme).within(w, h, self.shell.coarse);
        if style != a.style {
            a.style = style;
            self.geometry.measure = style.line();
            let around = self.geometry.around(style);
            for room in &mut self.rooms {
                room.timeline.set_padding(around);
            }
            self.measure_rooms();
            self.fit_room();
        }
    }
    /// Whether the colours changed since this was asked last: a slider or
    /// the colour card then changes every window while the pointer moves.
    pub fn recoloured(&mut self) -> bool {
        std::mem::take(&mut self.appearance.recoloured)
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
        let a = &mut self.appearance;
        a.open = true;
        a.page = page.unwrap_or(if live {
            Page::Account
        } else {
            Page::Appearance
        });
        a.profile.open(&self.shell.me_id);
        a.switches.open();
        a.popups.open();
        a.encryption.open();
        // The sheet covers the composer, so its grid does not wait underneath.
        self.emoji.close();
        let a = &mut self.appearance;
        a.nav_scroll = 0;
        a.scroll = 0;
        a.grip = Grip::default();
        a.focus = None;
        a.pressed = None;
        a.error = None;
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
            Switch(_) | Giphy | Startup | Unblock(_) | Shortcut(_) => {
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
                self.entered_page()
            }
            Close => self.close_settings(),
            Logout => {
                self.close_settings();
                self.action = Some(Action::Logout)
            }
            Language(i) => self.pick_locale(language::Locale::ALL[i]),
        }
    }
    pub(super) fn appearance_event(&mut self, e: Event) {
        if self.theme_question_event(&e) || self.looks_event(&e) {
            return;
        }
        let before = self.appearance.focus;
        self.pane_event(e);
        self.look_moved(before);
    }
    fn pane_event(&mut self, e: Event) {
        if matches!(e, Event::Move(..)) {
            self.settings_follow_up();
        }
        if self.bio_emoji_event(&e)
            || self.profile_key(&e)
            || self.security_key(&e)
            || self.encryption_key(&e)
        {
            return;
        }
        let layout = self.settings_layout();
        let a = &mut self.appearance;
        let dragged = a
            .grip
            .hear(&e, self.pointer, |what| layout.scroll_bar(what));
        if dragged != Dragged::No {
            match dragged {
                Dragged::To(Scroller::List, at) => a.nav_scroll = at,
                Dragged::To(Scroller::Pane, at) => a.scroll = at,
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
            Event::Move(x, y) => self.pointer = Some((x, y)),
            Event::Blur | Event::Leave => {
                self.pointer = None;
                a.pressed = None
            }
            Event::Down => {
                a.pressed = hit(self.pointer);
                a.focus = a.pressed;
                if let Some(Target::Field(_)) = a.focus
                    && let Some(item) = items.iter().find(|it| Some(it.target) == a.focus)
                    && let Some((x, y)) = self.pointer
                {
                    self.point_field(item, x, y);
                }
            }
            Event::Up => activate = a.pressed.take().filter(|v| Some(*v) == hit(self.pointer)),
            Event::Key(Key::Escape) => activate = Some(Target::Close),
            Event::Key(Key::Enter) => activate = a.focus,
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
            Event::Tab { .. } | Event::Key(Key::Up | Key::Down | Key::Left | Key::Right) => {
                let prev = matches!(
                    e,
                    Event::Tab { reverse: true } | Event::Key(Key::Left | Key::Up)
                );
                let n = items.len();
                let next = |i: usize| if prev { (i + n - 1) % n } else { (i + 1) % n };
                let focus = self.appearance.focus;
                let from = items.iter().position(|it| Some(it.target) == focus);
                let mut i = from.map_or(if prev { n - 1 } else { 0 }, next);
                while !self.look_stop(items, items[i].target) {
                    i = next(i)
                }
                let a = &mut self.appearance;
                let item = &items[i];
                a.focus = Some(item.target);
                if matches!(item.target, Target::Nav(_)) {
                    a.nav_scroll = layout.reveal(item.rect);
                }
                if item.scrolling {
                    a.scroll = layout.bring(item.rect)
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
        self.wallpaper_shaded(25);
    }
    #[cfg(test)]
    pub(crate) fn wallpaper_shaded(&mut self, shade: u8) {
        let shown = self.appearance.current.wallpaper.get_or_insert_default();
        shown.shade = shade;
    }
    pub fn set_wallpaper(&mut self, wall: Option<stellarr_client::images::Wallpaper>) {
        self.images.wallpaper = wall;
    }
    /// A picture lies behind the app, and what stands on it lets it through.
    pub(crate) fn wallpapered(&self) -> bool {
        self.shown_wallpaper().is_some()
    }
    /// The picture over all of `area` under the theme's shade.
    fn paint_wall(&self, s: &mut Surface, area: Rect) {
        let Some((wall, shown)) = self.shown_wallpaper() else {
            return;
        };
        let layer = shown.blur.div_ceil(4) as usize;
        let Some(f) = wall.layers().get(layer) else {
            return;
        };
        if [area.width, area.height, f.width, f.height].contains(&0) {
            return;
        }
        // Blurring fades the edges, so the web draws it a little larger.
        let scale = (area.width as f64 / f.width as f64).max(area.height as f64 / f.height as f64)
            * (1. + f64::from(shown.blur) / 120.);
        let w = (f.width as f64 * scale).ceil() as u32;
        let h = (f.height as f64 * scale).ceil() as u32;
        let r = Rect::new(
            area.x - (w - area.width) as i32 / 2,
            area.y - (h - area.height) as i32 / 2,
            w,
            h,
        );
        s.with_clip(area, |s| {
            let picture = stellarr_ui::paint::Picture {
                id: crate::images::picture_id("wallpaper", (wall.serial(), layer)),
                version: wall.serial(),
                width: f.width,
                height: f.height,
                rgba: &f.rgba,
            };
            if shown.shade < 100 {
                s.kept_bitmap(r, picture, false);
            }
            let shade = (u32::from(shown.shade) * 255 / 100) as u8;
            s.fill(area, crate::shell::fade(self.solid(CANVAS), shade))
        })
    }
    /// The theme's own value of a colour, to make a see-through one of it.
    fn solid(&self, color: Color) -> Color {
        let i = match color {
            CANVAS => 13,
            PANEL => 1,
            _ => 0,
        };
        self.appearance.colors[i]
    }
    /// What the whole app stands on: the room's colour, or the wallpaper
    /// with the room on it from `left` on.
    pub(crate) fn paint_ground(&self, s: &mut Surface, left: i32, right: i32) {
        if !self.wallpapered() {
            return s.clear(ROOM);
        }
        let (w, h) = (self.geometry.w, self.geometry.h);
        s.clear(CANVAS);
        self.paint_wall(s, Rect::new(0, 0, w, h));
        let room = Rect::new(left, 0, (right - left).max(0) as u32, h);
        self.surface(s, room, ROOM);
    }
    /// One of the app's structural surfaces (wallpaper.css): the servers'
    /// column in CANVAS, the columns beside the room in PANEL and the room
    /// in ROOM. A wallpaper shows through them. What floats over the app, a
    /// drawer too, keeps its solid colour.
    pub(crate) fn surface(&self, s: &mut Surface, r: Rect, color: Color) {
        if !self.wallpapered() {
            s.fill(r, color)
        } else if color != CANVAS {
            s.fill(r, crate::shell::fade(self.solid(color), 153))
        }
    }
    /// The wallpaper in a box of its own, with the room on it.
    pub(crate) fn wallpaper(&self, s: &mut Surface, area: Rect) {
        if self.wallpapered() {
            self.paint_wall(s, area);
            self.surface(s, area, ROOM);
        }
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
    /// White and unshaded, it lights what stands on it by exactly what the
    /// web's surfaces let through (wallpaper.css); drawers let nothing.
    #[test]
    fn a_wallpaper_lies_behind_the_app_and_not_behind_drawers() {
        use stellarr_client::images::{Frame, Wallpaper};
        let white = || {
            Wallpaper::new(vec![Frame {
                width: 4,
                height: 4,
                rgba: vec![255; 64],
                delay_ms: 0,
            }])
        };
        let start = |w: u32| {
            let mut c = ChatScene::connected(w, 800, "Test".into(), "Ja".into(), vec!["a".into()]);
            let look = c.appearance.current.wallpaper.get_or_insert_default();
            (look.shade, look.blur) = (0, 0);
            c.set_wallpaper(Some(white()));
            c
        };
        let at = |c: &ChatScene, (x, y): (u32, u32)| {
            let mut s = Surface::new(c.geometry.w, 800);
            c.draw(&mut s);
            let i = ((y * c.geometry.w + x) * 4) as usize;
            [0, 1, 2].map(|k| s.pixels()[i + k])
        };
        let over = |c: &ChatScene, under: [u8; 3], role: usize| {
            let color = c.appearance.colors[role];
            let mut k = 0;
            [color.r, color.g, color.b].map(|v| {
                k += 1;
                (f32::from(under[k - 1]) * 0.4 + f32::from(v) * 0.6).round() as i32
            })
        };
        let near = |is: [u8; 3], want: [i32; 3]| {
            let apart = |k: usize| (i32::from(is[k]) - want[k]).abs();
            assert!((0..3).all(|k| apart(k) <= 2), "{is:?} is not {want:?}");
        };
        let mut c = start(1280);
        let light = [255; 3];
        let (servers, rail, room, people) = ((6, 500), (200, 600), (640, 300), (1270, 700));
        near(at(&c, servers), [255; 3]);
        near(at(&c, rail), over(&c, light, 1));
        near(at(&c, room), over(&c, light, 0));
        near(at(&c, people), over(&c, light, 1));
        // A docked panel stands on the room, as the web's grid nests them.
        c.open_channel_panel(1);
        let r = c.panel_rect();
        let panel = (r.x as u32 + 40, 700);
        let under = over(&c, light, 0).map(|v| v as u8);
        near(at(&c, panel), over(&c, under, 1));
        // The shade is the canvas over the picture.
        c.close_channel_panel();
        c.wallpaper_shaded(100);
        let canvas = c.appearance.colors[13];
        near(
            at(&c, servers),
            [canvas.r, canvas.g, canvas.b].map(i32::from),
        );
        // Both drawers of a narrow window keep their own colour.
        let mut c = start(680);
        let solid = c.appearance.colors[1];
        let solid = [solid.r, solid.g, solid.b].map(i32::from);
        c.activate(Control::Menu);
        near(at(&c, rail), solid);
        c.show_roster(true);
        near(at(&c, (670, 700)), solid);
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
                c.room().timeline.height(i)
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
