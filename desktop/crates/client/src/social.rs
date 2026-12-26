//! Account-scoped social data never enters the channel cache.
mod ago;
pub(crate) mod attach;
pub(crate) mod plan;
use crate::chat_ops::uploads::Waiting;
use crate::{
    INVALID, ResultWire,
    http::{Api, checked, read, valid_id},
};
pub use ago::short_ago;
pub use attach::Upload;
pub use plan::Plan;
pub const MAX_ATTACHMENTS: usize = 10;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Default, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: String,
    pub username: String,
    pub display_name: String,
    #[serde(flatten)]
    pub profile: Box<Profile>,
}
impl User {
    /// The row a bot writes under, not an account. Its username is the
    /// server's own, with a colon, which registration gives to nobody.
    pub fn is_bot(&self) -> bool {
        self.username.starts_with("bot:")
    }
}
impl std::ops::Deref for User {
    type Target = Profile;
    fn deref(&self) -> &Profile {
        &self.profile
    }
}
#[derive(Debug, Default, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    #[serde(default)]
    pub presence: String,
    pub avatar_url: Option<String>,
    pub banner_url: Option<String>,
    pub custom_status: Option<String>,
    pub bio: Option<String>,
    pub pronouns: Option<String>,
}
#[derive(Debug, Deserialize)]
pub struct Friend {
    pub since: Option<String>,
    pub user: User,
}
#[derive(Debug, Deserialize)]
pub struct Request {
    pub id: String,
    pub user: User,
    pub direction: String,
    #[serde(rename = "sentAt", default)]
    pub sent_at: Option<String>,
}
/// The server's answer to a friend invitation, as the add form words it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Invite {
    Sent,
    Unknown,
    AlreadyFriends,
    AlreadySent,
    Own,
    Blocked,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    pub id: String,
    pub peer: User,
    pub unread: u64,
    pub encryption: Option<Encryption>,
    /// The newest message for the rail's second line, absent on an empty
    /// conversation. It stays sealed when the conversation is encrypted.
    #[serde(default)]
    pub last_message: Option<Message>,
    /// This device lets no plaintext into it, whatever the server says of
    /// its encryption: that waits for the person's consent here.
    #[serde(skip)]
    pub held: bool,
    /// What the server says of the peer when that is a bot, see
    /// [`Conversation::bot`].
    #[serde(default, rename = "bot")]
    pub program: Option<Box<Bot>>,
}
/// The bot at the other end of a conversation: nobody's account, and never
/// encrypted, as whoever runs it reads what it is sent.
#[derive(Debug, Deserialize, Clone, PartialEq, Eq)]
pub struct Bot {
    pub slug: String,
    pub operator: Operator,
    /// It may answer the reader now. Its worker may still be away.
    pub available: bool,
}
#[derive(Debug, Deserialize, Clone, PartialEq, Eq)]
pub struct Operator {
    pub name: String,
    pub url: Option<String>,
}
#[derive(Debug, Deserialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Encryption {
    pub state: String,
    pub requested_by_id: Option<String>,
    pub enabled_at: Option<String>,
    pub current_epoch_id: Option<String>,
}
impl Encryption {
    /// The server takes plaintext in this state: encryption is off, or only
    /// asked for, as the web asks (`state === "on"` in adapters/friends.ts).
    pub fn takes_plain(&self) -> bool {
        matches!(&*self.state, "off" | "requested")
            && self.enabled_at.is_none()
            && self.current_epoch_id.is_none()
    }
}
impl Conversation {
    /// The server takes plaintext here.
    pub fn takes_plain(&self) -> bool {
        self.encryption
            .as_ref()
            .is_some_and(Encryption::takes_plain)
    }
    /// Plaintext may go out here, to the server and from this device.
    pub fn plain(&self) -> bool {
        self.takes_plain() && !self.held
    }
    /// The bot this conversation is with. What this device knows as
    /// encrypted is a person's, whatever the server says of it: no word of
    /// the server's takes the lock off.
    pub fn bot(&self) -> Option<&Bot> {
        self.program.as_deref().filter(|_| self.plain())
    }
    /// What stands after the `@`: a person's username, or a bot's slug.
    pub fn handle(&self) -> &str {
        self.bot().map_or(&self.peer.username, |bot| &bot.slug)
    }
}
#[derive(Debug, Deserialize, Default)]
pub struct State {
    pub friends: Vec<Friend>,
    pub requests: Vec<Request>,
    pub blocked: Vec<User>,
    pub conversations: Vec<Conversation>,
}
#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    #[serde(skip)]
    pub decrypted: bool,
    pub id: String,
    pub channel_id: String,
    pub author: User,
    pub content: String,
    pub created_at: String,
    pub encrypted: Option<Value>,
    pub system: Option<Value>,
    pub attachments: Vec<Value>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub messages: Vec<Message>,
    pub next_cursor: Option<String>,
}
#[derive(PartialEq, Eq, Clone)]
pub struct Secret(zeroize::Zeroizing<String>);
impl Secret {
    pub fn reveal(&self) -> &str {
        &self.0
    }
    pub fn new(code: String) -> Self {
        Self(zeroize::Zeroizing::new(code))
    }
}
impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}
#[derive(PartialEq, Eq, Clone)]
pub enum Op {
    Profile(String, Option<String>),
    Emoji,
    Plan(String, String, Plan),
    /// Sends a file ahead of its message, sealed in an encrypted
    /// conversation. Answers with `View::Upload`s under the file's id. Asked
    /// again for one the server has, it only says so, and one on its way
    /// goes on.
    Attach {
        conversation: String,
        peer: String,
        file: Waiting,
        sealed: bool,
    },
    /// Takes the file out again: its upload stops, and its key goes.
    Detach(String),
    CancelTransfer,
    SendFile {
        conversation: String,
        peer: String,
        text: String,
        key: String,
        files: Vec<Waiting>,
    },
    SaveFile(Box<stellarr_cache::Attachment>),
    /// Fetches a sound or a video of a message to play it. Answers with
    /// `View::Media`.
    Play(Box<stellarr_cache::Attachment>),
    /// A file of an encrypted message: the conversation, the author, the
    /// message id, its encrypted payload and the file id.
    Download(String, String, String, Value, String),
    Preview(String, String, String, Value, String),
    Decline(String),
    Prepare,
    RenewBackup(Secret),
    ReplaceBackup(String, Secret),
    /// The encryption settings page. Answers with `View::Encryption`.
    Encryption(crate::encryption::Task),
    /// Whether the backup is a PIN backup and the unlock attempts left.
    /// Answers with `View::BackupState`.
    BackupState,
    /// What this device keeps about a person's safety code. Answers with
    /// `View::Verification`. `Review` with a code confirms one.
    Verification(String),
    /// The person says the safety codes differ. Kept on this device; sends
    /// and new encrypted calls with them are refused until `Review` confirms
    /// a code again. Answers with `View::Verification`.
    Differ(String),
    Setup(Secret),
    Enable(String, bool),
    Disable(String, String, Option<Encryption>),
    Review(String, String, Option<String>),
    History(String, String, Secret),
    Safety(String),
    Unlock(String, String, Secret),
    Sealed {
        files: Vec<Waiting>,
        conversation: String,
        peer: String,
        text: String,
        key: String,
    },
    Refresh,
    Invite(String),
    Accept(String),
    Dismiss(String),
    Remove(String),
    Block(String),
    Unblock(String),
    Open(String),
    Read(String, Option<String>),
    Mark(String),
    Send {
        conversation: String,
        peer: String,
        text: String,
        key: String,
    },
}
impl std::fmt::Debug for Op {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Social operation")
    }
}
#[derive(Debug)]
pub struct Membership {
    pub role: String,
    pub color: String,
    pub joined_at: String,
}

