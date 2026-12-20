use super::*;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub id: String,
    pub username: String,
    pub display_name: String,
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub user: Person,
    role_id: String,
    joined_at: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerKey {
    pub id: String,
    pub name: String,
}
#[derive(Debug)]
pub struct Directory {
    pub server: ServerKey,
    pub people: Vec<Member>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Delete(ServerKey),
    Transfer(ServerKey, Member),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verified(Change);
impl Change {
    pub fn phrase(&self) -> String {
        match self {
            Self::Delete(s) => format!("USUŃ {}", s.name),
            Self::Transfer(_, m) => format!("PRZEKAŻ @{}", m.user.username),
        }
    }
    pub fn verify(self, text: &str) -> Option<Verified> {
        (text == self.phrase()).then_some(Verified(self))
    }
}
#[derive(Debug)]
pub enum View {
    Review(Directory),
    Changed { deleted: bool },
}
async fn directory(api: &Api, scope: &Scope) -> ResultWire<Directory> {
    let menu = access::menu(api, scope).await?;
    let get = |url: &str| api.session(api.client.get(format!("{}/api/admin/{url}", api.origin)));
    let roles: Vec<Role> = read(get("roles")).await?;
    let mut people: Vec<Member> = read(get("members")).await?;
    let mut owners = people
        .iter()
        .filter(|m| roles.iter().any(|r| r.id == m.role_id && r.is_owner));
    if owners.next().is_none_or(|m| m.user.id != scope.user_id) || owners.next().is_some() {
        return Err("Dostęp tylko dla właściciela serwera.");
    }
    let mut seen = std::collections::HashSet::new();
    if people
        .iter()
        .any(|m| !valid_id(&m.user.id) || !seen.insert(&m.user.id))
    {
        return Err(INVALID);
    }
    people.retain(|m| m.user.id != scope.user_id && m.user.id != "system");
    Ok(Directory {
        server: ServerKey {
            id: menu.server.id,
            name: menu.server.name,
        },
        people,
    })
}
pub(super) async fn execute(
    api: &Api,
    scope: &Scope,
    verified: Option<Box<Verified>>,
) -> ResultWire<View> {
    let current = directory(api, scope).await?;
    let Some(change) = verified else {
        return Ok(View::Review(current));
    };
    let base = format!("{}/api/admin/server", api.origin);
    let (req, deleted) = match change.0 {
        Change::Delete(s) if s == current.server => (api.client.delete(base), true),
        Change::Transfer(s, m) if s == current.server && current.people.contains(&m) => (
            api.client
                .post(format!("{base}/transfer"))
                .json(&json!({"userId":m.user.id})),
            false,
        ),
        _ => return Err("Dane zmieniły się. Otwórz ponownie ustawienia właściciela."),
    };
    let response = api.session(req).send().await.map_err(|_| NETWORK)?;
    match response.status().as_u16() {
        409 if deleted => return Err("Nie można usunąć serwera głównego instancji."),
        403 => return Err("Sprawdź własność serwera. Może być wymagane ponowne logowanie z MFA."),
        code => crate::http::status(code)?,
    }
    Ok(View::Changed { deleted })
}
