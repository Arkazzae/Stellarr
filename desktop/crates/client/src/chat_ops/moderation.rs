//! Each mutation checks the current server and signed-in identity. The
//! server then applies role hierarchy, overrides and fresh-proof requirements.
use super::{
    admin::{Menu, Role},
    *,
};
use stellarr_cache::{Author, Scope};
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Task {
    Members,
    Invites,
    Bans,
    CreateInvite,
    InviteFriends(String),
    SendInvite(String, String),
    Revoke(String),
    Assign(String, String),
    Kick(String),
    Ban(String, String),
    Unban(String),
    DeleteRole(String),
    DeleteChannel(String),
}
#[derive(Debug)]
pub enum View {
    Members(Vec<Member>, Vec<Role>, Vec<String>),
    Invites(Vec<Invite>),
    Friends(String, String, Vec<(crate::social::User, bool)>),
    Created(Invite),
    Bans(Vec<Ban>),
    Done,
    ChannelDeleted,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub user: Author,
    pub role_id: String,
    #[serde(default)]
    pub joined_at: String,
    pub role_ids: Vec<String>,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Invite {
    pub id: String,
    pub url: String,
    pub uses: u64,
    pub created_by_name: String,
    pub expires_at: Option<String>,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ban {
    pub user_id: String,
    pub display_name: String,
    pub reason: String,
}

pub(super) async fn execute(api: &Api, scope: &Scope, task: Task) -> ResultWire<View> {
    let base = format!("{}/api/admin", api.origin);
    let get = |name: &str| api.session(api.client.get(format!("{base}/{name}")));
    let menu: Menu =
        read(api.session(api.client.get(format!("{}/api/bootstrap", api.origin)))).await?;
    if !menu.matches(scope) {
        return Err(INVALID);
    }
    let can = |p: &str| {
        menu.permissions
            .iter()
            .any(|k| k == p || k == "administrator")
    };
    let allowed = match &task {
        Task::Members => can("moderateMembers") || can("manageBans") || can("manageMembers"),
        Task::CreateInvite => can("createInvite"),
        Task::Invites | Task::Revoke(_) | Task::InviteFriends(_) | Task::SendInvite(..) => {
            can("manageServer")
        }
        Task::Assign(..) => can("manageMembers"),
        Task::Kick(_) => can("moderateMembers"),
        Task::Ban(..) | Task::Unban(_) | Task::Bans => can("manageBans"),
        Task::DeleteRole(_) => can("manageRoles"),
        Task::DeleteChannel(_) => can("manageChannels"),
    };
    if !allowed {
        return Err(crate::ACCESS);
    }
    let target = |user: &str| {
        if valid_id(user) && user != scope.user_id {
            Ok(())
        } else {
            Err(INVALID)
        }
    };
    let delete = |kind: &str, id: &str| {
        if !valid_id(id) {
            return Err(INVALID);
        }
        Ok(api.client.delete(format!("{base}/{kind}/{id}")))
    };
    let mutation = match task {
        Task::Members => {
            let members: Vec<Member> = read(get("members")).await?;
            let roles: Vec<Role> = read(get("roles")).await?;
            return Ok(View::Members(members, roles, menu.permissions));
        }
        Task::Bans => return Ok(View::Bans(read(get("bans")).await?)),
        Task::Invites => return Ok(View::Invites(read(get("invites")).await?)),
        Task::CreateInvite => {
            let invite: Invite =
                read(api.session(api.client.post(format!("{base}/invites")).json(&json!({}))))
                    .await?;
            if !valid_id(&invite.id) {
                return Err(INVALID);
            }
            return Ok(View::Created(invite));
        }
        Task::InviteFriends(ref invite) | Task::SendInvite(ref invite, _) => {
            let invites: Vec<Invite> = read(get("invites")).await?;
            if !valid_id(invite) || !invites.iter().any(|i| i.id == *invite) {
                return Err("Zaproszenie już nie jest dostępne.");
            }
            let state: crate::social::State =
                read(api.session(api.client.get(format!("{}/api/social", api.origin)))).await?;
            if let Task::SendInvite(_, ref user) = task {
                target(user)?;
                if menu.contains_member(user) || !state.friends.iter().any(|f| f.user.id == *user) {
                    return Err("Odśwież listę znajomych.");
                }
                api.client
                    .post(format!("{base}/invites/{invite}/members/{user}"))
            } else {
                let mut people: Vec<_> = state
                    .friends
                    .into_iter()
                    .map(|f| {
                        let joined = menu.contains_member(&f.user.id);
                        (f.user, joined)
                    })
                    .collect();
                people.sort_by(|(a, joined), (b, other)| {
                    joined
                        .cmp(other)
                        .then_with(|| a.display_name.cmp(&b.display_name))
                });
                return Ok(View::Friends(invite.clone(), menu.server.name, people));
            }
        }
        Task::Revoke(id) => delete("invites", &id)?,
        Task::Assign(user, role) => {
            target(&user)?;
            if !valid_id(&role) {
                return Err(INVALID);
            }
            api.client
                .patch(format!("{base}/members/{user}/role"))
                .json(&json!({"roleId":role}))
        }
        Task::Kick(id) => {
            target(&id)?;
            delete("members", &id)?
        }
        Task::Ban(id, reason) => {
            target(&id)?;
            let reason = (!reason.is_empty()).then_some(reason);
            api.client
                .post(format!("{base}/members/{id}/ban"))
                .json(&json!({"reason":reason}))
        }
        Task::Unban(id) => delete("bans", &id)?,
        Task::DeleteRole(id) => {
            let roles: Vec<Role> = read(get("roles")).await?;
            if !roles
                .iter()
                .any(|r| r.id == id && !r.is_owner && !r.is_system)
            {
                return Err(crate::ACCESS);
            }
            delete("roles", &id)?
        }
        Task::DeleteChannel(id) => {
            if !menu.channels.iter().any(|c| c.id == id)
                || !menu.channels.iter().any(|c| c.id != id && c.kind == "text")
            {
                return Err("Pozostaw przynajmniej jeden kanał tekstowy.");
            }
            checked(api.session(delete("channels", &id)?)).await?;
            return Ok(View::ChannelDeleted);
        }
    };
    checked(api.session(mutation)).await?;
    Ok(View::Done)
}
