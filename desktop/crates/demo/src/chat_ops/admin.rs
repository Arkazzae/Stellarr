pub(super) mod assets;
pub(super) mod bots;
pub(super) mod notices;
use super::*;
use stellarr_client::chat_ops::admin::{Account, BotCommand, Panel, Request, preference_labels};

#[derive(Clone)]
pub(super) enum Edit {
    Profile(Account),
    Invoke(BotCommand),
}

pub(super) fn request(name: impl Into<String>, r: Request) -> Choice {
    run(name, Op::Admin(r))
}
fn edit(name: impl Into<String>, item: Edit) -> Choice {
    (name.into(), Pick::Edit(Box::new(item)))
}
impl ChatScene {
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
    /// Server settings for someone who can manage something. Anyone else gets
    /// no dialog, as on the web.
    pub(crate) fn open_admin(&mut self) {
        self.open_server_settings(sheet::Pane::Overview);
    }
    pub(super) fn admin_result(&mut self, p: Panel) {
        let t = &mut self.tools;
        match p {
            // Only the server settings sheet asks for these, and it takes
            // its own answers first.
            Panel::Sheet(_)
            | Panel::Order(_)
            | Panel::VoiceMembers(_)
            | Panel::Assets(_)
            | Panel::Ownership(_)
            | Panel::Webhooks(_)
            | Panel::Bots(_)
            | Panel::Access(_)
            | Panel::Roles(_)
            | Panel::UpdatedRole(_)
            | Panel::UpdatedChannel(_) => {}
            Panel::Notices(view) => notices::show(t, view),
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
            Panel::UpdatedServer(server) => {
                if let Some(l) = &mut self.live {
                    l.server.clone_from(&server.name)
                }
                if let Some(name) = self.shell.servers.get_mut(self.shell.server) {
                    *name = server.name;
                }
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
        let mut add = |name: &str, value: &str| fields.push((name.into(), value.into()));
        let mut submit = web!("settings.save");
        let title = match &*edit {
            Edit::Profile(a) => {
                add(web!("srv.audit.f.name"), &a.display_name);
                add("Status", &a.custom_status);
                add(web!("account.aboutMe"), &a.bio);
                add(web!("account.pronouns"), &a.pronouns);
                tr!("Mój profil", "My profile", "Mein Profil").into()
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
        choices.push((submit.into(), Pick::Submit(edit)));
        self.show(title, "", choices);
        self.form.fields = fields
            .into_iter()
            .map(|(_, body)| Draft {
                caret: body.len(),
                body,
                anchor: None,
            })
            .collect();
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
        if !matches!(edit, Edit::Invoke(_)) && values.first().is_none_or(String::is_empty) {
            return Err(tr!("Wpisz nazwę.", "Enter a name.", "Namen eingeben."));
        }
        Ok(match edit {
            Edit::Profile(_) => Request::Profile {
                display_name: next()?,
                status: Some(next()?),
                bio: next()?,
                pronouns: next()?,
            },
            Edit::Invoke(cmd) => cmd.invoke(&values, self.nonce.clone())?,
        })
    }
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
            use stellarr_client::chat_ops::admin::{Bot, Field};
            let field = |name: &str, kind: &str| Field {
                name: name.into(),
                description: String::new(),
                kind: kind.into(),
                required: kind == "string",
            };
            c.tools.editor_form(Box::new(Edit::Invoke(BotCommand {
                installation_id: "bot".into(),
                name: "ankieta".into(),
                description: "Zakłada ankietę".into(),
                bot: Bot {
                    name: "Redakcja".into(),
                },
                options: vec![
                    field("pytanie", "string"),
                    field("czas", "integer"),
                    field("anonimowa", "boolean"),
                ],
            })));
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
