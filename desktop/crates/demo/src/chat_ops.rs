//! Channel dialogs operate on immutable message IDs, never row positions.
use super::*;
mod activities;
pub(crate) use activities::Activities;
mod admin;
mod agenda;
mod attachments;
mod board;
pub(crate) mod cards;
mod encryption;
mod form;
mod integration;
mod live;
mod memo;
mod moderation;
pub(crate) mod person;
mod security;
mod servers;
mod settings;
pub(crate) mod sheet;
use std::{path::PathBuf, sync::Arc};
use stellarr_client::chat_ops::moderation::Task;
use stellarr_client::{
    Message as Wire,
    chat_ops::{Op, ResultView},
    new_message_id,
};

impl Row {
    pub(super) fn wire(&self) -> Option<&Arc<Wire>> {
        self.remote.as_ref()?.raw.as_ref()
    }
    pub(super) fn extra_height(&self, column: u32) -> u32 {
        let Some(m) = self.wire() else { return 0 };
        24 * (u32::from(m.pinned_at.is_some())
            + u32::from(
                m.reactions
                    .iter()
                    .any(|r| r.emoji != stellarr_client::HEART),
            ))
            + self.preview_height(column)
            + m.attachments.iter().map(cards::file_height).sum::<u32>()
            + m.poll.as_ref().map_or(0, cards::poll_height)
    }
}
fn reactions() -> [(&'static str, &'static str); 9] {
    [
        ("👍", tr!("Super", "Great", "Super")),
        ("❤️", tr!("Serce", "Heart", "Herz")),
        ("😂", tr!("Śmiech", "Laugh", "Lachen")),
        ("🔥", tr!("Ogień", "Fire", "Feuer")),
        ("🎉", tr!("Świętowanie", "Celebrate", "Feiern")),
        ("👀", tr!("Patrzę", "Watching", "Augen")),
        ("😮", "Wow"),
        ("😢", tr!("Smutek", "Sad", "Traurig")),
        (
            "👎",
            tr!("Nie podoba mi się", "Dislike", "Gefällt mir nicht"),
        ),
    ]
}
fn reaction(emoji: &str) -> &str {
    reactions()
        .iter()
        .find(|r| r.0 == emoji)
        .map_or(emoji, |r| r.1)
}

#[derive(Clone)]
enum Pick {
    ConfirmEnd(String),
    Giphy(bool),
    ShowGif(String),
    Relationship(String, Box<stellarr_client::social::Op>),
    Deed(Box<person::Deed>),
    FormatTray,
    CodeMode,
    ThreadFormat,
    ThreadVoice,
    ThreadGif,
    ThreadCode(Option<usize>),
    MessageAction(String, fn(usize) -> Control),
    IntegrationLink(String),
    SignOut,
    OpenWeb(String),
    Memo(memo::Step),
    Board(Box<board::Step>),
    Credential(security::Step),
    Encryption(Box<encryption::Step>),
    Ownership(Box<admin::ownership::Step>),
    Asset(Box<admin::assets::Step>),
    VoiceMember(Box<admin::voice_members::Step>),
    Order(Box<admin::order::Step>),
    Webhook(Box<admin::webhooks::Step>),
    Info,
    Bots(Box<admin::bots::Step>),
    Servers(servers::Step),
    Import(servers::import::Step),
    Security(stellarr_client::chat_ops::security::Op),
    Activity(Box<activities::Step>),
    Agenda(Box<agenda::Step>),
    Member(Box<moderation::Target>),
    Confirm(String, Task),
    Apply(Task),
    Browse,
    Edit(Box<admin::Edit>),
    Submit(Box<admin::Edit>),
    Permission(&'static str, &'static str),
    Run(Op),
    Poll,
    Field(usize),
    Add,
    Remove,
    Duration,
    Multiple,
    Create,
    Upload,
    RemoveFile(usize),
    Reply(String),
    Detail(Arc<Wire>),
    Palette(Arc<Wire>),
    Custom(Arc<Wire>),
    Copy(String),
    Close,
}
type Choice = (String, Pick);

fn code_languages() -> Vec<Choice> {
    code::LANGUAGES
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let label = if name.is_empty() {
                tr!("Bez języka", "Plain text", "Klartext")
            } else {
                name
            };
            (label.into(), Pick::ThreadCode(Some(i)))
        })
        .collect()
}
fn run(name: impl Into<String>, op: Op) -> Choice {
    (name.into(), Pick::Run(op))
}
fn react(m: &Wire, emoji: &str) -> Choice {
    let r = m.reactions.iter().find(|r| r.emoji == emoji);
    let add = !r.is_some_and(|r| r.mine);
    run(
        format!(
            "{}   {}    {}",
            if add { "+" } else { web!("common.remove") },
            reaction(emoji),
            r.map_or(0, |r| r.count)
        ),
        Op::React(m.id.clone(), emoji.into(), add),
    )
}

