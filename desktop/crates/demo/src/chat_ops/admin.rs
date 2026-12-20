mod access;
pub(super) mod assets;
pub(super) mod bots;
pub(super) mod notices;
pub(super) mod order;
pub(super) mod ownership;
pub(super) mod voice_members;
pub(super) mod webhooks;
use super::*;
use stellarr_client::chat_ops::admin::access::{Action as Access, Rule, Section, Target};
use stellarr_client::chat_ops::admin::{
    Account, BotCommand, PREFS, Panel, Request, Role, Room as Channel, Server,
};

#[derive(Clone)]
pub(super) enum Edit {
    Rule(Target, String, Rule),
    Section(Option<Section>),
    Profile(Account),
    Server(Server),
    Room(Channel),
    Create(&'static str),
    Role(Option<Role>),
    Invoke(BotCommand),
}

pub(super) fn request(name: impl Into<String>, r: Request) -> Choice {
    run(name, Op::Admin(r))
}
fn edit(name: impl Into<String>, item: Edit) -> Choice {
    (name.into(), Pick::Edit(Box::new(item)))
}
const PERMISSIONS: [(&str, &str); 18] = [
    ("viewChannel", "Dostęp do kanału"),
    ("sendMessages", "Wysyłanie wiadomości"),
    ("attachFiles", "Załączniki"),
    ("addReactions", "Reakcje"),
    ("connect", "Kanały głosowe"),
    ("createInvite", "Zaproszenia"),
    ("createEvents", "Tworzenie wydarzeń"),
    ("mentionEveryone", "Wzmianki do wszystkich"),
    ("manageEvents", "Zarządzanie wydarzeniami"),
    ("manageMessages", "Moderacja czatu"),
    ("manageChannels", "Kanały"),
    ("manageRoles", "Role"),
    ("manageMembers", "Członkowie"),
    ("moderateMembers", "Moderacja członków"),
    ("manageBans", "Blokady"),
    ("viewAuditLog", "Dziennik zdarzeń"),
    ("manageServer", "Ustawienia serwera"),
    ("administrator", "Administrator"),
];

impl ChatScene {
    pub(crate) fn create_rail_room(&mut self, kind: &'static str) {
        self.tools.editor_form(Box::new(Edit::Create(kind)));
    }
    pub(crate) fn open_rail_section(&mut self, section: Section) {
        self.tools.show(
            "Sekcja",
            "",
            vec![request(
                "Odśwież",
                Request::Access(Access::Arrange(section)),
            )],
        );
        self.choose(0);
    }
    pub(crate) fn open_account_card(&mut self) {
        self.tools
            .show("Konto", "", vec![request("Odśwież", Request::Account)]);
        self.choose(0)
    }
    pub(crate) fn open_admin(&mut self) {
        if self.live.is_none() {
            return;
        }
        self.tools
            .show("Ustawienia", "", vec![request("Odśwież", Request::Menu)]);
        self.choose(0)
    }
    pub(super) fn admin_result(&mut self, p: Panel) {
        let t = &mut self.tools;
        match p {
            Panel::Order(layout) => order::show(t, order::Step::List(layout), self.geometry.w),
            Panel::VoiceMembers(roster) => voice_members::list(t, roster),
            Panel::Notices(view) => notices::show(t, view),
            Panel::Assets(view) => assets::list(t, view),
            Panel::Ownership(view) => ownership::show(t, view, self.geometry.w),
            Panel::Webhooks(view) => webhooks::show(t, view, self.geometry.w),
            Panel::Bots(catalogue) => bots::list(t, catalogue),
            Panel::Access(view) => access::show(t, view),
            Panel::Menu(menu) => {
                let mut choices = vec![
                    request("Mój profil i preferencje", Request::Account),
                    servers::menu(),
                    security::overview(),
                    request("Polecenia botów", Request::Commands),
                ];
                let allowed = |key: &str| {
                    menu.permissions
                        .iter()
                        .any(|k| k == key || k == "administrator")
                };
                use moderation::task;
                if allowed("createInvite") {
                    choices.push(task("Utwórz zaproszenie", Task::CreateInvite))
                }
                if allowed("manageMembers") || allowed("moderateMembers") || allowed("manageBans") {
                    choices.push(task("Zarządzaj członkami", Task::Members))
                }
                if allowed("moderateMembers") {
                    choices.push(voice_members::menu());
                }
                if allowed("manageBans") {
                    choices.push(task("Blokady", Task::Bans))
                }
                access::choices(&menu, allowed, &mut choices);
                if allowed("manageServer") {
                    choices.push(notices::defaults());
                    choices.push(assets::menu());
                    choices.push(ownership::menu());
                    choices.push(task("Aktywne zaproszenia", Task::Invites));
                    choices.push(edit("Nazwa i opis serwera", Edit::Server(menu.server)))
                }
                if allowed("manageRoles") {
                    choices.push(request("Role i uprawnienia", Request::Roles))
                }
                if allowed("manageChannels") {
                    choices.push(request("Kolejność i sekcje kanałów", Request::Order(None)));
                    choices.push(edit("+ Kanał tekstowy", Edit::Create("text")));
                    choices.push(edit("+ Kanał głosowy", Edit::Create("voice")));
                    for room in menu.channels {
                        choices.push(edit(
                            format!("Edytuj kanał    ·    {}", room.name),
                            Edit::Room(room),
                        ))
                    }
                }
                t.show("Ustawienia", "", choices)
            }
            Panel::Startup(on) => {
                let label = if on {
                    tr!(
                        "Wyłącz autostart",
                        "Disable startup",
                        "Autostart deaktivieren"
                    )
                } else {
                    tr!("Włącz autostart", "Enable startup", "Autostart aktivieren")
                };
                t.show(
                    tr!(
                        "Uruchamiaj po zalogowaniu",
                        "Start at sign-in",
                        "Beim Anmelden starten"
                    ),
                    "",
                    vec![
                        request(label, Request::Startup(Some(!on))),
                        request(tr!("Wróć", "Back", "Zurück"), Request::Account),
                    ],
                )
            }
            Panel::Account(a) => {
                let mut choices = vec![
                    edit("Edytuj profil", Edit::Profile(a.clone())),
                    notices::personal(),
                ];
                if cfg!(any(windows, target_os = "linux")) {
                    choices.push(request(
                        tr!(
                            "Autostart na tym urządzeniu",
                            "Startup on this device",
                            "Autostart auf diesem Gerät"
                        ),
                        Request::Startup(None),
                    ));
                }
                if let Some(on) = self.gifs.privacy() {
                    let label = if on {
                        tr!("Wyłącz GIPHY", "Disable GIPHY", "GIPHY deaktivieren")
                    } else {
                        tr!("Włącz GIPHY", "Enable GIPHY", "GIPHY aktivieren")
                    };
                    choices.insert(2, (label.into(), Pick::Giphy(!on)));
                }
                assets::pictures(&mut choices, &a);
                for (key, label) in PREFS {
                    if let Some(value) = a.preferences.get(key) {
                        choices.push(request(
                            format!("{}    ·    {label}", if *value { "Tak" } else { "Nie" }),
                            Request::Preference(key, !value),
                        ));
                    }
                }
                t.show("Preferencje konta", "", choices)
            }
            Panel::Roles(roles) => {
                let mut choices = vec![edit("+ Nowa rola", Edit::Role(None))];
                for role in roles.into_iter().filter(|r| !r.is_owner) {
                    choices.push(edit(
                        format!("{}    ·    {} uprawnień", role.name, role.permissions.len()),
                        Edit::Role(Some(role)),
                    ));
                }
                t.show("Role", "", choices)
            }
            Panel::Commands(commands) => {
                let items = commands
                    .into_iter()
                    .map(|cmd| {
                        edit(
                            format!(
                                "/{}    ·    {}    ·    {}",
                                cmd.name, cmd.bot.name, cmd.description
                            ),
                            Edit::Invoke(cmd),
                        )
                    })
                    .collect::<Vec<_>>();
                t.show(
                    if items.is_empty() {
                        "Brak poleceń na tym kanale"
                    } else {
                        "Polecenia botów"
                    },
                    "",
                    items,
                );
                t.watch = Some(stellarr_client::live::Target::Commands);
            }
            Panel::Interaction(id, state) => {
                let label = match state.as_str() {
                    "answered" => "Bot odpowiedział",
                    "declined" => "Bot odmówił",
                    "timeout" => "Upłynął czas oczekiwania",
                    "pending" => "Bot przetwarza polecenie",
                    _ => "Błędna odpowiedź bota",
                };
                let choices = if state == "pending" {
                    vec![request("Sprawdź wynik", Request::Status(id.clone()))]
                } else {
                    vec![]
                };
                t.show(label, "", choices);
                if state == "pending" {
                    t.watch = Some(stellarr_client::live::Target::Outcome(id));
                }
            }
            Panel::UpdatedRole(role) => t.show(
                format!("Zapisano rolę {}", role.name),
                "",
                vec![request("Wszystkie role", Request::Roles)],
            ),
            Panel::UpdatedChannel(room) => t.show(
                format!("Zapisano kanał {}", room.name),
                "",
                vec![request("Wróć do ustawień", Request::Menu)],
            ),
            Panel::UpdatedServer(server) => {
                if let Some(l) = &mut self.live {
                    l.server.clone_from(&server.name)
                }
                if let Some(name) = self.shell.servers.get_mut(self.shell.server) {
                    *name = server.name;
                }
                t.show(
                    "Zapisano ustawienia serwera",
                    "",
                    vec![request("Wróć do ustawień", Request::Menu)],
                )
            }
            Panel::UpdatedProfile(a) => {
                if let Some(l) = &mut self.live {
                    l.me = a.display_name;
                }
                t.show(
                    "Zapisano profil",
                    "",
                    vec![request("Preferencje konta", Request::Account)],
                )
            }
        }
    }
}

impl Tools {
    pub(super) fn editor_form(&mut self, edit: Box<Edit>) {
        let mut fields = Vec::<(String, String)>::new();
        let mut extra = vec![];
        let mut add = |name: &str, value: &str| fields.push((name.into(), value.into()));
        let mut permissions = Vec::new();
        let mut submit = "Zapisz";
        let title = match &*edit {
            Edit::Section(section) => {
                add("Nazwa", section.as_ref().map_or("", |s| &s.name));
                "Sekcja".into()
            }
            Edit::Rule(_, name, rule) => {
                for (key, label) in PERMISSIONS.into_iter().filter(|(k, _)| {
                    !matches!(*k, "administrator" | "createEvents" | "manageEvents")
                }) {
                    extra.push((
                        access::label(rule, key, label),
                        Pick::Permission(key, label),
                    ));
                }
                name.clone()
            }
            Edit::Profile(a) => {
                add("Nazwa", &a.display_name);
                add("Status", &a.custom_status);
                add("O mnie", &a.bio);
                add("Zaimki", &a.pronouns);
                "Mój profil".into()
            }
            Edit::Server(s) => {
                add("Nazwa", &s.name);
                add("Opis", &s.description);
                "Serwer".into()
            }
            Edit::Room(r) => {
                add("Nazwa", &r.name);
                add("Temat", &r.topic);
                "Edytuj kanał".into()
            }
            Edit::Create(kind) => {
                add("Nazwa", "");
                submit = "Utwórz kanał";
                if *kind == "text" {
                    "Kanał tekstowy".into()
                } else {
                    "Kanał głosowy".into()
                }
            }
            Edit::Role(r) => {
                add("Nazwa", r.as_ref().map_or("", |r| &r.name));
                add("Kolor", r.as_ref().map_or("#818cf8", |r| &r.color));
                permissions = r
                    .as_ref()
                    .map(|r| r.permissions.clone())
                    .unwrap_or_default();
                for (key, label) in PERMISSIONS {
                    extra.push((
                        permission_label(&permissions, key, label),
                        Pick::Permission(key, label),
                    ));
                }
                "Rola i uprawnienia".into()
            }
            Edit::Invoke(cmd) => {
                for opt in &cmd.options {
                    let suffix = match opt.kind.as_str() {
                        "integer" => " (liczba)",
                        "boolean" => " (tak/nie)",
                        _ => "",
                    };
                    add(
                        &format!(
                            "{}{}{suffix}",
                            if opt.required { "*" } else { "" },
                            opt.name
                        ),
                        "",
                    );
                }
                submit = "Wyślij polecenie do bota";
                format!("/{}   ·   {}", cmd.name, cmd.bot.name)
            }
        };
        let mut choices: Vec<_> = fields
            .iter()
            .enumerate()
            .map(|(i, (label, _))| (label.clone(), Pick::Field(i)))
            .collect();
        choices.extend(extra);
        let delete = match &*edit {
            Edit::Room(r) => Some(moderation::confirm(
                format!("Usuń kanał #{}", r.name),
                Task::DeleteChannel(r.id.clone()),
            )),
            Edit::Role(Some(role)) if !role.is_system && !role.is_owner => {
                Some(moderation::confirm(
                    format!("Usuń rolę {}", role.name),
                    Task::DeleteRole(role.id.clone()),
                ))
            }
            _ => None,
        };
        choices.push((submit.into(), Pick::Submit(edit)));
        choices.extend(delete);
        self.show(title, "", choices);
        self.permissions = permissions;
        self.form.fields = fields
            .into_iter()
            .map(|(_, body)| Draft {
                caret: body.len(),
                body,
                anchor: None,
            })
            .collect();
    }
    pub(super) fn permission(&mut self, i: usize, key: &'static str, label: &'static str) {
        if let Some(text) = access::cycle(&mut self.choices, key, label) {
            self.choices[i].0 = text;
            return;
        }
        if self.permissions.iter().any(|p| p == key) {
            self.permissions.retain(|p| p != key)
        } else {
            self.permissions.push(key.into())
        }
        self.choices[i].0 = permission_label(&self.permissions, key, label);
    }
    pub(super) fn request(&self, edit: &Edit) -> Result<Request, &'static str> {
        let values: Vec<String> = self
            .form
            .fields
            .iter()
            .map(|f| f.body.trim().into())
            .collect();
        let mut args = values.iter().cloned();
        let mut next = || args.next().ok_or("Brak pola formularza.");
        if !matches!(edit, Edit::Invoke(_) | Edit::Rule(..))
            && values.first().is_none_or(String::is_empty)
        {
            return Err("Wpisz nazwę.");
        }
        Ok(match edit {
            Edit::Section(section) => Request::Access(Access::Section(
                section.as_ref().map(|s| s.id.clone()),
                next()?,
            )),
            Edit::Rule(target, _, rule) => {
                Request::Access(Access::Save(target.clone(), rule.clone()))
            }
            Edit::Profile(_) => Request::Profile {
                display_name: next()?,
                status: next()?,
                bio: next()?,
                pronouns: next()?,
            },
            Edit::Server(_) => Request::Server(next()?, next()?),
            Edit::Room(room) => Request::EditChannel(room.id.clone(), next()?, next()?),
            Edit::Create(kind) => Request::CreateChannel(next()?, kind),
            Edit::Role(role) => Request::Role(
                role.as_ref().map(|r| r.id.clone()),
                next()?,
                next()?,
                self.permissions.clone(),
            ),
            Edit::Invoke(cmd) => cmd.invoke(&values, self.nonce.clone())?,
        })
    }
}
fn permission_label(permissions: &[String], key: &str, label: &str) -> String {
    format!(
        "{}   ·   {label}",
        if permissions.iter().any(|p| p == key) {
            "Tak"
        } else {
            "Nie"
        }
    )
}

