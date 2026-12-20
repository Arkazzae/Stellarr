//! Account inbox, scheduled channel messages and server calendar.
use super::*;
use time::{Duration, OffsetDateTime};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Catalogue,
    Inbox(Option<u64>),
    Read(String),
    ReadAll,
    Schedule,
    Save(Option<String>, String, String),
    Cancel(String),
    SendNow(String),
    Events,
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
    Catalogue(Catalogue),
    Inbox(Inbox),
    Notification(Notification),
    Schedule(Vec<Scheduled>),
    Events(Vec<Meeting>),
    Meeting(Meeting),
    Changed(&'static str, Request),
}
/// The native client lists metadata only. No launch, lease or SDK is needed.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalogue {
    pub activities: Vec<Activity>,
    pub voice_only: Vec<String>,
}
#[derive(Debug, Deserialize, Clone)]
pub struct Activity {
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    pub running: bool,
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
    pub title: String,
    pub body: String,
    pub read_at: Option<String>,
}
#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Scheduled {
    pub id: String,
    pub content: Option<String>,
    pub send_at: String,
    pub state: String,
    pub target: Destination,
}
#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Destination {
    pub channel_id: Option<String>,
    pub server_id: Option<String>,
}
#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Meeting {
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
}
#[derive(Debug, Deserialize, Clone)]
pub struct Place {
    pub text: Option<String>,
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
fn utc(text: &str) -> ResultWire<String> {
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
pub(super) async fn execute(
    api: &Api,
    scope: &stellarr_cache::Scope,
    request: Request,
) -> ResultWire<View> {
    use Request::*;
    let url = |path: &str| format!("{}/api/{path}", api.origin);
    let get = |path: &str| api.session(api.client.get(url(path)));
    let post = |path: &str| api.session(api.client.post(url(path)));
    let channel = key(&scope.channel_id)?;
    let here = |m: &Scheduled| {
        m.target.channel_id.as_deref() == Some(channel)
            && m.target
                .server_id
                .as_ref()
                .is_none_or(|id| id == &scope.server_id)
    };
    let valid = |e: &Meeting| {
        e.server_id == scope.server_id && valid_id(&e.id) && valid_id(&e.occurrence_id)
    };
    Ok(match request {
        Catalogue => {
            if !api.origin.starts_with("https://") {
                return Err("Katalog aktywności wymaga HTTPS.");
            }
            View::Catalogue(
                read(post("activities/personal/list").json(&json!({"device":"desktop"}))).await?,
            )
        }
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
            View::Notification(n)
        }
        ReadAll => {
            checked(post("notifications/read-all")).await?;
            View::Changed("Oznaczono jako przeczytane", Inbox(None))
        }
        Schedule => {
            let msgs: Vec<Scheduled> = read(get("scheduled")).await?;
            View::Schedule(msgs.into_iter().filter(here).collect())
        }
        Save(id, content, at) => {
            let req = match &id {
                None => post(&format!("channels/{channel}/scheduled")),
                Some(k) => api.session(api.client.patch(url(&format!("scheduled/{}", key(k)?)))),
            };
            let saved: Scheduled =
                read(req.json(&json!({"content":content,"sendAt":utc(&at)?}))).await?;
            if !here(&saved) || id.is_some_and(|k| k != saved.id) {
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
            View::Meeting(event)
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
            let updated: Meeting = read(api.session(req)).await?;
            if !valid(&updated) || updated.id != event || updated.occurrence_id != occurrence {
                return Err(INVALID);
            }
            View::Meeting(updated)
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

#[test]
fn catalogue_ignores_launch_metadata() {
    let c:Catalogue=serde_json::from_value(json!({"activities":[{"name":"Quiz","running":false,"version":"1.0","install":"id","supported":true}],"voiceOnly":["Cards"]})).unwrap();
    assert_eq!(c.activities[0].name, "Quiz");
    assert_eq!(c.voice_only, ["Cards"]);
}
