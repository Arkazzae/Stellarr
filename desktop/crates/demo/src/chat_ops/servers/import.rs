//! Bringing a server over from Discord, after the web's `DiscordImportModal`:
//! what its steps hold and ask for. How they look and answer to input is in
//! [`dialog`]. The bot's token stays in a [`Token`]; only a mask as long as
//! it reaches the screen.
mod dialog;
use super::{Action, ChatScene, Event, Key, Op, ResultView, Tools, new_message_id};
use crate::Draft;
use crate::chat_ops::agenda::picker::{self, Part, Picker};
use crate::chat_ops::card;
use crate::controls::Select;
use dialog::Hit;
use std::collections::HashSet;
use stellarr_client::chat_ops::agenda::clock::Date;
use stellarr_client::chat_ops::servers::{
    self, Request,
    import::{
        Entry, History, Kind, Options as Plan, Preview, Sources as Catalog, State, Status, Task,
        Token, View, cutoff,
    },
};
use stellarr_client::tr;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    Connect,
    Source,
    Channels,
    Review,
    /// A job's state, and the wait for the last one.
    #[default]
    Progress,
}
/// How much of the messages comes along.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kept {
    Structure,
    All,
    Since,
}
/// A request on its way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ask {
    /// The last import, when none is known, and the state of the known one.
    Latest,
    Status,
    /// Whether the list of servers was open already.
    Sources(bool),
    Preview,
    /// The same server again, for what the bot may read by now.
    Access,
    Start,
    Resume,
    Discard,
}
#[derive(Default)]
pub(in crate::chat_ops) struct Wizard {
    step: Step,
    asked: Option<Ask>,
    error: Option<&'static str>,
    secret: Token,
    /// The whole token is selected, and the next letter replaces it.
    picked: bool,
    sources: Option<Catalog>,
    source: String,
    preview: Option<Preview>,
    name: Draft,
    search: Draft,
    selected: HashSet<String>,
    kept: Option<Kept>,
    /// The digits typed into the date: its day, month and year.
    day: String,
    threads: bool,
    job: Option<Status>,
    /// The job that is asked about, sent or found.
    tracking: Option<String>,
    /// The last question about the job went unanswered.
    lost: bool,
    misses: u8,
    /// The token is asked for once more, for the files still missing.
    restoring: bool,
    /// Where the server list has the job's server.
    destination: Option<usize>,
    now: u64,
    next: Option<u64>,
    focus: Option<Hit>,
    pressed: Option<Hit>,
    scroll: i32,
    /// How far the channel list is scrolled.
    list: i32,
    choices: Select,
    /// The date's calendar while it is open, the part of it the keyboard is
    /// on and where the button went down.
    calendar: Option<Picker>,
    part: Part,
    month_down: Option<picker::Hit>,
}

fn problem(code: &str) -> &'static str {
    match code {
        "discord-invalid-token" => web!("discordImport.invalidToken"),
        "discord-bot-access" => web!("discordImport.botAccess"),
        "discord-message-content" => web!("discordImport.messageContent"),
        "discord-history-restricted" => web!("discordImport.historyRestricted"),
        "discord-selection-changed" => web!("discordImport.selectionChanged"),
        "discord-no-history-channels" => web!("discordImport.noHistory"),
        "discord-invalid-selection" => web!("discordImport.invalidSelection"),
        "discord-rate-limited" => web!("discordImport.rateLimited"),
        "discord-import-busy" => web!("discordImport.busy"),
        "discord-interrupted" => web!("discordImport.interrupted"),
        "discord-write-failed" => web!("discordImport.writeFailed"),
        "discord-media-storage-limit" => web!("discordImport.mediaStorageLimit"),
        "discord-media-user-quota" => web!("discordImport.mediaUserQuota"),
        _ => web!("discordImport.requestFailed"),
    }
}

impl Wizard {
    fn go(&mut self, step: Step) {
        self.error = None;
        if self.step != step {
            self.scroll = 0;
        }
        self.step = step;
        // The heading takes the focus, which nothing shows.
        self.focus = None;
        self.choices.close();
        self.calendar = None;
    }
    /// The files still missing are what the job is about.
    fn repairs(&self) -> bool {
        let of = |j: &Status| j.report.is_some() && j.state != State::Completed;
        self.job.as_ref().is_some_and(of)
    }
    fn repairable(&self) -> bool {
        let of = |j: &Status| j.state == State::Completed && j.pending_attachments > 0;
        self.job.as_ref().is_some_and(of)
    }

