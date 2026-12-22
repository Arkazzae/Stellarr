//! A message for later in a plain conversation. What waits is listed and
//! changed through the author's one list, as on the web; a conversation has
//! no list of its own here.
use super::*;
use crate::chat_ops::agenda::{Scheduled, refused};

/// The words, the UTC minute and the files of a message for later.
#[derive(PartialEq, Eq, Clone)]
pub struct Plan {
    pub content: String,
    pub at: String,
    pub files: Vec<crate::chat_ops::uploads::Waiting>,
}

fn here(m: &Scheduled, id: &str) -> bool {
    valid_id(&m.id)
        && m.target.kind == "conversation"
        && m.target.conversation_id.as_deref() == Some(id)
        && m.target.channel_id.is_none()
        && m.target.server_id.is_none()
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
        return Err(refused::ENCRYPTED);
    }
    let lock = vault.interlock();
    let plain = plain_call(api, &lock, &id, &peer).await;
    plain.map_err(|why| match why {
        crate::e2ee::PLAIN_REFUSED if lock.protects(&id) => refused::ENCRYPTED,
        crate::e2ee::PLAIN_REFUSED => refused::FORBIDDEN,
        why => why,
    })?;
    let url = format!("{}/api/social/conversations/{id}/scheduled", api.origin);
    let request = api
        .session(api.client.post(url))
        .json(&json!({"content":text,"sendAt":at,"attachmentIds":files}));
    let saved: Scheduled = crate::http::decode(refused::send(request).await?).await?;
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
