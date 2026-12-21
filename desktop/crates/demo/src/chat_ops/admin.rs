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
    Account, BotCommand, Panel, Request, Role, Room as Channel, Server, preference_labels,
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
fn permission_labels() -> [(&'static str, &'static str); 18] {
    [
        (
            "viewChannel",
            tr!("Dostęp do kanału", "Channel access", "Kanalzugriff"),
        ),
        ("sendMessages", web!("settings.permission.sendMessages")),
        ("attachFiles", tr!("Załączniki", "Attachments", "Anhänge")),
        ("addReactions", tr!("Reakcje", "Reactions", "Reaktionen")),
        ("connect", web!("srv.roles.groupVoice")),
        ("createInvite", web!("srv.audit.kind.invites")),
        ("createEvents", web!("settings.permission.createEvents")),
        (
            "mentionEveryone",
            tr!(
                "Wzmianki do wszystkich",
                "Mention everyone",
                "Alle erwähnen"
            ),
        ),
        ("manageEvents", web!("settings.permission.manageEvents")),
        (
            "manageMessages",
            tr!("Moderacja czatu", "Moderate chat", "Chat moderieren"),
        ),
        ("manageChannels", web!("srv.audit.f.channels")),
        ("manageRoles", web!("srv.audit.kind.roles")),
        ("manageMembers", web!("srv.audit.kind.members")),
        (
            "moderateMembers",
            tr!(
                "Moderacja członków",
                "Moderate members",
                "Mitglieder moderieren"
            ),
        ),
        ("manageBans", tr!("Blokady", "Bans", "Sperren")),
        ("viewAuditLog", web!("srv.nav.audit")),
        ("manageServer", web!("server.settings")),
        ("administrator", "Administrator"),
    ]
}

