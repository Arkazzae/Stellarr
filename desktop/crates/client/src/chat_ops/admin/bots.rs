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
const NOT_READY: &str = "Tego bota nie można teraz zainstalować: jest wyłączony albo jeszcze się nie połączył. Lista została wczytana ponownie.";
const INSTALLED: &str =
    "Ten bot jest już tu zainstalowany z innymi kanałami. Lista została wczytana ponownie.";
const VERSION: &str = "Bot zmienił się w międzyczasie, więc nic nie zostało przyjęte. Lista została wczytana ponownie: przejrzyj to, co czeka teraz, zanim przyjmiesz.";
const OPERATOR: &str = "Operator zmienił się w międzyczasie, więc nic nie zostało przyjęte. Lista została wczytana ponownie: przejrzyj operatora, zanim przyjmiesz.";
const CHANNELS: &str = "Wybierz tylko kanały tekstowe tego serwera.";
const GONE: &str = "Tego bota już tu nie ma. Lista została wczytana ponownie.";

/// What a refused change says, by its status and problem code.
fn refusal(status: u16, code: Option<&str>) -> Option<&'static str> {
    Some(match (status, code) {
        (400, _) => CHANNELS,
        (403, _) => "Sprawdź uprawnienia właściciela i zaloguj się ponownie.",
        (404, _) => GONE,
        (409, Some("bot-not-ready")) => NOT_READY,
        (409, Some("bot-installed")) => INSTALLED,
        (409, Some("bot-version-changed")) => VERSION,
        (409, Some("bot-operator-changed")) => OPERATOR,
        (409, _) => STALE,
        _ => return None,
    })
}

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
    /// The bot as it is now, unless it is not what was reviewed any more.
    fn reviewed(&self, was: &Self, app: &str) -> ResultWire<&Entry> {
        let find = |list: &Self| list.bots.iter().position(|e| e.app.id == app);
        let entry = &self.bots[find(self).ok_or(GONE)?];
        let mut previous = was.bots[find(was).ok_or(GONE)?].clone();
        previous.app.online = entry.app.online;
        if previous.app.operator != entry.app.operator {
            return Err(OPERATOR);
        }
        if previous != *entry {
            return Err(VERSION);
        }
        if was.server != self.server || was.name != self.name || was.channels != self.channels {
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
    let status = reply.status().as_u16();
    let code = if status == 409 {
        let problem: serde_json::Value = crate::http::decode(reply).await.unwrap_or_default();
        problem["code"].as_str().map(str::to_owned)
    } else {
        None
    };
    if let Some(why) = refusal(status, code.as_deref()) {
        return Err(why);
    }
    crate::http::status(status)?;
    Ok(Arc::new(list(api, scope).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_review_says_what_changed_since_it_was_read() {
        let party = |name: &str| Party {
            name: name.into(),
            url: "https://op.test".into(),
        };
        let was = Catalogue {
            server: "s".into(),
            name: "Ognisko".into(),
            channels: vec![("c1".into(), "ogólny".into())],
            bots: vec![Entry {
                app: App {
                    id: "b".into(),
                    slug: "b".into(),
                    name: "Kostka".into(),
                    description: String::new(),
                    author: party("Ola"),
                    operator: party("Ola"),
                    version: "1.0".into(),
                    enabled: true,
                    online: false,
                    commands: vec![],
                },
                installation: None,
            }],
        };
        let after = |change: fn(&mut Catalogue)| {
            let mut now = was.clone();
            change(&mut now);
            now.reviewed(&was, "b").err()
        };
        assert_eq!(after(|c| c.bots[0].app.online = true), None);
        assert_eq!(
            after(|c| c.bots[0].app.version = "2.0".into()),
            Some(VERSION)
        );
        assert_eq!(
            after(|c| c.bots[0].app.operator.name = "Kuba".into()),
            Some(OPERATOR)
        );
        assert_eq!(after(|c| c.channels.clear()), Some(STALE));
        assert_eq!(after(|c| c.bots.clear()), Some(GONE));
    }
}
