//! The shared tools dialog owns the entire wizard. Only the mask ever reaches Draft.
mod sheet;
use super::{
    Action, ChatScene, Choice, Event, Key, Op, Pick, Request, ResultView, Tools, new_message_id,
};
use std::collections::{HashMap, HashSet};
use stellarr_client::chat_ops::servers::{
    self,
    import::{
        Entry, History as Mode, Kind, Options as Plan, Preview, Reply, Sources as Catalog, State,
        Status, Task, Token, View, cutoff,
    },
};
use stellarr_client::tr;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::chat_ops) enum Step {
    Latest,
    Connect,
    Fetch,
    Sources,
    Source(usize),
    Install,
    Refresh,
    Channels,
    Toggle(usize),
    Section(usize),
    All,
    Search,
    Portal,
    TokenField,
    Rename,

    Structure,
    History,
    Since,
    Date,
    Threads,
    Review,
    Start,
    Progress,
    Poll,
    Resume,
    Retry,
    Discard,
    Delete,
    Open,
    Info,
}
use Step::*;
#[derive(Default)]
pub(in crate::chat_ops) struct Wizard {
    secret: Token,
    masked: bool,
    sources: Option<Catalog>,
    source: String,
    preview: Option<Preview>,
    name: crate::Draft,
    search: crate::Draft,
    filter: String,
    page: Option<Step>,
    scroll: u32,
    list_start: usize,
    channel_count: usize,
    selected: HashSet<String>,
    history: Option<Mode>,
    threads: bool,
    date: String,
    job: Option<Status>,
    tracking: Option<String>,
    destination: Option<usize>,
    now: u64,
    next: Option<u64>,
    pending: Option<Step>,
}
fn row(label: impl Into<String>, step: Step) -> Choice {
    (label.into(), Pick::Import(step))
}
fn back(step: Step) -> Choice {
    row(web!("activities.back"), step)
}
fn title() -> &'static str {
    tr!(
        "Importuj z Discorda",
        "Import from Discord",
        "Aus Discord importieren"
    )
}
pub(super) fn menu() -> Choice {
    row(title(), Latest)
}
fn problem(code: &str) -> &'static str {
    match code {
        "discord-invalid-token" => tr!(
            "Nieprawidłowy token",
            "Invalid bot token",
            "Ungültiger Bot-Token"
        ),
        "discord-bot-access" | "access" => {
            tr!("Brak dostępu", "Access denied", "Zugriff verweigert")
        }
        "discord-message-content" => tr!(
            "Włącz Message Content",
            "Enable Message Content",
            "Message Content aktivieren"
        ),
        "discord-history-restricted" => tr!(
            "Brak dostępu do historii",
            "History access denied",
            "Kein Zugriff auf Verlauf"
        ),
        "discord-no-history-channels" => tr!(
            "Brak kanałów z historią",
            "No channels with history",
            "Keine Kanäle mit Verlauf"
        ),
        "discord-selection-changed" => tr!(
            "Odśwież listę kanałów",
            "Refresh channel list",
            "Kanalliste aktualisieren"
        ),
        "discord-rate-limited" | "discord-import-busy" => tr!(
            "Spróbuj później",
            "Try again later",
            "Später erneut versuchen"
        ),
        "discord-interrupted" => tr!(
            "Przerwano import",
            "Import interrupted",
            "Import unterbrochen"
        ),
        "discord-write-failed" => tr!("Błąd zapisu", "Write failed", "Schreibfehler"),
        "discord-media-storage-limit" | "discord-media-user-quota" => tr!(
            "Brak miejsca na pliki",
            "Storage limit reached",
            "Speicherlimit erreicht"
        ),
        "missing" => tr!(
            "Nie znaleziono importu",
            "Import unavailable",
            "Import nicht gefunden"
        ),
        "discord-invalid-selection" => {
            tr!("Sprawdź wybór", "Check your selection", "Auswahl prüfen")
        }
        _ => tr!(
            "Błąd importu. Spróbuj ponownie.",
            "Import error. Try again.",
            "Importfehler. Erneut versuchen."
        ),
    }
}
impl Wizard {
    fn send(&mut self, t: &mut Tools, step: Step, task: Task) -> Op {
        self.next = None;
        self.pending = Some(step);
        t.nonce = new_message_id();
        Op::Servers(Request::Import(Box::new(
            self.secret.request(t.nonce.clone(), task),
        )))
    }
    fn visible(&self) -> impl Iterator<Item = (usize, &Entry)> {
        self.preview
            .iter()
            .flat_map(|p| p.channels.iter())
            .enumerate()
            .filter(|(_, c)| self.filter.is_empty() || c.name.to_lowercase().contains(&self.filter))
    }
    fn options(&self) -> Result<Plan, &'static str> {
        let invalid = problem("discord-invalid-selection");
        let p = self.preview.as_ref().ok_or(invalid)?;
        let history = self.history.clone().ok_or(invalid)?;
        let copy = !matches!(history, Mode::Structure);
        let name = self.name.body.trim();
        if name.is_empty() || name.chars().count() > 80 || self.selected.is_empty() {
            return Err(invalid);
        }
        if copy && !p.message_content {
            return Err(problem("discord-message-content"));
        }
        let mut ids = Vec::new();
        let mut any = false;
        for c in p.channels.iter().filter(|c| self.selected.contains(&c.id)) {
            ids.push(c.id.clone());
            if copy && (c.has_own_messages || (self.threads && c.kind == Kind::Text)) {
                if !c.can_copy_history {
                    return Err(problem("discord-history-restricted"));
                }
                any = true;
            }
        }
        if ids.len() != self.selected.len() {
            return Err(invalid);
        }
        if copy && !any {
            return Err(problem("discord-no-history-channels"));
        }
        Ok(Plan {
            source_id: self.source.clone(),
            name: name.into(),
            channel_ids: ids,
            history,
            include_threads: copy && self.threads,
        })
    }
    fn channel_rows(&self, p: &Preview) -> Vec<Choice> {
        let mut rows = vec![row("", Rename), row("", Search), row("", All)];
        let mut groups = HashMap::<_, Vec<_>>::new();
        let sections: HashSet<_> = p.sections.iter().map(|s| s.id.as_str()).collect();
        for (i, c) in self.visible() {
            let section = c.section_id.as_deref().filter(|id| sections.contains(id));
            groups
                .entry(section)
                .or_default()
                .push(row(&c.name, Toggle(i)));
        }
        if let Some(channels) = groups.remove(&None) {
            rows.extend(channels)
        }
        for (i, s) in p.sections.iter().enumerate() {
            if let Some(channels) = groups.remove(&Some(s.id.as_str())) {
                rows.push(row(&s.name, Section(i)));
                rows.extend(channels)
            }
        }
        rows
    }
    fn show_channels(&mut self, t: &mut Tools) {
        let p = self.preview.as_ref().unwrap();
        let mut rows = self.channel_rows(p);
        self.channel_count = rows.len() - 3;
        rows.push(row("", Structure));
        if p.message_content {
            rows.extend([row("", History), row("", Since)]);
            if matches!(self.history, Some(Mode::All | Mode::Since { .. })) {
                rows.push(row("", Threads))
            }
        }
        rows.extend([row("", Refresh), back(Sources), row("", Review)]);
        t.show(title(), "", rows);
    }
    fn screen(&mut self, t: &mut Tools, step: Step) {
        if self.page != Some(step) {
            self.scroll = 0
        }
        self.page = Some(step);
        self.masked = matches!(step, Connect | Resume);
        let token = tr!(
            "Token bota Discord",
            "Discord bot token",
            "Discord-Bot-Token"
        );
        let refresh = tr!("Odśwież", "Refresh", "Aktualisieren");
        let structure = tr!("Tylko struktura", "Structure only", "Nur Struktur");
        let history = tr!("Cała historia", "All history", "Gesamter Verlauf");
        let since = tr!("Historia od", "History since", "Verlauf ab");
        let threads = tr!("Wątki", "Threads", "Threads");
        let next = tr!("Dalej", "Next", "Weiter");

        let retry = tr!("Wznów import", "Resume import", "Import fortsetzen");
        let repair = tr!(
            "Przywróć pliki",
            "Restore attachments",
            "Anhänge wiederherstellen"
        );
        let discard = tr!("Odrzuć import", "Discard import", "Import verwerfen");
        match step {
            Latest => t.show(title(), "", vec![menu()]),
            Connect => {
                *self = Self {
                    page: Some(Connect),
                    threads: true,
                    masked: true,
                    ..Default::default()
                };
                t.show(
                    title(),
                    token,
                    vec![
                        row("", TokenField),
                        row("", Portal),
                        super::menu(),
                        row("", Fetch),
                    ],
                )
            }
            Portal => t.show(
                "Discord Developer Portal",
                "",
                vec![
                    back(Connect),
                    (
                        tr!(
                            "Otwórz discord.com",
                            "Open discord.com",
                            "discord.com öffnen"
                        )
                        .into(),
                        Pick::OpenWeb("https://discord.com/developers/applications".into()),
                    ),
                ],
            ),
            Sources => {
                let s = self.sources.as_ref().unwrap();
                let mut rows: Vec<_> = s
                    .servers
                    .iter()
                    .enumerate()
                    .map(|(i, c)| row(&c.name, Source(i)))
                    .collect();
                rows.extend([
                    row(refresh, Fetch),
                    row(
                        tr!(
                            "Dodaj bota · discord.com",
                            "Add bot · discord.com",
                            "Bot hinzufügen · discord.com"
                        ),
                        Install,
                    ),
                    back(Connect),
                ]);
                t.show(
                    tr!("Wybierz serwer", "Select a server", "Server auswählen"),
                    "",
                    rows,
                )
            }
            Install => t.show(
                "discord.com",
                "",
                vec![
                    back(Sources),
                    (
                        tr!(
                            "Otwórz w przeglądarce",
                            "Open in browser",
                            "Im Browser öffnen"
                        )
                        .into(),
                        Pick::OpenWeb(self.sources.as_ref().unwrap().install_url.clone()),
                    ),
                ],
            ),
            Channels => self.show_channels(t),
            Since => {
                t.show(since, "YYYY-MM-DD", vec![row(next, Date), back(Channels)]);
                t.edit.insert(&self.date)
            }
            Review => {
                let plan = self.options().unwrap();
                let mode = match plan.history {
                    Mode::Structure => structure.into(),
                    Mode::All => history.into(),
                    Mode::Since { .. } => format!("{since} {}", self.date),
                };
                let mut rows = vec![
                    back(Channels),
                    row(
                        format!("Discord · {}", self.preview.as_ref().unwrap().name),
                        Info,
                    ),
                    row(format!("Stellarr · {}", self.name.body), Info),
                    row(format!("{} · {}", self.selected.len(), mode), Info),
                ];
                if plan.include_threads {
                    rows.push(row(threads, Info))
                }
                if !matches!(self.history, Some(Mode::Structure)) {
                    rows.push(row(
                        tr!(
                            "Historia obejmuje też pliki",
                            "History includes attachments",
                            "Verlauf enthält Anhänge"
                        ),
                        Info,
                    ));
                }
                rows.push(row(
                    tr!(
                        "Utwórz serwer i importuj",
                        "Create server and import",
                        "Server erstellen und importieren"
                    ),
                    Start,
                ));
                rows.extend(
                    self.preview
                        .as_ref()
                        .unwrap()
                        .channels
                        .iter()
                        .filter(|c| self.selected.contains(&c.id))
                        .map(|c| row(format!("# {}", c.name), Info)),
                );
                t.show(
                    tr!("Potwierdź import", "Confirm import", "Import bestätigen"),
                    "",
                    rows,
                )
            }
            Progress => {
                let Some(j) = self.job.as_ref() else {
                    t.show(
                        title(),
                        "",
                        vec![
                            row(refresh, Poll),
                            row(
                                tr!("Ostatni import", "Latest import", "Letzter Import"),
                                Latest,
                            ),
                        ],
                    );
                    return;
                };
                let state = match j.state {
                    State::Running => tr!("Import trwa", "Import running", "Import läuft"),
                    State::Completed => tr!("Gotowe", "Completed", "Abgeschlossen"),
                    State::Failed => tr!("Błąd importu", "Import failed", "Import fehlgeschlagen"),
                };
                let mut rows = vec![
                    row(&j.name, Info),
                    row(
                        format!(
                            "{} · {} / {}",
                            tr!("Źródła", "Sources", "Quellen"),
                            j.completed_sources,
                            j.total_sources.map_or("…".into(), |n| n.to_string())
                        ),
                        Info,
                    ),
                    row(
                        format!(
                            "{} · {} / {}",
                            tr!(
                                "Kanały / sekcje",
                                "Channels / sections",
                                "Kanäle / Bereiche"
                            ),
                            j.channels_imported,
                            j.sections_imported
                        ),
                        Info,
                    ),
                ];
                if let Some(r) = &j.report {
                    for (text, n) in [
                        (tr!("Wiadomości", "Messages", "Nachrichten"), r.messages),
                        (
                            tr!("Pominięte", "Skipped", "Übersprungen"),
                            r.skipped_messages,
                        ),
                        (
                            tr!(
                                "Bez części plików",
                                "Missing attachments",
                                "Fehlende Anhänge"
                            ),
                            r.messages_missing_attachments,
                        ),
                        (
                            tr!("Oczekujące", "Pending", "Ausstehend"),
                            j.pending_attachments,
                        ),
                    ] {
                        rows.push(row(format!("{text} · {n}"), Info))
                    }
                }
                if let Some(error) = &j.error {
                    rows.push(row(problem(error), Info))
                }
                if self.destination.is_some() {
                    rows.push(row(
                        tr!("Otwórz serwer", "Open server", "Server öffnen"),
                        Open,
                    ))
                }
                match j.state {
                    State::Completed => {
                        if j.pending_attachments > 0 {
                            rows.push(row(repair, Resume))
                        }
                        rows.push(row(
                            tr!("Nowy import", "New import", "Neuer Import"),
                            Connect,
                        ))
                    }
                    State::Failed => {
                        rows.push(row(if j.report.is_some() { repair } else { retry }, Resume));
                        if j.report.is_none() && j.server_id.is_none() {
                            rows.push(row(discard, Discard))
                        }
                    }
                    State::Running => rows.push(row(refresh, Poll)),
                }
                t.show(state, "", rows)
            }
            Resume => {
                self.secret = Token::default();
                let action = if self.job.as_ref().unwrap().report.is_some() {
                    repair
                } else {
                    retry
                };
                t.show(action, token, vec![back(Progress), row(action, Retry)])
            }
            Discard => t.show(
                tr!(
                    "Usunąć niepełny serwer?",
                    "Delete incomplete server?",
                    "Unfertigen Server löschen?"
                ),
                "",
                vec![
                    back(Progress),
                    row(&self.job.as_ref().unwrap().name, Info),
                    row(discard, Delete),
                ],
            ),
            _ => unreachable!(),
        }
    }
}
impl ChatScene {
    pub(in crate::chat_ops) fn import_pick(&mut self, step: Step) -> Option<Op> {
        let t = &mut self.tools;
        let mut w = t.import.take().unwrap_or_default();
        let selected = t.selected;
        let mut keep = false;
        let mut request = None;
        let mut error = "";
        let mut screen = None;
        match step {
            Latest => {
                screen = Some(Latest);
                request = Some(Task::Latest)
            }
            Fetch | Retry if w.secret.is_empty() => error = problem("discord-invalid-token"),
            Fetch => request = Some(Task::Servers),
            Source(i) => {
                w.source = w.sources.as_ref()?.servers.get(i)?.id.clone();
                request = Some(Task::Preview(w.source.clone()))
            }
            Refresh => request = Some(Task::Preview(w.source.clone())),
            Toggle(_) | Section(_) | All => {
                let ids: Vec<_> = w
                    .visible()
                    .filter(|(i, c)| match step {
                        Toggle(n) => *i == n,
                        Section(n) => w
                            .preview
                            .as_ref()
                            .and_then(|p| p.sections.get(n))
                            .is_some_and(|s| Some(&s.id) == c.section_id.as_ref()),
                        _ => true,
                    })
                    .map(|(_, c)| c.id.clone())
                    .collect();
                if ids.iter().all(|id| w.selected.contains(id)) {
                    for id in ids {
                        w.selected.remove(&id);
                    }
                } else {
                    w.selected.extend(ids)
                }
                screen = Some(Channels);
                keep = true;
            }
            Rename | Search | TokenField => {}
            Date => {
                if let Some(mode) = cutoff(t.edit.body.trim()) {
                    w.date = t.edit.body.trim().into();
                    w.history = Some(mode);
                    screen = Some(Channels)
                } else {
                    error = tr!("Sprawdź datę", "Check the date", "Datum prüfen")
                }
            }
            Structure | History | Threads => {
                match step {
                    Structure => w.history = Some(Mode::Structure),
                    History => w.history = Some(Mode::All),
                    _ => w.threads = !w.threads,
                }
                screen = Some(Channels);
                keep = true
            }
            Review | Start => match w.options() {
                Ok(plan) if step == Start => {
                    let id = new_message_id();
                    w.tracking = Some(id.clone());
                    request = Some(Task::Start(id, plan))
                }
                Ok(_) => screen = Some(Review),
                Err(e) => error = e,
            },
            Poll => request = Some(Task::Status(w.tracking.clone()?)),
            Retry => request = Some(Task::Resume(w.tracking.clone()?)),
            Delete => request = Some(Task::Discard(w.tracking.clone()?)),
            Open => {
                let i = w.destination?;
                *t = Tools::default();
                self.action = Some(Action::Server(i));
                return None;
            }
            Info => {}
            Progress => {
                w.secret = Token::default();
                screen = Some(Progress)
            }
            other => screen = Some(other),
        }
        if let Some(page) = screen {
            w.screen(t, page);
            if keep {
                t.selected = selected.min(t.choices.len() - 1)
            }
        }
        t.error = error.into();
        let op = request.map(|task| w.send(t, step, task));
        t.import = Some(w);
        op
    }
    pub(in crate::chat_ops) fn import_event(&mut self, e: &Event) -> bool {
        if self.sheet_event(e) {
            return true;
        }
        self.masked_event(e)
    }
    fn masked_event(&mut self, e: &Event) -> bool {
        let t = &mut self.tools;
        let Some(w) = &mut t.import else { return false };
        if matches!(e, Event::Key(Key::Escape)) {
            *t = Tools::default();
            return true;
        }
        if matches!(e, Event::Drop(_)) {
            return true;
        }
        if t.busy || !w.masked {
            return false;
        }
        if matches!(e, Event::Text(_) | Event::Key(Key::Backspace | Key::Delete)) {
            t.error.clear()
        }
        match e {
            Event::Text(v) => {
                if !w.secret.append(v) {
                    w.secret = Token::default();
                    t.error = problem("discord-invalid-token").into()
                }
            }
            Event::Key(Key::Backspace) => w.secret.pop(),
            Event::Key(Key::Delete) => w.secret = Token::default(),
            _ => return false,
        }
        t.edit.body = "•".repeat(w.secret.len().min(24));
        t.edit.caret = t.edit.body.len();
        true
    }
    pub(in crate::chat_ops) fn matches_import(&self, result: &ResultView) -> bool {
        match result {
            ResultView::Servers(servers::View::Import(reply)) => {
                self.tools.import.is_some() && self.tools.nonce == reply.nonce
            }
            ResultView::Error(_) => true,
            _ => self.tools.import.is_none(),
        }
    }
    pub fn accepts_server_reply(&mut self, i: usize, view: &servers::View, now: u64) -> bool {
        let servers::View::Import(reply) = view else {
            return true;
        };
        if self.active != i || !self.tools.busy || self.tools.nonce != reply.nonce {
            return false;
        }
        let Some(w) = self.tools.import.as_mut() else {
            return false;
        };
        w.now = now;
        w.destination = None;
        true
    }
    pub fn import_destination(&mut self, index: Option<usize>) {
        if let Some(w) = &mut self.tools.import {
            w.destination = index
        }
    }
    pub fn import_deadline(&self) -> Option<u64> {
        self.tools.import.as_ref()?.next
    }
    pub fn poll_import(&mut self, now: u64) -> Option<(usize, Op)> {
        if self.tools.busy || now < self.import_deadline()? {
            return None;
        }
        let op = self.import_pick(Poll)?;
        self.tools.busy = true;
        Some((self.active, op))
    }
}
pub(super) fn receive(t: &mut Tools, reply: Reply) {
    let Some(mut w) = t.import.take() else { return };
    let pending = w.pending.take();
    match reply.result {
        Ok(View::Sources(s)) => {
            w.sources = Some(s);
            w.screen(t, Sources)
        }
        Ok(View::Preview(p)) => {
            if pending == Some(Refresh) {
                let available: HashSet<_> = p.channels.iter().map(|c| &c.id).collect();
                w.selected.retain(|id| available.contains(id));
                if !p.message_content {
                    w.history = None
                }
            } else {
                w.selected.clear();
                w.history = None;
                w.search = Default::default();
                w.filter.clear();
                w.list_start = 0;
                w.date.clear();
                w.name = Default::default();
                w.name.insert(&p.name.chars().take(80).collect::<String>());
                w.threads = true;
            }
            w.preview = Some(p);
            w.screen(t, Channels)
        }
        Ok(View::Job(None) | View::Discarded) => w.screen(t, Connect),
        Ok(View::Job(Some(j))) => {
            w.secret = Token::default();
            w.sources = None;
            w.preview = None;
            w.tracking = Some(j.id.clone());
            if j.state == State::Running {
                w.next = Some(w.now.saturating_add(1500))
            }
            w.job = Some(j);
            w.screen(t, Progress)
        }
        Err(code) => {
            if matches!(code.as_str(), "access" | "missing") {
                w = Box::default();
                w.screen(t, Latest)
            } else if matches!(pending, Some(Start | Retry | Poll | Delete)) && code.is_empty() {
                w.secret = Token::default();
                w.job = None;
                w.screen(t, Progress);
                w.next = Some(w.now.saturating_add(4000))
            } else if code == "discord-invalid-token" {
                w.screen(
                    t,
                    if pending == Some(Retry) {
                        Resume
                    } else {
                        Connect
                    },
                )
            } else if pending == Some(Poll) {
                w.screen(t, Progress)
            }
            t.error = problem(&code).into();
        }
    }
    t.import = Some(w)
}

#[cfg(test)]
mod tests;
