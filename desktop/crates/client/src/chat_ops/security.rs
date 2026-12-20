use super::*;
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Overview,
    Enroll,
    RemoveMethod(String),
    Regenerate,
    Revoke(String),
    RevokeOthers,
    Untrust(String),
}
impl Op {
    pub fn changes_mfa(&self) -> bool {
        matches!(
            self,
            Self::Enroll | Self::RemoveMethod(_) | Self::Regenerate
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
    pub methods: Vec<Method>,
    pub remaining_recovery_codes: u32,
    pub trusted_devices: Vec<Trusted>,
}
#[derive(Debug)]
pub struct View {
    pub account: Account,
    pub sessions: Vec<Session>,
}
pub(super) async fn execute(api: &Api, op: Op) -> ResultWire<View> {
    let url = format!("{}/api/me/security", api.origin);
    let list = || read::<Vec<Session>>(api.session(api.client.get(format!("{url}/sessions"))));
    let req = match op {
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
        account: read(api.session(api.client.get(&url))).await?,
        sessions: list().await?,
    })
}
