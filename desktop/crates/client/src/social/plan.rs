//! Direct queues share the account agenda format, but a channel's management
//! permissions must never be enough to operate on an unrelated conversation.
use super::*;
use crate::chat_ops::agenda::{Scheduled, utc};

#[derive(PartialEq, Eq, Clone)]
pub enum Plan {
    New {
        content: String,
        at: String,
        paths: Vec<std::path::PathBuf>,
    },
    List,
    Edit(String, String, String),
    Cancel(String),
    Deliver(String),
}

fn here(m: &Scheduled, id: &str) -> bool {
    valid_id(&m.id)
        && m.target.kind == "conversation"
        && m.target.conversation_id.as_deref() == Some(id)
        && m.target.channel_id.is_none()
        && m.target.server_id.is_none()
}

pub(crate) async fn rows(api: &Api, id: &str) -> ResultWire<Vec<Scheduled>> {
    let all: Vec<Scheduled> =
        read(api.session(api.client.get(format!("{}/api/scheduled", api.origin)))).await?;
    Ok(all.into_iter().filter(|m| here(m, id)).collect())
}

pub(super) async fn change(
    api: &Api,
    vault: &crate::e2ee::Vault,
    id: &str,
    peer: &str,
    plan: Plan,
) -> ResultWire<View> {
    identifier(id)?;
    let mut list = rows(api, id).await?;
    let item = match &plan {
        Plan::List => return Ok(View::Schedule(id.into(), list)),
        Plan::New { .. } => return Err(INVALID),
        Plan::Edit(k, ..) | Plan::Cancel(k) | Plan::Deliver(k) => k,
    };
    let i = list
        .iter()
        .position(|m| m.id == *item)
        .ok_or("Tej wiadomości nie ma już w kolejce.")?;
    let url = format!("{}/api/scheduled/{}", api.origin, identifier(item)?);
    if !matches!(plan, Plan::Cancel(_)) {
        if !vault.plain_for(id, peer) {
            return Err(INVALID);
        }
        plain_call(api, id, peer).await?;
    }
    match plan {
        Plan::Edit(k, text, time) => {
            let saved: Scheduled = read(
                api.session(api.client.patch(url))
                    .json(&json!({"content":text,"sendAt":utc(&time)?})),
            )
            .await?;
            if !here(&saved, id) || saved.id != k {
                return Err(INVALID);
            }
            list[i] = saved;
        }
        Plan::Cancel(_) => {
            checked(api.session(api.client.delete(url))).await?;
            list.remove(i);
        }
        Plan::Deliver(_) => {
            checked(api.session(api.client.post(format!("{url}/send")))).await?;
            list.remove(i);
        }
        _ => return Err(INVALID),
    }
    Ok(View::Schedule(id.into(), list))
}

pub(super) async fn create(
    api: &Api,
    vault: &crate::e2ee::Vault,
    id: String,
    peer: String,
    text: String,
    at: String,
    files: Vec<String>,
) -> ResultWire<View> {
    identifier(&id)?;
    if !vault.plain_for(&id, &peer) {
        return Err(INVALID);
    }
    plain_call(api, &id, &peer).await?;
    let url = format!("{}/api/social/conversations/{id}/scheduled", api.origin);
    let response = api
        .session(api.client.post(url))
        .json(&json!({"content":text,"sendAt":at,"attachmentIds":files}))
        .send()
        .await
        .map_err(|_| "Sprawdź kolejkę przed ponowną próbą.")?;
    crate::http::status(response.status().as_u16())?;
    let saved: Scheduled = crate::http::decode(response).await?;
    if !here(&saved, &id)
        || saved.attachments.len() != files.len()
        || saved.attachments.iter().any(|a| !files.contains(&a.id))
    {
        return Err(INVALID);
    }
    Ok(View::Queued(id))
}

pub(crate) async fn emoji(api: &Api) -> ResultWire<View> {
    #[derive(Deserialize)]
    struct Item {
        shortcode: String,
    }
    let list: Vec<Item> =
        read(api.session(api.client.get(format!("{}/api/emoji", api.origin)))).await?;
    Ok(View::Emoji(
        list.into_iter()
            .map(|e| e.shortcode)
            .filter(|s| s.starts_with(':') && s.ends_with(':') && s.len() <= 66)
            .collect(),
    ))
}