impl ChatScene {
    pub(crate) fn create_rail_room(&mut self, kind: &'static str) {
        self.tools.editor_form(Box::new(Edit::Create(kind)));
    }
    pub(crate) fn open_rail_section(&mut self, section: Section) {
        self.tools.show(
            web!("srv.audit.f.section"),
            "",
            vec![request(
                tr!("Odśwież", "Refresh", "Aktualisieren"),
                Request::Access(Access::Arrange(section)),
            )],
        );
        self.choose(0);
    }
    pub(crate) fn open_account_card(&mut self) {
        self.tools.show(
            web!("settings.group.account"),
            "",
            vec![request(
                tr!("Odśwież", "Refresh", "Aktualisieren"),
                Request::Account,
            )],
        );
        self.choose(0)
    }
    /// Server settings for someone who can manage something, otherwise the
    /// list of account and server choices.
    pub(crate) fn open_admin(&mut self) {
        if self.live.is_none() || self.open_server_settings(sheet::Pane::Overview) {
            return;
        }
        self.tools.show(
            tr!("Ustawienia", "Settings", "Einstellungen"),
            "",
            vec![request(
                tr!("Odśwież", "Refresh", "Aktualisieren"),
                Request::Menu,
            )],
        );
        self.choose(0)
    }
    pub(super) fn admin_result(&mut self, p: Panel) {
        if self.sheet.open && matches!(p, Panel::Menu(_) | Panel::Sheet(_)) {
            // "Back to settings" from a list opened over the sheet.
            self.tools = Tools::default();
            return;
        }
        let t = &mut self.tools;
        match p {
            Panel::Sheet(_) => {}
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
                    request(
                        tr!(
                            "Mój profil i preferencje",
                            "My profile and preferences",
                            "Profil und Einstellungen"
                        ),
                        Request::Account,
                    ),
                    servers::menu(),
                    security::overview(),
                    request(
                        tr!("Polecenia botów", "Bot commands", "Bot-Befehle"),
                        Request::Commands,
                    ),
                ];
                let allowed = |key: &str| {
                    menu.permissions
                        .iter()
                        .any(|k| k == key || k == "administrator")
                };
                use moderation::task;
                if allowed("createInvite") {
                    choices.push(task(
                        tr!("Utwórz zaproszenie", "Create invite", "Einladung erstellen"),
                        Task::CreateInvite,
                    ))
                }
                if allowed("manageMembers") || allowed("moderateMembers") || allowed("manageBans") {
                    choices.push(task(
                        tr!(
                            "Zarządzaj członkami",
                            "Manage members",
                            "Mitglieder verwalten"
                        ),
                        Task::Members,
                    ))
                }
                if allowed("moderateMembers") {
                    choices.push(voice_members::menu());
                }
                if allowed("manageBans") {
                    choices.push(task(tr!("Blokady", "Bans", "Sperren"), Task::Bans))
                }
                access::choices(&menu, allowed, &mut choices);
                if allowed("manageServer") {
                    choices.push(notices::defaults());
                    choices.push(assets::menu());
                    choices.push(ownership::menu());
                    choices.push(task(
                        tr!(
                            "Aktywne zaproszenia",
                            "Active invites",
                            "Aktive Einladungen"
                        ),
                        Task::Invites,
                    ));
                    choices.push(edit(
                        tr!(
                            "Nazwa i opis serwera",
                            "Server name and description",
                            "Servername und Beschreibung"
                        ),
                        Edit::Server(menu.server),
                    ))
                }
                if allowed("manageRoles") {
                    choices.push(request(
                        tr!(
                            "Role i uprawnienia",
                            "Roles and permissions",
                            "Rollen und Rechte"
                        ),
                        Request::Roles,
                    ))
                }
                if allowed("manageChannels") {
                    choices.push(request(
                        tr!(
                            "Kolejność i sekcje kanałów",
                            "Channel order and sections",
                            "Kanalreihenfolge und Bereiche"
                        ),
                        Request::Order(None),
                    ));
                    choices.push(edit(
                        tr!("+ Kanał tekstowy", "+ Text channel", "+ Textkanal"),
                        Edit::Create("text"),
                    ));
                    choices.push(edit(
                        tr!("+ Kanał głosowy", "+ Voice channel", "+ Sprachkanal"),
                        Edit::Create("voice"),
                    ));
                    for room in menu.channels {
                        choices.push(edit(
                            tr_fmt!(
                                "Edytuj kanał    ·    {}",
                                "Edit channel    ·    {}",
                                "Kanal bearbeiten    ·    {}",
                                room.name
                            ),
                            Edit::Room(room),
                        ))
                    }
                }
                t.show(tr!("Ustawienia", "Settings", "Einstellungen"), "", choices)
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
                    edit(web!("profile.editTitle"), Edit::Profile(a.clone())),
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
                for (key, label) in preference_labels() {
                    if let Some(value) = a.preferences.get(key) {
                        choices.push(request(
                            format!(
                                "{}    ·    {label}",
                                if *value {
                                    tr!("Tak", "Yes", "Ja")
                                } else {
                                    tr!("Nie", "No", "Nein")
                                }
                            ),
                            Request::Preference(key, !value),
                        ));
                    }
                }
                t.show(
                    tr!(
                        "Preferencje konta",
                        "Account preferences",
                        "Kontoeinstellungen"
                    ),
                    "",
                    choices,
                )
            }
            Panel::Roles(roles) => {
                let mut choices = vec![edit(
                    tr!("+ Nowa rola", "+ New role", "+ Neue Rolle"),
                    Edit::Role(None),
                )];
                for role in roles.into_iter().filter(|r| !r.is_owner) {
                    choices.push(edit(
                        format!(
                            "{}    ·    {}",
                            role.name,
                            language::counted(
                                role.permissions.len() as u32,
                                ["uprawnienie", "uprawnienia", "uprawnień"],
                                ["permission", "permissions"],
                                ["Recht", "Rechte"]
                            )
                        ),
                        Edit::Role(Some(role)),
                    ));
                }
                t.show(web!("srv.audit.kind.roles"), "", choices)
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
                        tr!(
                            "Brak poleceń na tym kanale",
                            "No commands in this channel",
                            "Keine Befehle in diesem Kanal"
                        )
                    } else {
                        tr!("Polecenia botów", "Bot commands", "Bot-Befehle")
                    },
                    "",
                    items,
                );
                t.watch = Some(stellarr_client::live::Target::Commands);
            }
            Panel::Interaction(id, state) => {
                let label = match state.as_str() {
                    "answered" => tr!("Bot odpowiedział", "Bot replied", "Bot hat geantwortet"),
                    "declined" => tr!("Bot odmówił", "Bot declined", "Bot hat abgelehnt"),
                    "timeout" => tr!(
                        "Upłynął czas oczekiwania",
                        "Request timed out",
                        "Zeitüberschreitung"
                    ),
                    "pending" => tr!(
                        "Bot przetwarza polecenie",
                        "Bot is processing the command",
                        "Bot verarbeitet den Befehl"
                    ),
                    _ => tr!(
                        "Błędna odpowiedź bota",
                        "Invalid bot response",
                        "Ungültige Bot-Antwort"
                    ),
                };
                let choices = if state == "pending" {
                    vec![request(
                        tr!("Sprawdź wynik", "Check result", "Ergebnis prüfen"),
                        Request::Status(id.clone()),
                    )]
                } else {
                    vec![]
                };
                t.show(label, "", choices);
                if state == "pending" {
                    t.watch = Some(stellarr_client::live::Target::Outcome(id));
                }
            }
            Panel::UpdatedRole(role) => t.show(
                tr_fmt!(
                    "Zapisano rolę {}",
                    "Saved role {}",
                    "Rolle {} gespeichert",
                    role.name
                ),
                "",
                vec![request(web!("srv.roles.back"), Request::Roles)],
            ),
            Panel::UpdatedChannel(room) => t.show(
                tr_fmt!(
                    "Zapisano kanał {}",
                    "Saved channel {}",
                    "Kanal {} gespeichert",
                    room.name
                ),
                "",
                vec![request(
                    tr!(
                        "Wróć do ustawień",
                        "Back to settings",
                        "Zurück zu Einstellungen"
                    ),
                    Request::Menu,
                )],
            ),
            Panel::UpdatedServer(server) => {
                if let Some(l) = &mut self.live {
                    l.server.clone_from(&server.name)
                }
                if let Some(name) = self.shell.servers.get_mut(self.shell.server) {
                    *name = server.name;
                }
                t.show(
                    tr!(
                        "Zapisano ustawienia serwera",
                        "Server settings saved",
                        "Servereinstellungen gespeichert"
                    ),
                    "",
                    vec![request(
                        tr!(
                            "Wróć do ustawień",
                            "Back to settings",
                            "Zurück zu Einstellungen"
                        ),
                        Request::Menu,
                    )],
                )
            }
            Panel::UpdatedProfile(a) => {
                if let Some(l) = &mut self.live {
                    l.me = a.display_name;
                }
                t.show(
                    tr!("Zapisano profil", "Profile saved", "Profil gespeichert"),
                    "",
                    vec![request(
                        tr!(
                            "Preferencje konta",
                            "Account preferences",
                            "Kontoeinstellungen"
                        ),
                        Request::Account,
                    )],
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
        let mut submit = web!("settings.save");
        let title = match &*edit {
            Edit::Section(section) => {
                add(
                    web!("srv.audit.f.name"),
                    section.as_ref().map_or("", |s| &s.name),
                );
                web!("srv.audit.f.section").into()
            }
            Edit::Rule(_, name, rule) => {
                for (key, label) in permission_labels().into_iter().filter(|(k, _)| {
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
                add(web!("srv.audit.f.name"), &a.display_name);
                add("Status", &a.custom_status);
                add(web!("account.aboutMe"), &a.bio);
                add(web!("account.pronouns"), &a.pronouns);
                tr!("Mój profil", "My profile", "Mein Profil").into()
            }
            Edit::Server(s) => {
                add(web!("srv.audit.f.name"), &s.name);
                add(web!("srv.audit.f.description"), &s.description);
                web!("srv.audit.kind.server").into()
            }
            Edit::Room(r) => {
                add(web!("srv.audit.f.name"), &r.name);
                add(web!("srv.audit.f.topic"), &r.topic);
                tr!("Edytuj kanał", "Edit channel", "Kanal bearbeiten").into()
            }
            Edit::Create(kind) => {
                add(web!("srv.audit.f.name"), "");
                submit = web!("channel.create");
                if *kind == "text" {
                    web!("shell.starterTextChannel").into()
                } else {
                    web!("voice.mediaSessionChannel").into()
                }
            }
            Edit::Role(r) => {
                add(web!("srv.audit.f.name"), r.as_ref().map_or("", |r| &r.name));
                add(
                    web!("srv.audit.f.color"),
                    r.as_ref().map_or("#818cf8", |r| &r.color),
                );
                permissions = r
                    .as_ref()
                    .map(|r| r.permissions.clone())
                    .unwrap_or_default();
                for (key, label) in permission_labels() {
                    extra.push((
                        permission_label(&permissions, key, label),
                        Pick::Permission(key, label),
                    ));
                }
                tr!(
                    "Rola i uprawnienia",
                    "Role and permissions",
                    "Rolle und Rechte"
                )
                .into()
            }
            Edit::Invoke(cmd) => {
                for opt in &cmd.options {
                    let suffix = match opt.kind.as_str() {
                        "integer" => tr!(" (liczba)", " (number)", " (Zahl)"),
                        "boolean" => tr!(" (tak/nie)", " (yes/no)", " (ja/nein)"),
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
                submit = tr!(
                    "Wyślij polecenie do bota",
                    "Send command to bot",
                    "Befehl an Bot senden"
                );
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
                tr_fmt!(
                    "Usuń kanał #{}",
                    "Delete channel #{}",
                    "Kanal #{} löschen",
                    r.name
                ),
                Task::DeleteChannel(r.id.clone()),
            )),
            Edit::Role(Some(role)) if !role.is_system && !role.is_owner => {
                Some(moderation::confirm(
                    tr_fmt!(
                        "Usuń rolę {}",
                        "Delete role {}",
                        "Rolle {} löschen",
                        role.name
                    ),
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
        let mut next = || {
            args.next().ok_or(tr!(
                "Brak pola formularza.",
                "Form field missing.",
                "Formularfeld fehlt."
            ))
        };
        if !matches!(edit, Edit::Invoke(_) | Edit::Rule(..))
            && values.first().is_none_or(String::is_empty)
        {
            return Err(tr!("Wpisz nazwę.", "Enter a name.", "Namen eingeben."));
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
                status: Some(next()?),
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
            tr!("Tak", "Yes", "Ja")
        } else {
            tr!("Nie", "No", "Nein")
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
