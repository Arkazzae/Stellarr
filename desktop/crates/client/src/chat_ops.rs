//! Channel-scoped message operations. Search and thread results stay outside
//! the sequential transcript so they can't create gaps in history pagination.
pub mod activities;
pub mod admin;
pub mod agenda;
pub mod appearance;
pub mod integration;
pub mod moderation;
pub mod players;
pub mod polls;
pub mod saves;
pub mod security;
pub mod servers;
pub mod uploads;
use crate::voice::memo::Clip;
use crate::{
    INVALID, Message, NETWORK, ResultWire,
    http::{Api, checked, read, valid_id},
};
use reqwest::multipart::{Form, Part};
pub(crate) use saves::download;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};
pub use stellarr_cache::{Answer, Attachment, Embed, Poll, Reaction, Seconds};
use stellarr_cache::{Cache, Quote};
use uploads::extras;

/// Canonical destination for a user-confirmed external browser action.
/// The authenticated client never issues requests to message URLs.
pub fn safe_link(value: &str) -> Option<String> {
    Some(checked_url(value)?.to_string())
}

/// Derive the visible host from the actual destination, not an arbitrary label.
pub fn preview_destination(value: &str) -> Option<(String, String)> {
    let url = checked_url(value)?;
    let host = url.host_str()?.to_ascii_uppercase();
    Some((url.to_string(), host))
}
/// An invite link to the server at `home`, as [`safe_link`] gives it; None for
/// every other address. The parsed address decides, never how it is written.
pub fn own_invite(value: &str, home: &str) -> Option<String> {
    let (link, _) = invite(value)?;
    (link.origin() == reqwest::Url::parse(home).ok()?.origin()).then(|| link.to_string())
}
/// Where an invite link to another address than `home` leads, and its code.
/// None for one the app could not sign in to, and for any other link. Other
/// services write their invites the same way, so only the address itself can
/// say whether it is a Stellarr instance.
pub fn invite_elsewhere(value: &str, home: &str) -> Option<(String, String)> {
    let (link, code) = invite(value)?;
    if link.origin() == reqwest::Url::parse(home).ok()?.origin() {
        return None;
    }
    let origin = crate::http::origin(&link.origin().ascii_serialization()).ok()?;
    Some((origin, code))
}
/// An invite link's address and its code.
fn invite(value: &str) -> Option<(reqwest::Url, String)> {
    let link = checked_url(value)?;
    let path = link.path().strip_suffix('/').unwrap_or(link.path());
    let code = path.strip_prefix("/invite/")?.to_owned();
    valid_id(&code).then_some((link, code))
}
fn checked_url(value: &str) -> Option<reqwest::Url> {
    if value.len() > 2048
        || !(value.starts_with("https://") || value.starts_with("http://"))
        || value.contains(|c: char| {
            c.is_whitespace() || c.is_control() || matches!(c, '\\' | '\u{202e}' | '\u{202d}')
        })
    {
        return None;
    }
    let parsed = reqwest::Url::parse(value).ok()?;
    if !parsed.has_host() || !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    (parsed.as_str().len() <= 2048).then_some(parsed)
}

