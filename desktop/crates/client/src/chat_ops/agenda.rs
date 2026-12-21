//! Account inbox, scheduled channel messages and server calendar.
pub mod account;
pub mod clock;
pub mod events;
use super::*;
use time::{Duration, OffsetDateTime};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Inbox(Option<u64>),
    Read(String),
    ReadAll,
    DeleteNotice(String),
    Voters(String, u32, Option<String>),
    Schedule,
    AccountQueue,
    Manage(Box<account::Version>, account::Change),
    Upload(Vec<PathBuf>, String, String),
    /// Files the composer's chips already uploaded, their caption and UTC
    /// minute, as the web schedules a message with its files.
    Attached(Vec<String>, String, String),
    Queue(Box<Prepared>),
    Save(Option<String>, String, String),
    Cancel(String),
    SendNow(String),
    Events,
    Calendar(events::Action),
    Create {
        name: String,
        place: String,
        start: String,
        end: String,
        description: String,
    },
    Attend(String, String, bool),
}
#[derive(Debug)]
pub enum View {
    Inbox(Inbox),
    Notification(Box<Notification>),
    Voters(String, u32, Voters),
    Schedule(Vec<Scheduled>),
    AccountQueue(Vec<Scheduled>),
    Events(Vec<Meeting>),
    Meeting(Box<Meeting>),
    Editor(Box<events::Editor>),
    People(events::Page),
    Changed(&'static str, Request),
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Inbox {
    pub items: Vec<Notification>,
    pub unread_count: u64,
    pub next_before_sequence: Option<u64>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Notification {
    pub id: String,
    #[serde(default)]
    pub sequence: u64,
    pub title: String,
    pub body: String,
    pub read_at: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub source: Option<Source>,
    pub target: Option<Box<Target>>,
    #[serde(skip)]
    pub channel_index: Option<usize>,
}
/// Who sent a notice: a package and one of its modules, such as the
/// mention package with the author's name as the module.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Source {
    pub package_id: String,
    pub package_name: String,
    pub module_id: String,
    pub module_name: String,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    #[serde(rename = "type")]
    pub kind: String,
    pub channel_id: Option<String>,
    pub event_id: Option<String>,
    pub server_name: Option<String>,
    pub invite_code: Option<String>,
    #[serde(default)]
    pub invited_by_name: Option<String>,
    #[serde(default)]
    pub server_id: Option<String>,
    /// Where `server_id` stands in the reader's server list, filled by the app.
    #[serde(skip)]
    pub server_index: Option<usize>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Voters {
    pub voters: Vec<events::Person>,
    pub next_cursor: Option<String>,
}
#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Scheduled {
    pub reply_to_message_id: Option<String>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    pub failure: Option<Failure>,
    pub id: String,
    pub content: Option<String>,
    pub send_at: String,
    pub state: String,
    pub target: Destination,
}
#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Destination {
    pub kind: String,
    pub channel_name: Option<String>,
    pub server_name: Option<String>,
    pub conversation_id: Option<String>,
    pub channel_id: Option<String>,
    pub server_id: Option<String>,
    /// Set by the app: the channel is on another server than the one on
    /// screen, so a list names that server beside it.
    #[serde(skip)]
    pub elsewhere: bool,
    /// Set by the app: where the channel stands in the reader's list when it
    /// is on the server on screen, so a field can tell what waits for it.
    #[serde(skip)]
    pub channel_index: Option<usize>,
}
#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Meeting {
    pub revision: u64,
    pub time_zone: String,
    pub repeat: String,
    pub seats: Option<u32>,
    pub announce_message_id: Option<String>,
    pub my_position: Option<u32>,
    pub id: String,
    pub server_id: String,
    pub occurrence_id: String,
    pub name: String,
    pub description: Option<String>,
    pub place: Place,
    pub starts_at: String,
    pub ends_at: Option<String>,
    pub mine: Option<String>,
    pub signed_up: u64,
    pub waiting: u64,
    pub state: String,
    /// When a running event started; the card says "since" this time.
    #[serde(default)]
    pub live_since: Option<String>,
    /// The first people signed up, for the card's faces.
    #[serde(default)]
    pub faces: Vec<events::Person>,
    /// Who made it; they may change and cancel it.
    #[serde(default)]
    pub created_by: Option<String>,
}
#[derive(Debug, Deserialize, Clone)]
pub struct Place {
    #[serde(rename = "channelId")]
    pub channel_id: Option<String>,
    pub text: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Failure {
    pub code: String,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared {
    reply: Option<String>,
    scope: stellarr_cache::Scope,
    content: String,
    at: String,
    attachments: Vec<String>,
}
pub(super) fn transfer(
    api: Api,
    scope: stellarr_cache::Scope,
    paths: Vec<PathBuf>,
    content: String,
    time: String,
    reply: Option<String>,
) -> ResultWire<Transfer> {
    if !valid_batch(&paths) {
        return Err(INVALID);
    }
    let at = utc(&time)?;
    Ok(Box::pin(async move {
        let mut attachments = Vec::with_capacity(paths.len());
        for path in paths {
            let file = upload(&api, &path).await?;
            if !valid_id(&file.id) || attachments.contains(&file.id) {
                return Err(INVALID);
            }
            attachments.push(file.id);
        }
        Ok(Finished::Scheduled(Box::new(Prepared {
            reply,
            scope,
            content,
            at,
            attachments,
        })))
    }))
}

pub fn utc_after(minutes: i64) -> String {
    let t = OffsetDateTime::now_utc() + Duration::minutes(minutes.clamp(0, 525600));
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        t.year(),
        t.month() as u8,
        t.day(),
        t.hour(),
        t.minute()
    )
}
pub(crate) fn utc(text: &str) -> ResultWire<String> {
    const BAD: &str = "Wpisz czas UTC jako RRRR-MM-DD GG:MM.";
    if text.len() != 16
        || !text.is_ascii()
        || &text[4..5] != "-"
        || &text[7..8] != "-"
        || &text[10..11] != " "
        || &text[13..14] != ":"
    {
        return Err(BAD);
    }
    let num = |s: &str| s.parse::<u8>().map_err(|_| BAD);
    let month = time::Month::try_from(num(&text[5..7])?).map_err(|_| BAD)?;
    let day = time::Date::from_calendar_date(
        text[..4].parse().map_err(|_| BAD)?,
        month,
        num(&text[8..10])?,
    )
    .map_err(|_| BAD)?;
    day.with_hms(num(&text[11..13])?, num(&text[14..])?, 0)
        .map_err(|_| BAD)?;
    Ok(format!("{}T{}:00Z", &text[..10], &text[11..]))
}
fn key(value: &str) -> ResultWire<&str> {
    valid_id(value).then_some(value).ok_or(INVALID)
}
pub(crate) async fn execute(
    api: &Api,
    scope: &stellarr_cache::Scope,
    request: Request,
) -> ResultWire<View> {
    execute_for(api, scope, request, None).await
}
pub(super) async fn execute_for(
    api: &Api,
    scope: &stellarr_cache::Scope,
    request: Request,
    reply: Option<String>,
) -> ResultWire<View> {
    use Request::*;
    let url = |path: &str| format!("{}/api/{path}", api.origin);
    let get = |path: &str| api.session(api.client.get(url(path)));
    let post = |path: &str| api.session(api.client.post(url(path)));
    let channel = if matches!(
        request,
        Inbox(_) | Read(_) | ReadAll | DeleteNotice(_) | AccountQueue
    ) {
        ""
    } else {
        key(&scope.channel_id)?
    };
    let here = |m: &Scheduled| {
        m.target.kind == "channel"
            && m.target.conversation_id.is_none()
            && m.target.channel_id.as_deref() == Some(channel)
            && m.target
                .server_id
                .as_ref()
                .is_none_or(|id| id == &scope.server_id)
    };
    let valid = |e: &Meeting| {
        e.server_id == scope.server_id && valid_id(&e.id) && valid_id(&e.occurrence_id)
    };
    if let Cancel(id) | SendNow(id) | Save(Some(id), ..) = &request {
        let rows: Vec<Scheduled> = read(get("scheduled")).await?;
        if !rows.iter().any(|m| m.id == *id && here(m)) {
            return Err("Nie ma już tej wiadomości w kolejce kanału.");
        }
    }
    Ok(match request {
        Inbox(before) => {
            let req = get("notifications").query(&[("beforeSequence", before)]);
            View::Inbox(read(req).await?)
        }
        Read(id) => {
            let n: Notification = read(
                api.session(
                    api.client
                        .put(url(&format!("notifications/{}/read", key(&id)?))),
                ),
            )
            .await?;
            if n.id != id || n.read_at.is_none() {
                return Err(INVALID);
            }
            View::Notification(Box::new(n))
        }
        DeleteNotice(id) => {
            checked(
                api.session(
                    api.client
                        .delete(url(&format!("notifications/{}", key(&id)?))),
                ),
            )
            .await?;
            View::Changed("Usunięto powiadomienie", Inbox(None))
        }
        Voters(id, answer, cursor) => {
            let page: self::Voters = read(
                get(&format!(
                    "messages/{}/poll/answers/{answer}/voters",
                    key(&id)?
                ))
                .query(&[("limit", "20")])
                .query(&[("cursor", cursor.as_deref())]),
            )
            .await?;
            if page.voters.iter().any(|u| !valid_id(&u.id))
                || page.next_cursor.is_some() && page.next_cursor == cursor
            {
                return Err(INVALID);
            }
            View::Voters(id, answer, page)
        }
        ReadAll => {
            checked(post("notifications/read-all")).await?;
            View::Changed("Oznaczono jako przeczytane", Inbox(None))
        }
        Upload(..) => return Err(INVALID),
        Attached(files, content, time) => {
            if !valid_batch_ids(&files) {
                return Err(INVALID);
            }
            let payload = reply_body(
                json!({"content":content,"sendAt":utc(&time)?,"attachmentIds":files}),
                reply.as_deref(),
            );
            let saved: Scheduled =
                read(post(&format!("channels/{channel}/scheduled")).json(&payload)).await?;
            if !here(&saved)
                || saved.reply_to_message_id != reply
                || saved.attachments.len() != files.len()
                || saved.attachments.iter().any(|a| !files.contains(&a.id))
            {
                return Err(INVALID);
            }
            View::Changed("Zaplanowano wiadomość z załącznikami", Schedule)
        }
        Queue(prepared) => {
            if prepared.scope != *scope {
                return Err(INVALID);
            }
            let payload = reply_body(
                json!({
                    "content":prepared.content,
                    "sendAt":prepared.at,
                    "attachmentIds":prepared.attachments
                }),
                prepared.reply.as_deref(),
            );
            let saved: Scheduled =
                read(post(&format!("channels/{channel}/scheduled")).json(&payload)).await?;
            if !here(&saved)
                || saved.reply_to_message_id != prepared.reply
                || saved.attachments.len() != prepared.attachments.len()
                || saved
                    .attachments
                    .iter()
                    .any(|a| !prepared.attachments.contains(&a.id))
            {
                return Err(INVALID);
            }
            View::Changed("Zaplanowano wiadomość z załącznikami", Schedule)
        }
        AccountQueue => View::AccountQueue(account::list(api).await?),
        Manage(..) => return Err(INVALID), // Requires a vault check in the session worker.
        Schedule => {
            let msgs: Vec<Scheduled> = read(get("scheduled")).await?;
            View::Schedule(msgs.into_iter().filter(here).collect())
        }
        Save(id, content, at) => {
            let req = match &id {
                None => post(&format!("channels/{channel}/scheduled")),
                Some(k) => api.session(api.client.patch(url(&format!("scheduled/{}", key(k)?)))),
            };
            let saved: Scheduled = read(req.json(&reply_body(
                json!({"content":content,"sendAt":utc(&at)?}),
                reply.as_deref(),
            )))
            .await?;
            if !here(&saved)
                || (id.is_none() && saved.reply_to_message_id != reply)
                || id.is_some_and(|k| k != saved.id)
            {
                return Err(INVALID);
            }
            View::Changed("Zapisano wiadomość", Schedule)
        }
        Cancel(id) => {
            checked(api.session(api.client.delete(url(&format!("scheduled/{}", key(&id)?)))))
                .await?;
            View::Changed("Usunięto z kolejki", Schedule)
        }
        SendNow(id) => {
            checked(post(&format!("scheduled/{}/send", key(&id)?))).await?;
            View::Changed("Wysłano wiadomość", Schedule)
        }
        Calendar(action) => events::execute(api, scope, action).await?,
        Events => {
            let events: Vec<Meeting> = read(get("events")).await?;
            if !events.iter().all(valid) {
                return Err(INVALID);
            }
            View::Events(events)
        }
        Create {
            name,
            place,
            start,
            end,
            description,
        } => {
            let start = utc(&start)?;
            let end = utc(&end)?;
            if start >= end {
                return Err("Koniec musi być później niż początek.");
            }
            let body = json!({"name":name,"description":description,"place":{"kind":"elsewhere","text":place},"startsAt":start,"endsAt":end,"timeZone":"UTC","repeat":"none"});
            let event: Meeting = read(post("events").json(&body)).await?;
            if !valid(&event) {
                return Err(INVALID);
            }
            View::Meeting(Box::new(event))
        }
        Attend(event, occurrence, join) => {
            let path = url(&format!(
                "events/{}/occurrences/{}/signup",
                key(&event)?,
                key(&occurrence)?
            ));
            let req = if join {
                api.client.put(path)
            } else {
                api.client.delete(path)
            };
            let updated: Meeting =
                crate::http::decode(events::send(api.session(req)).await?).await?;
            if !valid(&updated) || updated.id != event || updated.occurrence_id != occurrence {
                return Err(INVALID);
            }
            View::Meeting(Box::new(updated))
        }
    })
}
#[test]
fn utc_minutes_validate_calendar_and_time() {
    assert_eq!(utc("2028-02-29 00:01").unwrap(), "2028-02-29T00:01:00Z");
    assert!(utc(&utc_after(30)).is_ok());
    for bad in [
        "2027-02-29 10:11",
        "2027-12-01 24:00",
        "2028-12-01 10:60",
        "2029-01-02T03:04",
        "👩‍💻",
    ] {
        assert!(utc(bad).is_err())
    }
}