#[derive(Debug)]
pub enum View {
    Profile(String, Option<String>, Option<Membership>),
    Emoji(Vec<String>),
    /// The server's emoji could not be read. Nothing waits on them.
    NoEmoji,
    Queued(String),
    /// How far the file waiting under this id is.
    Upload(String, Upload),
    Sync(State),
    /// The lists as they stand after an outage, when the hub may have left
    /// something out.
    Back(State),
    Invited(String, Invite, State),
    /// What protects this conversation changed: the account or the device
    /// here, the person there or their compared code. What is open in it
    /// closes, and an encrypted call in it ends.
    Changed(String, Option<Encryption>),
    /// Only the switch of a conversation that was or now is encrypted moved.
    /// What is open in it closes the same way, and a call in it goes on as
    /// it is.
    Toggled(String, Option<Encryption>),
    /// The switch moved in a conversation that is encrypted neither before
    /// nor after it: asked for, refused or taken back. Nothing closes, and
    /// what may go out there stays as it was.
    Switched(String, Encryption),
    AccountChanged,
    /// The saving of this file did not start.
    Unsaved(String, &'static str),
    Preview(String, String, crate::images::Picture),
    /// A file that was asked for to be played, or how that went.
    Media(crate::media::Fetched),
    Declined(String),
    Prepared(Option<Secret>),
    Replacement(Secret, String, bool),
    BackupSaved,
    Safety(String),
    Unlocked(String, Page),
    Reviewed(String, bool),
    History(String, Page),
    List(State),
    Conversation(State, String, Page),
    /// The page of a conversation before the cursor it was asked with.
    Older(String, String, Page),
    /// That page could not be read. Nothing waits on it.
    NoOlder(String, String),
    Sent(Message),
    /// The newest message of a conversation, now readable in the rail.
    Newest(Message),
    Marked(String),
    Encryption(crate::encryption::Report),
    BackupState(crate::encryption::Backup),
    /// A person and what this device keeps about their safety code.
    Verification(String, crate::encryption::Verification),
    Error(&'static str),
}

fn identifier(id: &str) -> ResultWire<&str> {
    valid_id(id).then_some(id).ok_or(INVALID)
}
pub(crate) async fn state(api: &Api) -> ResultWire<State> {
    read(api.session(api.client.get(format!("{}/api/social", api.origin)))).await
}
async fn page(api: &Api, id: &str, cursor: Option<String>) -> ResultWire<Page> {
    let request = api
        .client
        .get(format!(
            "{}/api/social/conversations/{}/messages",
            api.origin,
            identifier(id)?
        ))
        .query(&[("cursor", cursor)]);
    let page: Page = read(api.session(request)).await?;
    if page.messages.iter().any(|m| m.channel_id != id) {
        return Err(INVALID);
    }
    Ok(page)
}

impl Op {
    pub fn is_transfer(&self) -> bool {
        matches!(
            self,
            Self::Plan(..) | Self::Preview(..) | Self::SendFile { .. } | Self::Sealed { .. }
        )
    }
    /// The id of the file this saves, as its message's row knows it.
    pub fn saves(&self) -> Option<String> {
        match self {
            Self::SaveFile(file) => Some(file.id.clone()),
            Self::Download(.., file) => Some(format!("{SEALED}{file}")),
            _ => None,
        }
    }
    /// What answers for this operation when it was never sent.
    pub fn refused(&self, why: &'static str) -> View {
        if let Some(file) = self.saves() {
            return View::Unsaved(file, why);
        }
        match self {
            // Scrolling asks for it, so its failure stops nothing else.
            Self::Read(id, Some(cursor)) => View::NoOlder(id.clone(), cursor.clone()),
            // Its chip offers to try again.
            Self::Attach { file, .. } => View::Upload(file.id.clone(), Upload::Failed),
            Self::Play(file) => View::Media(crate::media::Fetched {
                attachment: file.id.clone(),
                result: Some(Err(why)),
            }),
            Self::Emoji => View::NoEmoji,
            _ => View::Error(why),
        }
    }
}

// Retain the uploads, and for an encrypted message its files and the
// payload last posted, only while the result of a final POST is unknown. A
// retry is always an explicit composer action. The binding avoids retaining
// another copy of private text; it knows the files by their ids.
#[derive(Clone)]
pub(crate) struct Retry {
    conversation: String,
    binding: ring::digest::Digest,
    encrypted: Option<crate::e2ee::Outgoing>,
    ids: Vec<String>,
}
impl Retry {
    pub(crate) fn plain_for(&self, id: &str) -> bool {
        self.conversation == id && self.encrypted.is_none()
    }
    fn binding(
        id: &str,
        peer: &str,
        text: &str,
        key: &str,
        files: &[Waiting],
    ) -> ring::digest::Digest {
        let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
        for bytes in [
            id.as_bytes(),
            peer.as_bytes(),
            text.as_bytes(),
            key.as_bytes(),
        ]
        .into_iter()
        .chain(files.iter().map(|f| f.id.as_bytes()))
        {
            hash.update(&bytes.len().to_le_bytes());
            hash.update(bytes);
        }
        hash.finish()
    }
}
pub(crate) enum Submission {
    Preview(String, String, crate::images::Picture),
    Planned {
        conversation: String,
        peer: String,
        text: String,
        at: String,
        files: Vec<String>,
    },
    Message {
        conversation: String,
        peer: String,
        text: String,
        key: String,
        binding: Option<ring::digest::Digest>,
        encrypted: Option<crate::e2ee::Outgoing>,
        ids: Vec<String>,
    },
}
impl Submission {
    pub async fn send(
        self,
        api: &Api,
        vault: &mut crate::e2ee::Vault,
        me: &str,
    ) -> ResultWire<View> {
        let (conversation, peer, text, key, binding, mut encrypted, ids) = match self {
            Self::Preview(id, file, picture) => return Ok(View::Preview(id, file, picture)),
            Self::Planned {
                conversation,
                peer,
                text,
                at,
                files,
            } => {
                let ids = files.clone();
                let view = plan::create(api, vault, conversation, peer, text, at, files).await?;
                vault.uploads_sent(&ids);
                return Ok(view);
            }
            Self::Message {
                conversation,
                peer,
                text,
                key,
                binding,
                encrypted,
                ids,
            } => (conversation, peer, text, key, binding, encrypted, ids),
        };
        let request = api.client.post(format!(
            "{}/api/social/conversations/{}/messages",
            api.origin,
            identifier(&conversation)?
        ));
        let response: ResultWire<Message> = if let Some(outgoing) = encrypted.as_mut() {
            // The epoch is decided now, with the keys read again.
            let result = vault
                .post(api, [&conversation, &peer, &text, &key], outgoing)
                .await;
            // The keys no longer belong here: locked, as a key event does,
            // in the state they were read in.
            if result.is_err()
                && let Some(changed) = vault.locked(&conversation)
            {
                return Ok(changed);
            }
            result
        } else {
            if !vault.plain_for(&conversation, &peer) {
                return Err(INVALID);
            }
            let lock = vault.interlock();
            let plain = plain_call(api, &lock, &conversation, &peer).await;
            plain.map_err(unsent)?;
            let request =
                request.json(&json!({"content":text,"clientMessageId":key,"attachmentIds":ids}));
            read(api.session(request)).await
        };
        vault.retry = None;
        let sent = ids.clone();
        let mut message = match response {
            Err(crate::NETWORK) if binding.is_some() => {
                vault.retry = binding.map(|binding| Retry {
                    conversation,
                    binding,
                    encrypted,
                    ids,
                });
                return Err(crate::NETWORK);
            }
            other => other?,
        };
        vault.uploads_sent(&sent);
        vault.present(&mut message);
        if message.channel_id != conversation
            || message.author.id != me
            || message.id != key
            || message.encrypted.is_some() != encrypted.is_some()
            || encrypted.is_some() && (!message.decrypted || message.content != text)
        {
            return Err(INVALID);
        }
        Ok(View::Sent(message))
    }
}

pub(crate) type Transfer = std::pin::Pin<Box<dyn Future<Output = ResultWire<Submission>> + Send>>;
pub(crate) fn transfer(
    api: std::sync::Arc<Api>,
    op: Op,
    vault: &crate::e2ee::Vault,
) -> ResultWire<Transfer> {
    match op {
        Op::Plan(
            conversation,
            peer,
            Plan {
                content: text,
                at,
                files: waiting,
            },
        ) => {
            if waiting.len() > MAX_ATTACHMENTS {
                return Err(INVALID);
            }
            if !vault.plain_for(&conversation, &peer) {
                return Err(crate::chat_ops::agenda::refused::ENCRYPTED);
            }
            let at = crate::chat_ops::agenda::utc(&at)?;
            let waiting = vault.plain_load(&conversation, waiting);
            let (lock, on) = (vault.interlock(), vault.protection(conversation.clone()));
            Ok(Box::pin(vault.guarded(until(on, async move {
                let place = [&*conversation, &*peer];
                let files = attach::plain_files(&api, &lock, place, waiting).await?;
                Ok(Submission::Planned {
                    conversation,
                    peer,
                    text,
                    at,
                    files,
                })
            }))))
        }
        Op::SendFile {
            conversation,
            peer,
            text,
            key,
            files,
        } if !files.is_empty() => {
            if files.len() > MAX_ATTACHMENTS || !vault.plain_for(&conversation, &peer) {
                return Err(INVALID);
            }
            let binding = Retry::binding(&conversation, &peer, &text, &key, &files);
            let retry = vault
                .retry
                .as_ref()
                .filter(|r| r.binding.as_ref() == binding.as_ref() && r.plain_for(&conversation))
                .cloned();
            let files = vault.plain_load(&conversation, files);
            let (lock, on) = (vault.interlock(), vault.protection(conversation.clone()));
            Ok(Box::pin(vault.guarded(until(on, async move {
                let ids = if let Some(retry) = retry {
                    retry.ids
                } else {
                    attach::plain_files(&api, &lock, [&conversation, &peer], files).await?
                };
                Ok(Submission::Message {
                    conversation,
                    peer,
                    text,
                    key,
                    binding: Some(binding),
                    encrypted: None,
                    ids,
                })
            }))))
        }
        Op::Preview(id, author, message, data, file) => {
            let found = vault.find([&id, &author, &message], &data, &file)?;
            Ok(Box::pin(vault.guarded(async move {
                let picture = found.preview(&api).await?;
                Ok(Submission::Preview(id, file, picture))
            })))
        }
        Op::Sealed {
            conversation,
            peer,
            text,
            key,
            files,
        } => {
            vault.ready(&conversation, &peer)?;
            let binding = Retry::binding(&conversation, &peer, &text, &key, &files);
            let retry = vault
                .retry
                .as_ref()
                .filter(|r| r.binding.as_ref() == binding.as_ref())
                .and_then(|r| r.encrypted.clone());
            let files = vault.sealed_load(&conversation, files);
            Ok(Box::pin(vault.guarded(async move {
                // Files go up under keys of their own. The epoch that
                // carries those keys is decided when the message is posted.
                let outgoing = match retry {
                    Some(outgoing) => outgoing,
                    None => crate::e2ee::Outgoing::upload(&api, files).await?,
                };
                let ids = outgoing.ids();
                Ok(Submission::Message {
                    conversation,
                    peer,
                    text,
                    key,
                    binding: Some(binding),
                    encrypted: Some(outgoing),
                    ids,
                })
            })))
        }
        _ => Err(INVALID),
    }
}

// Files on their way up in the clear, until `on` says that their
// conversation is encrypted now: none of them goes on then.
async fn until<T>(
    on: impl Future<Output = ()>,
    job: impl Future<Output = ResultWire<T>>,
) -> ResultWire<T> {
    tokio::select! {
        biased;
        _ = on => Err(crate::encryption::SEND_FAILED),
        done = job => done.map_err(unsent),
    }
}
// A message or a file that found its conversation encrypted did not go out,
// and the composer says what it says of any other failure, as on the web.
fn unsent(error: &'static str) -> &'static str {
    if error == crate::e2ee::PLAIN_REFUSED {
        crate::encryption::SEND_FAILED
    } else {
        error
    }
}

/// Saves a file of a private message, beside everything else that goes on.
/// One out of an encrypted message stops when its keys go.
pub(crate) fn save(
    api: std::sync::Arc<Api>,
    op: Op,
    vault: &crate::e2ee::Vault,
    jobs: &mut crate::chat_ops::saves::Jobs,
) -> ResultWire<()> {
    let id = op.saves().ok_or(INVALID)?;
    if jobs.saving(&id) {
        return Ok(());
    }
    match op {
        Op::SaveFile(file) => jobs.run(id, move |count| async move {
            count
                .size
                .store(file.size, std::sync::atomic::Ordering::Relaxed);
            let dir = crate::system::downloads().ok_or(INVALID)?;
            crate::chat_ops::download(&api, &file, &dir, &count.got).await
        }),
        Op::Download(conversation, author, message, data, file) => {
            let found = vault.find([&conversation, &author, &message], &data, &file)?;
            let found = found.savable()?;
            jobs.run(id, |count| {
                vault.guarded(async move { found.save(&api, &count).await })
            });
        }
        _ => return Err(INVALID),
    }
    Ok(())
}

// How long opening a conversation may read keys, the account, the backup and
// its history before it gives up.
const UNLOCK_LIMIT: std::time::Duration =
    std::time::Duration::from_secs(if cfg!(test) { 5 } else { 30 });

pub(crate) async fn run(
    api: &Api,
    op: Op,
    vault: &mut crate::e2ee::Vault,
    me: &str,
) -> ResultWire<View> {
    let back = matches!(op, Op::Refresh);
    let mut result = execute(api, op, vault, me).await?;
    // Navigation stops neither a transfer nor a call, as on the web: only
    // history read with the recovery code closes. Unlocking another
    // conversation replaces the one open for sending.
    match &result {
        View::Conversation(_, id, _) => {
            vault.leave();
            vault.opened = Some(id.clone())
        }
        // A friendship changed from the open conversation leaves it open,
        // while the server still has it.
        View::List(list) | View::Invited(_, _, list) => {
            let there = |id: &String| list.conversations.iter().any(|c| c.id == *id);
            if back || !vault.opened.as_ref().is_some_and(there) {
                vault.leave();
                vault.opened = None
            }
        }
        _ => {}
    }
    match &mut result {
        View::List(list) | View::Conversation(list, ..) | View::Invited(_, _, list) => {
            vault.take_list(list)
        }
        View::Older(.., data) | View::Unlocked(_, data) | View::History(_, data) => {
            for m in &mut data.messages {
                vault.present(m);
            }
        }
        _ => {}
    }
    Ok(result)
}
async fn execute(api: &Api, op: Op, vault: &mut crate::e2ee::Vault, me: &str) -> ResultWire<View> {
    let url = format!("{}/api/social", api.origin);
    let client = &api.client;
    use crate::e2ee::Purpose;
    let purpose = match op {
        Op::History(..) => Purpose::Read,
        _ => Purpose::Active,
    };
    let request = match op {
        Op::Profile(user, banner) => {
            use crate::chat_ops::{admin::Role, moderation::Member};
            let get =
                |kind: &str| api.session(client.get(format!("{}/api/admin/{kind}", api.origin)));
            let facts = async {
                let (members, roles) = tokio::try_join!(
                    read::<Vec<Member>>(get("members")),
                    read::<Vec<Role>>(get("roles"))
                )?;
                let member = members
                    .into_iter()
                    .find(|m| m.user.id == user)
                    .ok_or(INVALID)?;
                let role = roles
                    .into_iter()
                    .find(|r| r.id == member.role_id)
                    .ok_or(INVALID)?;
                Ok(Membership {
                    role: role.name,
                    color: role.color,
                    joined_at: member.joined_at,
                })
            }
            .await;
            if matches!(facts, Err(crate::SESSION)) {
                return Err(crate::SESSION);
            }
            return Ok(View::Profile(user, banner, facts.ok()));
        }
        Op::Emoji => {
            return match plan::emoji(api).await {
                Err(error) if error != crate::SESSION => Ok(View::NoEmoji),
                read => read,
            };
        }
        Op::Plan(..)
        | Op::Preview(..)
        | Op::Download(..)
        | Op::SendFile { .. }
        | Op::SaveFile(_)
        | Op::Play(_)
        | Op::Attach { .. }
        | Op::Detach(_)
        | Op::CancelTransfer => {
            return Err(INVALID);
        }
        Op::Decline(id) => {
            crate::socket::decline(api, identifier(&id)?).await?;
            return Ok(View::Declined(id));
        }
        Op::RenewBackup(code) => {
            let (code, ticket, legacy) = vault.prepare_replacement(api, code.reveal()).await?;
            return Ok(View::Replacement(code, ticket, legacy));
        }
        Op::ReplaceBackup(ticket, password) => {
            vault
                .replace_backup(api, &ticket, password.reveal())
                .await?;
            // The write already succeeded. A later account notification
            // will validate the new metadata, even if this read fails.
            if let Err(crate::SESSION) = vault.sync_account(api).await {
                return Err(crate::SESSION);
            }
            return Ok(View::BackupSaved);
        }
        Op::Prepare => return Ok(View::Prepared(crate::e2ee::prepare(vault, api).await?)),
        // Failures stay on the settings page, apart from an ended session.
        Op::Encryption(task) => {
            return Ok(View::Encryption(match vault.settings(api, task).await {
                Ok(report) => report,
                Err(crate::SESSION) => return Err(crate::SESSION),
                Err(error) => crate::encryption::Report::Error(error),
            }));
        }
        Op::Setup(code) => {
            crate::e2ee::setup(vault, api, &code.0).await?;
            return Ok(View::Prepared(None));
        }
        Op::Safety(id) => return Ok(View::Safety(vault.safety(&id)?)),
        Op::BackupState => {
            return Ok(View::BackupState(
                crate::e2ee::Vault::backup_state(api).await?,
            ));
        }
        Op::Verification(peer) => {
            identifier(&peer)?;
            let kept = vault.verification(&peer);
            return Ok(View::Verification(peer, kept));
        }
        Op::Differ(peer) => {
            identifier(&peer)?;
            vault.differ(&peer)?;
            let kept = vault.verification(&peer);
            return Ok(View::Verification(peer, kept));
        }
        Op::Disable(id, peer, expected) => {
            // Bind the confirmation to this conversation and peer. An
            // already disabled remote chat needs local consent, no POST.
            identifier(&id)?;
            let matches = |c: &&Conversation| c.id == id && c.peer.id == peer;
            let before = state(api).await?;
            let current = before.conversations.iter().find(matches).ok_or(INVALID)?;
            // As the web's switchConversation (client.ts): only a
            // switch-off is consent to plaintext.
            let mut accepted = true;
            if let Some(expected) = expected {
                let actual = current.encryption.as_ref().ok_or(INVALID)?;
                if expected.state != actual.state
                    || expected.enabled_at != actual.enabled_at
                    || expected.requested_by_id != actual.requested_by_id
                {
                    return Err("Stan E2EE uległ zmianie. Odśwież rozmowę.");
                }
                let action = match actual.state.as_str() {
                    "requested" if actual.requested_by_id.as_deref() == Some(me) => "cancel",
                    "requested" if actual.requested_by_id.as_deref() == Some(&peer) => "disable",
                    "on" if actual.enabled_at.is_some() => "disable",
                    _ => return Err(INVALID),
                };
                accepted = action == "disable";
                let result: Encryption =
                    read(api.session(
                        client.post(format!("{url}/conversations/{id}/encryption/{action}")),
                    ))
                    .await?;
                if result.state != "off"
                    || result.enabled_at.is_some()
                    || result.current_epoch_id.is_some()
                {
                    return Err(INVALID);
                }
            } else if !current.takes_plain() {
                return Err(INVALID);
            }
            let after = state(api).await?;
            if !after
                .conversations
                .iter()
                .find(matches)
                .is_some_and(Conversation::takes_plain)
            {
                return Err(INVALID);
            }
            let messages = page(api, &id, None).await?;
            if accepted {
                vault.accept_plain(&id, &peer)?;
            } else {
                vault.withdraw_plain(&id)?;
            }
            return Ok(View::Conversation(after, id, messages));
        }
        Op::Enable(id, confirm) => {
            let action = if confirm { "confirm" } else { "request" };
            checked(api.session(client.post(format!(
                "{url}/conversations/{}/encryption/{action}",
                identifier(&id)?
            ))))
            .await?;
            if confirm {
                vault.seen_on(&id)
            } else {
                vault.withdraw_plain(&id)?
            }
            return Ok(View::Conversation(
                state(api).await?,
                id.clone(),
                page(api, &id, None).await?,
            ));
        }
        Op::Review(id, peer, confirmed) => {
            let pin = vault
                .review(api, me, &id, &peer, confirmed.as_deref())
                .await?;
            return Ok(View::Reviewed(pin, confirmed.is_some()));
        }
        Op::Unlock(id, peer, code) | Op::History(id, peer, code) => {
            // A changed or differing code opens an encrypted conversation
            // read only, like history. Its reads are bounded as a whole:
            // the worker's socket and a call's keys wait meanwhile, and a
            // server that slow ends it as a lost connection would.
            let unlock = vault.unlock(api, me, &id, &peer, &code.0, purpose);
            let sending = (tokio::time::timeout(UNLOCK_LIMIT, unlock).await)
                .map_err(|_| crate::NETWORK)??;
            let data = page(api, &id, None).await?;
            return Ok(if sending {
                View::Unlocked(id, data)
            } else {
                View::History(id, data)
            });
        }
        Op::Sealed { .. } => return Err(INVALID),
        Op::Refresh => return Ok(View::List(state(api).await?)),
        Op::Invite(name) => {
            let result: Value = read(
                api.session(
                    client
                        .post(format!("{url}/requests"))
                        .json(&json!({"username":name})),
                ),
            )
            .await?;
            let answer = match result["result"].as_str() {
                Some("sent") => Invite::Sent,
                Some("already-sent") => Invite::AlreadySent,
                Some("already-friends") => Invite::AlreadyFriends,
                Some("self") => Invite::Own,
                Some("blocked") => Invite::Blocked,
                Some("unknown-user") => Invite::Unknown,
                _ => return Err(INVALID),
            };
            return Ok(View::Invited(name, answer, state(api).await?));
        }
        Op::Accept(id) => client.post(format!("{url}/requests/{}/accept", identifier(&id)?)),
        Op::Dismiss(id) => client.delete(format!("{url}/requests/{}", identifier(&id)?)),
        Op::Remove(id) => client.delete(format!("{url}/friends/{}", identifier(&id)?)),
        Op::Block(id) => client.post(format!("{url}/blocks/{}", identifier(&id)?)),
        Op::Unblock(id) => client.delete(format!("{url}/blocks/{}", identifier(&id)?)),
        Op::Open(user) => {
            let answer: Value = read(
                api.session(
                    client
                        .post(format!("{url}/conversations"))
                        .json(&json!({"userId":user})),
                ),
            )
            .await?;
            let id = answer["id"].as_str().ok_or(INVALID)?;
            let list = state(api).await?;
            if user == me
                || list.blocked.iter().any(|u| u.id == user)
                || !list
                    .conversations
                    .iter()
                    .any(|c| c.id == id && c.peer.id == user)
            {
                return Err(INVALID);
            }
            let data = page(api, id, None).await?;
            return Ok(View::Conversation(list, id.to_owned(), data));
        }
        Op::Read(id, cursor) => {
            let data = page(api, &id, cursor.clone()).await;
            if let Some(cursor) = cursor {
                return match data {
                    Ok(data) => Ok(View::Older(id, cursor, data)),
                    Err(crate::SESSION) => Err(crate::SESSION),
                    Err(_) => Ok(View::NoOlder(id, cursor)),
                };
            }
            let data = data?;
            let list = state(api).await?;
            if !list.conversations.iter().any(|c| c.id == id) {
                return Err(INVALID);
            }
            return Ok(View::Conversation(list, id, data));
        }
        Op::Mark(id) => {
            checked(
                api.session(client.post(format!("{url}/conversations/{}/read", identifier(&id)?))),
            )
            .await?;
            return Ok(View::Marked(id));
        }
        Op::Send {
            conversation,
            peer,
            text,
            key,
        } => {
            return Submission::Message {
                binding: None,
                encrypted: None,
                conversation,
                peer,
                text,
                key,
                ids: vec![],
            }
            .send(api, vault, me)
            .await;
        }
    };
    checked(api.session(request)).await?;
    Ok(View::List(state(api).await?))
}

/// The last question before plaintext goes out to `peer` in `id`: what the
/// server says of it now. A conversation it finds encrypted takes none from
/// here on, also before the hub says so and whatever is read after it.
pub(crate) async fn plain_call(
    api: &Api,
    lock: &crate::e2ee::Interlock,
    id: &str,
    peer: &str,
) -> ResultWire<()> {
    let list = state(api).await?;
    let found = list.conversations.iter().find(|c| c.id == id);
    if found.is_some_and(|c| !c.takes_plain()) {
        lock.protect(id);
    }
    if !lock.protects(id)
        && found.is_some_and(|c| c.peer.id == peer)
        && !list.blocked.iter().any(|u| u.id == peer)
    {
        Ok(())
    } else {
        Err(crate::e2ee::PLAIN_REFUSED)
    }
}

/// Starts what stands for an address on a file of an encrypted message,
/// before the id its bytes are opened by. They are opened on this device
/// and are nowhere to be fetched from as they are.
pub const SEALED: &str = "sealed:";

/// A message or a file on its way was stopped, by hand or with the server
/// it went over. No words tell so, as on the web.
pub const STOPPED: &str = "stopped";

/// The largest file of an encrypted message that opens as a picture.
pub const PICTURE: u64 = crate::images::gallery::MAX_FILE as u64;

impl Message {
    pub fn private_previews(&self) -> impl Iterator<Item = (&str, Op)> {
        self.attachments.iter().filter_map(|file| {
            if !self.decrypted
                || !file["contentType"].as_str()?.starts_with("image/")
                || file["size"].as_u64()? > PICTURE
            {
                return None;
            }
            Some((
                file["name"].as_str()?,
                Op::Preview(
                    self.channel_id.clone(),
                    self.author.id.clone(),
                    self.id.clone(),
                    self.encrypted.clone()?,
                    file["id"].as_str()?.into(),
                ),
            ))
        })
    }

    pub fn downloads(&self) -> impl Iterator<Item = (&str, Op)> {
        self.attachments.iter().filter_map(|file| {
            if !self.decrypted {
                return None;
            }
            Some((
                file["name"].as_str()?,
                Op::Download(
                    self.channel_id.clone(),
                    self.author.id.clone(),
                    self.id.clone(),
                    self.encrypted.clone()?,
                    file["id"].as_str()?.into(),
                ),
            ))
        })
    }
}

impl View {
    pub(crate) fn queue_images(&self, queue: &crate::images::Sender) {
        if let View::Sync(list)
        | View::Back(list)
        | View::List(list)
        | View::Conversation(list, ..) = self
        {
            for u in list
                .conversations
                .iter()
                .map(|c| &c.peer)
                .chain(list.friends.iter().map(|f| &f.user))
                .chain(list.requests.iter().map(|r| &r.user))
            {
                if let Some(path) = &u.avatar_url {
                    crate::images::queue(queue, path, true)
                }
            }
        }
        if let View::Profile(_, Some(path), _) = self {
            crate::images::queue(queue, path, false)
        }
    }
}

impl Message {
    pub fn plain_files(&self) -> impl Iterator<Item = stellarr_cache::Attachment> + '_ {
        self.attachments
            .iter()
            .filter(|_| self.encrypted.is_none() && !self.decrypted)
            .filter_map(|file| {
                serde_json::from_value::<stellarr_cache::Attachment>(file.clone()).ok()
            })
            .filter(|f| valid_id(&f.id))
    }
    /// The files of an encrypted message this device opened. None has an
    /// address, only what stands for one, whatever the message says; the id
    /// its sender wrote is marked too, so it never passes for the id of
    /// another message's file.
    pub fn private_files(&self) -> impl Iterator<Item = stellarr_cache::Attachment> + '_ {
        let files = self.attachments.iter().filter(|_| self.decrypted);
        files.filter_map(|file| {
            let text = |key: &str| file[key].as_str().map(str::to_owned);
            let id = text("id").filter(|id| valid_id(id))?;
            let opened = |key| text(key).filter(|at| at.starts_with(SEALED));
            let side = |key: &str| {
                let side = file[key].as_f64().filter(|v| (1. ..1e6).contains(v));
                side.map(|v| v.round() as i64)
            };
            Some(stellarr_cache::Attachment {
                name: text("name")?,
                size: file["size"].as_u64()?,
                content_type: text("contentType")?,
                is_voice_message: file["isVoiceMessage"] == true,
                preview_url: opened("previewUrl").or_else(|| Some(format!("{SEALED}{id}"))),
                width: side("width"),
                height: side("height"),
                placeholder: text("placeholder"),
                duration_seconds: file["durationSeconds"]
                    .as_f64()
                    .map(stellarr_cache::Seconds),
                poster_url: opened("posterUrl"),
                id: format!("{SEALED}{id}"),
            })
        })
    }
}

// Same empty-state WebP artwork as the web client's friends/stickers.ts.
// Decode a trusted local resource on first use, outside the asset queue.
pub enum Moment {
    Invite,
    Pending,
    Search,
    Offline,
    Blocked,
    Safety,
}
impl Moment {
    pub fn rgba(&self) -> (u32, u32, &'static [u8]) {
        macro_rules! baked {
            ($file:literal) => {{
                static IMAGE: std::sync::OnceLock<image::RgbaImage> = std::sync::OnceLock::new();
                IMAGE.get_or_init(|| {
                    image::load_from_memory(include_bytes!(concat!(
                        "../../../../web/public/mascot/",
                        $file,
                        "-104.webp"
                    )))
                    .expect("bundled friends artwork")
                    .into_rgba8()
                })
            }};
        }
        let image = match self {
            Self::Invite => baked!("05-invite-friends"),
            Self::Search => baked!("33-finding-message"),
            Self::Offline => baked!("51-quiet-night"),
            Self::Pending => baked!("10-reading"),
            Self::Blocked => baked!("55-moderation"),
            Self::Safety => baked!("41-avatar-online"),
        };
        (image.width(), image.height(), image.as_raw())
    }
}

#[test]
fn a_conversation_with_a_bot_says_so_and_never_takes_the_lock_off() {
    let mut value = json!({
        "id":"dm",
        "peer":{"id":"helium","username":"bot:4f1c","displayName":"Helium"},
        "unread":0,
        "encryption":{"state":"off","requestedById":null,"enabledAt":null,"currentEpochId":null},
        "lastMessage":null
    });
    let read = |value: &Value| serde_json::from_value::<Conversation>(value.clone()).unwrap();
    assert!(read(&value).bot().is_none(), "a server from before");
    assert!(read(&value).peer.is_bot());
    value["bot"] = Value::Null;
    assert!(read(&value).bot().is_none());
    value["bot"] =
        json!({"slug":"helium","operator":{"name":"Domowe Boty","url":null},"available":true});
    let with = read(&value);
    assert!(with.bot().is_some_and(|bot| bot.available));
    let held = Conversation { held: true, ..with };
    assert!(held.bot().is_none(), "it was encrypted on this device");
    value["encryption"]["state"] = "on".into();
    assert!(read(&value).bot().is_none());
}
