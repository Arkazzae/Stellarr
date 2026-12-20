use super::*;
use stellarr_cache::Scope;
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Version {
    pub id: String,
    pub occurrence: String,
    pub revision: u64,
}
impl Meeting {
    pub fn version(&self) -> Version {
        Version {
            id: self.id.clone(),
            occurrence: self.occurrence_id.clone(),
            revision: self.revision,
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
    Save(Box<Draft>),
    Cancel(Version),
    People(Version, Option<String>),
}
#[derive(Debug)]
pub struct Editor {
    pub event: Option<Meeting>,
    pub rooms: Vec<admin::Room>,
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
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub id: String,
    pub display_name: String,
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
    let event = read(
        api.session(
            api.client
                .get(format!("{}/api/events/{}", api.origin, key(id)?)),
        ),
    )
    .await?;
    validate(event, scope, Some(id))
}
async fn fresh(api: &Api, scope: &Scope, v: &Version) -> ResultWire<Meeting> {
    let e = load(api, scope, &v.id).await?;
    if e.version() != *v || !matches!(e.state.as_str(), "upcoming" | "live") {
        return Err("Wydarzenie się zmieniło. Otwórz je ponownie.");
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
        if same(&old.starts_at, &d.start) {
            map.remove("startsAt");
        }
        if old
            .ends_at
            .as_deref()
            .map_or(d.end.is_empty(), |at| same(at, &d.end))
        {
            map.remove("endsAt");
        }
        if old.place.channel_id == d.voice
            && (d.voice.is_some() || old.place.text.as_deref() == Some(&d.place))
        {
            map.remove("place");
        }
        if old.time_zone == d.zone {
            map.remove("timeZone");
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
        Action::Edit(version) => {
            let event = match version {
                Some(v) => Some(fresh(api, scope, &v).await?),
                None => None,
            };
            let menu: admin::Menu =
                read(api.session(api.client.get(format!("{}/api/bootstrap", api.origin)))).await?;
            if !menu.matches(scope) {
                return Err(INVALID);
            }
            View::Editor(Box::new(Editor {
                event,
                rooms: menu.channels,
            }))
        }
        Action::Cancel(v) => {
            fresh(api, scope, &v).await?;
            checked(api.session(api.client.delete(format!("{base}/{}", v.id)))).await?;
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
            let mut raw: Value = read(api.session(req).json(&data)).await?;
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