    /// The channels the search leaves, by their places in the preview.
    fn visible(&self) -> impl Iterator<Item = (usize, &Entry)> {
        let needle = self.search.body.trim().to_lowercase();
        let all = self.preview.iter().flat_map(|p| &p.channels).enumerate();
        all.filter(move |(_, c)| c.name.to_lowercase().contains(&needle))
    }
    /// Whether everything the search leaves is chosen.
    fn whole(&self) -> bool {
        let mut any = false;
        for (_, c) in self.visible() {
            if !self.selected.contains(&c.id) {
                return false;
            }
            any = true;
        }
        any
    }
    fn checked(&self) -> impl Iterator<Item = &Entry> {
        let all = self.preview.iter().flat_map(|p| &p.channels);
        all.filter(|c| self.selected.contains(&c.id))
    }
    fn copies(&self) -> bool {
        matches!(self.kept, Some(Kept::All | Kept::Since))
    }
    /// The chosen channels that have messages to bring.
    fn with_history(&self) -> impl Iterator<Item = &Entry> {
        self.checked()
            .filter(|c| c.has_own_messages || self.threads && c.kind == Kind::Text)
    }
    fn restricted(&self) -> impl Iterator<Item = &Entry> {
        self.with_history().filter(|c| !c.can_copy_history)
    }
    /// The typed day, once it is one.
    fn date(&self) -> Option<Date> {
        let part = |from: usize, to: usize| self.day.get(from..to)?.parse::<i16>().ok();
        let (day, month, year) = (part(0, 2)?, part(2, 4)?, part(4, 8)?);
        Date::new(year, month as i8, day as i8).ok()
    }
    fn history(&self) -> Option<History> {
        match self.kept? {
            Kept::Structure => Some(History::Structure),
            Kept::All => Some(History::All),
            Kept::Since => cutoff(&self.date()?.to_string()),
        }
    }
    /// What the import is to bring, once everything it needs is chosen.
    fn plan(&self) -> Option<Plan> {
        let name = self.name.body.trim();
        let history = self.history()?;
        let copies = self.copies();
        let reads = self.preview.as_ref()?.message_content
            && self.with_history().next().is_some()
            && self.restricted().next().is_none();
        if name.is_empty() || self.checked().next().is_none() || copies && !reads {
            return None;
        }
        Some(Plan {
            source_id: self.source.clone(),
            name: name.into(),
            channel_ids: self.checked().map(|c| c.id.clone()).collect(),
            history,
            include_threads: copies && self.threads,
        })
    }
    /// Whether the main button does anything.
    fn ready(&self) -> bool {
        match self.step {
            Step::Connect => !self.secret.is_empty(),
            Step::Source => !self.source.is_empty(),
            Step::Channels | Step::Review => self.plan().is_some(),
            Step::Progress => {
                let failed = self.job.as_ref().is_some_and(|j| j.state == State::Failed);
                (failed || self.restoring) && !self.secret.is_empty()
            }
        }
    }
    fn forget_job(&mut self) {
        self.tracking = None;
        self.job = None;
        self.secret = Token::default();
        self.restoring = false;
        self.lost = false;
        self.next = None;
    }
}

