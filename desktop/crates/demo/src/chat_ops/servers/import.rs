//! The shared tools dialog owns the entire wizard. Only the mask ever reaches Draft.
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
    Filter,
    Rename,
    Save,
    Options,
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
    name: String,
    search: String,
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
        "Import z Discorda",
        "Import from Discord",
        "Aus Discord importieren"
    )
}
pub(super) fn menu() -> Choice {
    row(title(), Latest)
}
fn label(value: bool) -> &'static str {
    if value { "[✓]" } else { "[  ]" }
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
            .filter(|(_, c)| self.search.is_empty() || c.name.to_lowercase().contains(&self.search))
    }
    fn options(&self) -> Result<Plan, &'static str> {
        let invalid = problem("discord-invalid-selection");
        let p = self.preview.as_ref().ok_or(invalid)?;
        let history = self.history.clone().ok_or(invalid)?;
        let copy = !matches!(history, Mode::Structure);
        let name = self.name.trim();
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
        let mut rows = vec![
            row(
                tr!("Dalej · historia", "Next · history", "Weiter · Verlauf"),
                Options,
            ),
            row(
                format!(
                    "{} · {}",
                    tr!("Zmień nazwę", "Rename", "Umbenennen"),
                    self.name
                ),
                Rename,
            ),
            row(
                format!("{} {}", tr!("Szukaj", "Search", "Suchen"), self.search),
                Search,
            ),
            row(
                tr!(
                    "Zaznacz / odznacz widoczne",
                    "Toggle visible channels",
                    "Sichtbare Kanäle umschalten"
                ),
                All,
            ),
            row(
                tr!(
                    "Odśwież uprawnienia",
                    "Refresh permissions",
                    "Berechtigungen aktualisieren"
                ),
                Refresh,
            ),
            back(Sources),
        ];
        if p.restricted_channels > 0 {
            rows.push(row(
                format!(
                    "{} · {}",
                    tr!("Ukryte", "Restricted", "Eingeschränkt"),
                    p.restricted_channels
                ),
                Info,
            ))
        }
        let mut groups = HashMap::<_, Vec<_>>::new();
        for (i, c) in self.visible() {
            groups
                .entry(c.section_id.as_deref())
                .or_default()
                .push((i, c))
        }
        let append = |rows: &mut Vec<Choice>, channels: Vec<(usize, &Entry)>| {
            for (i, c) in channels {
                let kind = if c.kind == Kind::Text { "#" } else { "♪" };
                let restricted = if c.can_copy_history {
                    ""
                } else {
                    tr!(" · bez historii", " · no history", " · ohne Verlauf")
                };
                rows.push(row(
                    format!(
                        "{} {kind} {}{restricted}",
                        label(self.selected.contains(&c.id)),
                        c.name
                    ),
                    Toggle(i),
                ));
            }
        };
        if let Some(channels) = groups.remove(&None) {
            append(&mut rows, channels)
        }
        for (i, s) in p.sections.iter().enumerate() {
            if let Some(channels) = groups.remove(&Some(s.id.as_str())) {
                let all = channels.iter().all(|(_, c)| self.selected.contains(&c.id));
                rows.push(row(format!("{}  {}", label(all), s.name), Section(i)));
                append(&mut rows, channels);
            }
        }
        for channels in groups.into_values() {
            append(&mut rows, channels)
        }
        rows
    }
    fn screen(&mut self, t: &mut Tools, step: Step) {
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
        let name = tr!("Nazwa serwera", "Server name", "Servername");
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
                    threads: true,
                    masked: true,
                    ..Default::default()
                };
                t.show(
                    title(),
                    token,
                    vec![
                        row(
                            tr!("Pobierz serwery", "Load servers", "Server laden"),
                            Fetch,
                        ),
                        row(
                            tr!(
                                "Token otrzyma serwer Stellarr",
                                "Token goes to Stellarr server",
                                "Token geht an Stellarr-Server"
                            ),
                            Info,
                        ),
                        row(
                            tr!(
                                "Użyj tylko tokenu bota",
                                "Use a bot token only",
                                "Nur Bot-Token verwenden"
                            ),
                            Info,
                        ),
                        row(
                            tr!(
                                "Historia wymaga Message Content",
                                "History needs Message Content",
                                "Verlauf braucht Message Content"
                            ),
                            Info,
                        ),
                        super::menu(),
                    ],
                )
            }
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
            Channels => {
                let p = self.preview.as_ref().unwrap();
                t.show(
                    format!(
                        "{} · {} / {}",
                        tr!("Kanały", "Channels", "Kanäle"),
                        self.selected.len(),
                        p.channels.len()
                    ),
                    "",
                    self.channel_rows(p),
                )
            }
            Rename | Search | Since => {
                let (hint, value, apply, previous) = match step {
                    Rename => (name, &self.name, Save, Channels),
                    Search => (
                        tr!("Nazwa kanału", "Channel name", "Kanalname"),
                        &self.search,
                        Filter,
                        Channels,
                    ),
                    _ => ("YYYY-MM-DD", &self.date, Date, Options),
                };
                t.show(
                    if step == Since { since } else { hint },
                    hint,
                    vec![row(next, apply), back(previous)],
                );
                t.edit.insert(value);
            }
            Options => {
                let mut rows = vec![row(
                    format!(
                        "{} {structure}",
                        label(matches!(self.history, Some(Mode::Structure)))
                    ),
                    Structure,
                )];
                if self.preview.as_ref().unwrap().message_content {
                    rows.extend([
                        row(
                            format!(
                                "{} {history}",
                                label(matches!(self.history, Some(Mode::All)))
                            ),
                            History,
                        ),
                        row(
                            format!(
                                "{} {since} {}",
                                label(matches!(self.history, Some(Mode::Since { .. }))),
                                self.date
                            ),
                            Since,
                        ),
                    ]);
                    if matches!(self.history, Some(Mode::All | Mode::Since { .. })) {
                        rows.push(row(format!("{} {threads}", label(self.threads)), Threads))
                    }
                } else {
                    rows.push(row(problem("discord-message-content"), Info))
                }
                rows.extend([
                    row(
                        tr!("Sprawdź import", "Review import", "Import prüfen"),
                        Review,
                    ),
                    back(Channels),
                ]);
                t.show(
                    tr!("Zakres importu", "Import scope", "Importumfang"),
                    "",
                    rows,
                )
            }
            Review => {
                let plan = self.options().unwrap();
                let mode = match plan.history {
                    Mode::Structure => structure.into(),
                    Mode::All => history.into(),
                    Mode::Since { .. } => format!("{since} {}", self.date),
                };
                let mut rows = vec![
                    back(Options),
                    row(
                        format!("Discord · {}", self.preview.as_ref().unwrap().name),
                        Info,
                    ),
                    row(format!("Stellarr · {}", self.name), Info),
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
            Save => {
                let v = t.edit.body.trim();
                if v.is_empty() || v.chars().count() > 80 {
                    error = problem("discord-invalid-selection")
                } else {
                    w.name = v.into();
                    screen = Some(Channels)
                }
            }
            Filter => {
                w.search = t.edit.body.trim().to_lowercase();
                screen = Some(Channels)
            }
            Date => {
                if let Some(mode) = cutoff(t.edit.body.trim()) {
                    w.date = t.edit.body.trim().into();
                    w.history = Some(mode);
                    screen = Some(Options)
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
                screen = Some(Options);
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
                w.search.clear();
                w.date.clear();
                w.name = p.name.chars().take(80).collect();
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
