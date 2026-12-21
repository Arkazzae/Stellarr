mod grid;
use super::emoji::EMOJI;
use super::*;
use crate::chat_ops::agenda::picker::{self, Hit, Part, Picker};
use grid::Grid;
use stellarr_client::{chat_ops::agenda::clock, social::Plan};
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
    scroll: usize,
    text: Draft,
    /// The day and time, from the calendar the channel's schedule uses.
    time: Option<Picker>,
    time_focus: bool,
    /// The calendar under the time field is open.
    calendar: bool,
}
/// The emoji grid, or the time for the draft. What waits is listed in the
/// scheduled dialog the bar over the field opens, as on the web.
#[derive(Default)]
enum Mode {
    #[default]
    Closed,
    Emoji,
    Edit,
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
    /// The draft's words and the calendar's time, as the web's clock opens
    /// its picker for the message being written.
    fn edit(&mut self, message: &str) {
        self.text = draft(message.into());
        self.time = Some(Picker::schedule(clock::zone(), None, None));
        self.time_focus = true;
        self.calendar = false;
        self.mode = Mode::Edit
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
            Mode::Edit => {
                list.push((Button::Input, Rect::new(a.x, 76, a.width, 34), ""));
                list.push((Button::Time, Rect::new(a.x, 128, a.width, 34), ""));
                list.push((
                    Button::Submit,
                    Rect::new(a.x, a.bottom + 5, 88, 34),
                    web!("settings.save"),
                ));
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
                match e {
                    e if tool.time_focus => tool.time_key(e),
                    Event::Text(t) => tool.text.insert(&t.replace(['\n', '\r'], " ")),
                    Event::Key(k) => tool.text.edit(k),
                    _ => {}
                }
                p.notice = "";
                p.home.focus = None;
                tool.scroll = 0;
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
            // The clock takes the draft to the calendar, as the web's opens
            // its picker for the message being written.
            Button::Queue if plain => {
                tool.edit(&p.field.body);
                return;
            }
            Button::Back => {
                *tool = Composer::default();
                return;
            }
            Button::Input | Button::Time => {
                tool.time_focus = b == Button::Time;
                tool.calendar = b == Button::Time;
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
            Button::Submit if plain && matches!(tool.mode, Mode::Edit) => {
                if tool.text.body.trim().is_empty() && p.files.is_empty() {
                    p.notice = tr!(
                        "Najpierw wpisz wiadomość lub dodaj plik.",
                        "Enter a message or attach a file first.",
                        "Erst Nachricht schreiben oder Datei anhängen."
                    );
                    return;
                }
                let at = match tool.time.as_ref().map(Picker::checked) {
                    Some(Ok(at)) => clock::utc_minute(at),
                    Some(Err(problem)) => {
                        p.notice = problem;
                        tool.calendar = true;
                        return;
                    }
                    None => return,
                };
                plan(Plan::New {
                    content: tool.text.body.clone(),
                    at,
                    paths: p.files.clone(),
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
    let title = match tool.mode {
        Mode::Emoji => unreachable!(),
        Mode::Edit => tr_fmt!("Termin · {}", "Time · {}", "Zeit · {}", clock::name()),
        Mode::Closed => return,
    };
    label(s, a.x + 78, 18, a.end, &title, 14, INK);
    {
        let file = p
            .files
            .iter()
            .filter_map(|path| path.file_name())
            .map(|n| n.to_string_lossy())
            .collect::<Vec<_>>()
            .join(", ");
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
    }
    for (b, r, t) in tool.buttons(&a) {
        let hot = p.hover.as_ref() == Some(&b) || p.home.focus.as_ref() == Some(&b);
        s.rounded(r, 8, if b == Button::Submit { BRAND } else { FIELD });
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
        } else {
            draw(
                s,
                r.x + (r.width as i32 - width(t, 13) as i32) / 2,
                r.y + 8,
                t,
                13,
                INK,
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
/// A plain conversation, open.
#[cfg(test)]
pub(super) fn dm_plain(w: u32, h: u32) -> ChatScene {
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
    scene
}
/// A plain conversation with a draft and its schedule editor open.
#[cfg(test)]
fn dm_editor(w: u32, h: u32) -> ChatScene {
    let mut scene = dm_plain(w, h);
    scene.event(Event::Text("Do jutra".into()), 0);
    // The clock takes the draft straight to the calendar.
    dm_press(&mut scene, Button::Queue);
    assert!(scene.take_action().is_none());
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
/// The author's messages: two waiting for "dm", one failed there, one
/// for another conversation and one for a channel.
#[cfg(test)]
fn dm_rows() -> Vec<stellarr_client::chat_ops::agenda::Scheduled> {
    use stellarr_client::chat_ops::agenda::{Destination, Scheduled};
    let row = |id: &str, to: Option<&str>, state: &str, days: i64| {
        let now = clock::Timestamp::now().as_millisecond();
        Scheduled {
            reply_to_message_id: None,
            attachments: vec![],
            failure: None,
            id: id.into(),
            content: Some(format!("Słowa {id}")),
            send_at: clock::Timestamp::from_millisecond(now + days * 86_400_000)
                .unwrap()
                .to_string(),
            state: state.into(),
            target: Destination {
                kind: if to.is_some() {
                    "conversation"
                } else {
                    "channel"
                }
                .into(),
                channel_name: to.is_none().then(|| "ogólny".into()),
                server_name: None,
                conversation_id: to.map(Into::into),
                channel_id: to.is_none().then(|| "c0".into()),
                server_id: to.is_none().then(|| "s".into()),
                elsewhere: false,
                channel_index: to.is_none().then_some(0),
            },
        }
    };
    vec![
        row("a", Some("dm"), "pending", 2),
        row("b", Some("dm"), "pending", 1),
        row("f", Some("dm"), "failed", -1),
        row("o", Some("other"), "pending", 1),
        row("c", None, "pending", 1),
    ]
}
#[test]
fn a_conversation_bar_opens_its_scheduled_messages_in_the_shared_list() {
    use stellarr_client::live::{Page as Read, Read as Ask};
    crate::language::sign_in(crate::language::Locale::Pl);
    let mut scene = dm_plain(960, 640);
    let shown = |scene: &ChatScene| {
        scene
            .social_buttons()
            .into_iter()
            .find(|b| b.0 == Button::ShowScheduled)
            .map(|b| b.1)
    };
    let bottom = scene.social_area().bottom;
    assert!(shown(&scene).is_none());
    let account = |scene: &mut ChatScene, rows| {
        let read = Ask {
            target: Target::AccountQueue,
            nonce: String::new(),
            user: "Leon".into(),
            server: "Klub".into(),
            channel: "ogólny".into(),
        };
        let channels = ["ogólny".to_string(), "podróże".to_string()];
        let view = stellarr_client::chat_ops::agenda::View::AccountQueue(rows);
        scene.refreshed(&channels, read, Ok(Read::Agenda(view)));
    };
    account(&mut scene, dm_rows());
    // Pending ones for this conversation; the bar lifts the conversation.
    assert_eq!(scene.dm_waiting().map(|w| w.count), Some(2));
    assert_eq!(scene.social_area().bottom, bottom - 35);
    let show = shown(&scene).expect("the bar's button");
    let field = scene.dm_probe().0;
    assert!(show.y < field.y && show.y + show.height as i32 > field.y - 35);
    // Tab reaches it before the field's plus, as the web's order has it.
    let order: Vec<_> = scene.social_buttons().into_iter().map(|b| b.0).collect();
    let at = |b: Button| order.iter().position(|o| *o == b).unwrap();
    assert!(at(Button::ShowScheduled) < at(Button::Browse));
    super::tests::click(&mut scene, show);
    // The channels' dialog, narrowed to this conversation, failed included;
    // nothing is read, the author's list is at hand.
    assert!(scene.take_action().is_none());
    let rows = |scene: &ChatScene| {
        let (only, ids) = scene.scheduled_list().unwrap();
        assert_eq!(only, Some("dm"));
        ids.into_iter().map(String::from).collect::<Vec<_>>()
    };
    assert_eq!(rows(&scene), ["b", "a", "f"]);
    let mut surface = Surface::new(960, 640);
    scene.draw(&mut surface);
    // A change elsewhere reaches the open list and the bar from the hub.
    scene.hear_scheduled(stellarr_client::live::Queued::Removed("a".into()));
    assert_eq!(rows(&scene), ["b", "f"]);
    assert_eq!(scene.dm_waiting().map(|w| w.count), Some(1));
    // Escape closes it over the conversation, which stays.
    scene.event(Event::Key(Key::Escape), 0);
    assert!(!scene.tools.is_open());
    assert!(scene.social.open);
    // An encrypted conversation holds nothing for later: no bar.
    use super::tests::{page, state};
    scene.social_result(View::Conversation(state(), "dm".into(), page(true)));
    assert_eq!(scene.dm_waiting(), None);
    assert!(shown(&scene).is_none());
}
#[test]
fn the_clock_schedules_the_draft_or_asks_for_one() {
    let mut scene = dm_plain(960, 640);
    dm_press(&mut scene, Button::Queue);
    assert!(scene.social.extra.open());
    dm_press(&mut scene, Button::Submit);
    assert!(scene.take_action().is_none());
    assert_eq!(
        scene.social.notice,
        "Najpierw wpisz wiadomość lub dodaj plik."
    );
    // Back leaves the draft as it was.
    dm_press(&mut scene, Button::Back);
    assert!(!scene.social.extra.open());
}
#[test]
#[ignore = "writes direct message bar previews to STELLARR_PREVIEW_DIR"]
fn preview_direct_message_bar() {
    use stellarr_client::live::{Page as Read, Read as Ask};
    for (w, h) in [(960, 640), (420, 760)] {
        let mut scene = dm_plain(w, h);
        let read = Ask {
            target: Target::AccountQueue,
            nonce: String::new(),
            user: "Leon".into(),
            server: "Klub".into(),
            channel: "ogólny".into(),
        };
        let view = stellarr_client::chat_ops::agenda::View::AccountQueue(dm_rows());
        scene.refreshed(&["ogólny".into()], read, Ok(Read::Agenda(view)));
        let mut surface = Surface::new(w, h);
        scene.draw(&mut surface);
        crate::room_header::preview(&surface, &format!("dm-bar-{w}"));
        scene.show_dm_scheduled();
        let mut surface = Surface::new(w, h);
        scene.draw(&mut surface);
        crate::room_header::preview(&surface, &format!("dm-bar-list-{w}"));
    }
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
            Mode::Emoji if self.can_call(c) => Target::Emoji,
            _ => return None,
        };
        Some((target, &self.extra.nonce))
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
