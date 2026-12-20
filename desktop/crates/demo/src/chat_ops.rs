//! Channel dialogs operate on immutable message IDs, never row positions.
use super::*;
use std::{path::PathBuf, sync::Arc};
use stellarr_client::{
    Message as Wire,
    chat_ops::{Op, ResultView},
    new_message_id,
};

impl Row {
    fn wire(&self) -> Option<&Arc<Wire>> {
        self.remote.as_ref()?.raw.as_ref()
    }
    pub(super) fn extra_height(&self, _column: u32) -> u32 {
        let Some(m) = self.wire() else { return 0 };
        24 * (u32::from(m.pinned_at.is_some())
            + m.embeds.len() as u32
            + u32::from(
                m.reactions
                    .iter()
                    .any(|r| r.emoji != stellarr_client::HEART),
            ))
            + m.attachments
                .iter()
                .map(|a| {
                    if a.content_type.starts_with("image/") {
                        84
                    } else {
                        28
                    }
                })
                .sum::<u32>()
            + m.poll
                .as_ref()
                .map_or(0, |p| 34 + 28 * p.answers.len() as u32)
    }
}
const REACTIONS: [(&str, &str); 9] = [
    ("👍", "Super"),
    ("❤️", "Serce"),
    ("😂", "Śmiech"),
    ("🔥", "Ogień"),
    ("🎉", "Świętowanie"),
    ("👀", "Patrzę"),
    ("😮", "Wow"),
    ("😢", "Smutek"),
    ("👎", "Nie podoba mi się"),
];
fn reaction(emoji: &str) -> &str {
    REACTIONS
        .iter()
        .find(|r| r.0 == emoji)
        .map_or(emoji, |r| r.1)
}

