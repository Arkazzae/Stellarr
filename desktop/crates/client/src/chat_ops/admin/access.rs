//! Roles carry tri-state permissions. An absent rule inherits from the parent.
use super::*;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Section {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Channel(String),
    Section(String),
}
impl Target {
    fn path(&self) -> ResultWire<String> {
        let (kind, key) = match self {
            Self::Channel(k) => ("channels", k),
            Self::Section(k) => ("sections", k),
        };
        Ok(format!("admin/{kind}/{}/permissions", id(key)?))
    }
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(untagged, deny_unknown_fields)]
pub enum Subject {
    Role {
        #[serde(rename = "roleId")]
        role_id: String,
    },
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Rule {
    #[serde(flatten)]
    pub subject: Subject,
    pub allow: Vec<String>,
    pub deny: Vec<String>,
}
/// A line of the audit log. An older one has only its sentence, in the
/// server's language; a newer one also has the parts a client says it with.
#[derive(Clone, Debug, Deserialize)]
pub struct Entry {
    pub id: String,
    pub at: String,
    pub summary: String,
    #[serde(default)]
    pub actor: Option<Actor>,
    /// What was done, such as `role.update` or `member.ban`.
    #[serde(default)]
    pub action: Option<String>,
    #[serde(default)]
    pub target: Option<Audited>,
    #[serde(default)]
    pub changes: Option<Vec<Change>>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Actor {
    pub id: String,
    #[serde(rename = "displayName")]
    pub display_name: String,
}
/// What an audited action was done to, by the name it had then.
#[derive(Clone, Debug, Deserialize)]
pub struct Audited {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub name: Option<String>,
}
/// One field an audited action changed. Values are names as they were, or
/// fixed tokens such as `public`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Change {
    pub field: String,
    pub from: Option<String>,
    pub to: Option<String>,
    /// Permission names, for the fields that hold permissions.
    pub added: Option<Vec<String>>,
    pub removed: Option<Vec<String>>,
    pub from_color: Option<String>,
    pub to_color: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Section(Option<String>, String),
    Arrange(Section),
    Shift(Vec<Section>, usize, bool),
    ConfirmDelete(Section),
    Delete(Section),
    List(Target),
    Save(Target, Rule),
    Audit(Option<String>),
}
#[derive(Debug)]
pub enum View {
    Section(Section),
    Layout(Vec<Section>, usize),
    ConfirmDelete(Section),
    Deleted,
    Rules(Target, String, Vec<Role>, Vec<Rule>),
    Saved(Target, Subject),
    Audit(Vec<Entry>),
}

pub(super) async fn menu(api: &Api, scope: &Scope) -> ResultWire<Menu> {
    let menu: Menu =
        read(api.session(api.client.get(format!("{}/api/bootstrap", api.origin)))).await?;
    if !menu.matches(scope) || menu.server.id != api.server {
        return Err(INVALID);
    }
    Ok(menu)
}
impl Target {
    fn title(&self, m: &Menu) -> ResultWire<String> {
        match self {
            Self::Channel(k) => m
                .channels
                .iter()
                .find(|c| c.id == *k)
                .map(|c| format!("#{}", c.name)),
            Self::Section(k) => m
                .sections
                .iter()
                .find(|s| s.id == *k)
                .map(|s| format!("Sekcja {}", s.name)),
        }
        .ok_or(INVALID)
    }
}
/// The answer to deleting a section that still has channels.
pub const NOT_EMPTY: &str = "Można usunąć tylko pustą sekcję.";
const STALE: &str = "Lista sekcji zmieniła się. Otwórz ustawienia ponownie.";
fn reordered(
    current: &[Section],
    seen: &[Section],
    index: usize,
    up: bool,
) -> ResultWire<(Vec<Section>, usize)> {
    let mut ids = std::collections::HashSet::new();
    if current != seen
        || !current.iter().all(|s| valid_id(&s.id) && ids.insert(&s.id))
        || index >= current.len()
    {
        return Err(STALE);
    }
    let next = if up {
        index.checked_sub(1)
    } else {
        index.checked_add(1)
    }
    .filter(|i| *i < current.len())
    .ok_or(STALE)?;
    let mut sections = current.to_vec();
    sections.swap(index, next);
    Ok((sections, next))
}

pub(super) async fn execute(api: &Api, scope: &Scope, action: Action) -> ResultWire<View> {
    let url = |suffix: &str| format!("{}/api/{suffix}", api.origin);
    let get = |suffix: &str| api.session(api.client.get(url(suffix)));
    Ok(match action {
        Action::Arrange(section) => {
            let sections = menu(api, scope).await?.sections;
            let index = sections.iter().position(|s| s == &section).ok_or(STALE)?;
            View::Layout(sections, index)
        }
        Action::Shift(seen, index, up) => {
            let current = menu(api, scope).await?.sections;
            let (sections, next) = reordered(&current, &seen, index, up)?;
            let ids: Vec<_> = sections.iter().map(|s| &s.id).collect();
            checked(
                api.session(api.client.put(url("admin/sections/order")))
                    .json(&json!({"sectionIds":ids})),
            )
            .await?;
            View::Layout(sections, next)
        }
        Action::ConfirmDelete(section) => View::ConfirmDelete(section),
        Action::Delete(section) => {
            if !menu(api, scope).await?.sections.contains(&section) {
                return Err(STALE);
            }
            let path = format!("admin/sections/{}", id(&section.id)?);
            let result = api
                .session(api.client.delete(url(&path)))
                .send()
                .await
                .map_err(|_| NETWORK)?;
            if result.status().as_u16() == 409 {
                return Err(NOT_EMPTY);
            }
            crate::http::status(result.status().as_u16())?;
            View::Deleted
        }
        Action::Section(key, name) => {
            let req = match &key {
                Some(k) => api.client.patch(url(&format!("admin/sections/{}", id(k)?))),
                None => api.client.post(url("admin/sections")),
            };
            let section: Section = read(api.session(req.json(&json!({"name":name})))).await?;
            id(&section.id)?;
            if key.is_some_and(|k| k != section.id) {
                return Err(INVALID);
            }
            View::Section(section)
        }
        Action::List(target) => {
            let title = target.title(&menu(api, scope).await?)?;
            let rules: Vec<Rule> = read(get(&target.path()?)).await?;
            let roles: Vec<Role> = read(get("admin/roles")).await?;
            if roles.iter().any(|r| !valid_id(&r.id))
                || rules
                    .iter()
                    .any(|r| !matches!(&r.subject,Subject::Role{role_id} if valid_id(role_id)))
            {
                return Err(INVALID);
            }
            View::Rules(target, title, roles, rules)
        }
        Action::Save(target, rule) => {
            target.title(&menu(api, scope).await?)?;
            let roles: Vec<Role> = read(get("admin/roles")).await?;
            let suffix = match &rule.subject {
                Subject::Role { role_id }
                    if roles.iter().any(|r| r.id == *role_id && !r.is_owner) =>
                {
                    id(role_id)?.to_owned()
                }
                _ => return Err(INVALID),
            };
            let path = url(&format!("{}/{suffix}", target.path()?));
            if rule.allow.is_empty() && rule.deny.is_empty() {
                checked(api.session(api.client.delete(path))).await?;
            } else {
                if rule.allow.iter().any(|k| rule.deny.contains(k))
                    || rule.allow.iter().chain(&rule.deny).any(|k| {
                        matches!(
                            k.as_str(),
                            "administrator" | "createEvents" | "manageEvents"
                        )
                    })
                {
                    return Err(INVALID);
                }
                let body = json!({"allow":rule.allow,"deny":rule.deny});
                let saved: Rule = read(api.session(api.client.put(path).json(&body))).await?;
                if saved.subject != rule.subject {
                    return Err(INVALID);
                }
            }
            View::Saved(target, rule.subject)
        }
        Action::Audit(before) => {
            let mut req = get("admin/audit");
            if let Some(at) = before {
                req = req.query(&[("before", at)]);
            }
            View::Audit(read(req).await?)
        }
    })
}

#[test]
fn rejects_ambiguous_subjects() {
    for data in [
        json!({"roleId":"r","userId":"u","allow":[],"deny":[]}),
        json!({"allow":[],"deny":[]}),
    ] {
        assert!(serde_json::from_value::<Rule>(data).is_err());
    }
}

#[test]
fn section_moves_require_current_unique_lists_and_valid_neighbors() {
    let sections = ["a", "b"].map(|s| Section {
        id: s.into(),
        name: s.into(),
    });
    let (shifted, index) = reordered(&sections, &sections, 0, false).unwrap();
    assert_eq!(index, 1);
    assert_eq!(shifted[1], sections[0]);
    assert!(reordered(&sections, &shifted, 1, true).is_err());
    assert!(reordered(&sections, &sections, 0, true).is_err());
    assert!(reordered(&sections, &sections, 1, false).is_err());
    let dup = vec![sections[0].clone(); 2];
    assert!(reordered(&dup, &dup, 0, false).is_err());
}
