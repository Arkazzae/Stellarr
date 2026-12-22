//! Scope every command and settings request to the authenticated session.
//! The client presents the server's permissions. The API enforces them again
//! at write time, including role hierarchy and fresh authentication.
pub mod access;
pub mod assets;
pub mod bots;
pub mod notices;
pub mod order;
pub mod ownership;
mod startup;
pub mod voice_members;
pub mod wallpaper;
pub mod webhooks;
use super::*;
use serde::Serialize;
use std::collections::BTreeMap;
use stellarr_cache::Scope;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Startup(Option<bool>),
    Picture(assets::Picture, Option<String>, Option<PathBuf>),
    /// A new wallpaper for the account, or none.
    Wallpaper(Option<wallpaper::Source>),
    /// A picture set on the crop card.
    Framed(assets::Place, crate::images::crop::Framed),
    /// Writes the theme to a file with the account's picture, which is at
    /// this address, in it.
    ThemeFile(Box<super::appearance::Theme>, String, PathBuf),
    Ownership(Option<Box<ownership::Verified>>),
    Assets(assets::Action),
    Notices(notices::Source, Option<notices::Edit>),
    VoiceMembers(Option<Box<voice_members::Change>>),
    Order(Option<order::Change>),
    Webhooks(webhooks::Action),
    Bots(bots::Action),
    Access(access::Action),
    Sheet,
    Visibility(bool),
    Account,
    Roles,
    Commands,
    /// `status: None` leaves the custom status as it is on the server.
    Profile {
        display_name: String,
        status: Option<String>,
        bio: String,
        pronouns: String,
    },
    Preference(&'static str, bool),
    /// Several switches that change together, saved in one request.
    Preferences(Vec<(&'static str, bool)>),
    Server(String, String),
    CreateChannel(String, &'static str),
    EditChannel(String, String, String),
    Channel(Box<ChannelChange>),
    Role(Option<String>, String, String, Vec<String>),
    Invoke {
        installation: String,
        name: String,
        args: BTreeMap<String, Argument>,
        nonce: String,
    },
    Status(String),
}
#[derive(Debug)]
pub enum Panel {
    Startup(bool),
    /// The server's icon, just replaced.
    Icon(String),
    Ownership(ownership::View),
    Assets(assets::View),
    Notices(notices::View),
    VoiceMembers(voice_members::Roster),
    Order(std::sync::Arc<order::Layout>),
    Webhooks(webhooks::View),
    Bots(std::sync::Arc<bots::Catalogue>),
    Access(access::View),
    Sheet(Box<Context>),
    Account(Account),
    /// The account after its wallpaper changed, the new picture's stand-in
    /// and whether only the first frame of an animation was kept.
    Wallpaper(Account, Option<std::sync::Arc<str>>, bool),
    /// The theme is written, and whether its picture could be put in it.
    ThemeFile(bool),
    Roles(Vec<Role>),
    Commands(Vec<BotCommand>),
    Interaction(String, String),
    UpdatedServer(Server),
    UpdatedChannel(Room),
    UpdatedRole(Role),
    UpdatedProfile(Account),
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum Argument {
    Number(i64),
    Flag(bool),
    Text(String),
}

#[derive(Debug, Deserialize)]
pub struct Menu {
    pub server: Server,
    pub channels: Vec<Room>,
    #[serde(default)]
    pub sections: Vec<access::Section>,
    pub permissions: Vec<String>,
    #[serde(default)]
    members: Vec<Identity>,
    user: Identity,
}
#[derive(Debug, Deserialize)]
struct Identity {
    id: String,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Server {
    #[serde(rename = "iconUrl")]
    pub icon_url: Option<String>,
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default, rename = "isPublic")]
    pub is_public: bool,
    #[serde(default, rename = "createdAt")]
    pub created_at: String,
}
/// What the server settings sheet reads in one request: the server, its
/// layout and the viewer's permissions, plus each list the viewer's
/// permissions open. A list that is not allowed or fails stays `None`.
#[derive(Debug)]
pub struct Context {
    pub menu: Menu,
    pub roles: Vec<Role>,
    pub members: Vec<super::moderation::Member>,
    pub invites: Option<Vec<super::moderation::Invite>>,
    pub bans: Option<Vec<super::moderation::Ban>>,
    pub audit: Option<Vec<access::Entry>>,
    pub emoji: Option<Vec<assets::Emoji>>,
    pub board: Option<crate::voice::board::Board>,
    pub paces: Vec<Pace>,
}
impl Context {
    /// The member holding the owner role, if the member list was readable.
    pub fn owner(&self) -> Option<&super::moderation::Member> {
        let owner = self.roles.iter().find(|r| r.is_owner)?;
        self.members.iter().find(|m| m.role_id == owner.id)
    }
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Room {
    #[serde(rename = "sectionId")]
    pub section_id: Option<String>,
    pub id: String,
    pub name: String,
    pub topic: String,
    #[serde(default, rename = "userLimit")]
    pub user_limit: usize,
    pub kind: String,
}
/// How a channel paces its messages and how long it stays in the rail once
/// quiet, read beside the layout for the channel settings dialog.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Pace {
    pub id: String,
    #[serde(default)]
    pub slow_mode_seconds: u32,
    #[serde(default)]
    pub hide_after_inactivity_hours: u32,
}
/// A channel to create, or every setting of one to save, as the channel
/// settings dialog edits it. A new channel takes only its name, kind and
/// section; the rest is saved from its settings afterwards.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelChange {
    pub id: Option<String>,
    pub name: String,
    pub kind: &'static str,
    pub section: Option<String>,
    pub topic: String,
    pub slow_mode_seconds: u32,
    pub hide_after_inactivity_hours: u32,
    pub user_limit: u32,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    #[serde(flatten)]
    pub pictures: Box<assets::Pictures>,
    pub id: String,
    pub display_name: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub email: Option<String>,
    pub custom_status: String,
    pub bio: String,
    pub pronouns: String,
    pub preferences: Preferences,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Preferences {
    #[serde(flatten)]
    pub alerts: crate::attention::Settings,
    #[serde(flatten, deserialize_with = "preferences")]
    flags: BTreeMap<String, bool>,
}
/// What the instance can send this account by e-mail and Web Push.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Delivery {
    pub email: bool,
    /// The account's address answered a code sent to it.
    pub verified: bool,
    pub push: bool,
    /// The instance has a key browsers can subscribe with.
    pub key: bool,
}
impl Delivery {
    fn read(answer: &Value) -> Option<Self> {
        let is = |key: &str| answer[key].as_bool();
        let key = &answer["applicationServerKey"];
        if !key.is_null() && !key.is_string() {
            return None;
        }
        Some(Self {
            email: is("emailAvailable")?,
            verified: is("emailVerified")?,
            push: is("pushAvailable")?,
            key: key.as_str().is_some_and(|k| !k.trim().is_empty()),
        })
    }
}
pub(crate) async fn delivery(api: &Api) -> ResultWire<Delivery> {
    let url = format!("{}/api/me/notification-delivery", api.origin);
    let answer: Value = read(api.session(api.client.get(url))).await?;
    Delivery::read(&answer).ok_or(INVALID)
}
#[test]
fn an_empty_push_key_is_no_key() {
    let answer = |key: Value| json!({"emailAvailable": true, "emailVerified": false, "pushAvailable": true, "applicationServerKey": key});
    let read = |key| Delivery::read(&answer(key)).map(|d| (d.email, d.verified, d.push, d.key));
    assert_eq!(read(json!("BPk")), Some((true, false, true, true)));
    assert_eq!(read(json!(" ")), Some((true, false, true, false)));
    assert_eq!(read(Value::Null), Some((true, false, true, false)));
    assert_eq!(read(json!(1)), None);
    assert_eq!(Delivery::read(&json!({"emailAvailable": true})), None);
}
impl Preferences {
    pub fn get(&self, key: &str) -> Option<&bool> {
        let alerts = &self.alerts;
        Some(match key {
            "desktopNotifications" => &alerts.desktop_notifications,
            "mentionPopups" => &alerts.mention_popups,
            "messageSound" => &alerts.message_sound,
            "mentionsOnly" => &alerts.mentions_only,
            "callRingtone" => &alerts.call_ringtone,
            "pushNotifications" => &alerts.push_notifications,
            _ => self.flags.get(key)?,
        })
    }
}
impl std::ops::Index<&str> for Preferences {
    type Output = bool;
    fn index(&self, key: &str) -> &bool {
        self.get(key).unwrap()
    }
}
fn preferences<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeMap<String, bool>, D::Error> {
    Ok(BTreeMap::<String, Value>::deserialize(d)?
        .into_iter()
        .filter_map(|(k, v)| Some((k, v.as_bool()?)))
        .collect())
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Role {
    pub id: String,
    pub name: String,
    pub permissions: Vec<String>,
    pub color: String,
    pub is_owner: bool,
    pub is_system: bool,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BotCommand {
    pub installation_id: String,
    pub name: String,
    pub description: String,
    pub bot: Bot,
    pub options: Vec<Field>,
}
#[derive(Debug, Deserialize, Clone)]
pub struct Bot {
    pub name: String,
    #[serde(default)]
    pub slug: String,
}
#[derive(Debug, Deserialize, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub description: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub required: bool,
}

impl Menu {
    pub(super) fn contains_member(&self, id: &str) -> bool {
        self.members.iter().any(|m| m.id == id)
    }
    pub(super) fn matches(&self, scope: &Scope) -> bool {
        self.server.id == scope.server_id
            && self.user.id == scope.user_id
            && self.channels.iter().all(|c| valid_id(&c.id))
            && self.sections.iter().all(|s| valid_id(&s.id))
    }
}
impl BotCommand {
    pub fn invoke(&self, values: &[String], nonce: String) -> ResultWire<Request> {
        if self.options.len() != values.len() {
            return Err(INVALID);
        }
        let mut args = BTreeMap::new();
        for (f, v) in self.options.iter().zip(values) {
            let text = v.trim();
            if text.is_empty() {
                if f.required {
                    return Err("Wypełnij pola z gwiazdką.");
                }
                continue;
            }
            let arg = match f.kind.as_str() {
                "integer" => Argument::Number(text.parse().map_err(|_| "Podaj liczbę całkowitą.")?),
                "boolean" => Argument::Flag(match text {
                    "tak" | "yes" | "ja" | "true" => true,
                    "nie" | "no" | "nein" | "false" => false,
                    _ => return Err("Użyj wartości tak lub nie."),
                }),
                "string" => Argument::Text(text.into()),
                _ => return Err(INVALID),
            };
            args.insert(f.name.clone(), arg);
        }
        Ok(Request::Invoke {
            installation: self.installation_id.clone(),
            name: self.name.clone(),
            args,
            nonce,
        })
    }
}
pub fn preference_labels() -> [(&'static str, &'static str); 13] {
    [
        (
            "allowDirectMessages",
            crate::tr!(
                "Wiadomości prywatne",
                "Direct messages",
                "Direktnachrichten"
            ),
        ),
        (
            "allowFriendRequests",
            crate::tr!(
                "Zaproszenia do znajomych",
                "Friend requests",
                "Freundschaftsanfragen"
            ),
        ),
        (
            "showPresence",
            crate::tr!("Pokaż obecność", "Show presence", "Status anzeigen"),
        ),
        (
            "desktopNotifications",
            crate::tr!(
                "Powiadomienia na komputerze",
                "Desktop notifications",
                "Desktop-Mitteilungen"
            ),
        ),
        (
            "emailNotifications",
            crate::tr!("E-mail", "Email", "E-Mail"),
        ),
        (
            "pushNotifications",
            crate::tr!(
                "Powiadomienia push",
                "Push notifications",
                "Push-Mitteilungen"
            ),
        ),
        (
            "mentionsOnly",
            crate::tr!("Tylko wzmianki", "Mentions only", "Nur Erwähnungen"),
        ),
        (
            "mentionPopups",
            crate::tr!(
                "Wyskakujące wzmianki",
                "Mention pop-ups",
                "Pop-ups für Erwähnungen"
            ),
        ),
        (
            "messageSound",
            crate::tr!("Dźwięk wiadomości", "Message sound", "Nachrichtenton"),
        ),
        (
            "joinLeaveSound",
            crate::tr!(
                "Dźwięk dołączenia i wyjścia",
                "Join and leave sounds",
                "Töne beim Beitritt und Verlassen"
            ),
        ),
        (
            "callRingtone",
            crate::tr!("Dzwonek połączenia", "Call ringtone", "Klingelton"),
        ),
        (
            "developerMode",
            crate::tr!("Tryb programisty", "Developer mode", "Entwicklermodus"),
        ),
        (
            "reducedMotion",
            crate::tr!("Ogranicz ruch", "Reduce motion", "Bewegung reduzieren"),
        ),
    ]
}

fn id(value: &str) -> ResultWire<&str> {
    valid_id(value).then_some(value).ok_or(INVALID)
}
fn interaction(value: Value, channel: &str, requested: Option<&str>) -> ResultWire<Panel> {
    let interaction = id(value["interactionId"].as_str().ok_or(INVALID)?)?;
    if requested.is_some_and(|r| r != interaction || value["channelId"] != channel) {
        return Err(INVALID);
    }
    let state = value[if requested.is_some() {
        "outcome"
    } else {
        "state"
    }]
    .as_str()
    .ok_or(INVALID)?;
    if !matches!(
        state,
        "pending" | "answered" | "declined" | "timeout" | "invalid"
    ) {
        return Err(INVALID);
    }
    Ok(Panel::Interaction(interaction.into(), state.into()))
}
/// An omitted field keeps its saved value, so a profile save that does not
/// show the status cannot overwrite one set elsewhere in the meantime.
fn keep_status(mut body: Value) -> Value {
    if let Some(fields) = body.as_object_mut()
        && fields.get("customStatus").is_some_and(Value::is_null)
    {
        fields.remove("customStatus");
    }
    body
}
#[cfg(feature = "fixtures")]
impl Account {
    pub fn fixture(
        id: &str,
        display_name: &str,
        username: &str,
        pronouns: &str,
        bio: &str,
    ) -> Self {
        serde_json::from_value(json!({
            "id": id, "displayName": display_name, "username": username,
            "customStatus": "", "bio": bio, "pronouns": pronouns, "preferences": {}
        }))
        .unwrap()
    }
    /// The same account with these preferences on and every other one off.
    pub fn with_preferences(mut self, on: &[&str]) -> Self {
        let on: serde_json::Map<String, Value> =
            on.iter().map(|k| (k.to_string(), true.into())).collect();
        self.preferences = serde_json::from_value(Value::Object(on)).unwrap();
        self
    }
}
pub(crate) async fn execute(api: &Api, scope: &Scope, request: Request) -> ResultWire<Panel> {
    use Request::*;
    let url = |suffix: &str| format!("{}/api/{suffix}", api.origin);
    let get = |suffix: &str| api.session(api.client.get(url(suffix)));
    let patch = |suffix: &str, body: Value| api.session(api.client.patch(url(suffix)).json(&body));
    let post = |suffix: &str, body: Value| api.session(api.client.post(url(suffix)).json(&body));
    let commands = || id(&scope.channel_id).map(|id| format!("channels/{id}/commands"));
    let result=match request{
        Startup(value)=>Panel::Startup(startup::change(value).await?),
        VoiceMembers(change)=>Panel::VoiceMembers(voice_members::execute(api,scope,change).await?),
        Notices(source,edit)=>Panel::Notices(notices::execute(api,scope,source,edit).await?),
        Assets(action)=>Panel::Assets(assets::execute(api,scope,action).await?),
        Ownership(change)=>Panel::Ownership(ownership::execute(api,scope,change).await?),
        Order(change)=>Panel::Order(order::execute(api,scope,change).await?),
        Webhooks(action)=>Panel::Webhooks(webhooks::execute(api,scope,action).await?),
        Bots(action)=>Panel::Bots(bots::execute(api,scope,action).await?),
        Access(action)=>Panel::Access(access::execute(api,scope,action).await?),
        Sheet=>{
            use super::moderation::{Task,View as Moderated};
            let raw:Value=read(get("bootstrap")).await?;
            #[derive(Deserialize)]struct Paces{#[serde(default)]channels:Vec<Pace>}
            let paces=serde_json::from_value::<Paces>(raw.clone()).map_err(|_|INVALID)?.channels;
            let menu:self::Menu=serde_json::from_value(raw).map_err(|_|INVALID)?;
            if !menu.matches(scope) || menu.server.id!=api.server{return Err(INVALID)}
            let can=|keys:&[&str]|menu.permissions.iter().any(|k|k=="administrator"||keys.contains(&k.as_str()));
            let (people,server,bans,audit)=(can(&["manageServer","manageRoles","manageMembers","moderateMembers","manageBans"]),can(&["manageServer"]),can(&["manageBans"]),can(&["viewAuditLog"]));
            let (roles,members,invites,banned,entries,emoji,board)=tokio::join!(
                async{if people{read::<Vec<self::Role>>(get("admin/roles")).await.ok()}else{None}},
                async{if people{read::<Vec<super::moderation::Member>>(get("admin/members")).await.ok()}else{None}},
                async{match server{true=>super::moderation::execute(api,scope,Task::Invites).await.ok(),false=>None}},
                async{match bans{true=>super::moderation::execute(api,scope,Task::Bans).await.ok(),false=>None}},
                async{match audit{true=>access::execute(api,scope,access::Action::Audit(None)).await.ok(),false=>None}},
                async{match server{true=>assets::execute(api,scope,assets::Action::List).await.ok(),false=>None}},
                async{match server{true=>crate::voice::board::load(api).await.ok(),false=>None}},
            );
            let (roles,members)=(roles.unwrap_or_default(),members.unwrap_or_default());
            if roles.iter().any(|r|!valid_id(&r.id)) || members.iter().any(|m|!valid_id(&m.user.id)){return Err(INVALID)}
            Panel::Sheet(Box::new(Context{
                menu,roles,members,
                invites:match invites{Some(Moderated::Invites(list))=>Some(list),_=>None},
                bans:match banned{Some(Moderated::Bans(list))=>Some(list),_=>None},
                audit:match entries{Some(access::View::Audit(rows))=>Some(rows),_=>None},
                emoji:emoji.map(|v|v.emoji),
                board,
                paces,
            }))
        }
        Visibility(public)=>{
            let s:self::Server=read(patch("admin/server",json!({"isPublic":public}))).await?;
            if s.id!=scope.server_id || s.is_public!=public{return Err(INVALID)}
            Panel::UpdatedServer(s)
        }
        Picture(kind,expected,path)=>Panel::Account(assets::picture(api,scope,kind,expected,path).await?),
        Wallpaper(source)=>{
            let (account,stand_in,first_frame)=wallpaper::change(api,source).await?;
            Panel::Wallpaper(account,stand_in,first_frame)
        }
        Framed(place,picture)=>assets::framed(api,scope,place,picture).await?,
        ThemeFile(theme,address,path)=>Panel::ThemeFile(wallpaper::export(api,*theme,&address,path).await?),
        Account=>Panel::Account(read(get("me")).await?),
        Profile{display_name,status,bio,pronouns}=>Panel::UpdatedProfile(read(patch("me",keep_status(json!({"displayName":display_name,"customStatus":status,"bio":bio,"pronouns":pronouns})))).await?),
        Preference(key,enabled)=>{
            if !preference_labels().iter().any(|p|p.0==key){return Err(INVALID)}
            let data:Value=read(patch("me/preferences",json!({(key):enabled}))).await?;
            if data[key]!=enabled{return Err(INVALID)}
            Panel::Account(read(get("me")).await?)
        }
        Preferences(pairs)=>{
            if pairs.is_empty()||pairs.iter().any(|(key,_)|!preference_labels().iter().any(|p|p.0==*key)){return Err(INVALID)}
            let body:serde_json::Map<String,Value>=pairs.iter().map(|&(key,enabled)|(key.to_owned(),Value::Bool(enabled))).collect();
            let data:Value=read(patch("me/preferences",Value::Object(body))).await?;
            if pairs.iter().any(|&(key,enabled)|data[key]!=enabled){return Err(INVALID)}
            Panel::Account(read(get("me")).await?)
        }
        Server(name,description)=>{
            let s:self::Server=read(patch("admin/server",json!({"name":name,"description":description}))).await?;
            if s.id!=scope.server_id{return Err(INVALID)}
            Panel::UpdatedServer(s)
        }
        CreateChannel(name,kind)=>Panel::UpdatedChannel(read(post("admin/channels",json!({"name":name,"kind":kind}))).await?),
        Channel(c)=>{
            if !matches!(c.kind,"text"|"voice") || c.section.as_deref().is_some_and(|s|!valid_id(s)) || c.name.trim().is_empty(){return Err(INVALID)}
            let r:Room=match &c.id{
                None=>read(post("admin/channels",json!({"name":c.name,"kind":c.kind,"sectionId":c.section}))).await?,
                // The API refuses a text setting on a voice channel and the
                // other way round, so each kind sends only its own.
                Some(room)=>read(patch(&format!("admin/channels/{}",id(room)?),if c.kind=="voice"{
                    json!({"name":c.name,"hideAfterInactivityHours":c.hide_after_inactivity_hours,"userLimit":c.user_limit})
                }else{
                    json!({"name":c.name,"topic":c.topic,"slowModeSeconds":c.slow_mode_seconds,"hideAfterInactivityHours":c.hide_after_inactivity_hours})
                })).await?,
            };
            if !valid_id(&r.id) || c.id.as_ref().is_some_and(|room|room!=&r.id) || r.kind!=c.kind{return Err(INVALID)}
            Panel::UpdatedChannel(r)
        }
        EditChannel(room,name,topic)=>{
            let r:Room=read(patch(&format!("admin/channels/{}",id(&room)?),json!({"name":name,"topic":topic}))).await?;
            if r.id!=room{return Err(INVALID)}
            Panel::UpdatedChannel(r)
        }
        Roles=>Panel::Roles(read(get("admin/roles")).await?),
        Role(role,name,color,permissions)=>{
            let body=json!({"name":name,"color":color,"permissions":permissions});
            let req=match &role{Some(r)=>patch(&format!("admin/roles/{}",id(r)?),body),None=>post("admin/roles",body)};
            let r:self::Role=read(req).await?;
            if role.is_some_and(|expected|r.id!=expected)|| !valid_id(&r.id){return Err(INVALID)}
            Panel::UpdatedRole(r)
        }
        Commands=>{
            #[derive(Deserialize)]struct List{commands:Vec<BotCommand>}
            let list:List=read(get(&commands()?)).await?;
            Panel::Commands(list.commands.into_iter().filter(|c|valid_id(&c.installation_id) && c.options.iter().all(|f|matches!(f.kind.as_str(),"integer"|"string"|"boolean"))).collect())
        }
        Invoke{installation,name,args,nonce}=>{
            let body=json!({"installationId":id(&installation)?,"name":name,"args":args,"requestId":id(&nonce)?});
            interaction(read(post(&commands()?,body)).await?,&scope.channel_id,None)?
        }
        Status(key)=>interaction(read(get(&format!("interactions/{}",id(&key)?))).await?,id(&scope.channel_id)?,Some(&key))?,
    };
    match &result {
        Panel::Account(a) | Panel::UpdatedProfile(a) | Panel::Wallpaper(a, ..)
            if a.id != scope.user_id =>
        {
            Err(INVALID)
        }
        Panel::UpdatedChannel(r) if !valid_id(&r.id) => Err(INVALID),
        _ => Ok(result),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_command_and_scoped_result() {
        let cmd:BotCommand=serde_json::from_value(json!({"installationId":"abc","name":"choose","bot":{"name":"Sample"},"description":"choose","options":[{"name":"n","type":"integer","description":"value","required":true},{"name":"ok","type":"boolean","description":"enabled","required":false}]})).unwrap();
        assert!(cmd.invoke(&["".into(), "tak".into()], "x".into()).is_err());
        let Request::Invoke { args, .. } = cmd
            .invoke(&["42".into(), "tak".into()], "x".into())
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(json!(args), json!({"n":42,"ok":true}));
        for (input, value) in [("ja", true), ("yes", true), ("nein", false), ("no", false)] {
            let Request::Invoke { args, .. } = cmd
                .invoke(&["42".into(), input.into()], "x".into())
                .unwrap()
            else {
                panic!()
            };
            assert_eq!(json!(args), json!({"n":42,"ok":value}));
        }
        let answer = json!({"channelId":"ch","outcome":"answered","interactionId":"a"});
        assert!(interaction(answer.clone(), "ch", Some("a")).is_ok());
        assert!(interaction(answer, "other", Some("a")).is_err());
    }
    #[test]
    fn profile_saves_leave_an_unshown_status_alone() {
        let body = |status: Option<&str>| {
            keep_status(json!({"displayName":"Ada","customStatus":status,"bio":"","pronouns":""}))
        };
        assert_eq!(
            body(None),
            json!({"displayName":"Ada","bio":"","pronouns":""})
        );
        assert_eq!(body(Some("Away"))["customStatus"], "Away");
    }
}
