//! Server-owner bot grants. Only app IDs, text channel IDs and reviewed
//! consent data cross the wire. Bot worker tokens never enter this client.
use super::*;
use std::sync::Arc;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct Party {
    pub name: String,
    pub url: String,
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Command {
    pub name: String,
    pub description: String,
    pub options: Vec<Field>,
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct App {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub author: Party,
    pub operator: Party,
    pub version: String,
    pub enabled: bool,
    pub online: bool,
    pub commands: Vec<Command>,
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Difference {
    pub kind: String,
    pub changes: Vec<Change>,
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Change {
    pub what: String,
    pub command: Option<String>,
    pub option: Option<String>,
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Pending {
    pub version: String,
    pub difference: Difference,
    pub expires_at: String,
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Installation {
    pub id: String,
    pub channel_ids: Vec<String>,
    pub version: String,
    pub operator: Party,
    pub state: String,
    pub pending: Option<Pending>,
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Entry {
    pub app: App,
    pub installation: Option<Installation>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalogue {
    pub server: String,
    pub name: String,
    pub channels: Vec<(String, String)>,
    pub bots: Vec<Entry>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeSet {
    Install(Vec<String>),
    Channels(Vec<String>),
    AcceptVersion,
    AcceptOperator,
    Remove,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    List,
    Apply {
        reviewed: Arc<Catalogue>,
        app: String,
        change: ChangeSet,
    },
}
const STALE: &str = "Dane bota lub kanałów zmieniły się. Otwórz ponownie listę botów.";

async fn list(api: &Api, scope: &Scope) -> ResultWire<Catalogue> {
    #[derive(Deserialize)]
    struct Listing {
        bots: Vec<Entry>,
    }
    let get = |path: &str| api.session(api.client.get(format!("{}/api/{path}", api.origin)));
    let menu: Menu = read(get("bootstrap")).await?;
    if !menu.matches(scope) || scope.server_id != api.server {
        return Err(INVALID);
    }
    let Listing { bots } = read(get("admin/bots")).await.map_err(|e| {
        if e == crate::ACCESS {
            "Tylko właściciel serwera może zarządzać botami."
        } else {
            e
        }
    })?;
    let channels: Vec<_> = menu
        .channels
        .into_iter()
        .filter(|r| r.kind == "text")
        .map(|r| (r.id, r.name))
        .collect();
    let mut ids = std::collections::HashSet::new();
    for entry in &bots {
        let app = &entry.app;
        if !valid_id(&app.id)
            || !ids.insert(&app.id)
            || app.commands.is_empty()
            || app
                .commands
                .iter()
                .flat_map(|c| &c.options)
                .any(|o| !matches!(o.kind.as_str(), "integer" | "string" | "boolean"))
        {
            return Err(INVALID);
        }
        if let Some(i) = &entry.installation
            && (!valid_id(&i.id)
                || !matches!(
                    i.state.as_str(),
                    "active" | "needs-channel" | "awaiting-operator" | "awaiting-revision"
                )
                || i.pending.as_ref().is_some_and(|p| p.version != app.version)
                || !valid_channels(&i.channel_ids, &channels))
        {
            return Err(INVALID);
        }
    }
    Ok(Catalogue {
        server: api.server.clone(),
        name: menu.server.name,
        channels,
        bots,
    })
}
fn valid_channels(ids: &[String], rooms: &[(String, String)]) -> bool {
    let mut seen = std::collections::HashSet::new();
    ids.iter()
        .all(|id| seen.insert(id) && rooms.iter().any(|(room, _)| room == id))
}
impl Catalogue {
    fn reviewed(&self, was: &Self, app: &str) -> ResultWire<&Entry> {
        let entry = self.bots.iter().find(|e| e.app.id == app).ok_or(STALE)?;
        let mut previous = was
            .bots
            .iter()
            .find(|e| e.app.id == app)
            .ok_or(STALE)?
            .clone();
        previous.app.online = entry.app.online;
        if was.server != self.server
            || was.name != self.name
            || was.channels != self.channels
            || previous != *entry
        {
            return Err(STALE);
        }
        Ok(entry)
    }
}
pub(super) async fn execute(
    api: &Api,
    scope: &Scope,
    action: Action,
) -> ResultWire<Arc<Catalogue>> {
    let current = list(api, scope).await?;
    let Action::Apply {
        reviewed,
        app,
        change,
    } = action
    else {
        return Ok(Arc::new(current));
    };
    let entry = current.reviewed(&reviewed, &app)?;
    let path = format!("{}/api/admin/bots/{}", api.origin, id(&app)?);
    let req = match (&entry.installation, change) {
        (None, ChangeSet::Install(ids))
            if entry.app.enabled && !ids.is_empty() && valid_channels(&ids, &current.channels) =>
        {
            api.client
                .post(format!("{path}/install"))
                .json(&json!({"channelIds":ids}))
        }
        (Some(_), ChangeSet::Channels(ids)) if valid_channels(&ids, &current.channels) => api
            .client
            .put(format!("{path}/channels"))
            .json(&json!({"channelIds":ids})),
        (Some(i), ChangeSet::AcceptVersion) if i.pending.is_some() => api
            .client
            .post(format!("{path}/accept"))
            .json(&json!({"version":entry.app.version})),
        (Some(i), ChangeSet::AcceptOperator) if i.operator != entry.app.operator => api
            .client
            .post(format!("{path}/accept"))
            .json(&json!({"operator":entry.app.operator})),
        (Some(_), ChangeSet::Remove) => api.client.delete(path),
        _ => return Err(INVALID),
    };
    let reply = api.session(req).send().await.map_err(|_| NETWORK)?;
    match reply.status().as_u16() {
        403 => return Err("Sprawdź uprawnienia właściciela i zaloguj się ponownie."),
        400 | 404 | 409 => return Err(STALE),
        n => crate::http::status(n)?,
    }
    Ok(Arc::new(list(api, scope).await?))
}
