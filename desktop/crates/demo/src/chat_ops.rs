//! Channel dialogs operate on immutable message IDs, never row positions.
use super::*;
mod access;
mod activities;
pub(crate) use activities::{
    Activities, ActivityPart, Layer as ActivityLayer, Stop as ActivityStop, initials, oklch,
};
mod admin;
pub(crate) mod agenda;
mod ask;
mod attachments;
mod board;
pub(crate) mod card;
pub(crate) mod cards;
mod clips;
pub(crate) mod confirm;
pub(crate) mod parts;
pub(crate) use agenda::Marks;
pub(crate) use board::{Part as BoardPart, Soundboard};
#[cfg(test)]
pub(crate) use clips::tests as clip_tests;
pub(crate) use clips::{Carried, Clips, Part as ClipPart, Screen, beside_tall, plays};
mod event;
#[cfg(test)]
pub(crate) use event::tests::meeting;
pub(crate) use event::{
    Card as EventCard, Home as EventHome, Meetings, Part as EventPart, Place as EventPlace,
    words::coming as coming_events,
};
mod form;
pub(crate) mod given;
mod integration;
pub(crate) use integration::{isolate, reads_history};
mod live;
mod memo;
mod moderation;
pub(crate) mod person;
mod players;
pub(crate) use players::{Film, Players};
mod poll;
pub(crate) use poll::{Card as PollCard, Part as PollPart, Place as PollPlace, Polls};
mod rail;
pub(crate) mod saves;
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
use stellarr_ui::text::LineBox;

