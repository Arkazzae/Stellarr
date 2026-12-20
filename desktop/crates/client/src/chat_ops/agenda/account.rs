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
    fn valid(&self) -> bool {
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Edit(String, String),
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
    if !rows
        .iter()
        .any(|m| m.id == expected.id && *m.version() == *expected)
    {
        return Err("Wiadomość zmieniono lub usunięto. Otwórz ponownie kolejkę.");
    }
    if let Some(id) = &expected.conversation
        && !matches!(change, Change::Cancel)
        && (!vault.plain(id)
            || !crate::social::state(api)
                .await?
                .conversations
                .iter()
                .any(|c| c.id == *id && c.plain()))
    {
        return Err("Nie można wysłać zaplanowanej wiadomości do zabezpieczonej rozmowy.");
    }
    let url = format!("{}/api/scheduled/{}", api.origin, expected.id);
    let title = match change {
        Change::Edit(content, at) => {
            if expected.state != "pending" {
                return Err(INVALID);
            }
            let saved: Scheduled = read(
                api.session(api.client.patch(url))
                    .json(&json!({"content":content,"sendAt":utc(&at)?})),
            )
            .await?;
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
        Change::Cancel => {
            checked(api.session(api.client.delete(url))).await?;
            "Usunięto z kolejki"
        }
        Change::Deliver => {
            checked(api.session(api.client.post(format!("{url}/send")))).await?;
            "Wysłano wiadomość"
        }
    };
    Ok(View::Changed(title, Request::AccountQueue))
}
