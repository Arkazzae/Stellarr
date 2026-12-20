//! Access rules are role-scoped. An absent rule inherits from the parent.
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
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub role_id: String,
    pub allow: Vec<String>,
    pub deny: Vec<String>,
}
#[derive(Debug, Deserialize)]
pub struct Entry {
    pub at: String,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Section(Option<String>, String),
    List(Target),
    Save(Target, Rule),
    Audit(Option<String>),
}
#[derive(Debug)]
pub enum View {
    Section(Section),
    Rules(Target, Vec<Role>, Vec<Rule>),
    Saved(Target),
    Audit(Vec<Entry>),
}

pub(super) async fn execute(api: &Api, action: Action) -> ResultWire<View> {
    let url = |suffix: &str| format!("{}/api/{suffix}", api.origin);
    let get = |suffix: &str| api.session(api.client.get(url(suffix)));
    Ok(match action {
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
            let rules: Vec<Rule> = read(get(&target.path()?)).await?;
            let roles: Vec<Role> = read(get("admin/roles")).await?;
            if roles.iter().any(|r| !valid_id(&r.id)) || rules.iter().any(|r| !valid_id(&r.role_id))
            {
                return Err(INVALID);
            }
            View::Rules(target, roles, rules)
        }
        Action::Save(target, rule) => {
            let path = url(&format!("{}/{}", target.path()?, id(&rule.role_id)?));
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
                if saved.role_id != rule.role_id {
                    return Err(INVALID);
                }
            }
            View::Saved(target)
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