#[derive(Default)]
pub(super) struct Tools {
    watch: Option<stellarr_client::live::Target>,
    page: Option<stellarr_client::live::Target>,
    import: Option<Box<servers::import::Wizard>>,
    agenda: Option<Box<agenda::Sheet>>,
    memo: memo::Memo,
    board: board::State,
    permissions: Vec<String>,
    files: Vec<PathBuf>,
    upload_target: Option<usize>,
    thread: Option<(usize, String)>,
    thread_row: Option<(usize, Arc<Wire>)>,
    submitted: Option<String>,
    form: form::Form,
    title: String,
    hint: String,
    choices: Vec<Choice>,
    edit: Draft,
    selected: usize,
    first: usize,
    down: Option<usize>,
    busy: bool,
    pub(super) rail_move: bool,
    deed: bool,
    transferring: bool,
    cancel_down: bool,
    error: String,
    nonce: String,
    message: Option<Arc<Wire>>,
}
impl Tools {
    pub(super) fn is_open(&self) -> bool {
        !self.choices.is_empty()
    }
    fn show(&mut self, title: impl Into<String>, hint: &str, mut choices: Vec<Choice>) {
        choices.push((web!("e2ee.safety.close").into(), Pick::Close));
        let thread = self.thread.take();
        let title = title.into();
        let title = if thread.is_some() {
            format!("{} · {title}", web!("room.thread"))
        } else {
            title
        };
        *self = Self {
            thread,
            thread_row: self.thread_row.take(),
            title,
            hint: hint.into(),
            choices,
            nonce: new_message_id(),
            ..Self::default()
        }
    }
    /// The message menu. Developer mode adds the message ID after its text, as
    /// on the web.
    pub(super) fn detail(&mut self, m: Arc<Wire>, shell: &shell::Shell) {
        let me = shell.me_id.as_str();
        let id = m.id.clone();
        let mut items = vec![];
        if let Some(p) = &m.poll
            && p.ended_at.is_none()
        {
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
                        if selected {
                            tr!("Cofnij głos", "Undo vote", "Stimme zurückziehen")
                        } else {
                            tr!("Głosuj", "Vote", "Abstimmen")
                        },
                        a.text,
                        a.votes
                    ),
                    Op::Vote(id.clone(), votes),
                ))
            }
            if m.author.id == me {
                items.push((
                    tr!("Zakończ ankietę", "End poll", "Umfrage beenden").into(),
                    Pick::ConfirmEnd(id.clone()),
                ))
            }
        }
        agenda::voters(&mut items, &m);
        for f in &m.attachments {
            if f.is_voice_message {
                items.push(run(
                    tr!("Odtwórz nagranie", "Play recording", "Aufnahme abspielen"),
                    Op::Listen(id.clone(), f.id.clone()),
                ));
            }
            items.push(run(
                tr_fmt!(
                    "Pobierz   ·   {}",
                    "Download   ·   {}",
                    "Herunterladen   ·   {}",
                    f.name
                ),
                Op::Download(id.clone(), f.id.clone()),
            ))
        }
        items.push((
            tr!("Dodaj reakcję", "Add reaction", "Reaktion hinzufügen").into(),
            Pick::Palette(m.clone()),
        ));
        for r in &m.reactions {
            items.push(react(&m, &r.emoji))
        }
        items.push(run(
            web!("message.action.thread"),
            Op::Thread(
                m.reply_to
                    .as_ref()
                    .map_or_else(|| id.clone(), |q| q.id.clone()),
            ),
        ));
        items.push(run(
            if m.pinned_at.is_some() {
                web!("room.unpin")
            } else {
                web!("message.action.pin")
            },
            Op::Pin(id, m.pinned_at.is_none()),
        ));
        if !m.content.is_empty() {
            items.push((
                tr!("Kopiuj wiadomość", "Copy message", "Nachricht kopieren").into(),
                Pick::Copy(m.content.clone()),
            ));
        }
        if shell.developer {
            items.push((
                web!("message.action.copyId").into(),
                Pick::Copy(m.id.clone()),
            ));
        }
        for e in &m.embeds {
            items.push((
                tr_fmt!(
                    "Kopiuj link   ·   {}",
                    "Copy link   ·   {}",
                    "Link kopieren   ·   {}",
                    e.domain
                ),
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
    pub(super) fn confirm_link(&mut self, url: String) {
        let mut rows = vec![(web!("friends.cancel").into(), Pick::Close)];
        admin::bots::info(&mut rows, &url, self.geometry.w);
        if self.held_giphy(&url) {
            rows.push((
                tr!(
                    "Wczytaj raz z GIPHY",
                    "Load once from GIPHY",
                    "Einmal von GIPHY laden"
                )
                .into(),
                Pick::ShowGif(url.clone()),
            ));
        }
        rows.push((
            web!("srv.webhooks.issued.copy").into(),
            Pick::Copy(url.clone()),
        ));
        rows.push((
            tr!(
                "Otwórz w przeglądarce",
                "Open in browser",
                "Im Browser öffnen"
            )
            .into(),
            Pick::OpenWeb(url),
        ));
        self.tools.show(
            tr!("Link zewnętrzny", "External link", "Externer Link"),
            "",
            rows,
        );
    }
    pub(super) fn open_more(&mut self, i: usize) {
        if let Some(m) = self.room().messages.get(i).and_then(Row::wire).cloned() {
            self.tools.detail(m.clone(), &self.shell);
            if self.geometry.compact_actions {
                let action = |f: fn(usize) -> Control| Pick::MessageAction(m.id.clone(), f);
                if self.room().messages[i].own() {
                    self.tools.choices.insert(
                        0,
                        (
                            tr!("Usuń wiadomość", "Delete message", "Nachricht löschen").into(),
                            action(Control::Delete),
                        ),
                    );
                    self.tools.choices.insert(
                        0,
                        (
                            tr!("Edytuj", "Edit", "Bearbeiten").into(),
                            action(Control::Edit),
                        ),
                    );
                }
                self.tools.choices.insert(
                    0,
                    (
                        tr!("Odpowiedz", "Reply", "Antworten").into(),
                        action(Control::Reply),
                    ),
                );
            }
            if let Some(kind) = m.integration {
                self.tools.choices.insert(
                    0,
                    run(
                        format!("{} · {}", integration::tag(kind), m.author.display_name),
                        Op::Integration(m.id.clone()),
                    ),
                );
            }
        }
    }
    pub(super) fn open_account_menu(&mut self) {
        self.tools.show(
            web!("settings.group.account"),
            "",
            vec![
                admin::request(
                    tr!(
                        "Mój profil i preferencje",
                        "My profile and preferences",
                        "Profil und Einstellungen"
                    ),
                    stellarr_client::chat_ops::admin::Request::Account,
                ),
                (web!("common.logout").into(), Pick::SignOut),
            ],
        );
    }
    pub(super) fn open_directory(&mut self) {
        servers::choose(&mut self.tools, servers::Step::Menu)
    }
    pub(super) fn open_notifications(&mut self) {
        let op = Op::Agenda(stellarr_client::chat_ops::agenda::Request::Inbox(None));
        self.tools.show(
            web!("channel.notifications"),
            "",
            vec![run(tr!("Odśwież", "Refresh", "Aktualisieren"), op)],
        );
        self.choose(0);
    }
    pub(crate) fn thread_link(&mut self, m: Arc<Wire>, url: String) {
        self.confirm_link(url);
        self.tools.thread_row = Some((self.active, m))
    }
    pub(crate) fn row_detail(
        &mut self,
        m: Arc<Wire>,
        target: channel_panel::RowTarget,
        thread: bool,
    ) {
        use channel_panel::RowTarget::*;
        self.tools.detail(m.clone(), &self.shell);
        if thread {
            self.tools.thread_row = Some((self.active, m.clone()));
        }
        self.tools.choices.retain(|(_, pick)| match pick {
            Pick::Run(Op::Thread(_)) => !thread,
            Pick::Run(Op::Pin(..)) => self.suggestions.allowed("manageMessages"),
            Pick::Palette(_) | Pick::Run(Op::React(_, _, true)) => {
                self.suggestions.allowed("addReactions")
            }
            Pick::Run(Op::Listen(..)) => self.voice.as_ref().is_some_and(|v| v.current.is_none()),
            _ => true,
        });
        let mut votes = 0;
        let index = self.tools.choices.iter().position(|(_, pick)| {
            if matches!(target, CardAction(cards::Hit::End)) && matches!(pick, Pick::ConfirmEnd(_))
            {
                return true;
            }
            let Pick::Run(op) = pick else { return false };
            match (&target, op) {
                (CardAction(cards::Hit::Vote(n)), Op::Vote(..)) => {
                    votes += 1;
                    votes == n + 1
                }
                (Reaction(n), Op::React(_, emoji, _)) => emoji == &m.reactions[*n].emoji,
                (CardAction(cards::Hit::Listen(n)), Op::Listen(_, file))
                | (CardAction(cards::Hit::Download(n)), Op::Download(_, file)) => {
                    file == &m.attachments[*n].id
                }
                _ => false,
            }
        });
        if let Some(i) = index {
            self.tools.selected = i;
            self.choose(i);
        }
    }
    // Keep an explicit destination through each dialog transition, including
    // file selection, recorder review and scheduling. RetryUpload already owns
    // an immutable scope, root, uploaded IDs, caption and nonce.
    pub(crate) fn close_thread_tools(&mut self) {
        if self.tools.thread.is_some() || self.tools.thread_row.is_some() {
            self.tools = Tools::default()
        }
    }
    pub(crate) fn thread_menu(&mut self) {
        let Some(key) = self.panel.reply_target() else {
            return;
        };
        let mut choices = Vec::new();
        if self.compact_composer(&self.geometry) {
            choices.push((web!("composer.format").into(), Pick::ThreadFormat));
        }
        choices.extend([
            (
                tr!("Wybierz pliki", "Choose files", "Dateien wählen").into(),
                Pick::Browse,
            ),
            (
                tr!("Utwórz ankietę", "Create poll", "Umfrage erstellen").into(),
                Pick::Poll,
            ),
            (
                tr!("Zaplanuj wiadomość", "Schedule message", "Nachricht planen").into(),
                Pick::Agenda(Box::new(agenda::Step::Message(None))),
            ),
            (
                tr!("Blok kodu", "Code block", "Codeblock").into(),
                Pick::ThreadCode(None),
            ),
        ]);
        if self.gif_offered() {
            choices.push(("GIF".into(), Pick::ThreadGif))
        }
        if self.recorder_available() {
            choices.push((
                web!("attachment.voiceMessageLabel").into(),
                Pick::ThreadVoice,
            ))
        }
        self.tools.thread = Some(key);
        self.tools
            .show(format!("#{}", self.channel(self.active)), "", choices)
    }
    /// The code button in the thread composer: pick a language, then the
    /// draft or selection becomes a fenced block.
    pub(crate) fn thread_code_menu(&mut self) {
        let Some(key) = self.panel.reply_target() else {
            return;
        };
        self.tools.thread = Some(key);
        self.tools.show(
            tr!("Język kodu", "Language", "Sprache"),
            "",
            code_languages(),
        )
    }
    pub(super) fn open_attach(&mut self) {
        // The touch row keeps only emoji and the microphone, so formatting,
        // code and GIFs open from here, as in the web plus sheet.
        let mut compact: Vec<Choice> = Vec::new();
        if self.compact_composer(&self.geometry) && self.room().language().is_none() {
            compact.push((web!("composer.format").into(), Pick::FormatTray));
            if !matches!(self.room().mode, Some(Mode::Edit(..) | Mode::Delete(..))) {
                compact.push((web!("composer.command.code.label").into(), Pick::CodeMode));
            }
            if self.gif_offered() {
                compact.push(("GIF".into(), Pick::ThreadGif));
            }
        }
        self.tools.show(
            tr!(
                "Przeciągnij plik do okna czatu",
                "Drag a file to the chat window",
                "Datei ins Chatfenster ziehen"
            ),
            "",
            compact
                .into_iter()
                .chain([
                    (
                        tr!("Utwórz ankietę", "Create poll", "Umfrage erstellen").into(),
                        Pick::Poll,
                    ),
                    (
                        tr!(
                            "Wybierz pliki z komputera",
                            "Choose files from computer",
                            "Dateien vom Computer wählen"
                        )
                        .into(),
                        Pick::Browse,
                    ),
                    run(
                        tr!("/  Polecenia botów", "/  Bot commands", "/  Bot-Befehle"),
                        Op::Admin(stellarr_client::chat_ops::admin::Request::Commands),
                    ),
                    run(tr!("Wątki", "Threads", "Threads"), Op::Threads),
                    run(
                        tr!(
                            "Przypięte wiadomości",
                            "Pinned messages",
                            "Angeheftete Nachrichten"
                        ),
                        Op::Pins,
                    ),
                ])
                .chain(agenda::menu())
                .chain(activities::menu(self))
                .chain([servers::menu()])
                .collect(),
        )
    }
    #[cfg(test)]
    pub(super) fn choice_labels(&self) -> Vec<&str> {
        self.tools.choices.iter().map(|p| p.0.as_str()).collect()
    }
    #[cfg(test)]
    pub(super) fn panel_reply(&mut self, id: String) {
        self.tools.show(
            web!("room.thread"),
            tr!(
                "Odpowiedz w wątku",
                "Reply in thread",
                "Im Thread antworten"
            ),
            vec![(
                tr!("Wyślij odpowiedź", "Send reply", "Antwort senden").into(),
                Pick::Reply(id),
            )],
        );
    }
    pub(super) fn slash_form(&mut self, command: suggestions::Command) {
        use stellarr_client::chat_ops::{
            admin::Request,
            agenda::{Request as ScheduleRequest, events::Action as Calendar},
        };
        use suggestions::Command::*;
        let op = match command {
            Bot(command) => {
                self.tools
                    .editor_form(Box::new(admin::Edit::Invoke(command)));
                return;
            }
            File => {
                self.action = Some(Action::Browse);
                return;
            }
            Poll => {
                self.tools.poll(0);
                return;
            }
            Schedule => {
                agenda::choose(
                    &mut self.tools,
                    agenda::Step::Message(None),
                    self.geometry.w,
                );
                return;
            }
            Event => Op::Agenda(ScheduleRequest::Calendar(Calendar::Compose)),
            Pinned => {
                self.open_channel_panel(1);
                return;
            }
            Status => Op::Admin(Request::Account),
            Moderate(task, name) => {
                self.tools.confirmation(name, task, self.geometry.w);
                return;
            }
        };
        self.tools.show(
            tr!("Polecenie", "Command", "Befehl"),
            "",
            vec![run(web!("room.retry"), op)],
        );
        self.choose(0);
    }
    pub(super) fn submit_rail_move(&mut self, req: stellarr_client::chat_ops::admin::Request) {
        self.tools
            .show(tr!("Przenoszenie…", "Moving…", "Verschiebe…"), "", vec![]);
        self.tools.busy = true;
        self.tools.rail_move = true;
        self.action = Some(Action::Chat(self.active, Op::Admin(req)));
    }
    pub fn chat_result(&mut self, i: usize, result: ResultView) {
        if let ResultView::Suggested(token, commands) = result {
            if self.active == i {
                self.receive_commands(token, commands)
            }
            return;
        }
        if let ResultView::Theme(theme) = result {
            self.receive_theme(theme);
            return;
        }
        if let ResultView::Activity(view) = result {
            self.activity_result(*view);
            return;
        }
        if let ResultView::Error(e) = result
            && !self.tools.busy
            && self.activity_error(e)
        {
            return;
        }
        let Some(result) = self.settings_result(i, result) else {
            return;
        };
        let Some(result) = self.sheet_result(i, result) else {
            return;
        };
        if !self.tools.busy && self.panel_unpin_result(i, &result) {
            return;
        }
        if !self.matches_import(&result) || self.active != i || !self.tools.busy {
            return;
        }
        // A delayed appearance acknowledgement must not dismiss a different dialog.
        if matches!(result, ResultView::Applied(_))
            && !matches!(
                self.tools.choices.first(),
                Some((_, Pick::Run(Op::Appearance(Some(_)))))
            )
        {
            return;
        }
        if self.tools.rail_move {
            self.tools = Tools::default();
            if let ResultView::Error(e) = result {
                self.notice(language::worker_message(e));
            }
            return;
        }
        self.tools.transferring = false;
        if matches!(result, ResultView::Posting) {
            self.tools.title = tr!(
                "Potwierdzanie wiadomości…",
                "Confirming message…",
                "Nachricht wird bestätigt…"
            )
            .into();
            return;
        }
        self.tools.busy = false;
        if self.tools.deed && !matches!(result, ResultView::Error(_)) {
            // A member action closes behind a confirmed success, as on web.
            self.tools = Tools::default();
            self.notice("");
            return;
        }
        if let Some(key) = self.tools.thread.clone()
            && matches!(
                result,
                ResultView::Done
                    | ResultView::Agenda(stellarr_client::chat_ops::agenda::View::Changed(..))
            )
        {
            let sent = self.tools.submitted.take();
            self.confirm_thread_post(key, sent.as_deref());
            self.tools = Tools::default();
            self.notice("");
            return;
        }
        match result {
            ResultView::Suggested(..) | ResultView::Posting | ResultView::Theme(_) => {
                unreachable!()
            }
            ResultView::Integration(card) => self.integration_answer(*card),
            ResultView::Applied(theme) => {
                self.tools = Tools::default();
                self.receive_theme(Some(theme));
                self.notice(tr!(
                    "Zapisano wygląd.",
                    "Appearance saved.",
                    "Darstellung gespeichert."
                ));
            }
            ResultView::Cancelled => {
                self.tools = Tools::default();
                self.notice(tr!(
                    "Przerwano transfer pliku.",
                    "File transfer stopped.",
                    "Dateiübertragung abgebrochen."
                ))
            }
            ResultView::Moderated(view) => self.tools.moderation(view, &self.shell.me_id),
            ResultView::Servers(view) => servers::show(&mut self.tools, view),
            ResultView::Encryption(report) => {
                // A new recovery code is never shown on a shared screen.
                if matches!(report, stellarr_client::encryption::Report::Code { .. })
                    && self
                        .voice
                        .as_ref()
                        .is_some_and(|v| v.source() == Some(stellarr_client::voice::Source::Screen))
                {
                    self.tools.show(
                        tr!(
                            "Zakończ udostępnianie ekranu",
                            "Stop screen sharing",
                            "Bildschirmfreigabe beenden"
                        ),
                        "",
                        vec![encryption::entry()],
                    );
                    return;
                }
                let names = self
                    .social
                    .list
                    .conversations
                    .iter()
                    .filter(|c| c.encryption.as_ref().is_some_and(|e| e.state == "on"))
                    .map(|c| c.peer.display_name.clone())
                    .collect();
                encryption::show(&mut self.tools, report, self.geometry.w, names)
            }
            ResultView::Security(view) => {
                if self
                    .voice
                    .as_ref()
                    .is_some_and(|v| v.source() == Some(stellarr_client::voice::Source::Screen))
                {
                    self.tools.show(
                        tr!(
                            "Zakończ udostępnianie ekranu",
                            "Stop screen sharing",
                            "Bildschirmfreigabe beenden"
                        ),
                        "",
                        vec![security::overview()],
                    )
                } else {
                    security::show(&mut self.tools, view, self.geometry.w)
                }
            }
            ResultView::Activity(_) => unreachable!(),
            ResultView::Agenda(view) => {
                use stellarr_client::{chat_ops::agenda::View, live::Target};
                let watch = match &view {
                    View::Inbox(page) => {
                        self.inbox_unread = page.unread_count;
                        self.tools.page.take().or(Some(Target::Inbox(None)))
                    }
                    View::Schedule(_) => Some(Target::Queue),
                    View::AccountQueue(_) => Some(Target::AccountQueue),
                    View::Events(_) => Some(Target::Events),
                    View::Meeting(e) => Some(Target::Meeting(e.id.clone())),
                    View::People(_) => self.tools.page.take(),
                    _ => None,
                };
                let refresh = matches!(view, View::Changed(..));
                agenda::show(&mut self.tools, view, self.geometry.w, &self.social.list);
                self.tools.watch = watch;
                if refresh {
                    self.choose(0);
                }
            }
            ResultView::Admin(panel) => self.admin_result(panel),
            ResultView::UploadPending(post, error) => {
                let submitted = self.tools.submitted.take();
                // The server may have committed the original caption. Until
                // acknowledged, only allow replay of that exact submission.
                self.tools.show(
                    tr!(
                        "Brak potwierdzenia wysyłki",
                        "Send unconfirmed",
                        "Versand nicht bestätigt"
                    ),
                    "",
                    vec![run(
                        tr!(
                            "Ponów tę samą wiadomość",
                            "Retry the same message",
                            "Nachricht erneut senden"
                        ),
                        Op::RetryUpload(post),
                    )],
                );
                self.tools.submitted = submitted;
                self.tools.error = language::worker_message(error).into();
            }
            ResultView::Board(view) => self.board_view(*view),
            ResultView::Memo(clip) => self.receive_memo(clip),
            ResultView::Error(e) => self.tools.error = language::worker_message(e).into(),
            ResultView::Done => {
                if let Some((_, m)) = self.tools.thread_row.clone() {
                    self.thread_metadata(i, &m.id)
                }
                self.tools = Tools::default();
                self.notice("");
            }
            ResultView::Saved(path) => self.tools.show(
                tr!(
                    "Zapisano w Downloads",
                    "Saved to Downloads",
                    "In Downloads gespeichert"
                ),
                "",
                vec![(
                    tr_fmt!(
                        "Kopiuj ścieżkę   ·   {}",
                        "Copy path   ·   {}",
                        "Pfad kopieren   ·   {}",
                        path.display()
                    ),
                    Pick::Copy(path.display().to_string()),
                )],
            ),
            ResultView::Rows(rows, next) => {
                let mut items = results(rows);
                if let Some(next) = next {
                    items.push(run(
                        tr!("Następna strona", "Next page", "Nächste Seite"),
                        next,
                    ))
                }
                self.tools.show(
                    if items.is_empty() {
                        web!("friends.queryEmptyTitle")
                    } else {
                        web!("dm.messages")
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
                                "{}   ·   {}   ·   {}",
                                language::counted(
                                    t.reply_count,
                                    ["odpowiedź", "odpowiedzi", "odpowiedzi"],
                                    ["reply", "replies"],
                                    ["Antwort", "Antworten"]
                                ),
                                t.root.author_name,
                                t.root.preview
                            ),
                            Op::Thread(t.root.id),
                        )
                    })
                    .collect::<Vec<_>>();
                self.tools.show(
                    if items.is_empty() {
                        tr!("Brak wątków", "No threads", "Keine Threads")
                    } else {
                        tr!("Wątki", "Threads", "Threads")
                    },
                    "",
                    items,
                )
            }
            ResultView::Thread(id, rows) => {
                let mut items = vec![(
                    tr!("Wyślij odpowiedź", "Send reply", "Antwort senden").into(),
                    Pick::Reply(id),
                )];
                items.extend(results(rows));
                self.tools.show(
                    web!("room.thread"),
                    tr!(
                        "Odpowiedz w wątku",
                        "Reply in thread",
                        "Im Thread antworten"
                    ),
                    items,
                )
            }
            ResultView::Emoji(id, emoji) => {
                if let Some(m) = self.tools.message.clone().filter(|m| m.id == id) {
                    self.reactions(m, emoji);
                }
            }
        }
    }

    fn choose(&mut self, i: usize) {
        let Some((_, pick)) = self.tools.choices.get(i).cloned() else {
            return;
        };
        if let Some(target) = &self.tools.thread
            && (self.panel.reply_target().as_ref() != Some(target) || self.active != target.0)
            && !matches!(pick, Pick::Close)
        {
            self.tools.error = tr!(
                "Wątek niedostępny.",
                "Thread unavailable.",
                "Thread nicht verfügbar."
            )
            .into();
            return;
        }
        if let Some((channel, m)) = &self.tools.thread_row
            && !matches!(pick, Pick::Close)
        {
            let allowed = match &pick {
                Pick::Run(Op::Pin(..)) => self.suggestions.allowed("manageMessages"),
                Pick::Run(Op::React(_, _, true)) | Pick::Custom(_) | Pick::Palette(_) => {
                    self.suggestions.allowed("addReactions")
                }
                Pick::Run(Op::Listen(..)) => {
                    self.voice.as_ref().is_some_and(|v| v.current.is_none())
                }
                _ => true,
            };
            if !allowed || *channel != self.active || !self.panel.thread_contains(m) {
                self.tools = Tools::default();
                self.notice(tr!(
                    "Wiadomość niedostępna.",
                    "Message unavailable.",
                    "Nachricht nicht verfügbar."
                ));
                return;
            }
        }
        let text = self.tools.edit.body.trim();
        let nonce = self.tools.nonce.clone();
        let op = match pick {
            Pick::ConfirmEnd(id) => {
                self.tools.show(
                    tr!("Zakończyć ankietę?", "End poll?", "Umfrage beenden?"),
                    "",
                    vec![
                        (web!("friends.cancel").into(), Pick::Close),
                        run(
                            tr!("Zakończ ankietę", "End poll", "Umfrage beenden"),
                            Op::End(id),
                        ),
                    ],
                );
                return;
            }
            Pick::ThreadCode(Some(n)) => {
                self.tools = Tools::default();
                self.thread_code(n);
                return;
            }
            Pick::ThreadCode(None) => {
                self.tools.show(
                    tr!("Język kodu", "Language", "Sprache"),
                    "",
                    code_languages(),
                );
                return;
            }
            Pick::ThreadFormat => {
                self.tools = Tools::default();
                self.open_thread_format();
                return;
            }
            Pick::ThreadGif => {
                self.tools = Tools::default();
                self.open_gifs();
                return;
            }
            Pick::ThreadVoice => {
                self.open_recorder();
                return;
            }
            Pick::ShowGif(url) => {
                self.tools = Tools::default();
                self.show_giphy_once(url);
                return;
            }
            Pick::Giphy(on) => {
                self.tools = Tools::default();
                self.set_giphy(on);
                return;
            }
            Pick::Board(step) => {
                let Some(req) = self.board_pick(*step) else {
                    return;
                };
                Op::Board(Box::new(req))
            }
            Pick::Memo(step) => {
                let Some(op) = self.memo_choose(step) else {
                    return;
                };
                op
            }
            Pick::Encryption(step) => {
                let Some(task) = encryption::choose(&mut self.tools, *step, self.geometry.w) else {
                    return;
                };
                Op::Encryption(task)
            }
            Pick::IntegrationLink(url) => {
                self.confirm_link(url);
                return;
            }
            Pick::Relationship(id, op) => {
                self.relationship(id, *op);
                return;
            }
            Pick::Deed(deed) => match self.deed_op(*deed) {
                Some(op) => op,
                None => return,
            },
            Pick::SignOut => {
                self.tools = Tools::default();
                self.action = Some(Action::Logout);
                return;
            }
            Pick::Close => {
                encryption::forget_code(&self.tools);
                self.tools = Tools::default();
                return;
            }
            Pick::VoiceMember(step) => {
                admin::voice_members::choose(&mut self.tools, *step, self.geometry.w);
                return;
            }
            Pick::Asset(step) => {
                self.tools.selected = i;
                self.choose_asset(*step);
                return;
            }
            Pick::Ownership(step) => {
                admin::ownership::choose(&mut self.tools, *step, self.geometry.w);
                return;
            }
            Pick::Order(step) => {
                admin::order::show(&mut self.tools, *step, self.geometry.w);
                return;
            }
            Pick::Webhook(step) => {
                if let Some(value) = admin::webhooks::choose(
                    &mut self.tools,
                    *step,
                    self.geometry.w,
                    self.voice.as_ref().is_some_and(|v| {
                        v.source() == Some(stellarr_client::voice::Source::Screen)
                    }),
                ) {
                    self.action = Some(Action::Copy(value));
                }
                return;
            }
            Pick::Info => return,
            Pick::Bots(step) => {
                admin::bots::choose(&mut self.tools, *step, self.geometry.w);
                return;
            }
            Pick::Activity(step) => {
                self.activity_step(*step);
                return;
            }
            Pick::Agenda(step) if matches!(*step, agenda::Step::Channel(_)) => {
                if let agenda::Step::Channel(index) = *step
                    && index < self.rooms.len()
                    && self.live.is_some()
                {
                    self.tools = Tools::default();
                    if self.panel.open {
                        self.close_channel_panel()
                    }
                    self.focus.focused = Some(Control::Channel(index));
                    self.activate_live();
                }
                return;
            }
            Pick::Agenda(step) => {
                if let agenda::Step::Files(target) | agenda::Step::Upload(target, ..) = &*step
                    && *target != self.active
                {
                    self.tools.error = tr!(
                        "Zmieniono kanał. Wybierz pliki ponownie.",
                        "Channel changed. Select files again.",
                        "Kanal gewechselt. Dateien neu wählen."
                    )
                    .into();
                    return;
                }
                let new_thread_schedule =
                    self.tools.thread.is_some() && matches!(*step, agenda::Step::Message(None));
                let Some(op) = agenda::choose(&mut self.tools, *step, self.geometry.w) else {
                    if new_thread_schedule {
                        let text = self.thread_caption().to_owned();
                        if let Some(d) = self.tools.agenda.as_mut().and_then(|s| s.text.as_mut()) {
                            d.insert(&text)
                        }
                    }
                    return;
                };
                op
            }
            Pick::Import(step) => {
                let Some(op) = self.import_pick(step) else {
                    return;
                };
                op
            }
            Pick::Servers(step) => {
                servers::choose(&mut self.tools, step);
                return;
            }
            Pick::Credential(step) => {
                if self
                    .voice
                    .as_ref()
                    .is_some_and(|v| v.source() == Some(stellarr_client::voice::Source::Screen))
                {
                    self.tools.show(
                        tr!(
                            "Zakończ udostępnianie ekranu",
                            "Stop screen sharing",
                            "Bildschirmfreigabe beenden"
                        ),
                        "",
                        vec![security::overview()],
                    );
                    return;
                }
                let Some(task) = security::choose(&mut self.tools, step, self.geometry.w) else {
                    return;
                };
                Op::Security(task)
            }
            Pick::Security(task) => {
                let title = self.tools.choices[i].0.clone();
                use stellarr_client::chat_ops::security::Op as Task;
                let (confirm, warning) = match &task {
                    Task::RemoveMethod(_) => (
                        tr!(
                            "Potwierdź usunięcie MFA",
                            "Confirm MFA removal",
                            "MFA-Entfernung bestätigen"
                        ),
                        tr!(
                            "Inne sesje wygasną.",
                            "Other sessions will expire.",
                            "Andere Sitzungen laufen ab."
                        ),
                    ),
                    Task::Regenerate => (
                        tr!(
                            "Wygeneruj nowe kody",
                            "Generate new codes",
                            "Neue Codes erstellen"
                        ),
                        tr!(
                            "Stare kody wygasną.",
                            "Old codes will expire.",
                            "Alte Codes laufen ab."
                        ),
                    ),
                    _ => (web!("e2ee.card.confirm"), ""),
                };
                self.tools.show(
                    title,
                    "",
                    vec![security::overview(), run(confirm, Op::Security(task))],
                );
                self.tools.error = warning.into();
                return;
            }
            Pick::Run(op @ (Op::Pins | Op::Threads)) => {
                self.tools = Tools::default();
                self.open_channel_panel(if matches!(op, Op::Pins) { 1 } else { 4 });
                return;
            }
            Pick::Run(Op::Thread(id)) => {
                self.tools = Tools::default();
                self.open_thread(self.active, id, false);
                return;
            }
            Pick::Run(op) => op,
            Pick::OpenWeb(url) => {
                self.tools = Tools::default();
                self.action = Some(Action::OpenWeb(url));
                return;
            }
            Pick::Copy(value) => {
                self.action = Some(Action::Copy(value));
                self.tools = Tools::default();
                return;
            }
            Pick::Upload => {
                if self.tools.upload_target != Some(self.active) {
                    self.tools.error = tr!(
                        "Zmieniono kanał. Wybierz pliki ponownie.",
                        "Channel changed. Select files again.",
                        "Kanal gewechselt. Dateien neu wählen."
                    )
                    .into();
                    return;
                }
                Op::Upload(self.tools.files.clone(), text.into(), nonce)
            }
            Pick::RemoveFile(index) => {
                if self.tools.upload_target != Some(self.active) {
                    self.tools.error = tr!(
                        "Zmieniono kanał. Wybierz pliki ponownie.",
                        "Channel changed. Select files again.",
                        "Kanal gewechselt. Dateien neu wählen."
                    )
                    .into();
                    return;
                }
                self.tools.files.remove(index);
                self.file_list();
                return;
            }
            Pick::Reply(id) => {
                if text.is_empty() {
                    self.tools.error =
                        tr!("Wpisz odpowiedź.", "Enter a reply.", "Antwort eingeben.").into();
                    return;
                }
                Op::Reply(id, text.into(), nonce)
            }
            Pick::Detail(m) => {
                self.tools.detail(m, &self.shell);
                return;
            }
            Pick::Palette(m) => {
                let mut items = vec![run(web!("emoji.server"), Op::Emoji(m.id.clone()))];
                items.extend(reactions().iter().map(|(e, _)| react(&m, e)));
                items.push((
                    tr!(
                        "Użyj wpisanego emoji",
                        "Use entered emoji",
                        "Eingegebenes Emoji verwenden"
                    )
                    .into(),
                    Pick::Custom(m.clone()),
                ));
                self.tools.show(
                    tr!("Reakcje", "Reactions", "Reaktionen"),
                    tr!(
                        "Wklej emoji lub wpisz :nazwę:",
                        "Paste emoji or type :name:",
                        "Emoji einfügen oder :Name: eingeben"
                    ),
                    items,
                );
                self.tools.message = Some(m);
                return;
            }
            Pick::Custom(m) => {
                if text.is_empty() {
                    self.tools.error =
                        tr!("Wpisz emoji.", "Enter emoji.", "Emoji eingeben.").into();
                    return;
                }
                let (_, Pick::Run(op)) = react(&m, text) else {
                    unreachable!()
                };
                op
            }
            Pick::Edit(edit) => {
                self.tools.editor_form(edit);
                return;
            }
            Pick::Permission(key, label) => {
                self.tools.permission(i, key, label);
                return;
            }
            Pick::Submit(edit) => match self.tools.request(&edit) {
                Ok(r) => Op::Admin(r),
                Err(e) => {
                    self.tools.error = language::worker_message(e).into();
                    return;
                }
            },
            Pick::Member(t) => {
                self.tools.member(*t);
                return;
            }
            Pick::Confirm(title, task) => {
                self.tools.confirmation(title, task, self.geometry.w);
                return;
            }
            Pick::Apply(Task::Ban(user, _)) => Op::Moderate(Task::Ban(user, text.into())),
            Pick::Apply(task) => Op::Moderate(task),
            Pick::MessageAction(id, control) => {
                self.tools = Tools::default();
                if let Some(i) = self
                    .room()
                    .messages
                    .iter()
                    .position(|row| row.wire().is_some_and(|m| m.id == id))
                {
                    self.activate(control(i));
                }
                return;
            }
            Pick::FormatTray => {
                self.tools = Tools::default();
                self.activate(Control::Format);
                return;
            }
            Pick::CodeMode => {
                self.tools = Tools::default();
                self.activate(Control::CodeMode);
                return;
            }
            Pick::Browse => {
                self.action = Some(Action::Browse);
                return;
            }
            Pick::Field(_) => {
                self.tools.selected = (i + 1).min(self.tools.choices.len() - 1);
                return;
            }
            Pick::Poll => {
                self.tools.poll(0);
                return;
            }
            Pick::Add => {
                let pos = self.tools.form.fields.len();
                if pos < 11 {
                    self.tools.form.fields.push(Draft::default());
                }
                self.tools.poll(pos);
                return;
            }
            Pick::Remove => {
                if self.tools.form.fields.len() > 3 {
                    self.tools.form.fields.pop();
                }
                self.tools.poll(0);
                return;
            }
            Pick::Duration => {
                self.tools.form.duration = (self.tools.form.duration + 1) % 6;
                self.tools.poll(i);
                return;
            }
            Pick::Multiple => {
                self.tools.form.multiple = !self.tools.form.multiple;
                self.tools.poll(i);
                return;
            }
            Pick::Create => {
                let Some(op) = self.tools.poll_op() else {
                    return;
                };
                op
            }
        };
        use stellarr_client::{
            chat_ops::agenda::{Request, events::Action as Calendar},
            live::Target,
        };
        self.tools.page = match &op {
            Op::Agenda(Request::Inbox(before)) => Some(Target::Inbox(*before)),
            Op::Agenda(Request::Calendar(Calendar::People(v, cursor))) => {
                Some(Target::People(v.clone(), cursor.clone()))
            }
            _ => None,
        };
        let op = if let Some((_, root)) = &self.tools.thread {
            match &op {
                Op::Upload(_, text, _)
                | Op::Agenda(Request::Upload(_, text, _) | Request::Save(None, text, _)) => {
                    self.tools.submitted = Some(text.clone())
                }
                Op::Voice(..) | Op::Poll { .. } | Op::RetryUpload(..) => {}
                _ => {
                    self.tools = Tools::default();
                    return;
                }
            }
            if matches!(op, Op::RetryUpload(..)) {
                op
            } else {
                Op::ThreadPost(root.clone(), Box::new(op))
            }
        } else {
            op
        };
        if let Op::Encryption(task) = &op
            && encryption::changes_keys(task)
            && self
                .voice
                .as_ref()
                .is_some_and(|v| v.current.is_some() || v.source().is_some())
        {
            self.tools.error = tr!(
                "Zakończ połączenie przed zmianą kodu.",
                "End the call before changing the code.",
                "Vor dem Codewechsel auflegen."
            )
            .into();
            return;
        }
        self.tools.transferring = op.transferring();
        self.tools.busy = true;
        self.tools.error.clear();
        self.action = Some(Action::Chat(self.active, op));
    }
    fn tools_rect(&self) -> (Rect, i32, usize) {
        let g = &self.geometry;
        let w = g.w.saturating_sub(24).min(540);
        let top = if self.tools.hint.is_empty() { 56 } else { 108 };
        let inset = self.voice_inset();
        let available = g.h.saturating_sub(inset);
        let count = ((available.saturating_sub(top + 72) / 40) as usize)
            .max(1)
            .min(self.tools.choices.len());
        let h = top + count as u32 * 40 + 44;
        (
            Rect::new(
                ((g.w - w) / 2) as i32,
                (inset + available.saturating_sub(h) / 2) as i32,
                w,
                h,
            ),
            top as i32,
            count,
        )
    }
    fn transfer_button(&self) -> Rect {
        let r = self.tools_rect().0;
        Rect::new(r.x + 16, r.y + 50, r.width.saturating_sub(32), 36)
    }
    pub(super) fn tools_event(&mut self, e: &Event) -> bool {
        if self.live.is_none() {
            return false;
        }
        if self.import_event(e) {
            return true;
        }
        if !self.tools.busy && self.pads_event(e) {
            return true;
        }
        if !self.tools.busy && self.board_drop(e) {
            return true;
        }
        if !self.tools.busy
            && let Event::Drop(path) = e
            && self.add_file(path)
        {
            return true;
        }
        if !self.tools.is_open() {
            return false;
        }
        if self.tools.busy {
            if self.tools.transferring {
                let hit = self
                    .pointer
                    .is_some_and(|(x, y)| self.transfer_button().contains(x, y));
                let cancel = match e {
                    Event::Key(Key::Escape) => true,
                    Event::Move(x, y) => {
                        self.pointer = Some((*x, *y));
                        false
                    }
                    Event::Down => {
                        self.tools.cancel_down = hit;
                        false
                    }
                    Event::Up => std::mem::take(&mut self.tools.cancel_down) && hit,
                    Event::Leave | Event::Blur => {
                        self.pointer = None;
                        self.tools.cancel_down = false;
                        false
                    }
                    _ => false,
                };
                if cancel {
                    self.action = Some(Action::Chat(self.active, Op::CancelTransfer));
                }
            }
            return true;
        }
        if self.agenda_event(e) {
            return true;
        }
        let (r, top, count) = self.tools_rect();
        let t = &mut self.tools;
        if t.field_input(e) {
            return true;
        }
        t.first = t
            .first
            .min(t.choices.len() - count)
            .min(t.selected)
            .max((t.selected + 1).saturating_sub(count));
        let hit = |pos: Option<(i32, i32)>| {
            let (x, y) = pos?;
            let n = y - r.y - top;
            (x >= r.x + 12 && x < r.x + r.width as i32 - 12 && n >= 0 && n < 40 * count as i32)
                .then_some(t.first + (n.max(0) / 40) as usize)
        };
        match e {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                if t.import.is_none()
                    && t.form.fields.is_empty()
                    && !t.choices.iter().any(|(_, p)| matches!(p, Pick::Apply(_)))
                    && let Some(i) = hit(self.pointer)
                {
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
                    if matches!(t.choices.get(i), Some((_, Pick::Field(_)))) {
                        t.selected = i;
                    } else {
                        self.choose(i)
                    }
                }
                return true;
            }
            Event::Key(Key::Escape) => {
                encryption::forget_code(&self.tools);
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
                } else if t.deed {
                    // A typed ban reason means the person meant to confirm.
                    t.choices.len() - 1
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
        if self.draw_import_sheet(s) || self.draw_pads(s) || self.draw_agenda(s) {
            return;
        }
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
            if t.transferring {
                let button = self.transfer_button();
                draw(
                    s,
                    x + 8,
                    r.y + 17,
                    tr!(
                        "Transfer pliku…",
                        "Transferring file…",
                        "Datei wird übertragen…"
                    ),
                    18,
                    INK,
                );
                s.rounded(button, 8, BRAND);
                draw(
                    s,
                    button.x + 10,
                    button.y + 9,
                    tr!(
                        "Anuluj transfer   ·   Esc",
                        "Cancel transfer   ·   Esc",
                        "Transfer abbrechen   ·   Esc"
                    ),
                    15,
                    INK,
                );
                return;
            }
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
            let start = t
                .first
                .min(t.choices.len() - count)
                .min(t.selected)
                .max((t.selected + 1).saturating_sub(count));
            for (j, (name, pick)) in t.choices.iter().skip(start).take(count).enumerate() {
                let y = r.y + top + j as i32 * 40;
                let active = start + j == t.selected;
                if let Pick::Field(index) = pick {
                    t.field(s, Rect::new(x, y, w, 36), *index, name, active);
                    continue;
                }
                if let Pick::Encryption(step) = pick
                    && let Some(code) = step.code()
                {
                    if active {
                        s.rounded(Rect::new(x, y, w, 36), 8, BRAND)
                    }
                    draw(s, x + 10, y + 9, code, 15, if active { ON_BRAND } else { INK });
                    continue;
                }
                if active {
                    s.rounded(Rect::new(x, y, w, 36), 8, BRAND)
                }
                let offset = if let Pick::Run(Op::React(_, code, _)) = pick
                    && images::draw_emoji(
                        s,
                        &self.images.emoji,
                        code,
                        Rect::new(x + 8, y + 6, 24, 24),
                    ) {
                    38
                } else {
                    10
                };
                draw(
                    s,
                    x + offset,
                    y + 9,
                    name,
                    15,
                    if active { ON_BRAND } else { BODY },
                );
            }
            let hint = if t.busy {
                tr!(
                    "Wysyłanie żądania…",
                    "Sending request…",
                    "Anfrage wird gesendet…"
                )
                .to_string()
            } else if !t.error.is_empty() {
                t.error.clone()
            } else {
                tr_fmt!(
                    "{} / {}     Enter   wybierz     Esc   zamknij",
                    "{} / {}     Enter   select     Esc   close",
                    "{} / {}     Enter   wählen     Esc   schließen",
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
    pub(super) fn thread_reactions<'a>(
        &'a self,
        m: &'a Wire,
        area: Rect,
    ) -> impl Iterator<Item = (usize, Rect)> + 'a {
        let mut x = area.x;
        m.reactions
            .iter()
            .enumerate()
            .map(move |(n, r)| {
                let glyph = if r.emoji == stellarr_client::HEART
                    || self.images.emoji.contains_key(r.emoji.trim_matches(':'))
                {
                    18
                } else {
                    width(&r.emoji, 16)
                };
                let w = glyph + 18 + width(&r.count.to_string(), 13);
                let rect = Rect::new(x, area.y, w, 22);
                x += w as i32 + 6;
                (n, rect)
            })
            .take_while(move |(_, r)| r.x < area.x + area.width as i32)
    }
    pub(super) fn draw_extra(&self, s: &mut Surface, i: usize, x: i32, y: i32) {
        let row = &self.room().messages[i];
        let w = self.geometry.column().min(480);
        self.draw_row_extra(s, row, Some(i), Rect::new(x, y, w, row.extra_height(w)))
    }
    pub(super) fn draw_row_extra(
        &self,
        s: &mut Surface,
        row: &Row,
        channel_index: Option<usize>,
        area: Rect,
    ) {
        let Some(m) = row.wire() else { return };
        let Rect {
            x, mut y, width: w, ..
        } = area;
        s.with_clip(area, |s| {
            if m.pinned_at.is_some() {
                draw(
                    s,
                    x,
                    y,
                    tr!(
                        "Przypięta wiadomość",
                        "Pinned message",
                        "Angeheftete Nachricht"
                    ),
                    13,
                    LILAC,
                );
                y += 24;
            }
            if let Some(p) = &m.poll {
                cards::poll(s, p, row.own(), x, y, w);
                y += cards::poll_height(p) as i32;
            }
            y += self.draw_previews(s, row, channel_index, Rect { y, ..area }) as i32;
            for f in &m.attachments {
                self.file_card(s, f, x, y, w);
                y += cards::file_height(f) as i32;
            }
            if channel_index.is_none() {
                for (n, rect) in self.thread_reactions(m, Rect { y, ..area }) {
                    let r = &m.reactions[n];
                    s.rounded(rect, 7, if r.mine { SOFT } else { OVER });
                    let glyph = Rect::new(rect.x + 6, y + 2, 18, 18);
                    if !images::draw_emoji(s, &self.images.emoji, &r.emoji, glyph) {
                        if r.emoji == stellarr_client::HEART {
                            stellarr_ui::icons::draw(s, "heart", glyph.x, glyph.y, 18, RED);
                        } else {
                            draw(s, glyph.x, y + 1, &r.emoji, 16, BODY);
                        }
                    }
                    let count = r.count.to_string();
                    draw(
                        s,
                        rect.x + rect.width as i32 - width(&count, 13) as i32 - 6,
                        y + 2,
                        &count,
                        13,
                        if r.mine { LILAC } else { BODY },
                    );
                }
                return;
            }
            let mut dx = x;
            for r in m
                .reactions
                .iter()
                .filter(|r| r.emoji != stellarr_client::HEART)
            {
                let label = if images::draw_emoji(
                    s,
                    &self.images.emoji,
                    &r.emoji,
                    Rect::new(dx, y, 18, 18),
                ) {
                    dx += 22;
                    r.count.to_string()
                } else {
                    format!("{} {}", r.emoji, r.count)
                };
                draw(s, dx, y, &label, 13, if r.mine { LILAC } else { BODY });
                dx += width(&label, 13) as i32 + 18;
                if dx >= x + w as i32 {
                    break;
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scene() -> ChatScene {
        ChatScene::connected(840, 600, "Home".into(), "Me".into(), vec!["channel".into()])
    }
    #[test]
    fn developer_mode_copies_the_message_id_after_its_text() {
        let wire = Arc::new(Wire {
            id: "m1".into(),
            content: "Hej".into(),
            ..Default::default()
        });
        let mut s = scene();
        s.snapshot(
            0,
            [Message {
                raw: Some(&wire),
                id: "m1",
                name: "Ola",
                author_id: "u1",
                created_at: "2026-07-14T10:00:00Z",
                content: "Hej",
                own: false,
                edited: false,
                likes: 0,
                liked: false,
                reply: None,
            }],
            false,
        );
        for developer in [false, true] {
            s.set_developer_mode(developer);
            s.open_more(0);
            let copy = s
                .tools
                .choices
                .iter()
                .position(|(label, _)| label == web!("message.action.copyId"));
            assert_eq!(copy.is_some(), developer);
            if let Some(i) = copy {
                assert!(matches!(&s.tools.choices[i - 1].1, Pick::Copy(text) if text == "Hej"));
                s.choose(i);
                assert_eq!(s.take_action(), Some(Action::Copy("m1".into())));
                assert!(!s.tools.is_open());
            } else {
                s.tools = Tools::default();
            }
        }
    }
    #[test]
    fn changing_mfa_requires_explicit_confirmation() {
        use stellarr_client::chat_ops::security::Op as Change;
        for task in [Change::RemoveMethod("m".into()), Change::Regenerate] {
            let mut s = scene();
            s.tools.show(
                "MFA",
                "",
                vec![("Change".into(), Pick::Security(task.clone()))],
            );
            s.choose(0);
            assert!(s.take_action().is_none());
            assert!(!s.tools.error.is_empty());
            assert!(matches!(
                s.tools.choices[s.tools.selected].1,
                Pick::Run(Op::Security(Change::Overview))
            ));
            s.choose(1);
            assert_eq!(s.take_action(), Some(Action::Chat(0, Op::Security(task))));
        }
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
    fn transfer_cancels_only_before_message_post() {
        let mut scene = scene();
        for click in [false, true] {
            scene.event(Event::Drop("file.png".into()), 0);
            scene.event(Event::Key(Key::Enter), 0);
            let _ = scene.take_action();
            if click {
                let button = scene.transfer_button();
                scene.event(Event::Move(button.x + 5, button.y + 5), 0);
                scene.event(Event::Down, 0);
                scene.event(Event::Up, 0);
            } else {
                scene.event(Event::Key(Key::Escape), 0);
            }
            assert_eq!(
                scene.take_action(),
                Some(Action::Chat(0, Op::CancelTransfer))
            );
            assert!(scene.tools.busy);
            scene.chat_result(0, ResultView::Cancelled);
            assert!(!scene.tools.is_open());
        }
        scene.event(Event::Drop("file.png".into()), 0);
        scene.event(Event::Key(Key::Enter), 0);
        let _ = scene.take_action();
        scene.chat_result(0, ResultView::Posting);
        scene.event(Event::Key(Key::Escape), 0);
        assert!(scene.take_action().is_none());
        assert!(scene.tools.busy);
        scene.chat_result(0, ResultView::Done);
        assert!(!scene.tools.is_open());
    }
    #[test]
    fn create_poll_search_and_render() {
        let mut scene = scene();
        scene.open_attach();
        scene.event(Event::Key(Key::Enter), 0);
        for value in ["Pytanie", "A", "B"] {
            scene.event(Event::Text(value.into()), 0);
            scene.event(Event::Key(Key::Enter), 0);
        }
        scene.event(Event::Key(Key::Enter), 0);
        scene.event(Event::Text("C".into()), 0);
        let index = |scene: &ChatScene, predicate: fn(&Pick) -> bool| {
            scene
                .tools
                .choices
                .iter()
                .position(|(_, p)| predicate(p))
                .unwrap()
        };
        scene.choose(index(&scene, |p| matches!(p, Pick::Remove)));
        scene.choose(index(&scene, |p| matches!(p, Pick::Duration)));
        scene.choose(index(&scene, |p| matches!(p, Pick::Multiple)));
        scene.tools.selected = index(&scene, |p| matches!(p, Pick::Create));
        scene.draw(&mut Surface::new(840, 600));
        scene.event(Event::Key(Key::Enter), 0);
        assert!(
            matches!(scene.take_action(),Some(Action::Chat(0,Op::Poll{answers,multiple:true,duration:"3d",..})) if answers==["A","B"])
        );
        scene.chat_result(0, ResultView::Done);
        scene.open_channel_panel(0);
        scene.take_action();
        scene.event(Event::Text("Żółć".into()), 0);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(
            matches!(scene.take_action(),Some(Action::Lookup(0,_,Some(Op::Index{query,..}))) if query=="Żółć")
        );
    }
}
