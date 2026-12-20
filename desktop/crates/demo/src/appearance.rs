//! Shared transcript metrics and scene-scoped colours, rebuilt only on change.
use super::*;
use stellarr_client::chat_ops::appearance::{Change, Theme};
mod presets;
use presets::PRESETS;
mod pane;
use pane::{Item, Target};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Type {
    pub size: u32,
    pub leading: u32,
    pub pad: u32,
}
impl Default for Type {
    fn default() -> Self {
        Self::from(Theme::default())
    }
}
impl From<Theme> for Type {
    fn from(t: Theme) -> Self {
        // Nearest available baked masks to the web's 13.5, 15 and 16.5 px.
        let size = (15 + t.size.clamp(-1, 1)) as u32;
        Self {
            size,
            leading: (size * if t.compact { 145 } else { 160 } + 50) / 100,
            pad: if t.compact { 9 } else { 14 },
        }
    }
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
fn palette(theme: Theme, light: bool) -> [Color; 16] {
    let p = &PRESETS[theme.preset];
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
    ] = if light { p.light } else { p.dark }.map(color);
    let black = rgb(0, 0, 0);
    let target = if light { black } else { WHITE };
    if theme.high {
        ink = target;
        body = mix(body, target, 50);
        dim = mix(dim, target, 55);
        line = mix(line, target, 40);
    }
    let raw = color(theme.accent.unwrap_or(p.accent));
    let accent = if light { mix(raw, black, 31) } else { raw };
    let on = if contrast(accent, WHITE) >= 4.5 {
        WHITE
    } else {
        black
    };
    let soft = mix(room, raw, if light { 12 } else { 14 });
    let text = |c| {
        let mut t = c;
        for i in 1..=20 {
            if [room, panel, field, over, soft]
                .iter()
                .all(|bg| contrast(t, *bg) >= if theme.high { 7. } else { 4.5 })
            {
                break;
            }
            t = mix(c, target, 5 * i);
        }
        t
    };
    [
        room,
        panel,
        field,
        line,
        ink,
        text(body),
        text(dim),
        accent,
        text(mix(raw, target, if light { 55 } else { 53 })),
        text(color(p.success)),
        over,
        soft,
        text(color(p.danger)),
        canvas,
        on,
        target,
    ]
}
#[derive(Default)]
pub(super) struct Appearance {
    pub open: bool,
    pub colors: [Color; 16],
    pub style: Type,
    current: Theme,
    saved: Theme,
    system_light: bool,
    collapsed: bool,
    focus: Option<Target>,
    pressed: Option<Target>,
    scroll: i32,
    hex: String,
    reset: bool,
    error: Option<&'static str>,
}
impl Appearance {
    pub fn initial() -> Self {
        Self {
            colors: palette(Theme::default(), false),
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
        if self.focus == Some(Target::Hex) {
            Cursor::Text
        } else {
            Cursor::Pointer
        }
    }
    fn dirty(&self) -> bool {
        self.reset || self.current != self.saved
    }
}
impl ChatScene {
    fn apply_theme(&mut self, theme: Theme) {
        let a = &mut self.appearance;
        a.current = theme;
        a.colors = palette(theme, a.light());
        let style = Type::from(theme);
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
            self.apply_theme(self.appearance.current)
        }
    }
    pub(super) fn receive_theme(&mut self, theme: Option<Theme>) {
        let Some(theme) = theme else {
            self.appearance.error = Some("Nie pobrano wyglądu");
            return;
        };
        if self.appearance.open && self.appearance.dirty() {
            return;
        }
        self.appearance.saved = theme;
        self.apply_theme(theme);
        self.sync_hex();
    }
    fn sync_hex(&mut self) {
        let t = self.appearance.current;
        self.appearance.hex = format!("{:06x}", t.accent.unwrap_or(PRESETS[t.preset].accent));
    }
    pub fn open_appearance(&mut self) {
        self.appearance.open = true;
        self.appearance.scroll = 0;
        self.appearance.focus = None;
        self.appearance.pressed = None;
        self.appearance.reset = false;
        self.sync_hex();
    }
    fn activate_setting(&mut self, target: Target) {
        use Target::*;
        let mut t = self.appearance.current;
        match target {
            Close | Nav(_) => {
                self.appearance.open = false;
                self.apply_theme(self.appearance.saved);
                if let Nav(index) = target {
                    self.setting_request(index);
                }
                return;
            }
            Rail => {
                self.appearance.collapsed = !self.appearance.collapsed;
                return;
            }
            Save => {
                if self.appearance.hex.len() != 6 {
                    self.appearance.error = Some("Wpisz 6 cyfr szesnastkowych");
                    return;
                }
                self.appearance.open = false;
                if self.appearance.dirty() && self.live.is_some() {
                    let change = Change {
                        before: self.appearance.saved,
                        after: t,
                        reset: self.appearance.reset,
                    };
                    self.apply_theme(self.appearance.saved);
                    self.save_theme(change);
                } else {
                    self.appearance.saved = t;
                }
                return;
            }
            Preset(i) => {
                t.preset = i;
                t.accent = None
            }
            Scheme(i) => {
                t.system = i == 2;
                t.light = i == 1
            }
            Contrast => t.high = !t.high,
            Size(i) => t.size = i,
            Density(compact) => t.compact = compact,
            Reset => {
                self.appearance.reset = true;
                t = Theme::default()
            }
            Hex => return,
        }
        self.appearance.error = None;
        self.apply_theme(t);
        self.sync_hex();
    }
    pub(super) fn appearance_event(&mut self, e: Event) {
        let layout = self.settings_layout();
        let items = &layout.items;
        let hit = |pos: Option<(i32, i32)>| {
            pos.and_then(|(x, y)| {
                items
                    .iter()
                    .find(|it| {
                        it.rect.contains(x, y) && (!it.scrolling || layout.body.contains(x, y))
                    })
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
                a.focus = a.pressed
            }
            Event::Up => activate = a.pressed.take().filter(|v| Some(*v) == hit(self.pointer)),
            Event::Key(Key::Escape) => activate = Some(Target::Close),
            Event::Key(Key::Enter) => activate = a.focus,
            Event::Scroll(delta) => {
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
                if item.scrolling {
                    let r = item.rect;
                    let top = layout.body.y;
                    let end = top + layout.body.height as i32;
                    let dy = (r.y - top).min(0) + (r.y + r.height as i32 - end).max(0);
                    a.scroll = (layout.offset + dy).clamp(0, layout.max)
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
                    let mut t = a.current;
                    t.accent = Some(value);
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