impl Row {
    pub(super) fn wire(&self) -> Option<&Arc<Wire>> {
        self.remote.as_ref()?.raw.as_ref()
    }
    /// The files under the message, whichever world it was sent in.
    pub(super) fn files(&self) -> &[stellarr_client::chat_ops::Attachment] {
        match (self.wire(), self.private()) {
            (Some(m), _) => &m.attachments,
            (None, Some(private)) => &private.files,
            (None, None) => &[],
        }
    }
    /// The previews, the files, the poll and the event under the message's
    /// text.
    pub(super) fn material_height(&self, column: u32, style: Type) -> u32 {
        self.files_height(column, style) + self.poll_height(column) + self.event_height(column)
    }
    /// Everything under the message's text in the channel: its material,
    /// then the reaction chips.
    pub(super) fn extra_height(&self, column: u32, style: Type) -> u32 {
        self.material_height(column, style) + self.chip_height(column, style)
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
    OpenWeb(String),
    Memo(memo::Step),
    Asset(Box<admin::assets::Step>),
    Info,
    Agenda(Box<agenda::Step>),
    Edit(Box<admin::Edit>),
    Submit(Box<admin::Edit>),
    Run(Op),
    Field(usize),
    /// Sends the poll on the sheet.
    Create,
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
    ask: Option<Box<ask::Ask>>,
    memo: memo::Memo,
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
    transferring: bool,
    cancel_down: bool,
    error: String,
    nonce: String,
    message: Option<Arc<Wire>>,
    steps: crate::smooth::Steps,
    /// An event to open once the app has switched to its server.
    after_switch: Option<(usize, String)>,
}
impl Tools {
    pub(super) fn is_open(&self) -> bool {
        !self.choices.is_empty() || self.import.is_some()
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
    pub(super) fn detail(&mut self, m: Arc<Wire>, shell: &shell::Shell, saves: &saves::Saves) {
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
            // A file that plays has its player in the message.
            if f.is_voice_message && clips::plays(f).is_none() {
                items.push(run(
                    tr!("Odtwórz nagranie", "Play recording", "Aufnahme abspielen"),
                    Op::Listen(id.clone(), f.id.clone()),
                ));
            }
            let name = if saves.running(&f.id) {
                format!("{}   ·   {}", saves::stop_words(), f.name)
            } else {
                tr_fmt!(
                    "Pobierz   ·   {}",
                    "Download   ·   {}",
                    "Herunterladen   ·   {}",
                    f.name
                )
            };
            items.push(run(name, Op::Download(id.clone(), f.id.clone())))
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
/// Whether `shown` reads as an address, and `url` is not where it goes.
fn misleads(shown: &str, url: &str) -> bool {
    use stellarr_client::chat_ops::{preview_destination, safe_link};
    let shown = shown.trim();
    let Some((to, host)) = preview_destination(url) else {
        return true;
    };
    let scheme = shown.split_once("://").map(|(scheme, _)| scheme);
    if scheme.is_some_and(|s| s.eq_ignore_ascii_case("http") || s.eq_ignore_ascii_case("https")) {
        return safe_link(shown) != Some(to);
    }
    // "klub.example/mapa" names a place as well as a whole address does.
    let bare = |host: &str| host.strip_prefix("WWW.").unwrap_or(host).to_owned();
    preview_destination(&format!("https://{shown}")).is_some_and(|(_, named)| {
        let ends_in_a_name = named.rsplit_once('.').is_some_and(|(_, last)| {
            !last.is_empty() && last.chars().all(|c| c.is_ascii_alphabetic())
        });
        ends_in_a_name && bare(&named) != bare(&host)
    })
}
impl ChatScene {
    /// Follows a link someone wrote at once, as the web does: an invite to
    /// this server into its join card, one to another Stellarr instance to
    /// its address page, and any other address into the browser. Only words
    /// that are an address of their own that it does not go to are asked
    /// about, before that address hears anything.
    pub(crate) fn follow_link(&mut self, url: String, shown: &str) {
        if self.open_own_invite(&url) {
            return;
        }
        if misleads(shown, &url) {
            return self.confirm_link(url);
        }
        let elsewhere = stellarr_client::chat_ops::invite_elsewhere(&url, &self.home);
        self.action = Some(match elsewhere {
            Some((origin, code)) => Action::Invite(crate::Invite { origin, code, url }),
            None => Action::OpenWeb(url),
        })
    }
    /// Asks before the browser opens an address.
    pub(super) fn confirm_link(&mut self, url: String) {
        if self.open_own_invite(&url) {
            return;
        }
        let mut rows = vec![(web!("friends.cancel").into(), Pick::Close)];
        admin::bots::info(&mut rows, &url, self.geometry.w);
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
    /// The one way into the inbox: the card opens with what is known, or
    /// fills when the first page arrives.
    pub(super) fn open_notifications(&mut self) {
        if self.open_kept_notices() {
            return;
        }
        let op = Op::Agenda(stellarr_client::chat_ops::agenda::Request::Inbox(None));
        self.tools
            .show(web!("notifications.title"), "", vec![run("", op)]);
        self.choose(0);
        self.tools.agenda = Some(Box::new(agenda::Sheet::loading_inbox()));
    }
    /// The list of everything a message of the open thread holds.
    pub(crate) fn row_detail(&mut self, m: Arc<Wire>) {
        if outgoing::is_outgoing(&m.id) {
            return;
        }
        let saves = &self.entries.saves;
        self.tools.detail(m.clone(), &self.shell, saves);
        self.tools.thread_row = Some((self.active, m));
        self.tools.choices.retain(|(_, pick)| match pick {
            Pick::Run(Op::Thread(_)) => false,
            Pick::Run(Op::Pin(..)) => self.suggestions.allowed("manageMessages"),
            Pick::Palette(_) | Pick::Run(Op::React(_, _, true)) => {
                self.suggestions.allowed("addReactions")
            }
            Pick::Run(Op::Listen(..)) => self.voice.as_ref().is_some_and(|v| v.current.is_none()),
            _ => true,
        });
    }
    // Keep an explicit destination through each dialog transition, including
    // file selection and scheduling. RetryUpload already owns an immutable
    // scope, root, uploaded IDs, caption and nonce.
    /// Closes the list dialog when the room it works on was lost: its
    /// answers would come back for a room no longer shown.
    pub(crate) fn close_tools_of_lost_room(&mut self) {
        if self.tools.is_open() || self.tools.busy {
            self.tools = Tools::default();
        }
    }
    pub(crate) fn close_thread_tools(&mut self) {
        if self.tools.thread.is_some() || self.tools.thread_row.is_some() {
            self.tools = Tools::default()
        }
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
    /// **/event**: the form for a new event.
    pub(super) fn compose_event(&mut self) {
        use stellarr_client::chat_ops::agenda::{Request, events::Action as Calendar};
        let op = Op::Agenda(Request::Calendar(Calendar::Compose));
        self.ask_at_once(web!("composer.event.title"), op)
    }
    /// Opens a dialog on a request already on its way.
    fn ask_at_once(&mut self, title: &str, op: Op) {
        self.tools = Tools::default();
        self.tools
            .show(title, "", vec![run(web!("room.retry"), op)]);
        self.choose(0);
    }
    /// The list of the server's events is open.
    pub(crate) fn events_listed(&self) -> bool {
        self.tools.watch == Some(stellarr_client::live::Target::Events)
    }
    pub fn chat_result(&mut self, i: usize, result: ResultView) {
        // A move in the rail, a vote, a list of voters, a place in an event,
        // a bot's command, a notice marked, a message for later and a change to
        // one are each settled by their own answer.
        if let ResultView::Tagged(tag, view) = result {
            if !self.rail_move_answer(tag, &view)
                && let Some(view) = self.poll_answer(tag, *view)
                && let Some(view) = self.event_answer(tag, view)
                && let Some(view) = self.mark_answer(tag, view)
                && let Some(view) = self.queue_answer(tag, view)
                && let Some(view) = self.crop_answer(tag, view)
                && let Some(view) = self.command_answer(tag, view)
                && let Some(view) = self.given_answer(tag, view)
                && let Some(view) = self.banner_answer(tag, view)
            {
                self.channel_later_answer(tag, view)
            }
            return;
        }
        if self.chip_result(&result) {
            return;
        }
        // A player's file, for whichever player asked, beside any dialog.
        if let ResultView::Media(fetched) = result {
            self.clip_result(fetched);
            return;
        }
        if matches!(result, ResultView::Error(_)) {
            self.clip_refused();
        }
        if let ResultView::Suggested(token, offer) = result {
            if self.active == i {
                self.receive_offer(token, offer)
            }
            return;
        }
        if let ResultView::Theme(theme) = result {
            self.receive_theme(theme);
            return;
        }
        if let ResultView::Integration(card) = result {
            self.integration_answer(card);
            return;
        }
        if let ResultView::Activity(view) = result {
            self.activity_result(*view);
            return;
        }
        if matches!(result, ResultView::Error(_)) && !self.tools.busy && self.integration_refused()
        {
            return;
        }
        if let ResultView::Error(e) = result
            && !self.tools.busy
            && self.activity_error(e)
        {
            return;
        }
        if self.rail_quiet_result(i, &result) {
            return;
        }
        let Some(result) = self.settings_result(i, result) else {
            self.settle_voice();
            return;
        };
        let Some(result) = self.sheet_result(i, result) else {
            return;
        };
        if !self.tools.busy && self.panel_unpin_result(i, &result) {
            return;
        }
        if !self.tools.busy && self.entry_quiet_result(i, &result) {
            return;
        }
        if !self.matches_import(&result) || self.active != i || !self.tools.busy {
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
        if let Some(ask) = self.tools.ask.as_deref_mut() {
            if matches!(result, ResultView::Error(_)) {
                ask.refuse()
            } else if ask.op().is_none() {
                // A member was dealt with, and the card closes.
                self.tools = Tools::default();
                self.notice("");
                return;
            }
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
            ResultView::Suggested(..)
            | ResultView::Tagged(..)
            | ResultView::Posting
            | ResultView::Integration(_)
            | ResultView::Theme(_)
            | ResultView::ChipProgress { .. }
            | ResultView::ChipReady { .. }
            | ResultView::ChipFailed { .. } => {
                unreachable!()
            }
            ResultView::Cancelled => {
                self.tools = Tools::default();
                self.notice("")
            }
            ResultView::Moderated(view) => self.tools.moderation(view),
            ResultView::Servers(view) => {
                if let servers::View::Import(reply) = view {
                    self.import_answer(reply.result)
                }
            }
            ResultView::Error(_) if self.importing() => self.import_answer(Err(String::new())),
            ResultView::Security(_) => {}
            ResultView::Activity(_) => unreachable!(),
            ResultView::Agenda(view) => {
                let Some(view) = self.event_card_result(view) else {
                    return;
                };
                let Some(view) = self.queue_result(view) else {
                    return;
                };
                use stellarr_client::{chat_ops::agenda::View, live::Target};
                if let View::Events(rows) = &view {
                    self.rail_events(rows)
                }
                let watch = match &view {
                    View::Inbox(page) => {
                        self.inbox_unread = page.unread_count;
                        self.tools.page.take().or(Some(Target::Inbox(None)))
                    }
                    View::Events(_) => Some(Target::Events),
                    View::Meeting(e) => Some(Target::Meeting(e.id.clone())),
                    View::People(_) => self.tools.page.take(),
                    _ => None,
                };
                let refresh = matches!(view, View::Changed(..));
                agenda::show(&mut self.tools, view, self.geometry.w);
                self.sync_events();
                // A saved event closes its sheet; nothing is left to watch.
                self.tools.watch = watch.filter(|_| self.tools.is_open());
                self.want_scheduled_count();
                self.inbox_answered();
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
            // Only the server settings read these; a late one is dropped.
            ResultView::Waveform(_) => {}
            ResultView::Memo(clip) => self.receive_memo(clip),
            // Taken at the top; it never reaches here.
            ResultView::Media(_) => {}
            ResultView::Error(e) => {
                // A row changed elsewhere: as the web does, the author's
                // list is read again, so what shows next is what is there.
                if e == stellarr_client::chat_ops::agenda::account::CHANGED {
                    self.want_scheduled()
                }
                self.tools.failed(e);
                self.inbox_failed()
            }
            ResultView::Refused(fields) => self.tools.refused(&fields),
            ResultView::Done => {
                if let Some((_, m)) = self.tools.thread_row.clone() {
                    self.thread_metadata(i, &m.id)
                }
                self.tools = Tools::default();
                self.notice("");
            }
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
            Pick::ConfirmEnd(id) => return self.ask_poll_end(id, None),
            Pick::Giphy(on) => {
                self.tools = Tools::default();
                self.set_giphy(on);
                return;
            }
            Pick::Memo(step) => {
                self.memo_choose(step);
                return;
            }
            Pick::Close => {
                self.tools = Tools::default();
                return;
            }
            Pick::Asset(step) => {
                self.tools.selected = i;
                self.choose_asset(*step);
                return;
            }
            Pick::Info => return,
            Pick::Agenda(step) if matches!(*step, agenda::Step::Channel(_)) => {
                if let agenda::Step::Channel(index) = *step
                    && index < self.rooms.len()
                    && self.live.is_some()
                    && self.show_server_side()
                {
                    self.tools = Tools::default();
                    if self.panel.open {
                        self.close_channel_panel()
                    }
                    self.focus.focused = Some(Control::Channel(index));
                    self.activate_live();
                    self.focus.focused = None;
                    // The bars over the field belong to the channel left.
                    self.relayout();
                }
                return;
            }
            Pick::Agenda(step) => {
                let Some(op) = agenda::choose(&mut self.tools, *step, self.geometry.w) else {
                    return;
                };
                op
            }
            Pick::Run(Op::Thread(id)) => {
                self.tools = Tools::default();
                self.open_thread(self.active, id, false);
                return;
            }
            Pick::Run(Op::Download(message, file)) => {
                self.tools = Tools::default();
                self.start_save(&message, &file);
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
            Pick::Reply(id) => {
                if text.is_empty() {
                    self.tools.error =
                        tr!("Wpisz odpowiedź.", "Enter a reply.", "Antwort eingeben.").into();
                    return;
                }
                Op::Reply(id, text.into(), nonce)
            }
            Pick::Detail(m) => {
                self.tools.detail(m, &self.shell, &self.entries.saves);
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
            Pick::Submit(edit) => match self.tools.request(&edit) {
                Ok(r) => Op::Admin(r),
                Err(e) => {
                    self.tools.error = language::worker_message(e).into();
                    return;
                }
            },
            Pick::Field(_) => {
                self.tools.selected = (i + 1).min(self.tools.choices.len() - 1);
                return;
            }
            Pick::Create => {
                let sheet = self.tools.agenda.as_deref_mut();
                let poll = sheet.and_then(|s| s.poll.as_deref_mut());
                let Some(op) = poll.and_then(|p| p.op(nonce)) else {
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
                | Op::Agenda(
                    Request::Upload(_, text, _)
                    | Request::Attached(_, text, _)
                    | Request::Save(text, _),
                ) => self.tools.submitted = Some(text.clone()),
                Op::Poll { .. } | Op::RetryUpload(..) => {}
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
        self.tools.transferring = op.transferring();
        self.tools.busy = true;
        self.tools.error.clear();
        self.action = Some(Action::Chat(self.active, op));
    }
    fn tools_rect(&self) -> (Rect, i32, usize) {
        let g = &self.geometry;
        let w = g.w.saturating_sub(24).min(540);
        let top = if self.tools.hint.is_empty() { 56 } else { 108 };
        let available = g.h;
        let count = ((available.saturating_sub(top + 72) / 40) as usize)
            .max(1)
            .min(self.tools.choices.len());
        let h = top + count as u32 * 40 + 44;
        (
            Rect::new(
                ((g.w - w) / 2) as i32,
                (available.saturating_sub(h) / 2) as i32,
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
        if self.ask_event(e) {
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
        if matches!(e, Event::Move(..) | Event::Leave) {
            // The pointer is on what is open, and lights nothing behind it.
            self.focus.hovered = None;
        }
        if self.tools.busy {
            if self.agenda_busy_event(e) {
                return true;
            }
            if !self.tools.is_open() {
                return false;
            }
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
        // A press beside the inbox closed it, and goes on.
        if !self.tools.is_open() {
            return false;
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
                if t.form.fields.is_empty()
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
                self.tools = Tools::default();
                return true;
            }
            Event::Key(Key::Enter) => {
                let i = t.selected;
                self.choose(i);
                return true;
            }
            // Space presses a row as Enter does, where nothing is typed.
            Event::Text(v) if v == " " && t.hint.is_empty() => {
                let i = t.selected;
                self.choose(i);
                return true;
            }
            Event::Key(Key::Down) => t.selected = (t.selected + 1) % t.choices.len(),
            Event::Key(Key::Up) => {
                t.selected = (t.selected + t.choices.len() - 1) % t.choices.len()
            }
            Event::Tab { reverse } => {
                let field = |i: &usize| matches!(t.choices[*i].1, Pick::Field(_));
                let next = crate::editor::tab_field(
                    0..t.choices.len(),
                    field,
                    Some(&t.selected),
                    *reverse,
                );
                t.selected = next.unwrap_or(t.selected)
            }
            Event::Scroll(d) => {
                t.selected = t
                    .selected
                    .saturating_add_signed(t.steps.by(*d, 40))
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
                if k.erases() {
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
        self.draw_tools_under(s);
        self.paint_ask(s);
    }
    fn draw_tools_under(&self, s: &mut Surface) {
        if self.draw_import(s) || self.draw_agenda(s) {
            return;
        }
        let t = &self.tools;
        if !t.is_open() || t.ask.is_some() {
            return;
        }
        let (r, top, count) = self.tools_rect();
        s.fill(
            Rect::new(0, 0, self.geometry.w, self.geometry.h),
            self.appearance.tones.scrim_strong,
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
                    r.y + 18,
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
                    LineBox::centred(15, button.y, button.height),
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
            draw(s, x + 8, r.y + 18, &t.title, 18, INK);
            if !t.hint.is_empty() {
                s.rounded(Rect::new(x, r.y + 54, w, 40), 8, ROOM);
                if t.edit.body.is_empty() {
                    draw(s, x + 10, r.y + 65, &t.hint, 14, DIM)
                } else {
                    let caret = caret_x(&t.edit.body, 15, t.edit.caret);
                    let left = x + 10 - caret.saturating_sub(w.saturating_sub(26)) as i32;
                    draw(s, left, r.y + 65, &t.edit.body, 15, INK);
                    if self.caret_lit(s) {
                        let face = stellarr_ui::text::Face::regular(15);
                        let caret = face.caret_left(&t.edit.body, t.edit.caret);
                        s.fill(Rect::new(left + caret as i32, r.y + 65, 1, 19), LILAC)
                    }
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
                    let lit = active && self.caret_lit(s);
                    t.field(s, Rect::new(x, y, w, 36), *index, name, (active, lit));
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
                    LineBox::centred(15, y, 36),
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
                r.y + r.height as i32 - 31,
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
    /// Where what lies under row `i`'s text starts, as wide as the column.
    pub(crate) fn material(&self, i: usize) -> Rect {
        self.front().material(i)
    }
    pub(super) fn draw_extra(&self, s: &mut Surface, front: &transcript::Front, i: usize) {
        let row = &front.messages[i];
        if row.wire().is_none() && row.private().is_none() {
            return;
        }
        let channel_index = (!front.thread()).then_some(i);
        let (files, area, scale) = (row.files(), front.material(i), s.scale());
        let top = front.material_top(i);
        // The outline of a focused card or picture lies round it.
        let around = Rect::new(area.x - 4, area.y, area.width + 8, area.height + 4);
        s.with_clip(around, |s| {
            s.nudged(front.nudge(scale, i, top), |s| {
                self.draw_previews(s, row, channel_index, area)
            });
            let file = |s: &mut Surface, n: usize, r: Rect| {
                let (f, key) = (&files[n], channel_index.map(|i| (i, n)));
                match row.stands(f) {
                    parts::Stands::Picture => {
                        let hot = channel_index.map_or_else(
                            || self.pointed(false).is_some_and(|(x, y)| r.contains(x, y)),
                            |i| self.on_row(Control::Picture(i, n)).0,
                        );
                        self.paint_still(s, f, r, hot, channel_index.is_none());
                    }
                    parts::Stands::Player if self.draw_clip_card(s, f, key, r) => {}
                    _ => self.file_card(s, f, key, r, front.style),
                }
            };
            for part in front.parts(i) {
                s.nudged(front.nudge(scale, i, top + part.top), |s| {
                    part.tiles(front.style).for_each(|(n, r)| file(s, n, r))
                });
            }
            // They are counted up from the end in whole pixels: what they lack
            // to those puts them lower, and a thin border their words higher.
            let (x, y) = front.end_nudge(scale, i);
            let down = f64::from(-row.cards_rest(area.width, front.style)) / 64.;
            s.nudged((x, y + down * f64::from(scale) - s.spare()), |s| {
                self.draw_poll(s, row, channel_index, front.poll(i));
                self.draw_event(s, row, channel_index, front.event(i));
            })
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
        use crate::transcript::MenuEntry;
        for developer in [false, true] {
            s.set_developer_mode(developer);
            let entries = s.message_entries(0);
            let copy = entries.iter().position(|e| *e == Some(MenuEntry::CopyId));
            assert_eq!(copy.is_some(), developer);
            let Some(k) = copy else { continue };
            assert_eq!(entries[k - 1], Some(MenuEntry::CopyText));
            let e = s.entry_rect(0);
            s.event(Event::Move(e.x + 40, e.y + 10), 0);
            s.event(Event::Secondary, 0);
            assert!(s.entries.menu.is_some());
            s.activate(Control::EntryMenu(k as u8));
            assert_eq!(s.take_action(), Some(Action::Copy("m1".into())));
            assert!(s.entries.menu.is_none());
        }
    }
    #[test]
    fn create_poll_search_and_render() {
        let mut scene = scene();
        scene.open_poll("");
        for value in ["Pytanie", "A", "B"] {
            scene.event(Event::Text(value.into()), 0);
            scene.event(Event::Key(Key::Enter), 0);
        }
        scene.draw(&mut Surface::new(840, 600));
        // Enter past the last answer added one, which stays empty.
        scene.choose(0);
        let Some(Action::Chat(0, Op::Poll { answers, .. })) = scene.take_action() else {
            panic!("the poll goes out")
        };
        let answers: Vec<_> = answers.iter().map(|a| a.text.as_str()).collect();
        assert_eq!(answers, ["A", "B"]);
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