#[test]
fn edit_keeps_unknown_permissions() {
    let mut t = Tools::default();
    let role = Edit::Role(Some(Role {
        id: "id".into(),
        is_owner: false,
        is_system: false,
        name: "Test".into(),
        color: "#aaa".into(),
        permissions: vec!["future".into(), "viewChannel".into()],
    }));
    t.editor_form(Box::new(role.clone()));
    t.permission(2, "viewChannel", "Dostęp do kanału");
    let Request::Role(_, _, _, permissions) = t.request(&role).unwrap() else {
        panic!()
    };
    assert_eq!(permissions, ["future"]);
}

#[test]
fn responsive_native_forms() {
    let mut c = ChatScene::connected(
        1280,
        800,
        "Pracownia".into(),
        "Marta".into(),
        vec!["ogólny".into(), "spotkania".into(), "zdjęcia".into()],
    );
    c.channels(vec![(String::new(), "Zespół".into()); 3]);
    c.status("Połączono");
    c.snapshot(
        0,
        [
            "O której robimy przegląd?",
            "Po południu mam czas.",
            "Wrzucę ankietę.",
        ]
        .iter()
        .enumerate()
        .map(|(i, content)| Message {
            raw: None,
            id: ["a", "b", "c"][i],
            author_id: ["1", "2", "3"][i],
            name: ["Zofia", "Paweł", "Marta"][i],
            created_at: "2026-07-14T16:30:00Z",
            content,
            edited: false,
            own: i == 2,
            likes: 0,
            liked: false,
            reply: None,
        }),
        false,
    );
    c.open_attach();
    c.choose(0);
    for value in ["O której robimy przegląd?", "14:00", "16:30"] {
        c.event(Event::Text(value.into()), 0);
        c.event(Event::Key(Key::Enter), 0);
    }
    for panel in ["poll", "admin"] {
        if panel == "admin" {
            c.tools.editor_form(Box::new(Edit::Role(Some(Role {
                id: "role".into(),
                name: "Redakcja".into(),
                color: "#818cf8".into(),
                permissions: vec![
                    "viewChannel".into(),
                    "sendMessages".into(),
                    "attachFiles".into(),
                    "addReactions".into(),
                ],
                is_owner: false,
                is_system: false,
            }))));
        }
        for w in [1280, 420, 290] {
            c.resize(w, 800);
            let mut s = Surface::new(w, 800);
            c.draw(&mut s);
            assert!(c.tools.is_open());
            if let Some(dir) = std::env::var_os("STELLARR_PREVIEW_PATH") {
                std::fs::write(
                    PathBuf::from(dir).join(format!("{panel}-{w}.rgba")),
                    s.pixels(),
                )
                .unwrap();
            }
        }
    }
}
