use super::*;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Participant {
    pub user_id: String,
    pub display_name: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Channel {
    pub id: String,
    pub name: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub member: Participant,
    pub from: Channel,
    pub to: Option<Channel>,
}
#[derive(Debug)]
pub struct Roster {
    pub channels: Vec<Channel>,
    pub people: BTreeMap<String, Vec<Participant>>,
}
#[derive(Deserialize)]
struct Snapshot {
    #[serde(flatten)]
    menu: Menu,
    voice: BTreeMap<String, Vec<Participant>>,
}
impl Roster {
    fn contains(&self, change: &Change) -> bool {
        self.channels.contains(&change.from)
            && self
                .people
                .get(&change.from.id)
                .is_some_and(|members| members.contains(&change.member))
            && change
                .to
                .as_ref()
                .is_none_or(|to| to.id != change.from.id && self.channels.contains(to))
    }
}
async fn load(api: &Api, scope: &Scope) -> ResultWire<Roster> {
    let Snapshot { menu, mut voice } =
        read(api.session(api.client.get(format!("{}/api/bootstrap", api.origin)))).await?;
    if !menu.matches(scope) || api.server != menu.server.id {
        return Err(INVALID);
    }
    let channels = menu
        .channels
        .into_iter()
        .filter(|r| r.kind == "voice")
        .map(|r| Channel {
            id: r.id,
            name: r.name,
        })
        .collect();
    for occupants in voice.values_mut() {
        occupants.retain(|p| p.user_id != scope.user_id && valid_id(&p.user_id))
    }
    Ok(Roster {
        channels,
        people: voice,
    })
}
pub(super) async fn execute(
    api: &Api,
    scope: &Scope,
    change: Option<Box<Change>>,
) -> ResultWire<Roster> {
    let current = load(api, scope).await?;
    let Some(change) = change else {
        return Ok(current);
    };
    if !current.contains(&change) {
        return Err("Lista rozmówców zmieniła się. Sprawdź kanały ponownie.");
    }
    let url = format!(
        "{}/api/admin/channels/{}/members/{}",
        api.origin, change.from.id, change.member.user_id
    );
    let req = match change.to {
        None => api.client.delete(url),
        Some(to) => api
            .client
            .patch(url)
            .json(&json!({"targetChannelId":to.id})),
    };
    checked(api.session(req)).await?;
    load(api, scope).await
}