#[test]
fn external_links_are_web_only_and_have_no_credentials() {
    for input in [
        "file:///tmp/x",
        "javascript:alert(1)",
        "https://good.example@bad.example",
        "https://a.example/\n--flag",
        "data:image/png",
        "//example.org",
        "https://a.example/\\x",
    ] {
        assert_eq!(safe_link(input), None);
    }
    assert_eq!(
        safe_link("https://EXAMPLE.org/ż").as_deref(),
        Some("https://example.org/%C5%BC")
    );
}
#[test]
fn only_an_invite_to_the_same_server_is_its_own() {
    let home = "https://czat.example";
    for link in [
        "https://czat.example/invite/abc123",
        "https://CZAT.example:443/invite/abc123/?x=1",
        "https://czat.example/a/../invite/abc123",
    ] {
        let own = own_invite(link, home).unwrap();
        assert_eq!(servers::invite_code(&own), "abc123", "{link}");
    }
    for link in [
        "https://inny.example/invite/abc123",
        "https://czat.example.inny.example/invite/abc123",
        "http://czat.example/invite/abc123",
        "https://czat.example:8443/invite/abc123",
        "https://inny.example/?https://czat.example/invite/abc123",
        "https://czat.example@inny.example/invite/abc123",
        "https://czat.example/invite/",
        "https://czat.example/invite/abc123/more",
        "https://czat.example/files/invite/abc123",
        "https://czat.example/invite/%2e%2e",
    ] {
        assert_eq!(own_invite(link, home), None, "{link}");
    }
}
#[test]
fn an_invite_to_another_address_names_it_and_its_code() {
    let home = "https://czat.example";
    let leads = |link| invite_elsewhere(link, home);
    let to = |origin: &str| Some((origin.to_owned(), "abc123".to_owned()));
    assert_eq!(
        leads("https://INNY.example:443/invite/abc123/?x=1"),
        to("https://inny.example")
    );
    assert_eq!(
        leads("https://czat.example:8443/invite/abc123"),
        to("https://czat.example:8443")
    );
    assert_eq!(
        leads("http://localhost:8080/invite/abc123"),
        to("http://localhost:8080")
    );
    for link in [
        "https://czat.example/invite/abc123",
        // The app signs in over a safe connection only.
        "http://inny.example/invite/abc123",
        "https://inny.example/invite/",
        "https://inny.example/files/invite/abc123",
        "https://czat.example@inny.example/invite/abc123",
    ] {
        assert_eq!(leads(link), None, "{link}");
    }
    assert_eq!(
        invite_elsewhere("https://inny.example/invite/abc123", ""),
        None
    );
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    /// The card of the webhook or bot that wrote a message.
    Integration(String),
    /// The card of a bot known by its author's id, before it writes.
    BotCard(String),
    Board(Box<crate::voice::board::Request>),
    /// Decodes a recording for the sound editor.
    Waveform(crate::voice::board::Source),
    SuggestCommands(u64),
    /// Reads the account's theme; changes go by `Command::Appearance`.
    Appearance,
    Security(security::Op),
    Servers(servers::Request),
    Moderate(moderation::Task),
    Admin(admin::Request),
    Activity(activities::Request),
    Agenda(agenda::Request),
    Index {
        query: String,
        kind: &'static str,
        cursor: Option<String>,
        /// Page size; the API takes 1 to 100.
        limit: u8,
    },
    Pins,
    Thread(String),
    ThreadPost(String, Box<Op>),
    Emoji(String),
    React(String, String, bool),
    Pin(String, bool),
    /// Deletes a message: your own, as a moderator anyone's, or a bot's
    /// reply to your command. The server decides; the answer says.
    Remove(String),
    Vote(String, Vec<u32>),
    End(String),
    Reply(String, String, String),
    Poll {
        question: String,
        answers: Vec<polls::Written>,
        multiple: bool,
        duration: &'static str,
        nonce: String,
    },
    Upload(Vec<PathBuf>, String, String),
    Listen(String, String),
    CancelTransfer,
    RetryUpload(Box<UploadedPost>),
    Download(String, String),
    /// Fetches a message's sound or video for its player, beside any file
    /// transfer.
    Play(String, String),
    /// Starts the upload of a composer chip, by the chip's own number.
    Attach(u64, uploads::Source),
    /// Stops a chip's upload, when the chip is removed.
    Detach(u64),
    /// A request under the scene's number, one of those [`Op::numbered`]
    /// names. Its answer, a refusal included, comes back under the same
    /// number, as a post's answer carries its message id, so no other answer
    /// settles it.
    Tagged(u64, Box<Op>),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    channel_id: String,
    pub root: Quote,
    pub reply_count: u32,
    #[serde(default)]
    last_reply_at: String,
}

/// What one message did to the threads of its channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThreadChange {
    /// A reply to the quoted message, sent at this time.
    Reply(Quote, String),
    /// New words in a message, which may be the first of a thread.
    Edited(String),
    Removed(String),
}
impl ThreadChange {
    /// Nothing for a message that starts no thread and answers none.
    pub(crate) fn of(event: &str, data: &serde_json::Value) -> Option<Self> {
        let text = |v: &serde_json::Value| v.as_str().map(str::to_owned);
        match event {
            "MessageCreated" => Some(Self::Reply(
                Quote::deserialize(&data["replyTo"]).ok()?,
                text(&data["createdAt"])?,
            )),
            "MessageUpdated" => text(&data["id"]).map(Self::Edited),
            "MessageDeleted" => text(&data["messageId"]).map(Self::Removed),
            _ => None,
        }
    }
}
impl Thread {
    /// Counts one more reply on its thread, which goes to the top as the one
    /// that last heard something back. The first reply starts the thread.
    pub fn count_reply(threads: &mut Vec<Self>, root: Quote, at: String) {
        if let Some(t) = threads.iter_mut().find(|t| t.root.id == root.id) {
            t.root = root;
            t.reply_count += 1;
            t.last_reply_at = at;
        } else {
            threads.push(Self {
                channel_id: String::new(),
                root,
                reply_count: 1,
                last_reply_at: at,
            });
        }
        sort_threads(threads);
    }
}

