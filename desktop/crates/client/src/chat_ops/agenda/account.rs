//! Operations on the authenticated author's private, cross-server queue.
//! Keep the channel-only and conversation-only APIs strict even when the
//! active channel and the destination happen to be on the same server.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    id: String,
    server: Option<String>,
    channel: Option<String>,
    conversation: Option<String>,
    content: Option<String>,
    send_at: String,
    state: String,
}
impl Scheduled {
    pub fn version(&self) -> Box<Version> {
        Box::new(Version {
            id: self.id.clone(),
            server: self.target.server_id.clone(),
            channel: self.target.channel_id.clone(),
            conversation: self.target.conversation_id.clone(),
            content: self.content.clone(),
            send_at: self.send_at.clone(),
            state: self.state.clone(),
        })
    }
    pub(crate) fn valid(&self) -> bool {
        let t = &self.target;
        valid_id(&self.id)
            && matches!(self.state.as_str(), "pending" | "failed")
            && match t.kind.as_str() {
                "channel" => {
                    t.channel_id.as_deref().is_some_and(valid_id)
                        && t.server_id.as_deref().is_none_or(valid_id)
                        && t.conversation_id.is_none()
                }
                "conversation" => {
                    t.conversation_id.as_deref().is_some_and(valid_id)
                        && t.channel_id.is_none()
                        && t.server_id.is_none()
                }
                _ => false,
            }
    }
}

/// The refusal of a change to a row that is no longer as it was seen.
pub const CHANGED: &str = "Wiadomość zmieniono lub usunięto. Otwórz ponownie kolejkę.";

/// What can be done to a waiting message. A new text and a new time go
/// separately, as the web sends them: a text kept with its old time would
/// be refused once that time is less than a minute away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// New words, the time kept.
    Edit(String),
    /// A new time as a UTC minute, "YYYY-MM-DD HH:MM", the words kept.
    Move(String),
    Cancel,
    Deliver,
}

pub(super) async fn list(api: &Api) -> ResultWire<Vec<Scheduled>> {
    let rows: Vec<Scheduled> =
        read(api.session(api.client.get(format!("{}/api/scheduled", api.origin)))).await?;
    if !rows.iter().all(Scheduled::valid) {
        return Err(INVALID);
    }
    Ok(rows)
}

pub(crate) async fn apply(
    api: &Api,
    vault: &crate::e2ee::Vault,
    expected: &Version,
    change: Change,
) -> ResultWire<View> {
    let rows = list(api).await?;
    let gone = || Ok(View::Changed("Usunięto z kolejki", Request::AccountQueue));
    match rows.iter().find(|m| m.id == expected.id) {
        Some(row) if *row.version() == *expected => {}
        // Already gone is what was asked for.
        None if change == Change::Cancel => return gone(),
        _ => return Err(CHANGED),
    }
    if let Some(id) = &expected.conversation
        && !matches!(change, Change::Cancel)
        && !crate::social::state(api)
            .await?
            .conversations
            .iter()
            .any(|c| c.id == *id && c.takes_plain() && vault.plain_for(id, &c.peer.id))
    {
        return Err(refused::ENCRYPTED);
    }
    let url = format!("{}/api/scheduled/{}", api.origin, expected.id);
    let edit = match &change {
        Change::Edit(content) => Some(json!({ "content": content })),
        Change::Move(at) => Some(json!({ "sendAt": utc(at)? })),
        Change::Cancel | Change::Deliver => None,
    };
    let title = match (change, edit) {
        (_, Some(body)) => {
            if expected.state != "pending" {
                return Err(INVALID);
            }
            let request = api.session(api.client.patch(url)).json(&body);
            let saved: Scheduled = crate::http::decode(refused::send(request).await?).await?;
            if !saved.valid()
                || saved.id != expected.id
                || saved.target.server_id != expected.server
                || saved.target.channel_id != expected.channel
                || saved.target.conversation_id != expected.conversation
            {
                return Err(INVALID);
            }
            "Zapisano wiadomość"
        }
        (Change::Cancel, _) => {
            let request = api.session(api.client.delete(url));
            let response = request.send().await.map_err(|_| crate::NETWORK)?;
            if response.status().as_u16() != 404 {
                refused::answer(response).await?;
            }
            return gone();
        }
        _ => {
            refused::send(api.session(api.client.post(format!("{url}/send")))).await?;
            "Wysłano wiadomość"
        }
    };
    Ok(View::Changed(title, Request::AccountQueue))
}
