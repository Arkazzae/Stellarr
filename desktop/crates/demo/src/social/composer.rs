use super::*;
use stellarr_client::{
    chat_ops::agenda::{Scheduled, utc_after},
    social::Plan,
};
const EMOJI: [(&str, &str); 24] = [
    ("😀", "Uśmiech"),
    ("😂", "Śmiech"),
    ("😍", "Zachwyt"),
    ("😊", "Radość"),
    ("😉", "Mrugnięcie"),
    ("🥳", "Impreza"),
    ("😮", "Wow"),
    ("😢", "Smutek"),
    ("😅", "Uff"),
    ("😎", "Super"),
    ("🤔", "Myślę"),
    ("😴", "Śpię"),
    ("👍", "Tak"),
    ("👎", "Nie"),
    ("👏", "Brawo"),
    ("👋", "Cześć"),
    ("🙏", "Dzięki"),
    ("🤝", "Zgoda"),
    ("❤️", "Serce"),
    ("🔥", "Ogień"),
    ("🎉", "Święto"),
    ("👀", "Patrzę"),
    ("🚀", "Start"),
    ("✨", "Iskry"),
];

#[derive(Default)]
pub(super) struct Composer {
    mode: Mode,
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
        self.emoji = values;
        self.mode = Mode::Emoji;
        self.scroll = 0;
    }
    pub fn list(&mut self, rows: Vec<Scheduled>) {
        *self = Self {
            mode: Mode::List,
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
            m.and_then(|m| m.send_at.get(..16))
                .map(|d| d.replace('T', " "))
                .unwrap_or_else(|| utc_after(60)),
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
                let q = self.text.body.trim().to_lowercase();
                EMOJI
                    .iter()
                    .enumerate()
                    .map(|(i, (value, label))| (i, format!("{value}  {label}")))
                    .chain(
                        self.emoji
                            .iter()
                            .enumerate()
                            .map(|(i, name)| (EMOJI.len() + i, name.clone())),
                    )
                    .filter(|(_, name)| name.to_lowercase().contains(&q))
                    .collect()
            }
            Mode::List => self
                .rows
                .iter()
                .enumerate()
                .map(|(i, m)| {
                    let at = m.send_at.get(..16).unwrap_or_default().replace('T', " ");
                    (
                        i,
                        format!(
                            "{}{at}  ·  {}",
                            if m.failure.is_some() {
                                "Błąd · "
                            } else {
                                ""
                            },
                            m.content.as_deref().unwrap_or("Załącznik")
                        ),
                    )
                })
                .collect(),
            _ => vec![],
        }
    }
    fn visible(area: &BoxArea) -> usize {
        ((area.bottom - 63) / 38).max(1) as usize
    }
    pub fn buttons(&self, a: &BoxArea) -> Vec<(Button, Rect, &'static str)> {
        let mut list = vec![(Button::Back, Rect::new(a.x, 12, 65, 32), "Wróć")];
        match self.mode {
            Mode::Edit(i) => {
                list.push((Button::Input, Rect::new(a.x, 76, a.width, 34), ""));
                list.push((Button::Time, Rect::new(a.x, 128, a.width, 34), ""));
                let y = a.bottom + 5;
                list.push((Button::Submit, Rect::new(a.x, y, 88, 34), "Zapisz"));
                if i.is_some() {
                    list.push((
                        Button::Deliver,
                        Rect::new(a.x + 94, y, 107, 34),
                        "Wyślij teraz",
                    ));
                    list.push((Button::Cancel, Rect::new(a.x + 207, y, 76, 34), "Usuń"));
                }
            }
            Mode::List | Mode::Emoji => {
                list.push(if matches!(self.mode, Mode::Emoji) {
                    (Button::Input, Rect::new(a.x, 56, a.width, 34), "")
                } else {
                    (
                        Button::New,
                        Rect::new(a.x, 56, a.width, 34),
                        "+ Zaplanuj bieżący szkic",
                    )
                });
                for (n, (i, _)) in self
                    .items()
                    .into_iter()
                    .skip(self.scroll)
                    .take(Self::visible(a))
                    .enumerate()
                {
                    list.push((
                        Button::Item(i),
                        Rect::new(a.x, 99 + n as i32 * 38, a.width, 34),
                        "",
                    ))
                }
            }
            Mode::Closed => {}
        }
        list
    }
}
impl ChatScene {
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
            Event::Scroll(d) if !p.pending => {
                let max = tool.items().len().saturating_sub(Composer::visible(&a));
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
            Button::Emoji if allowed => Op::Emoji,
            Button::Queue if plain => plan(Plan::List),
            Button::Back => {
                if tool.confirm.take().is_none() {
                    if matches!(tool.mode, Mode::Edit(_)) {
                        tool.mode = Mode::List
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
                if p.field.body.trim().is_empty() && p.file.is_none() {
                    p.notice = "Najpierw wpisz wiadomość lub dodaj plik.";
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
            Button::Submit if plain => match tool.mode {
                Mode::Edit(Some(i)) => plan(Plan::Edit(
                    tool.rows[i].id.clone(),
                    tool.text.body.clone(),
                    tool.time.body.clone(),
                )),
                Mode::Edit(None) => plan(Plan::New {
                    content: tool.text.body.clone(),
                    at: tool.time.body.clone(),
                    file: p.file.clone(),
                }),
                _ => return,
            },
            Button::Cancel | Button::Deliver if plain => {
                let Mode::Edit(Some(i)) = tool.mode else {
                    return;
                };
                if tool.confirm.as_ref() != Some(&b) {
                    tool.confirm = Some(b);
                    p.notice = "Potwierdź ponownie dla zapisanej wersji.";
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
        let p = &self.social;
        let tool = &p.extra;
        let items = tool.items();
        let title = match tool.mode {
            Mode::Emoji => "Emoji",
            Mode::Edit(_) => "Termin wysyłki · UTC",
            _ => "Zaplanowane · UTC",
        };
        label(s, a.x + 78, 18, a.end, title, 16, INK);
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
                    p.file
                        .as_ref()
                        .and_then(|path| path.file_name())
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                });
            label(s, a.x, 54, a.end, &format!("Wiadomość  {file}"), 13, DIM);
            draw(s, a.x, 111, "RRRR-MM-DD GG:MM", 12, DIM);
            if a.bottom >= 242 {
                label(
                    s,
                    a.x,
                    179,
                    a.end,
                    "Bez E2EE · serwer odczyta treść i pliki.",
                    14,
                    LILAC,
                );
            }
        } else if items.is_empty() {
            draw(s, a.x, 105, "Brak pozycji", 14, DIM)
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
                        draw(s, x, r.y + 7, "Szukaj emoji", 14, DIM)
                    }
                    draw(s, x, r.y + 7, &f.body, 14, INK);
                    if active {
                        s.fill(Rect::new(x + caret, r.y + 7, 1, 20), INK)
                    }
                });
            } else if let Button::Item(i) = b {
                if let Some((_, name)) = items.iter().find(|(k, _)| *k == i) {
                    label(s, r.x + 10, r.y + 7, a.end - 8, name, 14, INK)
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
                "Planowanie… Esc · przerwij"
            } else if p.pending {
                "Łączenie…"
            } else {
                p.notice
            },
            13,
            LILAC,
        );
    }
}