#[derive(Debug)]
pub enum ResultView {
    /// The answer to a tagged operation, under its number.
    Tagged(u64, Box<ResultView>),
    Integration(Box<integration::Card>),
    Board(Box<crate::voice::board::View>),
    Waveform(Box<crate::voice::board::Waveform>),
    /// What the bots of the open channel offer, or None when it was not read.
    Suggested(u64, Option<admin::Offer>),
    Theme(Option<appearance::Theme>),
    Security(Box<security::View>),
    Servers(servers::View),
    Moderated(moderation::View),
    Admin(admin::Panel),
    Activity(Box<activities::View>),
    Agenda(agenda::View),
    Rows(Vec<Message>, Option<Op>),
    Thread(String, Vec<Message>),
    Emoji(String, Vec<String>),
    Memo(Clip),
    Posting,
    Cancelled,
    UploadPending(Box<UploadedPost>, &'static str),
    Media(crate::media::Fetched),
    /// Bytes of a chip's file the connection has taken, of its size.
    ChipProgress {
        chip: u64,
        sent: u64,
        total: u64,
    },
    /// A chip's file is on the server.
    ChipReady {
        chip: u64,
        file: Box<Attachment>,
    },
    ChipFailed {
        chip: u64,
        refusal: uploads::Refusal,
    },
    Done,
    /// The server will not take what a sheet sent, for these of its fields,
    /// named as the server's validation names them.
    Refused(Vec<String>),
    Error(&'static str),
}

#[derive(Deserialize)]
struct Rows {
    messages: Vec<Message>,
}

/// The fields a validation problem is about, if it names any.
fn refused_fields(problem: &serde_json::Value) -> Option<Vec<String>> {
    let fields = problem["errors"].as_object()?;
    (!fields.is_empty()).then(|| fields.keys().cloned().collect())
}

fn verify(channel: &str, rows: &[Message]) -> ResultWire<()> {
    if rows
        .iter()
        .all(|m| m.channel_id == channel && valid_id(&m.id) && valid_id(&m.author.id))
    {
        Ok(())
    } else {
        Err(INVALID)
    }
}

pub(crate) async fn catalogue(api: &Api, channel: &str) -> ResultWire<Vec<Thread>> {
    if !valid_id(channel) {
        return Err(INVALID);
    }
    let mut threads: Vec<Thread> = read(
        api.session(
            api.client
                .get(format!("{}/api/channels/{channel}/threads", api.origin)),
        ),
    )
    .await?;
    order_threads(channel, &mut threads)?;
    Ok(threads)
}

fn order_threads(channel: &str, threads: &mut [Thread]) -> ResultWire<()> {
    if !threads
        .iter()
        .all(|t| t.channel_id == channel && valid_id(&t.root.id))
    {
        return Err(INVALID);
    }
    sort_threads(threads);
    Ok(())
}

/// The thread that last had a reply comes first. The server breaks ties by
/// descending UUID; the web's rail does not.
fn sort_threads(threads: &mut [Thread]) {
    threads.sort_by_cached_key(|t| {
        (
            std::cmp::Reverse(
                time::OffsetDateTime::parse(
                    &t.last_reply_at,
                    &time::format_description::well_known::Rfc3339,
                )
                .ok(),
            ),
            t.root.id.clone(),
        )
    });
}

#[test]
fn thread_catalogue_matches_web_order_and_scope() {
    let channel = "00000000-0000-4000-8000-000000000001";
    let entry = |id: u8, stamp: &str| Thread {
        channel_id: channel.into(),
        root: Quote {
            id: format!("00000000-0000-4000-8000-{id:012}"),
            author_name: String::new(),
            preview: String::new(),
        },
        reply_count: 1,
        last_reply_at: stamp.into(),
    };
    let mut list = [
        entry(3, "2026-01-03T11:00:00Z"),
        entry(2, "2026-01-03T12:00:00+01:00"),
        entry(1, "2026-01-03T11:01:00Z"),
    ];
    order_threads(channel, &mut list).unwrap();
    assert!(list[0].root.id.ends_with('1') && list[1].root.id.ends_with('2'));
    assert!(order_threads("other", &mut list).is_err());

    // A reply lifts its thread and counts on it; one to a message without a
    // thread starts a thread.
    let mut list = Vec::from(list);
    let root = |id: u8, preview: &str| Quote {
        id: format!("00000000-0000-4000-8000-{id:012}"),
        author_name: "Ada".into(),
        preview: preview.into(),
    };
    let ends = |list: &[Thread]| -> Vec<(char, u32)> {
        list.iter()
            .map(|t| (t.root.id.chars().last().unwrap(), t.reply_count))
            .collect()
    };
    Thread::count_reply(&mut list, root(3, "słowa"), "2026-01-03T11:02:00Z".into());
    assert_eq!(ends(&list), [('3', 2), ('1', 1), ('2', 1)]);
    assert_eq!(list[0].root.preview, "słowa");
    Thread::count_reply(&mut list, root(4, ""), "2026-01-03T11:03:00Z".into());
    assert_eq!(ends(&list), [('4', 1), ('3', 2), ('1', 1), ('2', 1)]);
}

#[test]
fn only_replies_edits_and_deletions_change_threads() {
    use serde_json::json;
    let quote = json!({"id":"r","authorId":"u","authorName":"Ada","preview":"Kto idzie?"});
    let of = |name: &str, data| ThreadChange::of(name, &data);
    assert_eq!(
        of(
            "MessageCreated",
            json!({"id":"m","createdAt":"2026-01-03T11:00:00Z","replyTo":quote})
        ),
        Some(ThreadChange::Reply(
            Quote {
                id: "r".into(),
                author_name: "Ada".into(),
                preview: "Kto idzie?".into()
            },
            "2026-01-03T11:00:00Z".into()
        ))
    );
    let plain = json!({"id":"m","createdAt":"2026-01-03T11:00:00Z","replyTo":null});
    assert_eq!(of("MessageCreated", plain.clone()), None);
    assert_eq!(
        of("MessageUpdated", plain),
        Some(ThreadChange::Edited("m".into()))
    );
    assert_eq!(
        of("MessageDeleted", json!({"messageId":"m"})),
        Some(ThreadChange::Removed("m".into()))
    );
}

async fn thread(api: &Api, channel: &str, id: &str) -> ResultWire<Vec<Message>> {
    if !valid_id(id) {
        return Err(INVALID);
    }
    let rows: Rows = read(api.session(api.client.get(format!(
        "{}/api/channels/{channel}/threads/{id}",
        api.origin
    ))))
    .await?;
    verify(channel, &rows.messages)?;
    let mut ids = std::collections::HashSet::new();
    if rows.messages.iter().any(|m| {
        !ids.insert(m.id.as_str()) || (m.id != id && m.reply_to.as_ref().is_none_or(|q| q.id != id))
    }) || !ids.contains(id)
    {
        return Err(INVALID);
    }
    Ok(rows.messages)
}

fn validate_scope(
    api: &Api,
    cache: &Cache,
    server_only: bool,
) -> ResultWire<stellarr_cache::Scope> {
    let scope = cache.scope().clone();
    let channel = &scope.channel_id;
    if scope.server_id != api.server
        || scope.origin != api.origin
        || !(valid_id(channel) || server_only && channel.is_empty())
        || !valid_id(&scope.user_id)
    {
        return Err(INVALID);
    }
    Ok(scope)
}

// Poll the transfer in Chat::listen alongside socket events and commands.
// Dropping this future closes the HTTP transfer on cancel or session loss.
// The final POST runs separately and cannot be cancelled as a file transfer.
pub(crate) enum Finished {
    Uploaded(Box<UploadedPost>),
    Scheduled(Box<agenda::Prepared>),
    Memo(Clip),
}
pub(crate) type Transfer =
    std::pin::Pin<Box<dyn std::future::Future<Output = ResultWire<Finished>> + Send>>;
impl Op {
    /// The answer to an operation the worker could not take. One answered
    /// under a number or a place of its own is refused under it too.
    pub fn refused(&self, reason: &'static str) -> ResultView {
        match self {
            Self::Tagged(tag, _) => ResultView::Tagged(*tag, Box::new(ResultView::Error(reason))),
            Self::Activity(request) => ResultView::Activity(Box::new(request.refused(reason))),
            _ => ResultView::Error(reason),
        }
    }
    /// What a scene may number: a message saved for later, in a channel or
    /// one of its threads, a change to one, a move in the rail, a picture from the crop card,
    /// a profile's background, a bot's command, a notice marked read or
    /// deleted, and what the card of a poll or an event asks beside any
    /// dialog. Their answers come straight back.
    pub fn numbered(&self) -> bool {
        let op = if let Self::ThreadPost(_, inner) = self {
            inner.as_ref()
        } else {
            self
        };
        matches!(
            op,
            Self::Agenda(
                agenda::Request::Save(..)
                    | agenda::Request::Manage(..)
                    | agenda::Request::Read(_)
                    | agenda::Request::ReadAll
                    | agenda::Request::DeleteNotice(_)
                    | agenda::Request::Attached(..)
                    | agenda::Request::Voters(..)
                    | agenda::Request::Attend(..)
                    | agenda::Request::Calendar(agenda::events::Action::People(..))
            ) | Self::Vote(..)
                | Self::End(_)
                | Self::Admin(
                    admin::Request::Order(Some(_))
                        | admin::Request::VoiceMembers(Some(_))
                        | admin::Request::Framed(..)
                        | admin::Request::Banner(_)
                        | admin::Request::Invoke { .. }
                        | admin::Request::Status(_)
                )
        )
    }
    pub fn transferring(&self) -> bool {
        let op = if let Self::ThreadPost(_, inner) = self {
            inner.as_ref()
        } else {
            self
        };
        matches!(
            op,
            Self::Upload(..) | Self::Listen(..) | Self::Agenda(agenda::Request::Upload(..))
        )
    }
    // Never strip a thread destination from an unsupported operation.
    fn destination(self) -> ResultWire<(Self, Option<String>)> {
        match self {
            Self::ThreadPost(root, op)
                if valid_id(&root)
                    && matches!(
                        *op,
                        Self::Upload(..)
                            | Self::Poll { .. }
                            | Self::Agenda(
                                agenda::Request::Upload(..)
                                    | agenda::Request::Attached(..)
                                    | agenda::Request::Save(..)
                            )
                    ) =>
            {
                Ok((*op, Some(root)))
            }
            Self::ThreadPost(..) => Err(INVALID),
            other => Ok((other, None)),
        }
    }
}

#[test]
fn thread_destination_rejects_missing_roots_and_non_post_actions() {
    let root = "00000000-0000-4000-8000-000000000001";
    let schedule = Op::Agenda(agenda::Request::Save("test".into(), agenda::utc_after(30)));
    assert!(
        Op::ThreadPost(String::new(), Box::new(schedule))
            .destination()
            .is_err()
    );
    // A thread's files are scheduled into it, as its words are.
    let files = Op::Agenda(agenda::Request::Attached(
        vec![root.into()],
        String::new(),
        agenda::utc_after(30),
    ));
    assert_eq!(
        Op::ThreadPost(root.into(), Box::new(files.clone())).destination(),
        Ok((files, Some(root.into())))
    );
    for op in [
        Op::Pins,
        Op::Agenda(agenda::Request::Events),
        Op::CancelTransfer,
    ] {
        assert!(
            Op::ThreadPost(root.into(), Box::new(op))
                .destination()
                .is_err()
        );
    }
}

fn reply_body(mut body: serde_json::Value, root: Option<&str>) -> serde_json::Value {
    if let Some(id) = root {
        body["replyToMessageId"] = json!(id)
    }
    body
}

pub(crate) fn transfer(api: &Api, cache: &Cache, op: Op) -> ResultWire<Transfer> {
    let scope = validate_scope(api, cache, false)?;
    let api = api.clone();
    let (op, reply) = op.destination()?;
    match op {
        Op::Agenda(agenda::Request::Upload(paths, content, time)) => {
            agenda::transfer(api, scope, paths, content, time, reply)
        }
        Op::Upload(paths, content, nonce) => {
            if !valid_id(&nonce) || !valid_batch(&paths) {
                return Err(INVALID);
            }
            Ok(Box::pin(async move {
                // Only one multipart body is resident at a time. Dropping
                // the transfer cancels the rest before the message POST.
                let mut attachments = Vec::with_capacity(paths.len());
                for path in paths {
                    let file = upload(&api, uploads::Source::Path(path)).await?;
                    if attachments.contains(&file.id) {
                        return Err(INVALID);
                    }
                    attachments.push(file.id);
                }
                Ok(Finished::Uploaded(Box::new(UploadedPost {
                    scope,
                    reply,
                    content,
                    nonce,
                    attachments,
                })))
            }))
        }
        Op::Listen(message, id) => {
            let file = carried(&api, cache, message, id)?;
            Ok(Box::pin(async move {
                let file = file.await?;
                if !file.is_voice_message || file.size > 16 * 1024 * 1024 {
                    return Err(FILE_ERROR);
                }
                let bytes = read_asset(&api, &file).await?;
                Clip::received(bytes).map(Finished::Memo)
            }))
        }
        _ => Err(INVALID),
    }
}

/// File `id` of `message`: from the message as this device has it, or from
/// the message's thread as the server has it now.
fn carried(
    api: &Api,
    cache: &Cache,
    message: String,
    id: String,
) -> ResultWire<impl Future<Output = ResultWire<Attachment>> + Send + use<>> {
    if !valid_id(&message) || !valid_id(&id) {
        return Err(INVALID);
    }
    let api = api.clone();
    let channel = cache.scope().channel_id.clone();
    let existing = cache.get(&message).cloned();
    Ok(async move {
        let m = match existing {
            Some(m) => m,
            None => thread(&api, &channel, &message)
                .await?
                .into_iter()
                .find(|m| m.id == message)
                .ok_or(INVALID)?,
        };
        let mut files = m.attachments.into_iter();
        files.find(|f| f.id == id).ok_or(INVALID)
    })
}

/// The attachment a player asks for, from the message as this server has
/// it now.
async fn play_target(
    api: &Api,
    cache: &Cache,
    channel: &str,
    message: &str,
    id: &str,
) -> ResultWire<Attachment> {
    if !valid_id(message) || !valid_id(id) {
        return Err(INVALID);
    }
    let m = match cache.get(message) {
        Some(m) => m.clone(),
        None => thread(api, channel, message)
            .await?
            .into_iter()
            .find(|m| m.id == message)
            .ok_or(INVALID)?,
    };
    m.attachments
        .into_iter()
        .find(|a| a.id == id)
        .ok_or(INVALID)
}

pub(crate) async fn run(
    api: &Api,
    cache: &mut Cache,
    op: Op,
    activity_updates: tokio::sync::mpsc::Sender<crate::Event>,
    out: &crate::Output,
) -> ResultWire<ResultView> {
    let (op, reply) = op.destination()?;
    // Only explicitly server- or account-scoped operations may run without
    // a selected text room. Message transfers use the stricter path above.
    let server_only = matches!(
        op,
        Op::Appearance
            | Op::Agenda(
                agenda::Request::Inbox(_)
                    | agenda::Request::Read(_)
                    | agenda::Request::ReadAll
                    | agenda::Request::DeleteNotice(_)
                    | agenda::Request::AccountQueue
            )
            | Op::Board(_)
            | Op::Waveform(_)
            | Op::Servers(_)
            | Op::Admin(_)
            | Op::Moderate(_)
            | Op::Security(_)
            | Op::Activity(_)
    );
    let scope = validate_scope(api, cache, server_only)?;
    let channel = &scope.channel_id;
    let base = format!("{}/api/channels/{channel}", api.origin);
    // Detached search results may be much older than the cache. Verify their
    // channel on the server before using a message-only mutation endpoint.
    let target = match &op {
        Op::React(id, ..)
        | Op::Pin(id, _)
        | Op::Remove(id)
        | Op::Vote(id, _)
        | Op::End(id)
        | Op::Reply(id, ..)
        | Op::Emoji(id) => {
            if !valid_id(id) {
                return Err(INVALID);
            }
            Some(match cache.get(id) {
                Some(m) => m.clone(),
                None => thread(api, channel, id)
                    .await?
                    .into_iter()
                    .find(|m| m.id == *id)
                    .ok_or(INVALID)?,
            })
        }
        _ => None,
    };
    let mut polling = false;
    let body = match op {
        Op::Integration(id) => return integration::load(api, cache, &id).await,
        Op::BotCard(author) => return integration::of_bot(api, &author).await,
        Op::Board(r) => {
            return crate::voice::board::execute(api, *r)
                .await
                .map(|v| ResultView::Board(Box::new(v)));
        }
        Op::Waveform(source) => {
            return crate::voice::board::waveform(api, source)
                .await
                .map(|w| ResultView::Waveform(Box::new(w)));
        }
        Op::Appearance => {
            return match appearance::load(api, out).await {
                Err(crate::SESSION) => Err(crate::SESSION),
                result => Ok(ResultView::Theme(result.ok())),
            };
        }

        Op::Servers(req) => return servers::execute(api, req).await.map(ResultView::Servers),
        Op::Security(task) => {
            return security::execute(api, task)
                .await
                .map(|view| ResultView::Security(Box::new(view)));
        }
        Op::Moderate(task) => {
            return moderation::execute(api, &scope, task)
                .await
                .map(ResultView::Moderated);
        }
        Op::Activity(request) => {
            return activities::execute(api, &scope, request, activity_updates)
                .await
                .map(|view| ResultView::Activity(Box::new(view)));
        }
        Op::Agenda(request) => {
            return agenda::execute_for(api, &scope, request, reply)
                .await
                .map(|view| match view {
                    agenda::View::Refused(fields) => ResultView::Refused(fields),
                    view => ResultView::Agenda(view),
                });
        }
        Op::SuggestCommands(token) => {
            let admin::Panel::Commands(offer) =
                admin::execute(api, &scope, admin::Request::Commands).await?
            else {
                return Err(INVALID);
            };
            return Ok(ResultView::Suggested(token, Some(offer)));
        }
        Op::Admin(request) => {
            return admin::execute(api, &scope, request)
                .await
                .map(ResultView::Admin);
        }
        Op::Index {
            query,
            kind,
            cursor,
            limit,
        } => {
            let req = api
                .client
                .get(format!("{base}/messages/index"))
                .query(&[("kind", kind), ("query", query.as_str())])
                .query(&[("limit", limit.clamp(1, 100))])
                .query(&[("cursor", cursor)]);
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct IndexPage {
                messages: Vec<Message>,
                next_cursor: Option<String>,
            }
            let page: IndexPage = read(api.session(req)).await?;
            verify(channel, &page.messages)?;
            return Ok(ResultView::Rows(
                page.messages,
                page.next_cursor.map(|c| Op::Index {
                    query,
                    kind,
                    cursor: Some(c),
                    limit,
                }),
            ));
        }
        Op::Pins => {
            let rows: Rows = read(api.session(api.client.get(format!("{base}/pins")))).await?;
            verify(channel, &rows.messages)?;
            return Ok(ResultView::Rows(rows.messages, None));
        }
        Op::Thread(id) => {
            return Ok(ResultView::Thread(
                id.clone(),
                thread(api, channel, &id).await?,
            ));
        }
        Op::Emoji(id) => {
            #[derive(Deserialize)]
            struct Emoji {
                shortcode: String,
            }
            let list: Vec<Emoji> =
                read(api.session(api.client.get(format!("{}/api/emoji", api.origin)))).await?;
            return Ok(ResultView::Emoji(
                id,
                list.into_iter().map(|e| e.shortcode).collect(),
            ));
        }
        Op::React(id, emoji, add) => {
            if emoji.is_empty()
                || emoji.encode_utf16().count() > 64
                || emoji.contains(['/', '\\'])
                || matches!(emoji.as_str(), "." | "..")
            {
                return Err(INVALID);
            }
            let mut url = url::Url::parse(&api.target(&id)?).map_err(|_| INVALID)?;
            url.path_segments_mut()
                .map_err(|_| INVALID)?
                .extend(["reactions", &emoji]);
            let data: Value = read(api.session(if add {
                api.client.put(url)
            } else {
                api.client.delete(url)
            }))
            .await?;
            if data["messageId"] != id
                || data["channelId"] != *channel
                || data["userId"] != scope.user_id
                || data["emoji"] != emoji
                || data["added"] != add
            {
                return Err(INVALID);
            }
            cache.react(
                &id,
                &emoji,
                data["count"]
                    .as_u64()
                    .and_then(|v| v.try_into().ok())
                    .ok_or(INVALID)?,
                Some(add),
            );
            return Ok(ResultView::Done);
        }
        Op::Remove(id) => {
            api.delete(&id).await?;
            cache.delete(&id);
            return Ok(ResultView::Done);
        }
        Op::Pin(id, add) => {
            let url = format!("{}/pin", api.target(&id)?);
            let m: Message = read(api.session(if add {
                api.client.put(url)
            } else {
                api.client.delete(url)
            }))
            .await?;
            if m.id != id || m.channel_id != *channel || m.pinned_at.is_some() != add {
                return Err(INVALID);
            }
            cache.metadata(m);
            return Ok(ResultView::Done);
        }
        Op::Vote(..) | Op::End(_) => {
            let mut m = target.ok_or(INVALID)?;
            let url = format!("{}/poll", api.target(&m.id)?);
            let req = if let Op::Vote(_, answers) = op {
                api.client
                    .put(format!("{url}/vote"))
                    .json(&json!({"answers":answers}))
            } else {
                api.client.post(format!("{url}/end"))
            };
            m.poll = Some(polls::send(api.session(req)).await?);
            cache.metadata(m);
            return Ok(ResultView::Done);
        }
        Op::Reply(id, content, nonce) => {
            json!({"content":content,"replyToMessageId":id,"clientMessageId":nonce})
        }
        Op::Poll {
            question,
            answers,
            multiple,
            duration,
            nonce,
        } => {
            polling = true;
            json!({"content":"","clientMessageId":nonce,"poll":{"question":question,"answers":answers,"multiple":multiple,"duration":duration}})
        }
        Op::ThreadPost(..)
        | Op::Listen(..)
        | Op::Upload(..)
        | Op::Download(..)
        | Op::Attach(..)
        | Op::Detach(_)
        | Op::Tagged(..)
        | Op::CancelTransfer => {
            return Err(INVALID);
        }
        Op::RetryUpload(post) => {
            return post.submit(api, cache).await;
        }
        Op::Play(message, id) => {
            let file = match play_target(api, cache, channel, &message, &id).await {
                Ok(file) => file,
                Err(crate::SESSION) => return Err(crate::SESSION),
                // The player that asked hears why, and its button stays.
                Err(error) => {
                    return Ok(ResultView::Media(crate::media::Fetched {
                        attachment: id,
                        result: Some(Err(error)),
                    }));
                }
            };
            return Ok(crate::media::fetch::spawn(
                api.clone(),
                channel.clone(),
                file,
                activity_updates,
            ));
        }
    };
    let body = reply_body(body, reply.as_deref());
    let request = api.session(api.client.post(api.path(channel)).json(&body));
    let m: Message = if polling {
        match polls::post(request).await? {
            Ok(m) => m,
            Err(fields) => return Ok(ResultView::Refused(fields)),
        }
    } else {
        read(request).await?
    };
    if let Some(root) = reply
        && m.reply_to.as_ref().is_none_or(|q| q.id != root)
    {
        return Err(INVALID);
    }
    if m.channel_id != *channel || m.author.id != scope.user_id || !valid_id(&m.id) {
        return Err(INVALID);
    }
    cache.upsert(m);
    Ok(ResultView::Done)
}

// Only the pending dialog owns a replay ticket. Cancelling it, signing out or
// replacing the scene drops the ticket. A retry never reopens the local file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadedPost {
    reply: Option<String>,
    scope: stellarr_cache::Scope,
    content: String,
    nonce: String,
    attachments: Vec<String>,
}
impl UploadedPost {
    async fn submit(self: Box<Self>, api: &Api, cache: &mut Cache) -> ResultWire<ResultView> {
        if cache.scope() != &self.scope {
            return Err(crate::ACCESS);
        }
        let request = api
            .client
            .post(api.path(&self.scope.channel_id))
            .json(&reply_body(json!({
                "content":self.content,"clientMessageId":self.nonce,"attachmentIds":self.attachments
            }),self.reply.as_deref()));
        let response = read::<Message>(api.session(request)).await;
        match response {
            Ok(m)
                if m.channel_id == self.scope.channel_id
                    && m.author.id == self.scope.user_id
                    && m.id == self.nonce
                    && m.reply_to.as_ref().map(|q|&q.id)==self.reply.as_ref()
                    // The server can return IDs sorted independently of upload order.
                    && m.attachments.len()==self.attachments.len()
                    && self.attachments.iter().all(|id|m.attachments.iter().any(|a|&a.id==id)) =>
            {
                cache.upsert(m);
                Ok(ResultView::Done)
            }
            Err(error @ (crate::SESSION | crate::ACCESS)) => Err(error),
            Err(error) => Ok(ResultView::UploadPending(self, error)),
            Ok(_) => Ok(ResultView::UploadPending(self, INVALID)),
        }
    }
}

// 64 MiB can take almost nine minutes on a 1 Mbit/s uplink. Keep the
// ordinary 15-second deadline for metadata requests and the message POST.
pub(crate) const TRANSFER_TIMEOUT: Duration = Duration::from_secs(600);
pub const MAX_ATTACHMENTS: usize = 10;
fn valid_batch(paths: &[PathBuf]) -> bool {
    (1..=MAX_ATTACHMENTS).contains(&paths.len())
        && paths
            .iter()
            .enumerate()
            .all(|(i, path)| !paths[..i].contains(path))
}
/// One to ten uploaded files, each named once.
fn valid_batch_ids(ids: &[String]) -> bool {
    (1..=MAX_ATTACHMENTS).contains(&ids.len())
        && ids
            .iter()
            .enumerate()
            .all(|(i, id)| valid_id(id) && !ids[..i].contains(id))
}
const LIMIT: u64 = 64 * 1024 * 1024;
const FILE_ERROR: &str = "Nie można otworzyć pliku. Limit wynosi 64 MiB.";
/// A file ready to be sent, its size and type, and itself to be measured.
fn upload_part(source: &uploads::Source) -> ResultWire<(Part, u64, String, extras::Held)> {
    let mut data = source
        .read(LIMIT)
        .filter(|bytes| !bytes.is_empty())
        .ok_or(FILE_ERROR)?;
    let data = bytes::Bytes::from(std::mem::take(&mut *data));
    let name = source.name();
    let mime = uploads::mime_of(Path::new(&name));
    let size = data.len() as u64;
    let held = match source {
        uploads::Source::Path(path) => extras::Held::Disk(path.clone()),
        _ => extras::Held::Memory(data.clone()),
    };
    let part = Part::stream_with_length(data, size)
        .file_name(name)
        .mime_str(&mime)
        .map_err(|_| FILE_ERROR)?;
    Ok((part, size, mime, held))
}
pub(crate) async fn upload(api: &Api, source: uploads::Source) -> ResultWire<Attachment> {
    let (part, size, mime, held) = tokio::task::spawn_blocking(move || upload_part(&source))
        .await
        .map_err(|_| FILE_ERROR)??;
    let extras = extras::of(&mime, held).await;
    let req = api
        .client
        .post(format!("{}/api/uploads/images", api.origin))
        .multipart(extras.beside(Form::new().part("file", part)))
        .timeout(TRANSFER_TIMEOUT);
    let file: Attachment = read(api.session(req)).await?;
    if !valid_id(&file.id) || file.size != size {
        return Err(INVALID);
    }
    Ok(file)
}

async fn read_asset(api: &Api, file: &Attachment) -> ResultWire<Vec<u8>> {
    if file.size > LIMIT {
        return Err(FILE_ERROR);
    }
    let mut res = asset(api, file, TRANSFER_TIMEOUT).await?;
    // Its whole room at once: one that grows takes up to twice as much.
    let mut bytes = Vec::with_capacity(file.size as usize);
    while let Some(chunk) = res.chunk().await.map_err(|_| NETWORK)? {
        if (bytes.len() + chunk.len()) as u64 > file.size {
            return Err(INVALID);
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes.len() as u64 != file.size {
        return Err(INVALID);
    }
    Ok(bytes)
}
/// The server's answer with `file`, which has to be in within `limit`.
async fn asset(api: &Api, file: &Attachment, limit: Duration) -> ResultWire<reqwest::Response> {
    if !valid_id(&file.id) {
        return Err(FILE_ERROR);
    }
    // Never use a URL supplied by a message. The API client refuses redirects.
    let address = format!("{}/assets/{}", api.origin, file.id);
    checked(api.session(api.client.get(address).timeout(limit))).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upload_batches_are_bounded_and_unique() {
        let paths = (0..=MAX_ATTACHMENTS)
            .map(|i| PathBuf::from(format!("{i}.png")))
            .collect::<Vec<_>>();
        assert!(!valid_batch(&[]));
        assert!(valid_batch(&paths[..MAX_ATTACHMENTS]));
        assert!(!valid_batch(&paths));
        assert!(!valid_batch(&[paths[0].clone(), paths[0].clone()]));
    }
}
