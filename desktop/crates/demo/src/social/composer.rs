use super::emoji::EMOJI;
use super::*;
use stellarr_client::{
    chat_ops::agenda::{Scheduled, clock},
    social::Plan,
};
const GROUPS: [&str; 10] = ["🧩", "😀", "👋", "🐾", "🍎", "⚽", "🚗", "💡", "❤️", "🏳️"];
fn fold(s: &str) -> String {
    s.trim()
        .trim_matches(':')
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'ą' => 'a',
            'ć' => 'c',
            'ę' => 'e',
            'ł' => 'l',
            'ń' => 'n',
            'ó' => 'o',
            'ś' => 's',
            'ź' | 'ż' => 'z',
            other => other,
        })
        .collect()
}
#[derive(Default)]
pub(super) struct Composer {
    nonce: String,
    mode: Mode,
    group: usize,
    emoji: Vec<String>,
    rows: Vec<Scheduled>,
    scroll: usize,
    text: Draft,
    time: Draft,
    time_focus: bool,
    confirm: Option<Button>,
}
#[derive(Default)]
enum Mode {
    #[default]
    Closed,
    Emoji,
    List,
    Edit(Option<usize>),
}
fn draft(value: String) -> Draft {
    Draft {
        caret: value.len(),
        body: value,
        anchor: None,
    }
}
impl Composer {
    pub fn open(&self) -> bool {
        !matches!(self.mode, Mode::Closed)
    }
    pub fn emoji(&mut self, values: Vec<String>) {
        self.group = usize::from(values.is_empty());
        self.emoji = values;
        self.nonce = stellarr_client::new_message_id();
        self.mode = Mode::Emoji;
        self.scroll = 0;
    }
    pub fn list(&mut self, rows: Vec<Scheduled>) {
        *self = Self {
            mode: Mode::List,
            nonce: stellarr_client::new_message_id(),
            rows,
            ..Default::default()
        };
    }
    fn edit(&mut self, index: Option<usize>, message: &str) {
        let m = index.map(|i| &self.rows[i]);
        self.text = draft(
            m.map_or(message, |m| m.content.as_deref().unwrap_or_default())
                .into(),
        );
        self.time = draft(
            m.map(|m| clock::stamp(&m.send_at))
                .unwrap_or_else(|| clock::after(60)),
        );
        self.time_focus = true;
        self.confirm = None;
        self.mode = Mode::Edit(index)
    }
    fn field(&mut self) -> &mut Draft {
        if self.time_focus {
            &mut self.time
        } else {
            &mut self.text
        }
    }
    fn items(&self) -> Vec<(usize, String)> {
        match self.mode {
            Mode::Emoji => {
                let q = fold(&self.text.body);
                if q.is_empty() {
                    if self.group == 0 {
                        return self
                            .emoji
                            .iter()
                            .enumerate()
                            .map(|(i, name)| (EMOJI.len() + i, name.clone()))
                            .collect();
                    }
                    return EMOJI
                        .iter()
                        .enumerate()
                        .filter(|(_, r)| r.3 == self.group)
                        .map(|(i, r)| (i, r.0.into()))
                        .collect();
                }
                let mut hits = Vec::new();
                let mut add = |i, value: &str, code: &str, terms: &str| {
                    let name = fold(code);
                    let all = format!("{name} {terms} {value}");
                    if let Some(at) = all.find(&q) {
                        let rank = if name == q {
                            0
                        } else if at == 0 {
                            1
                        } else if all[..at].ends_with(' ') {
                            2
                        } else {
                            3
                        };
                        hits.push((rank, i, value.to_owned()));
                    }
                };
                for (i, name) in self.emoji.iter().enumerate() {
                    add(EMOJI.len() + i, name, name, "")
                }
                for (i, (value, code, terms, _)) in EMOJI.iter().enumerate() {
                    add(i, value, code, terms)
                }
                hits.sort_by_key(|r| r.0);
                hits.into_iter().take(120).map(|(_, i, v)| (i, v)).collect()
            }
            Mode::List => self
                .rows
                .iter()
                .enumerate()
                .map(|(i, m)| {
                    let at = clock::stamp(&m.send_at);
                    (
                        i,
                        format!(
                            "{}{at}  ·  {}",
                            if m.failure.is_some() {
                                tr!("Błąd · ", "Error · ", "Fehler · ")
                            } else {
                                ""
                            },
                            m.content.as_deref().unwrap_or(web!("dm.attachment"))
                        ),
                    )
                })
                .collect(),
            _ => vec![],
        }
    }
    fn grid(&self, a: &BoxArea) -> (usize, usize) {
        if matches!(self.mode, Mode::Emoji) {
            let cols = if self.group == 0 || !self.text.body.is_empty() {
                (a.width / 118).clamp(2, 6)
            } else {
                (a.width / 35).clamp(7, 12)
            };
            (cols as usize, ((a.bottom - 96) / 38).max(1) as usize)
        } else {
            (1, ((a.bottom - 63) / 38).max(1) as usize)
        }
    }
    pub fn buttons(&self, a: &BoxArea) -> Vec<(Button, Rect, &'static str)> {
        let mut list = vec![(
            Button::Back,
            Rect::new(a.x, 12, 65, 32),
            web!("activities.back"),
        )];
        match self.mode {
            Mode::Edit(i) => {
                list.push((Button::Input, Rect::new(a.x, 76, a.width, 34), ""));
                list.push((Button::Time, Rect::new(a.x, 128, a.width, 34), ""));
                let y = a.bottom + 5;
                list.push((
                    Button::Submit,
                    Rect::new(a.x, y, 88, 34),
                    web!("settings.save"),
                ));
                if i.is_some() {
                    list.push((
                        Button::Deliver,
                        Rect::new(a.x + 94, y, 107, 34),
                        web!("scheduled.sendNow"),
                    ));
                    list.push((
                        Button::Cancel,
                        Rect::new(a.x + 207, y, 76, 34),
                        web!("common.remove"),
                    ));
                }
            }
            Mode::List | Mode::Emoji => {
                list.push(if matches!(self.mode, Mode::Emoji) {
                    (Button::Input, Rect::new(a.x, 56, a.width, 34), "")
                } else {
                    (
                        Button::New,
                        Rect::new(a.x, 56, a.width, 34),
                        tr!(
                            "+ Zaplanuj bieżący szkic",
                            "+ Schedule current draft",
                            "+ Aktuellen Entwurf planen"
                        ),
                    )
                });
                let emoji = matches!(self.mode, Mode::Emoji);
                if emoji {
                    let step = (a.width / 10).min(55);
                    for (g, t) in GROUPS.iter().enumerate() {
                        list.push((
                            Button::Category(g),
                            Rect::new(a.x + (step * g as u32) as i32, 95, step - 2, 30),
                            t,
                        ));
                    }
                }
                let (cols, rows) = self.grid(a);
                let cell = a.width / cols as u32;
                for (n, (i, _)) in self
                    .items()
                    .into_iter()
                    .skip(self.scroll * cols)
                    .take(cols * rows)
                    .enumerate()
                {
                    let x = a.x + (n % cols) as i32 * cell as i32;
                    let y = if emoji { 132 } else { 99 } + (n / cols) as i32 * 38;
                    let mut w = cell - 2;
                    if emoji
                        && i >= EMOJI.len()
                        && cell >= 84
                        && let Some(code) = self.emoji.get(i - EMOJI.len())
                    {
                        w -= 32;
                        list.push((
                            Button::Preview(code.clone()),
                            Rect::new(x + w as i32 + 2, y, 30, 34),
                            "⌕",
                        ))
                    }
                    list.push((Button::Item(i), Rect::new(x, y, w, 34), ""))
                }
            }
            Mode::Closed => {}
        }
        list
    }
}
impl ChatScene {
    pub(crate) fn emoji_gallery(&mut self, source: String) {
        let items = self
            .emoji
            .server
            .iter()
            .map(|name| (name.clone(), name.clone()))
            .collect();
        self.gallery(items, &source);
    }
    pub(super) fn composer_event(
        &mut self,
        e: Event,
        controls: &[(Button, Rect, &'static str)],
    ) -> Option<Event> {
        let a = self.social_area();
        let p = &mut self.social;
        if !p.extra.open() {
            return self.home_event(e, controls);
        }
        let tool = &mut p.extra;
        match e {
            Event::Key(Key::Enter)
                if matches!(tool.mode, Mode::Emoji) && p.home.focus.is_none() =>
            {
                p.home.focus = controls
                    .iter()
                    .find(|(b, ..)| matches!(b, Button::Item(_)))
                    .map(|(b, ..)| b.clone());
                p.home.focus.as_ref()?;
                Some(e)
            }
            Event::Scroll(d) if !p.pending => {
                let (cols, rows) = tool.grid(&a);
                let max = tool.items().len().div_ceil(cols).saturating_sub(rows);
                tool.scroll = tool
                    .scroll
                    .saturating_add_signed(d.signum() as isize)
                    .min(max);
                p.hover = None;
                None
            }
            Event::Text(_) | Event::Key(_)
                if !p.pending && !matches!(e, Event::Key(Key::Escape | Key::Enter)) =>
            {
                if matches!(tool.mode, Mode::List) {
                    return None;
                }
                match e {
                    Event::Text(t) => tool.field().insert(&t.replace(['\n', '\r'], " ")),
                    Event::Key(k) => tool.field().edit(k),
                    _ => {}
                }
                p.notice = "";
                p.home.focus = None;
                tool.scroll = 0;
                tool.confirm = None;
                None
            }
            Event::Drop(_) => None,
            Event::Tab { .. } => {
                let event = self.home_event(e, controls);
                match self.social.home.focus {
                    Some(Button::Time) => self.social.extra.time_focus = true,
                    Some(Button::Input) => self.social.extra.time_focus = false,
                    _ => {}
                }
                event
            }
            Event::Move(..) => {
                p.home.focus = None;
                Some(e)
            }
            _ => Some(e),
        }
    }
    pub(super) fn composer_action(&mut self, b: Button) {
        let p = &mut self.social;
        let Some(c) = p.current() else { return };
        let (id, peer, plain) = (c.id.clone(), c.peer.id.clone(), c.plain() && !p.history);
        let allowed = p.can_call(c);
        let tool = &mut p.extra;
        p.notice = "";
        p.hover = None;
        p.home.focus = None;
        let plan = |plan| Op::Plan(id, peer, plan);
        let op = match b {
            Button::Preview(code) => {
                let items = tool
                    .emoji
                    .iter()
                    .map(|name| (name.clone(), name.clone()))
                    .collect();
                self.gallery(items, &code);
                return;
            }
            Button::Category(g) => {
                tool.group = g;
                tool.text = Draft::default();
                tool.scroll = 0;
                return;
            }
            Button::Emoji if allowed => Op::Emoji,
            Button::Queue if plain => plan(Plan::List),
            Button::Back => {
                if tool.confirm.take().is_none() {
                    if matches!(tool.mode, Mode::Edit(_)) {
                        tool.mode = Mode::List;
                        self.pending_changes.queue = true;
                    } else {
                        *tool = Composer::default()
                    }
                }
                return;
            }
            Button::Input | Button::Time => {
                tool.time_focus = b == Button::Time;
                tool.confirm = None;
                return;
            }
            Button::New if plain => {
                if p.field.body.trim().is_empty() && p.files.is_empty() {
                    p.notice = tr!(
                        "Najpierw wpisz wiadomość lub dodaj plik.",
                        "Enter a message or attach a file first.",
                        "Erst Nachricht schreiben oder Datei anhängen."
                    );
                    return;
                }
                tool.edit(None, &p.field.body);
                return;
            }
            Button::Item(i) if matches!(tool.mode, Mode::Emoji) && allowed => {
                if let Some(v) = EMOJI.get(i).map(|p| p.0).or_else(|| {
                    tool.emoji
                        .get(i.saturating_sub(EMOJI.len()))
                        .map(String::as_str)
                }) {
                    p.field.insert(v);
                    p.retry = None;
                    *tool = Composer::default()
                }
                return;
            }
            Button::Item(i) if plain && i < tool.rows.len() => {
                tool.edit(Some(i), "");
                return;
            }
            Button::Submit if plain && matches!(tool.mode, Mode::Edit(_)) => {
                let at = match clock::to_utc(&tool.time.body) {
                    Ok(at) => at,
                    Err(e) => {
                        p.notice = crate::language::worker_message(e);
                        return;
                    }
                };
                match tool.mode {
                    Mode::Edit(Some(i)) => plan(Plan::Edit(
                        tool.rows[i].id.clone(),
                        tool.text.body.clone(),
                        at,
                    )),
                    Mode::Edit(None) => plan(Plan::New {
                        content: tool.text.body.clone(),
                        at,
                        paths: p.files.clone(),
                    }),
                    _ => return,
                }
            }
            Button::Cancel | Button::Deliver if plain => {
                let Mode::Edit(Some(i)) = tool.mode else {
                    return;
                };
                if tool.confirm.as_ref() != Some(&b) {
                    tool.confirm = Some(b);
                    p.notice = tr!(
                        "Potwierdź ponownie dla zapisanej wersji.",
                        "Confirm again for the saved version.",
                        "Gespeicherte Version erneut bestätigen."
                    );
                    return;
                }
                let key = tool.rows[i].id.clone();
                tool.confirm = None;
                plan(if b == Button::Cancel {
                    Plan::Cancel(key)
                } else {
                    Plan::Deliver(key)
                })
            }
            _ => return,
        };
        p.pending = true;
        p.transferring = op.is_transfer();
        self.action = Some(Action::Social(op));
    }
    pub(super) fn draw_composer_tool(&self, s: &mut Surface) {
        let a = self.social_area();
        render(s, &self.social, a, 0, &self.images.emoji)
    }
}
fn render(
    s: &mut Surface,
    p: &Panel,
    a: BoxArea,
    top: i32,
    icons: &stellarr_client::images::emoji::Catalog,
) {
    let tool = &p.extra;
    let items = tool.items();
    let title = match tool.mode {
        Mode::Emoji => "Emoji".into(),
        Mode::Edit(_) => tr_fmt!("Termin · {}", "Time · {}", "Zeit · {}", clock::name()),
        Mode::List => tr_fmt!(
            "Kolejka · {}",
            "Queue · {}",
            "Warteschlange · {}",
            clock::name()
        ),
        Mode::Closed => return,
    };
    label(s, a.x + 78, top + 18, a.end, &title, 14, INK);
    if let Mode::Edit(i) = tool.mode {
        let file = i
            .map(|i| {
                tool.rows[i]
                    .attachments
                    .iter()
                    .map(|f| f.name.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_else(|| {
                p.files
                    .iter()
                    .filter_map(|path| path.file_name())
                    .map(|n| n.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join(", ")
            });
        label(
            s,
            a.x,
            54,
            a.end,
            &tr_fmt!("Wiadomość  {file}", "Message  {file}", "Nachricht  {file}"),
            13,
            DIM,
        );
        draw(
            s,
            a.x,
            111,
            tr!("RRRR-MM-DD GG:MM", "YYYY-MM-DD HH:MM", "JJJJ-MM-TT HH:MM"),
            12,
            DIM,
        );
        if a.bottom >= 242 {
            label(
                s,
                a.x,
                179,
                a.end,
                tr!(
                    "Bez E2EE · serwer odczyta treść i pliki.",
                    "No E2EE · server can read text and files.",
                    "Ohne E2EE · Server liest Text und Dateien."
                ),
                14,
                LILAC,
            );
        }
    } else if items.is_empty() {
        draw(
            s,
            a.x,
            top + 136,
            tr!("Brak pozycji", "No items", "Keine Einträge"),
            14,
            DIM,
        )
    }
    for (b, mut r, t) in tool.buttons(&a) {
        r.y += top;
        let hot = p.hover.as_ref() == Some(&b) || p.home.focus.as_ref() == Some(&b);
        s.rounded(
            r,
            8,
            if b == Button::Submit
                || b == Button::New
                || (b == Button::Category(tool.group) && tool.text.body.is_empty())
            {
                BRAND
            } else {
                FIELD
            },
        );
        if hot {
            s.border(r, 8, 1, LILAC)
        }
        if matches!(b, Button::Input | Button::Time) {
            let f = if b == Button::Time {
                &tool.time
            } else {
                &tool.text
            };
            let caret = width(&f.body[..f.caret], 14) as i32;
            let x = r.x + 8 - (caret + 16 - r.width as i32).max(0);
            let active = (b == Button::Time) == tool.time_focus;
            if active {
                s.border(r, 8, 1, BRAND)
            }
            s.with_clip(r, |s| {
                if f.body.is_empty() && matches!(tool.mode, Mode::Emoji) {
                    draw(s, x, r.y + 7, web!("emoji.search"), 14, DIM)
                }
                draw(s, x, r.y + 7, &f.body, 14, INK);
                if active {
                    s.fill(Rect::new(x + caret, r.y + 7, 1, 20), INK)
                }
            });
        } else if let Button::Item(i) = b {
            if let Some((_, name)) = items.iter().find(|(k, _)| *k == i) {
                if matches!(tool.mode, Mode::Emoji) && i < EMOJI.len() {
                    draw(
                        s,
                        r.x + (r.width as i32 - width(name, 20) as i32) / 2,
                        r.y + 4,
                        name,
                        20,
                        INK,
                    );
                    if hot {
                        label(s, a.x, a.bottom + 18, a.end, EMOJI[i].1, 13, LILAC)
                    }
                } else {
                    let offset = if matches!(tool.mode, Mode::Emoji)
                        && images::draw_emoji(s, icons, name, Rect::new(r.x + 6, r.y + 4, 24, 24))
                    {
                        34
                    } else {
                        6
                    };
                    label(
                        s,
                        r.x + offset,
                        r.y + 7,
                        r.x + r.width as i32 - 4,
                        name,
                        14,
                        INK,
                    )
                }
            }
        } else {
            if matches!(b, Button::Preview(_)) {
                stellarr_ui::icons::draw(s, "image", r.x + 6, r.y + 8, 18, LILAC);
                continue;
            }
            draw(
                s,
                r.x + (r.width as i32 - width(t, 13) as i32) / 2,
                r.y + 8,
                t,
                13,
                if b == Button::Cancel { RED } else { INK },
            );
        }
    }
    label(
        s,
        a.x,
        top + a.bottom + 45,
        a.end,
        if p.transferring {
            tr!(
                "Planowanie… Esc · przerwij",
                "Scheduling… Esc to cancel",
                "Planung… Esc zum Abbruch"
            )
        } else if p.pending {
            tr!("Łączenie…", "Connecting…", "Verbinde…")
        } else {
            p.notice
        },
        13,
        LILAC,
    );
}
/// Channel popover. All rows and artwork come from the same model as DMs.
#[derive(Default)]
pub(crate) struct EmojiPicker {
    panel: Box<Panel>,
    server: Vec<String>,
    preview: Option<String>,
}
impl EmojiPicker {
    pub fn take_preview(&mut self) -> Option<String> {
        self.preview.take()
    }
    pub fn open(&mut self) {
        self.preview = None;
        *self.panel = Default::default();
        self.panel.extra.emoji(self.server.clone());
    }
    pub fn is_open(&self) -> bool {
        self.panel.extra.open()
    }
    pub fn server(&mut self, names: Vec<String>) {
        self.server = names;
        if self.is_open() {
            self.panel.extra.emoji(self.server.clone())
        }
    }
    fn area(r: Rect) -> BoxArea {
        let w = r.width.saturating_sub(24).min(540);
        let x = r.x + ((r.width - w) / 2) as i32;
        BoxArea {
            x,
            width: w,
            end: x + w as i32,
            bottom: r.height as i32 - 73,
        }
    }
    pub fn draw(
        &self,
        s: &mut Surface,
        area: Rect,
        icons: &stellarr_client::images::emoji::Catalog,
    ) {
        if self.is_open() {
            s.with_clip(area, |s| {
                s.fill(area, ROOM);
                render(s, &self.panel, Self::area(area), area.y, icons)
            })
        }
    }
    pub fn event(&mut self, e: &Event, area: Rect) -> Option<String> {
        if !self.is_open() {
            return None;
        }
        let a = Self::area(area);
        let p = &mut self.panel;
        let tool = &mut p.extra;
        let buttons = tool.buttons(&a);
        let b = match e {
            Event::Move(x, y) => {
                p.hover = buttons
                    .iter()
                    .find(|(_, r, _)| r.contains(*x, *y - area.y))
                    .map(|(b, ..)| b.clone());
                p.home.focus = None;
                return None;
            }
            Event::Down => {
                p.pressed = p.hover.clone();
                return None;
            }
            Event::Up => p.pressed.take().filter(|b| p.hover.as_ref() == Some(b))?,
            Event::Key(Key::Escape) => Button::Back,
            Event::Tab { reverse } => {
                let n = buttons.len();
                let at = buttons
                    .iter()
                    .position(|(b, ..)| Some(b) == p.home.focus.as_ref());
                let i = if *reverse {
                    (at.unwrap_or(0) + n - 1) % n
                } else {
                    at.map_or(0, |i| (i + 1) % n)
                };
                p.home.focus = Some(buttons[i].0.clone());
                return None;
            }
            Event::Key(Key::Enter) => p.home.focus.clone().or_else(|| {
                buttons
                    .iter()
                    .find(|(b, ..)| matches!(b, Button::Item(_)))
                    .map(|(b, ..)| b.clone())
            })?,
            Event::Key(key) => {
                tool.text.edit(*key);
                tool.scroll = 0;
                p.home.focus = None;
                return None;
            }
            Event::Text(text) => {
                tool.text.insert(text);
                tool.scroll = 0;
                p.home.focus = None;
                return None;
            }
            Event::Scroll(delta) => {
                let (cols, rows) = tool.grid(&a);
                tool.scroll = tool
                    .scroll
                    .saturating_add_signed(delta.signum() as isize)
                    .min(tool.items().len().div_ceil(cols).saturating_sub(rows));
                p.hover = None;
                return None;
            }
            Event::Blur | Event::Leave => {
                p.pressed = None;
                p.hover = None;
                return None;
            }
            _ => return None,
        };
        p.hover = None;
        p.home.focus = None;
        match b {
            Button::Preview(code) => self.preview = Some(code),
            Button::Back => *tool = Composer::default(),
            Button::Category(g) => {
                tool.group = g;
                tool.scroll = 0;
                tool.text = Draft::default();
            }
            Button::Item(i) => {
                let value = EMOJI
                    .get(i)
                    .map(|p| p.0.to_owned())
                    .or_else(|| tool.emoji.get(i.saturating_sub(EMOJI.len())).cloned())?;
                *tool = Composer::default();
                return Some(value);
            }
            _ => {}
        }
        None
    }
}
#[test]
fn channel_picker_reuses_dm_search_terms_and_server_shortcodes() {
    let mut picker = EmojiPicker::default();
    let r = Rect::new(72, 52, 320, 300);
    picker.server(vec![":wave:".into()]);
    picker.open();
    assert_eq!(
        picker.event(&Event::Key(Key::Enter), r).as_deref(),
        Some(":wave:")
    );
    assert!(!picker.is_open());
    picker.open();
    picker.event(&Event::Text("uśmiech".into()), r);
    assert_eq!(
        picker.event(&Event::Key(Key::Enter), r).as_deref(),
        Some("😀")
    );
}

use stellarr_client::live::Target;
impl Panel {
    pub(crate) fn refresh_pending(&self) -> bool {
        self.open && self.pending
    }
    pub(crate) fn watch(&self) -> Option<(Target, &str)> {
        if !self.open || self.pending || self.security.is_some() {
            return None;
        }
        let c = self.current()?;
        let target = match self.extra.mode {
            Mode::List if c.plain() && !self.history => Target::Direct(c.id.clone()),
            Mode::Emoji if self.can_call(c) => Target::Emoji,
            _ => return None,
        };
        Some((target, &self.extra.nonce))
    }
    pub(crate) fn refresh_list(&mut self, id: &str, nonce: &str, rows: Vec<Scheduled>) {
        if self.watch() == Some((Target::Direct(id.into()), nonce)) {
            self.pressed = None;
            self.extra.rows = rows;
            self.extra.scroll = self
                .extra
                .scroll
                .min(self.extra.rows.len().saturating_sub(1));
        }
    }
    pub(crate) fn refresh_emoji(&mut self, nonce: &str, names: Vec<String>) {
        if self.watch() == Some((Target::Emoji, nonce)) {
            self.pressed = None;
            self.extra.emoji = names;
            self.extra.scroll = 0;
        }
    }
}
impl EmojiPicker {
    pub(crate) fn refresh(&mut self, names: Vec<String>) {
        self.server = names;
        if self.is_open() {
            self.panel.pressed = None;
            self.panel.extra.emoji.clone_from(&self.server);
            self.panel.extra.scroll = 0;
        }
    }
}
