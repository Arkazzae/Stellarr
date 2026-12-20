use super::*;
use crate::social::Secret;
mod credentials;
pub(crate) use credentials::change_password;
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Overview,
    Activity,
    Reverify,
    Password(Secret, Secret),
    FirstPassword(Secret),
    Email(Secret, Option<Secret>),
    ConfirmEmail(Secret),
    Unlink(String, Option<Secret>),
    Enroll,
    RemoveMethod(String),
    Regenerate,
    Revoke(String),
    RevokeOthers,
    Untrust(String),
}
impl Op {
    pub fn restarts_session(&self) -> bool {
        matches!(
            self,
            Self::Enroll
                | Self::RemoveMethod(_)
                | Self::Regenerate
                | Self::Reverify
                | Self::Password(..)
        )
    }
}
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub device: String,
    pub current: bool,
    pub last_seen_at: String,
    pub ip_address: String,
}
#[derive(Deserialize, Debug)]
pub struct Method {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub pending: bool,
}
#[derive(Deserialize, Debug)]
pub struct Trusted {
    pub id: String,
    #[serde(default)]
    pub name: String,
}
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub has_password: bool,
    pub identities: Vec<Identity>,
    pub identity_providers: Vec<Provider>,
    pub methods: Vec<Method>,
    pub remaining_recovery_codes: u32,
    pub trusted_devices: Vec<Trusted>,
}
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    pub id: String,
    pub name: String,
    pub created_at: String,
}
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    pub display_name: String,
}
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub kind: String,
    pub detail: String,
    pub created_at: String,
    pub device: String,
    pub ip_address: String,
}
#[derive(Debug)]
pub struct View {
    pub activity: Option<Vec<Entry>>,
    pub message: Option<&'static str>,
    pub account: Account,
    pub sessions: Vec<Session>,
}
pub(super) async fn execute(api: &Api, op: Op) -> ResultWire<View> {
    let url = format!("{}/api/me/security", api.origin);
    let list = || read::<Vec<Session>>(api.session(api.client.get(format!("{url}/sessions"))));
    let mut activity = None;
    let mut message = None;
    let req = match op {
        Op::Activity => {
            activity = Some(read(api.session(api.client.get(format!("{url}/events")))).await?);
            None
        }
        Op::FirstPassword(_) | Op::Email(..) | Op::ConfirmEmail(_) | Op::Unlink(..) => {
            message = Some(credentials::apply(api, op).await?);
            None
        }
        Op::Overview => None,
        Op::Revoke(id)
            if valid_id(&id) && list().await?.iter().any(|s| s.id == id && !s.current) =>
        {
            Some(api.client.delete(format!("{url}/sessions/{id}")))
        }
        Op::RevokeOthers => Some(api.client.post(format!("{url}/sessions/revoke-others"))),
        Op::Untrust(id) if valid_id(&id) => Some(api.client.delete(format!("{url}/trusted/{id}"))),
        _ => return Err(INVALID),
    };
    if let Some(req) = req {
        checked(api.session(req)).await?;
    }
    Ok(View {
        activity,
        message,
        account: read(api.session(api.client.get(&url))).await?,
        sessions: list().await?,
    })
}
