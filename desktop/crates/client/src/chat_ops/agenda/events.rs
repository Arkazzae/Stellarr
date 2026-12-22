use super::*;
pub use stellarr_cache::Person;
use stellarr_cache::Scope;
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Version {
    pub id: String,
    pub occurrence: String,
    pub revision: u64,
}
impl From<&Meeting> for Version {
    fn from(e: &Meeting) -> Self {
        Self {
            id: e.id.clone(),
            occurrence: e.occurrence_id.clone(),
            revision: e.revision,
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Draft {
    pub original: Option<Version>,
    pub name: String,
    pub description: String,
    pub place: String,
    pub voice: Option<String>,
    pub start: String,
    pub end: String,
    pub zone: String,
    pub repeat: String,
    pub seats: Option<u32>,
    pub announce: Option<String>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Action {
    Get(String),
    Edit(Option<Version>),
    /// A new event from the channel composer, announced there unless changed.
    Compose,
    Save(Box<Draft>),
    Cancel(Version),
    People(Version, Option<String>),
}
#[derive(Debug)]
pub struct Editor {
    pub event: Option<Meeting>,
    pub rooms: Vec<admin::Room>,
    /// The channel a new event is announced in by default.
    pub announce: Option<String>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub people: Vec<Entry>,
    pub next_cursor: Option<String>,
    #[serde(skip)]
    pub event: Option<Version>,
}
#[derive(Debug, Deserialize)]
pub struct Entry {
    pub user: Person,
    pub state: String,
    pub position: Option<u32>,
}
/// The refusals an event's card words as the web does.
pub const GONE: &str = "Tego wydarzenia już nie ma.";
pub const OVER: &str = "To wydarzenie już się skończyło albo zostało odwołane.";
pub const MOVED: &str = "Ten termin już minął, a karta pokazuje następny. Spróbuj jeszcze raz.";
pub const FORBIDDEN: &str = "Nie możesz tego zrobić w tym wydarzeniu.";
pub const LIMIT: &str = "Ten serwer ma już tyle nadchodzących wydarzeń, ile może.";
pub const LIVE: &str = "Trwające wydarzenie nie zmienia czasu ani miejsca.";
/// It changed since its sheet was opened.
pub const STALE: &str = "Wydarzenie się zmieniło. Otwórz je ponownie.";
pub const OTHER: &str = "Nie udało się. Spróbuj jeszcze raz.";
/// What a refused event request comes to, from its status and code.
fn refusal(status: u16, code: Option<&str>) -> Option<&'static str> {
    Some(match (status, code) {
        (403, _) => FORBIDDEN,
        (404, _) => GONE,
        (409, Some("event-over")) => OVER,
        (409, Some("event-occurrence-gone")) => MOVED,
        (409, Some("event-limit")) => LIMIT,
        (409, Some("event-live")) => LIVE,
        (409, _) => OTHER,
        _ => return None,
    })
}
/// Sends an event request; a refusal comes back in the card's words.
pub(super) async fn send(request: reqwest::RequestBuilder) -> ResultWire<reqwest::Response> {
    answer(request.send().await.map_err(|_| crate::NETWORK)?).await
}
/// Sends the sheet, and answers with the fields of it the server will not
/// take where it names them.
async fn save(
    request: reqwest::RequestBuilder,
) -> ResultWire<Result<reqwest::Response, Vec<String>>> {
    let response = request.send().await.map_err(|_| crate::NETWORK)?;
    if response.status().as_u16() == 400 {
        let problem = crate::http::decode(response).await.unwrap_or_default();
        return super::super::refused_fields(&problem).map(Err).ok_or(OTHER);
    }
    answer(response).await.map(Ok)
}
async fn answer(response: reqwest::Response) -> ResultWire<reqwest::Response> {
    let status = response.status().as_u16();
    if !matches!(status, 403 | 404 | 409) {
        crate::http::status(status)?;
        return Ok(response);
    }
    let body: Value = crate::http::decode(response).await.unwrap_or_default();
    Err(refusal(status, body.get("code").and_then(Value::as_str)).unwrap_or(OTHER))
}
fn validate(e: Meeting, scope: &Scope, id: Option<&str>) -> ResultWire<Meeting> {
    if e.server_id != scope.server_id
        || !valid_id(&e.id)
        || !valid_id(&e.occurrence_id)
        || id.is_some_and(|id| id != e.id)
    {
        return Err(INVALID);
    }
    Ok(e)
}
async fn load(api: &Api, scope: &Scope, id: &str) -> ResultWire<Meeting> {
    let request = api
        .client
        .get(format!("{}/api/events/{}", api.origin, key(id)?));
    let event = crate::http::decode(send(api.session(request)).await?).await?;
    // One from another server is not the reader's to see here; the app
    // switches to its server before asking.
    validate(event, scope, Some(id)).map_err(|_| GONE)
}
async fn fresh(api: &Api, scope: &Scope, v: &Version) -> ResultWire<Meeting> {
    let e = load(api, scope, &v.id).await?;
    if Version::from(&e) != *v || !matches!(e.state.as_str(), "upcoming" | "live") {
        return Err(STALE);
    }
    Ok(e)
}
fn body(d: &Draft, old: Option<&Meeting>) -> ResultWire<Value> {
    let start = utc(&d.start)?;
    let end = if d.end.is_empty() {
        None
    } else {
        Some(utc(&d.end)?)
    };
    if end.as_ref().is_some_and(|e| *e <= start) {
        return Err("Koniec musi być później niż początek.");
    }
    if d.name.trim().is_empty()
        || d.zone.trim().is_empty()
        || !matches!(
            d.repeat.as_str(),
            "none" | "weekly" | "biweekly" | "monthly"
        )
        || d.seats == Some(0)
    {
        return Err("Sprawdź nazwę, strefę czasową i liczbę miejsc.");
    }
    let place = if let Some(id) = &d.voice {
        json!({"kind":"voice","channelId":key(id)?})
    } else {
        if d.place.trim().is_empty() || end.is_none() {
            return Err("Podaj miejsce i koniec wydarzenia.");
        }
        json!({"kind":"elsewhere","text":d.place})
    };
    let description = (!d.description.is_empty()).then_some(d.description.as_str());
    let mut data = json!({"name":d.name,"description":description,"place":place,"startsAt":start,"endsAt":end,"timeZone":d.zone,"repeat":d.repeat,"seats":d.seats});
    if let Some(old) = old {
        let map = data.as_object_mut().ok_or(INVALID)?;
        let same =
            |at: &str, input: &str| at.get(..16).is_some_and(|s| s.replace('T', " ") == input);
        // The time travels whole, as the web sends it: a new start or end
        // brings the zone it was picked in, an unchanged one keeps the saved zone.
        if same(&old.starts_at, &d.start)
            && old
                .ends_at
                .as_deref()
                .map_or(d.end.is_empty(), |at| same(at, &d.end))
        {
            for k in ["startsAt", "endsAt", "timeZone"] {
                map.remove(k);
            }
        }
        if old.place.channel_id == d.voice
            && (d.voice.is_some() || old.place.text.as_deref() == Some(&d.place))
        {
            map.remove("place");
        }
        if old.name == d.name {
            map.remove("name");
        }
        if old.description.as_deref() == description {
            map.remove("description");
        }
        if old.seats == d.seats {
            map.remove("seats");
        }
        if old.repeat == d.repeat {
            map.remove("repeat");
        }
        if old.state == "live"
            && ["startsAt", "endsAt", "place"]
                .iter()
                .any(|k| map.contains_key(*k))
        {
            return Err("Nie można przenieść trwającego wydarzenia.");
        }
    }
    if let Some(channel) = &d.announce {
        if old.is_some_and(|e| e.announce_message_id.is_some()) {
            return Err("Wydarzenie już ogłoszono.");
        }
        data["announceChannelId"] = json!(key(channel)?);
    }
    Ok(data)
}
pub(super) async fn execute(api: &Api, scope: &Scope, action: Action) -> ResultWire<View> {
    let base = format!("{}/api/events", api.origin);
    Ok(match action {
        Action::Get(id) => View::Meeting(Box::new(load(api, scope, &id).await?)),
        Action::Edit(_) | Action::Compose => {
            let (version, here) = match action {
                Action::Edit(version) => (version, false),
                _ => (None, true),
            };
            let event = match version {
                Some(v) => Some(fresh(api, scope, &v).await?),
                None => None,
            };
            let menu: admin::Menu =
                read(api.session(api.client.get(format!("{}/api/bootstrap", api.origin)))).await?;
            if !menu.matches(scope) {
                return Err(INVALID);
            }
            let announce = menu
                .channels
                .iter()
                .find(|r| here && r.kind == "text" && r.id == scope.channel_id)
                .map(|r| r.id.clone());
            View::Editor(Box::new(Editor {
                event,
                rooms: menu.channels,
                announce,
            }))
        }
        Action::Cancel(v) => {
            fresh(api, scope, &v).await?;
            send(api.session(api.client.delete(format!("{base}/{}", key(&v.id)?)))).await?;
            View::Changed("Odwołano wydarzenie", Request::Events)
        }
        Action::Save(d) => {
            let (req, old) = match &d.original {
                Some(v) => (
                    api.client.patch(format!("{base}/{}", key(&v.id)?)),
                    Some(fresh(api, scope, v).await?),
                ),
                None => (api.client.post(base), None),
            };
            let data = body(&d, old.as_ref())?;
            let response = match save(api.session(req).json(&data)).await? {
                Ok(response) => response,
                Err(fields) => return Ok(View::Refused(fields)),
            };
            let mut raw: Value = crate::http::decode(response).await?;
            if let Some(wrapper) = raw.get_mut("event") {
                raw = wrapper.take();
            }
            let result = serde_json::from_value(raw).map_err(|_| INVALID)?;
            View::Meeting(Box::new(validate(
                result,
                scope,
                old.as_ref().map(|e| e.id.as_str()),
            )?))
        }
        Action::People(v, cursor) => {
            let path = format!(
                "{base}/{}/occurrences/{}/signups",
                key(&v.id)?,
                key(&v.occurrence)?
            );
            let mut page: Page = read(
                api.session(api.client.get(path))
                    .query(&[("limit", "100")])
                    .query(&[("cursor", cursor.as_deref())]),
            )
            .await?;
            if page
                .people
                .iter()
                .any(|p| !valid_id(&p.user.id) || !matches!(p.state.as_str(), "signed" | "waiting"))
                || page.next_cursor.is_some() && page.next_cursor == cursor
            {
                return Err(INVALID);
            }
            page.event = Some(v);
            View::People(page)
        }
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn saved() -> Meeting {
        serde_json::from_value(json!({
            "revision": 2, "timeZone": "Europe/Warsaw", "repeat": "none", "seats": null,
            "announceMessageId": null, "myPosition": null, "id": "e1", "serverId": "s1",
            "occurrenceId": "o1", "name": "Raid", "description": null,
            "place": {"channelId": null, "text": "Park"},
            "startsAt": "2026-11-27T19:00:00.000Z", "endsAt": "2026-11-27T21:00:00.000Z",
            "mine": null, "signedUp": 0, "waiting": 0, "state": "upcoming"
        }))
        .unwrap()
    }
    fn draft(start: &str, zone: &str) -> Draft {
        Draft {
            original: None,
            name: "Raid".into(),
            description: String::new(),
            place: "Park".into(),
            voice: None,
            start: start.into(),
            end: "2026-11-27 21:00".into(),
            zone: zone.into(),
            repeat: "none".into(),
            seats: None,
            announce: None,
        }
    }
    #[test]
    fn refusals_read_like_the_web_card() {
        assert_eq!(refusal(404, None), Some(GONE));
        assert_eq!(refusal(403, Some("event-over")), Some(FORBIDDEN));
        assert_eq!(refusal(409, Some("event-over")), Some(OVER));
        assert_eq!(refusal(409, Some("event-occurrence-gone")), Some(MOVED));
        assert_eq!(refusal(409, Some("event-limit")), Some(LIMIT));
        assert_eq!(refusal(409, Some("event-live")), Some(LIVE));
        assert_eq!(refusal(409, Some("event-announced")), Some(OTHER));
        assert_eq!(
            refusal(500, None),
            None,
            "other failures keep their wording"
        );
        let full: Meeting = serde_json::from_value(json!({
            "revision": 1, "timeZone": "UTC", "repeat": "none", "seats": 2,
            "announceMessageId": null, "myPosition": null, "id": "e1", "serverId": "s1",
            "occurrenceId": "o1", "name": "Raid", "description": null,
            "place": {"channelId": "v1", "text": null},
            "startsAt": "2026-11-27T19:00:00.000Z", "endsAt": null,
            "mine": "signed", "signedUp": 1, "waiting": 0, "state": "live",
            "liveSince": "2026-11-27T19:02:00.000Z", "createdBy": "u1",
            "faces": [{"id": "u1", "displayName": "Ola", "avatarUrl": null}]
        }))
        .unwrap();
        assert_eq!(full.live_since.as_deref(), Some("2026-11-27T19:02:00.000Z"));
        assert_eq!(full.created_by.as_deref(), Some("u1"));
        assert_eq!(full.faces[0].display_name, "Ola");
        assert!(saved().faces.is_empty(), "older replies read without faces");
    }
    #[test]
    fn an_edit_sends_start_end_and_zone_together_or_not_at_all() {
        let old = saved();
        let kept = body(&draft("2026-11-27 19:00", "America/New_York"), Some(&old)).unwrap();
        assert_eq!(kept, json!({}), "the same time keeps the saved zone");
        let moved = body(&draft("2026-11-27 18:30", "America/New_York"), Some(&old)).unwrap();
        assert_eq!(
            moved,
            json!({
                "startsAt": "2026-11-27T18:30:00Z",
                "endsAt": "2026-11-27T21:00:00Z",
                "timeZone": "America/New_York"
            })
        );
    }
}