#[derive(Clone)]
enum Pick {
    Run(Op),
    Search(&'static str),
    Poll,
    Create(bool),
    Upload(PathBuf),
    Reply(String),
    Detail(Arc<Wire>),
    Palette(Arc<Wire>),
    Custom(Arc<Wire>),
    Copy(String),
    Close,
}
type Choice = (String, Pick);
fn run(name: impl Into<String>, op: Op) -> Choice {
    (name.into(), Pick::Run(op))
}
fn react(m: &Wire, emoji: &str) -> Choice {
    let r = m.reactions.iter().find(|r| r.emoji == emoji);
    let add = !r.is_some_and(|r| r.mine);
    run(
        format!(
            "{}   {}    {}",
            if add { "+" } else { "Usuń" },
            reaction(emoji),
            r.map_or(0, |r| r.count)
        ),
        Op::React(m.id.clone(), emoji.into(), add),
    )
}

#[derive(Default)]
pub(super) struct Tools {
    title: String,
    hint: String,
    choices: Vec<Choice>,
    edit: Draft,
    selected: usize,
    first: usize,
    down: Option<usize>,
    busy: bool,
    error: String,
    nonce: String,
    message: Option<Arc<Wire>>,
}
impl Tools {
    pub(super) fn is_open(&self) -> bool {
        !self.title.is_empty()
    }
    fn show(&mut self, title: impl Into<String>, hint: &str, mut choices: Vec<Choice>) {
        choices.push(("Zamknij".into(), Pick::Close));
        *self = Self {
            title: title.into(),
            hint: hint.into(),
            choices,
            nonce: new_message_id(),
            ..Self::default()
        }
    }
    fn detail(&mut self, m: Arc<Wire>, me: &str) {
        let id = m.id.clone();
        let mut items = vec![];
        if let Some(p) = &m.poll {
            if p.ended_at.is_none() {
                for a in &p.answers {
                    let mut votes = p.mine.clone().unwrap_or_default();
                    let selected = votes.contains(&a.id);
                    if selected {
                        votes.retain(|v| *v != a.id)
                    } else {
                        if !p.multiple {
                            votes.clear()
                        }
                        votes.push(a.id)
                    }
                    items.push(run(
                        format!(
                            "{}   {}   ·   {}",
                            if selected { "Cofnij głos" } else { "Głosuj" },
                            a.text,
                            a.votes
                        ),
                        Op::Vote(id.clone(), votes),
                    ))
                }
                if m.author.id == me {
                    items.push(run("Zakończ ankietę", Op::End(id.clone())))
                }
            }
        }
        for f in &m.attachments {
            items.push(run(
                format!("Pobierz   ·   {}", f.name),
                Op::Download(id.clone(), f.id.clone()),
            ))
        }
        items.push(("Dodaj reakcję".into(), Pick::Palette(m.clone())));
        for r in &m.reactions {
            items.push(react(&m, &r.emoji))
        }
        items.push(run(
            "Otwórz wątek",
            Op::Thread(
                m.reply_to
                    .as_ref()
                    .map_or_else(|| id.clone(), |q| q.id.clone()),
            ),
        ));
        items.push(run(
            if m.pinned_at.is_some() {
                "Odepnij"
            } else {
                "Przypnij"
            },
            Op::Pin(id, m.pinned_at.is_none()),
        ));
        if !m.content.is_empty() {
            items.push(("Kopiuj wiadomość".into(), Pick::Copy(m.content.clone())));
        }
        for e in &m.embeds {
            items.push((
                format!("Kopiuj link   ·   {}", e.domain),
                Pick::Copy(e.url.clone()),
            ))
        }
        self.show(
            m.poll
                .as_ref()
                .map_or_else(|| m.author.display_name.clone(), |p| p.question.clone()),
            "",
            items,
        );
        self.message = Some(m);
    }
}

fn results(rows: Vec<Wire>) -> Vec<Choice> {
    rows.into_iter()
        .map(|m| {
            let text = m
                .poll
                .as_ref()
                .map(|p| &p.question)
                .or_else(|| m.attachments.first().map(|f| &f.name))
                .unwrap_or(&m.content);
            (
                format!(
                    "{}   ·   {}",
                    m.author.display_name,
                    text.chars()
                        .take(120)
                        .collect::<String>()
                        .replace('\n', " ")
                ),
                Pick::Detail(Arc::new(m)),
            )
        })
        .collect()
}
impl ChatScene {
    pub(super) fn open_more(&mut self, i: usize) {
        if let Some(m) = self.room().messages.get(i).and_then(Row::wire).cloned() {
            self.tools.detail(m, &self.shell.me_id)
        }
    }
    pub(super) fn open_attach(&mut self) {
        self.tools.show(
            "Przeciągnij plik do okna czatu",
            "",
            vec![
                ("Utwórz ankietę".into(), Pick::Poll),
                run("Wątki", Op::Threads),
                run("Przypięte wiadomości", Op::Pins),
            ],
        )
    }
    pub(super) fn open_search(&mut self) {
        self.tools.show(
            "Wyszukaj na kanale",
            "Wpisz tekst lub przeglądaj historię",
            vec![
                ("Wszystkie wiadomości".into(), Pick::Search("all")),
                ("Multimedia".into(), Pick::Search("media")),
                ("Linki".into(), Pick::Search("links")),
                run("Wątki", Op::Threads),
                run("Przypięte wiadomości", Op::Pins),
            ],
        )
    }
    pub fn chat_result(&mut self, i: usize, result: ResultView) {
        if self.active != i || !self.tools.busy {
            return;
        }
        self.tools.busy = false;
        match result {
            ResultView::Error(e) => self.tools.error = e.into(),
            ResultView::Done => {
                self.tools = Tools::default();
                self.notice("");
            }
            ResultView::Saved(path) => self.tools.show(
                "Zapisano w Downloads",
                "",
                vec![(
                    format!("Kopiuj ścieżkę   ·   {}", path.display()),
                    Pick::Copy(path.display().to_string()),
                )],
            ),
            ResultView::Rows(rows, next) => {
                let mut items = results(rows);
                if let Some(next) = next {
                    items.push(run("Następna strona", next))
                }
                self.tools.show(
                    if items.is_empty() {
                        "Brak wyników"
                    } else {
                        "Wiadomości"
                    },
                    "",
                    items,
                )
            }
            ResultView::Threads(rows) => {
                let items = rows
                    .into_iter()
                    .map(|t| {
                        run(
                            format!(
                                "{} odpowiedzi   ·   {}   ·   {}",
                                t.reply_count, t.root.author_name, t.root.preview
                            ),
                            Op::Thread(t.root.id),
                        )
                    })
                    .collect::<Vec<_>>();
                self.tools.show(
                    if items.is_empty() {
                        "Brak wątków"
                    } else {
                        "Wątki"
                    },
                    "",
                    items,
                )
            }
            ResultView::Thread(id, rows) => {
                let mut items = vec![("Wyślij odpowiedź".into(), Pick::Reply(id))];
                items.extend(results(rows));
                self.tools.show("Wątek", "Odpowiedz w wątku", items)
            }
            ResultView::Emoji(id, emoji) => {
                if let Some(m) = self.tools.message.clone().filter(|m| m.id == id) {
                    let items = emoji.iter().map(|e| react(&m, e)).collect();
                    self.tools.show(
                        if emoji.is_empty() {
                            "Brak emoji serwera"
                        } else {
                            "Emoji serwera"
                        },
                        "",
                        items,
                    )
                }
            }
        }
    }

