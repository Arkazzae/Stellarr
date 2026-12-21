mod grid;
use super::emoji::EMOJI;
use super::*;
use crate::chat_ops::agenda::picker::{self, Hit, Part, Picker};
use grid::Grid;
use stellarr_client::{
    chat_ops::agenda::{Scheduled, clock},
    social::Plan,
};
const GROUPS: [&str; 10] = ["🧩", "😀", "👋", "🐾", "🍔", "⚽", "✈️", "💡", "💠", "🏳️"];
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

    emoji: Vec<String>,
    rows: Vec<Scheduled>,
    scroll: usize,
    text: Draft,
    /// The day and time, from the calendar the channel's schedule uses.
    time: Option<Picker>,
    time_focus: bool,
    /// The calendar under the time field is open.
    calendar: bool,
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
        let at = m.and_then(|m| clock::parse(&m.send_at));
        self.time = Some(Picker::schedule(clock::zone(), None, at));
        self.time_focus = true;
        self.calendar = false;
        self.confirm = None;
        self.mode = Mode::Edit(index)
    }
    /// Typing into the time opens the calendar. Up and Down move the time
    /// by 15 minutes, Page Up and Page Down move the day.
    fn time_key(&mut self, e: Event) {
        let Some(picker) = &mut self.time else { return };
        self.calendar = true;
        match e {
            Event::Text(t) => picker.text(&t),
            Event::Key(k @ (Key::Up | Key::Down)) => {
                picker.key(Part::Time, k);
            }
            Event::Key(k @ (Key::PageUp | Key::PageDown)) => {
                let by = if k == Key::PageUp { -1 } else { 1 };
                picker.choose(clock::add_days(picker.day, by));
            }
            Event::Key(k) => picker.edit(k),
            _ => {}
        }
    }
    /// The calendar under the time field, or above it when the panel ends.
    fn calendar_rect(&self, a: &BoxArea) -> Option<(Rect, Rect)> {
        let picker = self.time.as_ref().filter(|_| self.calendar)?;
        let w = a.width.min(320);
        let inner = w.saturating_sub(28);
        let h = picker.height(inner) + 28;
        let below = 168;
        let y = if below + h as i32 <= a.bottom {
            below
        } else {
            (122 - h as i32).max(8)
        };
        let frame = Rect::new(a.x, y, w, h);
        Some((frame, Rect::new(a.x + 14, y + 14, inner, h - 28)))
    }
    /// What the time field shows: when the message goes out.
    fn when(&self) -> String {
        let Some(picker) = &self.time else {
            return String::new();
        };
        match picker.at() {
            Some(at) => picker::when_phrase(at, picker.now(), &clock::zone()),
            None => picker.time.as_ref().map_or("", |t| &t.body).into(),
        }
    }
    fn items(&self) -> Vec<(usize, String)> {
        match self.mode {
            Mode::Emoji => {
                let q = fold(&self.text.body);
                if q.is_empty() {
                    return vec![];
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
    pub(super) fn picking(&self) -> bool {
        matches!(self.mode, Mode::Emoji)
    }
    fn rows_fit(&self, a: &BoxArea) -> usize {
        ((a.bottom - 63) / 38).max(1) as usize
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
            Mode::List => {
                list.push((
                    Button::New,
                    Rect::new(a.x, 56, a.width, 34),
                    tr!(
                        "+ Zaplanuj bieżący szkic",
                        "+ Schedule current draft",
                        "+ Aktuellen Entwurf planen"
                    ),
                ));
                for (n, (i, _)) in self
                    .items()
                    .into_iter()
                    .skip(self.scroll)
                    .take(self.rows_fit(a))
                    .enumerate()
                {
                    list.push((
                        Button::Item(i),
                        Rect::new(a.x, 99 + n as i32 * 38, a.width.saturating_sub(2), 34),
                        "",
                    ))
                }
            }
            Mode::Emoji => unreachable!(),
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
    fn dm_grid(&self) -> Grid {
        let a = self.social_area();
        Grid::new(
            &self.social,
            Rect::new(a.x - 14, 0, a.width + 28, (a.bottom + 73).max(0) as u32),
        )
    }
    pub(super) fn dm_grid_buttons(&self) -> Vec<(Button, Rect, &'static str)> {
        self.dm_grid().buttons
    }
    pub(super) fn dm_picker_event(&mut self, e: &Event) {
        let grid = self.dm_grid();
        match grid.event(&mut self.social, e) {
            Some(Button::Category(g)) => grid.category(&mut self.social, g),
            Some(Button::Cancel) => {
                self.social.extra.text = Draft::default();
                self.social.extra.scroll = 0;
                self.social.hover = None;
                self.social.home.focus = None;
            }
            Some(b) => self.composer_action(b),
            _ => {}
        }
    }
    pub(super) fn composer_event(
        &mut self,
        e: Event,
        controls: &[(Button, Rect, &'static str)],
    ) -> Option<Event> {
        let a = self.social_area();
        let pointer = self.pointer;
        let p = &mut self.social;
        if !p.extra.open() {
            return self.home_event(e, controls);
        }
        let tool = &mut p.extra;
        match e {
            Event::Scroll(d) if !p.pending => {
                let max = tool.items().len().saturating_sub(tool.rows_fit(&a));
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
                    e if tool.time_focus => tool.time_key(e),
                    Event::Text(t) => tool.text.insert(&t.replace(['\n', '\r'], " ")),
                    Event::Key(k) => tool.text.edit(k),
                    _ => {}
                }
                p.notice = "";
                p.home.focus = None;
                tool.scroll = 0;
                tool.confirm = None;
                None
            }
            Event::Key(Key::Escape) if tool.calendar => {
                tool.calendar = false;
                None
            }
            // A press on the calendar picks a day or a month; one outside
            // closes it and goes on to what lies there.
            Event::Down if !p.pending => {
                let Some((frame, inner)) = tool.calendar_rect(&a) else {
                    return Some(e);
                };
                let Some((x, y)) = pointer.filter(|&(x, y)| frame.contains(x, y)) else {
                    tool.calendar = false;
                    return Some(e);
                };
                if let Some(picker) = &mut tool.time {
                    match picker.hit(inner, x, y) {
                        Some(Hit::Day(day)) => {
                            picker.choose(day);
                        }
                        Some(Hit::Part(Part::Prev)) => picker.shift(-1),
                        Some(Hit::Part(Part::Next)) => picker.shift(1),
                        Some(Hit::Part(_)) => tool.time_focus = true,
                        None => {}
                    }
                }
                p.notice = "";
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
                tool.calendar = b == Button::Time;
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
                let at = match tool.time.as_ref().map(Picker::checked) {
                    Some(Ok(at)) => clock::utc_minute(at),
                    Some(Err(problem)) => {
                        p.notice = problem;
                        tool.calendar = true;
                        return;
                    }
                    None => return,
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
        if self.social.extra.picking() {
            self.dm_grid().draw(s, &self.social, &self.images.emoji)
        } else {
            render(s, &self.social, a)
        }
    }
}
fn render(s: &mut Surface, p: &Panel, a: BoxArea) {
    let tool = &p.extra;
    let items = tool.items();
    let title = match tool.mode {
        Mode::Emoji => unreachable!(),
        Mode::Edit(_) => tr_fmt!("Termin · {}", "Time · {}", "Zeit · {}", clock::name()),
        Mode::List => tr_fmt!(
            "Kolejka · {}",
            "Queue · {}",
            "Warteschlange · {}",
            clock::name()
        ),
        Mode::Closed => return,
    };
    label(s, a.x + 78, 18, a.end, &title, 14, INK);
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
            136,
            tr!("Brak pozycji", "No items", "Keine Einträge"),
            14,
            DIM,
        )
    }
    for (b, r, t) in tool.buttons(&a) {
        let hot = p.hover.as_ref() == Some(&b) || p.home.focus.as_ref() == Some(&b);
        s.rounded(
            r,
            8,
            if b == Button::Submit || b == Button::New {
                BRAND
            } else {
                FIELD
            },
        );
        if hot {
            s.border(r, 8, 1, LILAC)
        }
        if b == Button::Time {
            if tool.time_focus {
                s.border(r, 8, 1, BRAND)
            }
            let end = r.x + r.width as i32 - 8;
            label(s, r.x + 8, r.y + 7, end, &tool.when(), 14, INK);
        } else if b == Button::Input {
            let f = &tool.text;
            let caret = width(&f.body[..f.caret], 14) as i32;
            let x = r.x + 8 - (caret + 16 - r.width as i32).max(0);
            let active = !tool.time_focus;
            if active {
                s.border(r, 8, 1, BRAND)
            }
            s.with_clip(r, |s| {
                draw(s, x, r.y + 7, &f.body, 14, INK);
                if active {
                    s.fill(Rect::new(x + caret, r.y + 7, 1, 20), INK)
                }
            });
        } else if let Button::Item(i) = b {
            if let Some((_, name)) = items.iter().find(|(k, _)| *k == i) {
                label(s, r.x + 6, r.y + 7, r.x + r.width as i32 - 4, name, 14, INK)
            }
        } else {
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
        a.bottom + 45,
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
    if let (Some((frame, inner)), Some(picker)) = (tool.calendar_rect(&a), &tool.time) {
        s.rounded(frame, 10, PANEL);
        s.border(frame, 10, 1, LINE);
        picker.draw(s, inner, tool.time_focus.then_some(Part::Time));
    }
}
#[cfg(test)]
fn dm_press(scene: &mut ChatScene, b: Button) {
    let rect = scene
        .social_buttons()
        .into_iter()
        .find(|i| i.0 == b)
        .unwrap()
        .1;
    super::tests::click(scene, rect);
}
/// A plain conversation with a draft and its schedule editor open.
#[cfg(test)]
fn dm_editor(w: u32, h: u32) -> ChatScene {
    use super::tests::{chat, page, state};
    use stellarr_client::social::Encryption;
    let mut scene = chat();
    scene.resize(w, h);
    scene.open_social();
    scene.take_action();
    let mut list = state();
    list.conversations[0].encryption = Some(Encryption {
        state: "off".into(),
        requested_by_id: None,
        enabled_at: None,
        current_epoch_id: None,
    });
    scene.social_result(View::Conversation(list, "dm".into(), page(false)));
    scene.event(Event::Text("Do jutra".into()), 0);
    dm_press(&mut scene, Button::Queue);
    scene.take_action();
    scene.social_result(View::Schedule("dm".into(), vec![]));
    dm_press(&mut scene, Button::New);
    scene
}
#[test]
fn a_direct_message_takes_its_time_from_the_calendar() {
    use super::tests::click;
    use stellarr_client::social::Plan;
    let mut scene = dm_editor(960, 640);
    let press = dm_press;
    // It opens on 9:00 tomorrow, as the channel's calendar does.
    assert_eq!(scene.social.extra.when(), "jutro o 9:00");
    assert!(!scene.social.extra.calendar);
    press(&mut scene, Button::Time);
    let a = scene.social_area();
    let (_, inner) = scene.social.extra.calendar_rect(&a).unwrap();
    let picker = scene.social.extra.time.as_ref().unwrap();
    let (first, x, y) = (inner.y..inner.y + inner.height as i32)
        .step_by(3)
        .flat_map(|y| {
            (inner.x..inner.x + inner.width as i32)
                .step_by(3)
                .map(move |x| (x, y))
        })
        .find_map(|(x, y)| match picker.hit(inner, x, y) {
            Some(Hit::Day(d)) if d != picker.day && picker.allowed(d) => Some((d, x, y)),
            _ => None,
        })
        .unwrap();
    click(&mut scene, Rect::new(x - 3, y - 4, 1, 1));
    assert_eq!(scene.social.extra.time.as_ref().unwrap().day, first);
    for e in [
        Event::Key(Key::SelectAll),
        Event::Text("14:30".into()),
        Event::Key(Key::Up),
        Event::Key(Key::PageDown),
        Event::Key(Key::Escape),
    ] {
        scene.event(e, 0);
    }
    // Escape closes the calendar and keeps the message.
    assert!(!scene.social.extra.calendar);
    assert!(scene.social.extra.open());
    press(&mut scene, Button::Submit);
    let day = clock::add_days(first, 1);
    let at = clock::utc_minute(clock::instant_at(day, 14, 45, &clock::zone()).unwrap());
    assert!(matches!(
        scene.take_action(),
        Some(Action::Social(Op::Plan(_, _, Plan::New { content, at: sent, .. })))
            if content == "Do jutra" && sent == at
    ));
    // A time that cannot be read is refused under the field.
    scene.social.pending = false;
    scene.social.extra.time_focus = true;
    for e in [Event::Key(Key::SelectAll), Event::Text("25:00".into())] {
        scene.event(e, 0);
    }
    press(&mut scene, Button::Submit);
    assert!(scene.take_action().is_none());
    assert_eq!(scene.social.notice, web!("composer.schedule.noTime"));
    assert!(scene.social.extra.calendar);
}
#[test]
#[ignore = "writes direct message calendar previews to STELLARR_PREVIEW_DIR"]
fn preview_direct_message_calendar() {
    for (w, h) in [(960, 640), (420, 760)] {
        let mut scene = dm_editor(w, h);
        for open in [false, true] {
            if open {
                dm_press(&mut scene, Button::Time);
            }
            let mut surface = Surface::new(w, h);
            scene.draw(&mut surface);
            let name = if open { "open" } else { "closed" };
            crate::room_header::preview(&surface, &format!("dm-calendar-{name}-{w}"));
        }
    }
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
    /// Closes the grid as its back button does.
    pub fn close(&mut self) {
        self.preview = None;
        self.panel.extra = Composer::default();
    }
    pub fn server(&mut self, names: Vec<String>) {
        self.server = names;
        if self.is_open() {
            self.panel.hover = None;
            self.panel.pressed = None;
            self.panel.home.focus = None;
            self.panel.extra.emoji(self.server.clone())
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
                Grid::new(&self.panel, area).draw(s, &self.panel, icons)
            })
        }
    }
    pub fn event(&mut self, e: &Event, area: Rect) -> Option<String> {
        if !self.is_open() {
            return None;
        }
        let p = &mut self.panel;
        let grid = Grid::new(p, area);
        let b = grid.event(p, e)?;
        p.hover = None;
        p.home.focus = None;
        let tool = &mut p.extra;
        match b {
            Button::Preview(code) => self.preview = Some(code),
            Button::Back => *tool = Composer::default(),
            Button::Cancel => {
                tool.scroll = 0;
                tool.text = Draft::default()
            }
            Button::Category(g) => grid.category(p, g),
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
            self.hover = None;
            self.home.focus = None;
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
            self.panel.hover = None;
            self.panel.home.focus = None;
            self.panel.extra.emoji.clone_from(&self.server);
            self.panel.extra.scroll = 0;
        }
    }
}
