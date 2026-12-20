//! Only creation and rotation return credentials. Keep them out of command
//! history, labels, diagnostics and the list view.
use super::*;
use crate::social::Secret;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Hook {
    pub id: String,
    pub name: String,
    pub channel_id: String,
    pub created_at: String,
    pub rotated_at: Option<String>,
}
#[derive(Debug, Deserialize)]
pub struct Listing {
    pub webhooks: Vec<Hook>,
    pub enabled: bool,
    pub limit: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    List,
    Create(String, String),
    Rename(Hook, String),
    Rotate(Hook),
    Delete(Hook),
}
#[derive(Debug)]
pub enum View {
    List(Listing, Vec<Room>),
    Issued(Hook, Secret),
    Saved,
}
const STALE: &str = "Webhook zmienił się. Odśwież listę.";
fn issued(origin: &str, hook: &Hook, url: String) -> ResultWire<Secret> {
    let secret = Secret::new(url);
    let prefix = format!("{origin}/api/webhooks/{}/", id(&hook.id)?);
    let token = secret.reveal().strip_prefix(&prefix).ok_or(INVALID)?;
    if token.len() != 43
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(INVALID);
    }
    Ok(secret)
}
pub(super) async fn execute(api: &Api, scope: &Scope, action: Action) -> ResultWire<View> {
    let base = format!("{}/api/admin/webhooks", api.origin);
    let menu = access::menu(api, scope).await?;
    let rooms: Vec<_> = menu
        .channels
        .into_iter()
        .filter(|r| r.kind == "text")
        .collect();
    let current: Listing = read(api.session(api.client.get(&base)))
        .await
        .map_err(|e| {
            if e == crate::ACCESS {
                "Tylko właściciel serwera może zarządzać webhookami."
            } else {
                e
            }
        })?;
    if current
        .webhooks
        .iter()
        .any(|h| !valid_id(&h.id) || !rooms.iter().any(|r| r.id == h.channel_id))
    {
        return Err(INVALID);
    }
    let path = |h: &Hook| {
        if current.webhooks.contains(h) {
            Ok(format!("{base}/{}", h.id))
        } else {
            Err(STALE)
        }
    };
    let (req, channel, existing) = match action {
        Action::List => return Ok(View::List(current, rooms)),
        Action::Create(channel, name)
            if current.enabled
                && current.webhooks.len() < current.limit
                && rooms.iter().any(|r| r.id == channel)
                && !name.trim().is_empty() =>
        {
            (
                api.client
                    .post(&base)
                    .json(&json!({"channelId":channel,"name":name})),
                channel,
                None,
            )
        }
        Action::Rotate(h) => (
            api.client.post(format!("{}/rotate", path(&h)?)),
            h.channel_id,
            Some(h.id),
        ),
        Action::Rename(h, name) if !name.trim().is_empty() => {
            let updated: Hook = read(
                api.session(api.client.patch(path(&h)?))
                    .json(&json!({"name":name})),
            )
            .await?;
            if updated.id != h.id || updated.channel_id != h.channel_id {
                return Err(INVALID);
            }
            return Ok(View::Saved);
        }
        Action::Delete(h) => {
            checked(api.session(api.client.delete(path(&h)?))).await?;
            return Ok(View::Saved);
        }
        _ => return Err("Sprawdź nazwę, kanał, limit i dostępność webhooków."),
    };
    #[derive(Deserialize)]
    struct Issued {
        webhook: Hook,
        url: String,
    }
    let Issued { webhook, url } = read(api.session(req)).await?;
    let secret = issued(&api.origin, &webhook, url)?;
    if webhook.channel_id != channel || existing.is_some_and(|id| id != webhook.id) {
        return Err(INVALID);
    }
    Ok(View::Issued(webhook, secret))
}

#[test]
fn scoped_secret() {
    let hook = Hook {
        id: "w".into(),
        name: "Tests".into(),
        channel_id: "r".into(),
        created_at: String::new(),
        rotated_at: None,
    };
    let token = "A".repeat(43);
    let origin = "https://example.test";
    let url = format!("{origin}/api/webhooks/w/{token}");
    let secret = issued(origin, &hook, url.clone()).unwrap();
    assert!(!format!("{secret:?}").contains(&token));
    for bad in [
        url.replace("/w/", "/x/"),
        url.replace("test", "test.example"),
        format!("{url}?secret"),
    ] {
        assert!(issued(origin, &hook, bad).is_err())
    }
}