    fn choose(&mut self, i: usize) {
        let Some((_, pick)) = self.tools.choices.get(i).cloned() else {
            return;
        };
        let text = self.tools.edit.body.trim();
        let nonce = self.tools.nonce.clone();
        let op = match pick {
            Pick::Close => {
                self.tools = Tools::default();
                return;
            }
            Pick::Run(op) => op,
            Pick::Copy(value) => {
                self.action = Some(Action::Copy(value));
                self.tools = Tools::default();
                return;
            }
            Pick::Search(kind) => Op::Index {
                kind,
                query: text.into(),
                cursor: None,
            },
            Pick::Upload(path) => Op::Upload(path, text.into(), nonce),
            Pick::Reply(id) => {
                if text.is_empty() {
                    self.tools.error = "Wpisz odpowiedź.".into();
                    return;
                }
                Op::Reply(id, text.into(), nonce)
            }
            Pick::Detail(m) => {
                self.tools.detail(m, &self.shell.me_id);
                return;
            }
            Pick::Palette(m) => {
                let mut items = vec![run("Emoji serwera", Op::Emoji(m.id.clone()))];
                items.extend(REACTIONS.iter().map(|(e, _)| react(&m, e)));
                items.push(("Użyj wpisanego emoji".into(), Pick::Custom(m.clone())));
                self.tools
                    .show("Reakcje", "Wklej emoji lub wpisz :nazwę:", items);
                self.tools.message = Some(m);
                return;
            }
            Pick::Custom(m) => {
                if text.is_empty() {
                    self.tools.error = "Wpisz emoji.".into();
                    return;
                }
                let (_, Pick::Run(op)) = react(&m, text) else {
                    unreachable!()
                };
                op
            }
            Pick::Poll => {
                self.tools.show(
                    "Nowa ankieta   ·   24 godziny",
                    "Pytanie | odpowiedź 1 | odpowiedź 2",
                    vec![
                        ("Utwórz   ·   jeden wybór".into(), Pick::Create(false)),
                        ("Utwórz   ·   wiele wyborów".into(), Pick::Create(true)),
                    ],
                );
                return;
            }
            Pick::Create(multiple) => {
                let mut parts = text.split('|').map(str::trim);
                let question = parts.next().unwrap_or_default().to_owned();
                let answers = parts.map(str::to_owned).collect::<Vec<_>>();
                if question.is_empty() || answers.len() < 2 || answers.iter().any(String::is_empty)
                {
                    self.tools.error =
                        "Oddziel pytanie i co najmniej dwie odpowiedzi znakiem |.".into();
                    return;
                }
                Op::Poll {
                    question,
                    answers,
                    multiple,
                    duration: "1d",
                    nonce,
                }
            }
        };
        self.tools.busy = true;
        self.tools.error.clear();
        self.action = Some(Action::Chat(self.active, op));
    }
    fn tools_rect(&self) -> (Rect, i32, usize) {
        let g = &self.geometry;
        let w = g.w.saturating_sub(24).min(540);
        let top = if self.tools.hint.is_empty() { 56 } else { 108 };
        let count = ((g.h.saturating_sub(top + 72) / 40) as usize)
            .max(1)
            .min(self.tools.choices.len());
        let h = top + count as u32 * 40 + 44;
        (
            Rect::new(
                ((g.w - w) / 2) as i32,
                (g.h.saturating_sub(h) / 2) as i32,
                w,
                h,
            ),
            top as i32,
            count,
        )
    }
    pub(super) fn tools_event(&mut self, e: &Event) -> bool {
        if self.live.is_none() {
            return false;
        }
        if !self.tools.busy
            && let Event::Drop(path) = e
            && (!self.tools.is_open()
                || self
                    .tools
                    .choices
                    .iter()
                    .any(|(_, p)| matches!(p, Pick::Poll)))
        {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            self.tools.show(
                format!("Załącznik   ·   {name}"),
                "Opcjonalny opis",
                vec![(
                    format!("Wyślij do #{}", self.channel(self.active)),
                    Pick::Upload(path.clone()),
                )],
            );
            return true;
        }
        if !self.tools.is_open() {
            return false;
        }
        if self.tools.busy {
            return true;
        }
        let (r, top, count) = self.tools_rect();
        let t = &mut self.tools;
        let hit = |pos: Option<(i32, i32)>| {
            let (x, y) = pos?;
            let n = y - r.y - top;
            (x >= r.x + 12 && x < r.x + r.width as i32 - 12 && n >= 0 && n < 40 * count as i32)
                .then_some(t.first + (n.max(0) / 40) as usize)
        };
        match e {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                if let Some(i) = hit(self.pointer) {
                    t.selected = i
                }
            }
            Event::Blur | Event::Leave => {
                self.pointer = None;
                t.down = None
            }
            Event::Down => t.down = hit(self.pointer),
            Event::Up => {
                if let Some(i) = t.down.take().filter(|&i| Some(i) == hit(self.pointer)) {
                    self.choose(i)
                }
                return true;
            }
            Event::Key(Key::Escape) => {
                self.tools = Tools::default();
                return true;
            }
            Event::Key(Key::Enter) => {
                let i = t.selected;
                self.choose(i);
                return true;
            }
            Event::Key(Key::Down) | Event::Tab { reverse: false } => {
                t.selected = (t.selected + 1) % t.choices.len()
            }
            Event::Key(Key::Up) | Event::Tab { reverse: true } => {
                t.selected = (t.selected + t.choices.len() - 1) % t.choices.len()
            }
            Event::Scroll(d) => {
                t.selected = t
                    .selected
                    .saturating_add_signed(d.signum() as isize)
                    .min(t.choices.len() - 1)
            }
            Event::Text(value) if !t.hint.is_empty() => {
                t.edit.insert(&value.replace(['\n', '\r'], " "));
                t.nonce = new_message_id();
                t.error.clear();
                t.selected = if t.message.is_some() {
                    t.choices.len() - 2
                } else {
                    0
                };
            }
            Event::Key(k) if !t.hint.is_empty() => {
                t.edit.edit(*k);
                if matches!(k, Key::Delete | Key::Backspace) {
                    t.nonce = new_message_id()
                }
            }
            _ => {}
        }
        t.first = t
            .first
            .min(t.choices.len() - count)
            .min(t.selected)
            .max((t.selected + 1).saturating_sub(count));
        true
    }
    pub(super) fn draw_tools(&self, s: &mut Surface) {
        let t = &self.tools;
        if !t.is_open() {
            return;
        }
        let (r, top, count) = self.tools_rect();
        s.fill(
            Rect::new(0, 0, self.geometry.w, self.geometry.h),
            Color::rgba(0, 0, 0, 150),
        );
        s.rounded(r, 15, PANEL);
        s.border(r, 15, 1, LINE);
        let x = r.x + 16;
        let w = r.width.saturating_sub(32);
        s.with_clip(Rect::new(x, r.y, w, r.height), |s| {
            draw(s, x + 8, r.y + 17, &t.title, 18, INK);
            if !t.hint.is_empty() {
                s.rounded(Rect::new(x, r.y + 54, w, 40), 8, ROOM);
                if t.edit.body.is_empty() {
                    draw(s, x + 10, r.y + 65, &t.hint, 14, DIM)
                } else {
                    let caret = width(&t.edit.body[..t.edit.caret], 15);
                    let left = x + 10 - caret.saturating_sub(w.saturating_sub(26)) as i32;
                    draw(s, left, r.y + 65, &t.edit.body, 15, INK);
                    s.fill(Rect::new(left + caret as i32, r.y + 64, 1, 20), LILAC)
                }
            }
            let start = t.first.min(t.choices.len() - count);
            for (j, (name, _)) in t.choices.iter().skip(start).take(count).enumerate() {
                let y = r.y + top + j as i32 * 40;
                let active = start + j == t.selected;
                if active {
                    s.rounded(Rect::new(x, y, w, 36), 8, BRAND)
                }
                draw(s, x + 10, y + 9, name, 15, if active { INK } else { BODY });
            }
            let hint = if t.busy {
                "Wysyłanie żądania…".to_string()
            } else if !t.error.is_empty() {
                t.error.clone()
            } else {
                format!(
                    "{} / {}     Enter   wybierz     Esc   zamknij",
                    t.selected + 1,
                    t.choices.len()
                )
            };
            draw(
                s,
                x + 8,
                r.y + r.height as i32 - 32,
                &hint,
                13,
                if t.error.is_empty() {
                    DIM
                } else {
                    rgb(255, 131, 136)
                },
            );
        });
    }
    pub(super) fn draw_extra(&self, s: &mut Surface, i: usize, x: i32, mut y: i32) {
        let Some(m) = self.room().messages[i].wire() else {
            return;
        };
        let w = self.geometry.column().min(480);
        s.with_clip(
            Rect::new(x, y, w, self.room().messages[i].extra_height(w)),
            |s| {
                if m.pinned_at.is_some() {
                    draw(s, x, y, "Przypięta wiadomość", 13, LILAC);
                    y += 24;
                }
                if let Some(p) = &m.poll {
                    draw(
                        s,
                        x,
                        y,
                        &format!(
                            "{}   ·   {} głosujących{}",
                            p.question,
                            p.voters,
                            if p.ended_at.is_some() {
                                "   ·   koniec"
                            } else {
                                ""
                            }
                        ),
                        15,
                        INK,
                    );
                    y += 30;
                    for a in &p.answers {
                        let mine = p.mine.as_ref().is_some_and(|v| v.contains(&a.id));
                        s.rounded(Rect::new(x, y, w, 24), 6, PANEL);
                        let fraction = (w as u64 * a.votes.min(p.voters) as u64
                            / p.voters.max(1) as u64) as u32;
                        if fraction > 0 {
                            s.rounded(
                                Rect::new(x, y, fraction, 24),
                                6,
                                if mine { BRAND } else { LINE },
                            )
                        }
                        draw(
                            s,
                            x + 8,
                            y + 3,
                            &format!(
                                "{}{}   ·   {}",
                                if mine { "Twój głos   " } else { "" },
                                a.votes,
                                a.text
                            ),
                            14,
                            INK,
                        );
                        y += 28;
                    }
                    y += 4;
                }
                for f in &m.attachments {
                    let image = f.content_type.starts_with("image/");
                    if image {
                        let url = f
                            .preview_url
                            .clone()
                            .unwrap_or_else(|| format!("/assets/{}", f.id));
                        self.draw_image(s, &url, Rect::new(x, y, 76, 76), false);
                    }
                    draw(
                        s,
                        x + if image { 86 } else { 0 },
                        y + 4,
                        &format!("{}   ·   {} KB", f.name, f.size.div_ceil(1024)),
                        14,
                        LILAC,
                    );
                    y += if image { 84 } else { 28 };
                }
                for e in &m.embeds {
                    draw(
                        s,
                        x,
                        y,
                        &format!("{}   ·   {}", e.domain, e.title.as_deref().unwrap_or("")),
                        14,
                        LILAC,
                    );
                    y += 24;
                }
                let mut dx = x;
                for r in m
                    .reactions
                    .iter()
                    .filter(|r| r.emoji != stellarr_client::HEART)
                {
                    let label = format!("{} {}", reaction(&r.emoji), r.count);
                    draw(s, dx, y, &label, 13, if r.mine { LILAC } else { BODY });
                    dx += width(&label, 13) as i32 + 18;
                    if dx >= x + w as i32 {
                        break;
                    }
                }
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scene() -> ChatScene {
        ChatScene::connected(840, 600, "Home".into(), "Me".into(), vec!["channel".into()])
    }
    #[test]
    fn drop_requires_confirmation_and_preserves_retry_id() {
        let mut scene = scene();
        scene.open_attach();
        scene.event(Event::Drop("file.png".into()), 0);
        assert!(scene.take_action().is_none());
        scene.event(Event::Key(Key::Escape), 0);
        assert!(scene.take_action().is_none());
        scene.event(Event::Drop("file.png".into()), 0);
        scene.event(Event::Text("opis".into()), 0);
        scene.event(Event::Key(Key::Enter), 0);
        let first = scene.take_action();
        assert!(matches!(&first,Some(Action::Chat(0,Op::Upload(_,s,_))) if s=="opis"));
        scene.chat_result(0, ResultView::Error("error"));
        scene.event(Event::Key(Key::Enter), 0);
        assert_eq!(scene.take_action(), first);
    }
    #[test]
    fn create_poll_search_and_render() {
        let mut scene = scene();
        scene.open_attach();
        scene.event(Event::Key(Key::Enter), 0);
        scene.event(Event::Text("Pytanie | A | B".into()), 0);
        scene.draw(&mut Surface::new(840, 600));
        scene.event(Event::Key(Key::Enter), 0);
        assert!(
            matches!(scene.take_action(),Some(Action::Chat(0,Op::Poll{answers,..})) if answers==["A","B"])
        );
        scene.chat_result(0, ResultView::Done);
        scene.open_search();
        scene.event(Event::Text("Żółć".into()), 0);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(
            matches!(scene.take_action(),Some(Action::Chat(0,Op::Index{query,..})) if query=="Żółć")
        );
    }
}