impl ChatScene {
    /// Opens the import: on the job it was left with, or else on whatever the
    /// last one came to.
    pub(in crate::chat_ops) fn open_discord_import(&mut self) {
        let import = Wizard {
            threads: true,
            tracking: self.discord_job.clone(),
            ..Wizard::default()
        };
        self.tools = Tools {
            import: Some(Box::new(import)),
            ..Tools::default()
        };
        self.import_ask(if self.discord_job.is_some() {
            Ask::Status
        } else {
            Ask::Latest
        });
    }
    pub(crate) fn importing(&self) -> bool {
        self.tools.import.is_some()
    }
    /// Whether a request the person made is on its way. The questions about a
    /// job's state leave everything usable.
    fn import_busy(&self) -> bool {
        let asked = self.tools.import.as_ref().and_then(|w| w.asked);
        self.tools.busy && !matches!(asked, Some(Ask::Latest | Ask::Status))
    }
    fn import_ask(&mut self, ask: Ask) {
        if let Some(op) = self.import_request(ask) {
            self.tools.busy = true;
            self.action = Some(Action::Chat(self.active, op));
        }
    }
    fn import_request(&mut self, ask: Ask) -> Option<Op> {
        let t = &mut self.tools;
        let w = t.import.as_mut()?;
        let task = match ask {
            Ask::Latest => Task::Latest,
            Ask::Status => Task::Status(w.tracking.clone()?),
            Ask::Sources(_) => Task::Servers,
            Ask::Preview | Ask::Access => Task::Preview(w.source.clone()),
            Ask::Start => {
                // The key stays the same until the server answers, so that a
                // repeated press cannot make a second server.
                let id = w.tracking.get_or_insert_with(new_message_id).clone();
                self.discord_job = Some(id.clone());
                Task::Start(id, w.plan()?)
            }
            Ask::Resume => Task::Resume(w.tracking.clone()?),
            Ask::Discard => Task::Discard(w.tracking.clone()?),
        };
        w.next = None;
        w.asked = Some(ask);
        if !matches!(ask, Ask::Latest | Ask::Status) {
            w.error = None;
        }
        t.nonce = new_message_id();
        let request = w.secret.request(t.nonce.clone(), task);
        Some(Op::Servers(Request::Import(Box::new(request))))
    }
    /// The main button, or Enter in a field.
    fn import_submit(&mut self) {
        if self.import_busy() {
            return;
        }
        let Some(w) = self.tools.import.as_mut().filter(|w| w.ready()) else {
            return;
        };
        let ask = match w.step {
            Step::Connect => Ask::Sources(false),
            Step::Source => Ask::Preview,
            Step::Channels => return w.go(Step::Review),
            Step::Review => Ask::Start,
            Step::Progress => Ask::Resume,
        };
        self.import_ask(ask)
    }
    fn import_back(&mut self) {
        let Some(w) = &mut self.tools.import else {
            return;
        };
        match w.step {
            Step::Connect => {
                self.tools = Tools::default();
                self.open_server_create();
            }
            Step::Source => w.go(Step::Connect),
            Step::Channels => w.go(Step::Source),
            Step::Review => w.go(Step::Channels),
            Step::Progress => {
                w.restoring = false;
                w.secret = Token::default();
                w.error = None;
                w.focus = None;
            }
        }
    }
    fn import_close(&mut self) {
        if !self.import_busy() {
            self.tools = Tools::default();
        }
    }
    fn import_anew(&mut self) {
        self.discord_job = None;
        if let Some(w) = &mut self.tools.import {
            w.forget_job();
            w.go(Step::Connect);
        }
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
    /// Where the server list put a server the scene asked to join or
    /// import.
    pub fn import_destination(&mut self, index: Option<usize>) {
        self.directory_destination(index);
        if let Some(w) = &mut self.tools.import {
            w.destination = index
        }
    }
    /// The list of servers changed: the made one stands elsewhere, or went.
    pub(super) fn import_moved(&mut self, place: &dyn Fn(usize) -> Option<usize>) {
        if let Some(w) = &mut self.tools.import {
            w.destination = w.destination.and_then(place)
        }
    }
    pub fn import_deadline(&self) -> Option<u64> {
        self.tools.import.as_ref()?.next
    }
    pub fn poll_import(&mut self, now: u64) -> Option<(usize, Op)> {
        if self.tools.busy || now < self.import_deadline()? {
            return None;
        }
        let known = self.tools.import.as_ref()?.tracking.is_some();
        let ask = if known { Ask::Status } else { Ask::Latest };
        let op = self.import_request(ask)?;
        self.tools.busy = true;
        Some((self.active, op))
    }
    /// The answer to the last request; an empty code when none came.
    pub(in crate::chat_ops) fn import_answer(&mut self, result: Result<View, String>) {
        let Some(w) = &mut self.tools.import else {
            return;
        };
        let asked = w.asked.take();
        match result {
            Ok(View::Sources(found)) => {
                let has = |id: &str| found.servers.iter().any(|s| s.id == id);
                if asked != Some(Ask::Sources(true)) || !has(&w.source) {
                    w.source = match found.servers.as_slice() {
                        [only] => only.id.clone(),
                        _ => String::new(),
                    };
                }
                w.sources = Some(found);
                if w.step != Step::Source {
                    w.go(Step::Source)
                }
            }
            Ok(View::Preview(found)) if asked == Some(Ask::Access) => {
                let there = |id: &String| found.channels.iter().any(|c| c.id == *id);
                w.selected.retain(there);
                w.preview = Some(found);
            }
            Ok(View::Preview(found)) => {
                w.name = Draft::default();
                card::type_in(&mut w.name, &found.name, 80);
                w.search = Draft::default();
                w.selected.clear();
                w.kept = None;
                w.day.clear();
                w.list = 0;
                w.preview = Some(found);
                w.go(Step::Channels)
            }
            Ok(View::Discarded) => self.import_anew(),
            Ok(View::Job(None)) => w.go(Step::Connect),
            Ok(View::Job(Some(job))) => {
                self.discord_job = Some(job.id.clone());
                w.tracking = self.discord_job.clone();
                w.lost = false;
                w.misses = 0;
                let running = job.state == State::Running;
                w.next = running.then(|| w.now.saturating_add(1500));
                let stood = w.job.replace(job).map(|j| j.state);
                let sent = matches!(asked, Some(Ask::Start | Ask::Resume));
                if sent {
                    w.secret = Token::default();
                    w.restoring = false;
                }
                if sent || stood.as_ref() != w.job.as_ref().map(|j| &j.state) {
                    w.go(Step::Progress)
                }
            }
            Err(code) if matches!(asked, Some(Ask::Latest | Ask::Status)) => {
                let missing = code == "missing";
                w.misses += u8::from(missing);
                if w.misses >= 4 {
                    self.discord_job = None;
                    w.forget_job();
                    w.go(Step::Connect);
                    w.error = Some(web!("discordImport.jobMissing"));
                    return;
                }
                w.lost |= !missing;
                let wait = if missing { 1500 } else { 4000 };
                w.next = Some(w.now.saturating_add(wait));
            }
            // It may have begun all the same, which its state will tell.
            Err(code) if asked == Some(Ask::Start) && code.is_empty() => {
                w.secret = Token::default();
                w.job = None;
                w.misses = 0;
                w.go(Step::Progress);
                w.next = Some(w.now);
            }
            Err(code) => {
                if asked == Some(Ask::Start) {
                    self.discord_job = None;
                    w.tracking = None;
                }
                w.error = Some(problem(&code));
            }
        }
    }
}

#[cfg(test)]
mod tests;
