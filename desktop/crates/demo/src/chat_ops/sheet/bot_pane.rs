//! The bots pane, as the web's: the instance's bots for the owner, a review
//! before anything is installed, and what an installed bot does here.
use super::panes::{Block, Control, Mark, Tone, button};
use super::*;
use stellarr_client::chat_ops::admin::bots::{
    Action as Bot, App, Catalogue, Change as Difference, ChangeSet, Entry, Party,
};

/// What the pane shows besides the list: a bot being installed or managed,
/// the channels ticked for it, and what the last change did.
#[derive(Default)]
pub(super) struct BotView {
    pub(super) list: Option<Arc<Catalogue>>,
    pub(super) open: Option<String>,
    pub(super) rooms: Vec<String>,
    /// The bot and the change last sent, said once its answer lands.
    pub(super) sent: Option<(String, ChangeSet)>,
    pub(super) done: Option<String>,
}

/// Names a manifest's author wrote sit in a run isolated for direction, so
/// a directional character in them cannot reorder what is around them.
fn isolate(text: &str) -> String {
    format!("\u{2068}{text}\u{2069}")
}
fn same(a: &Party, b: &Party) -> bool {
    a.name == b.name && a.url == b.url
}
fn party(p: &Party) -> String {
    format!("{} · {}", isolate(&p.name), p.url)
}
fn connection(app: &App, installed: bool) -> &'static str {
    if installed && !app.enabled {
        web!("srv.bots.disabled")
    } else if app.online {
        web!("srv.bots.online")
    } else {
        web!("srv.bots.offline")
    }
}
fn state(state: Option<&str>) -> &'static str {
    match state {
        None => web!("srv.bots.state.none"),
        Some("needs-channel") => web!("srv.bots.state.needsChannel"),
        Some("awaiting-revision") => web!("srv.bots.state.awaitingRevision"),
        Some("awaiting-operator") => web!("srv.bots.state.awaitingOperator"),
        Some(_) => web!("srv.bots.state.active"),
    }
}
fn explanation(state: &str) -> &'static str {
    match state {
        "needs-channel" => web!("srv.bots.explain.needsChannel"),
        "awaiting-revision" => web!("srv.bots.explain.awaitingRevision"),
        "awaiting-operator" => web!("srv.bots.explain.awaitingOperator"),
        _ => web!("srv.bots.explain.active"),
    }
}
fn option_kind(kind: &str) -> &'static str {
    match kind {
        "integer" => web!("srv.bots.type.integer"),
        "boolean" => web!("srv.bots.type.boolean"),
        _ => web!("srv.bots.type.string"),
    }
}
/// One difference between two revisions, worded for a person.
fn difference(c: &Difference) -> String {
    let command = isolate(&format!("/{}", c.command.as_deref().unwrap_or("")));
    let option = isolate(c.option.as_deref().unwrap_or(""));
    match c.what.as_str() {
        "description" => match (&c.command, &c.option) {
            (None, _) => web!("srv.bots.change.description").into(),
            (Some(_), None) => tr_fmt!(
                "Zmienia opis polecenia {command}.",
                "Changes the description of {command}.",
                "Ändert die Beschreibung von {command}."
            ),
            (Some(_), Some(_)) => tr_fmt!(
                "Zmienia opis opcji {option} polecenia {command}.",
                "Changes the description of the option {option} of {command}.",
                "Ändert die Beschreibung der Option {option} von {command}."
            ),
        },
        "name" => web!("srv.bots.change.name").into(),
        "author" => web!("srv.bots.change.author").into(),
        "command.added" => tr_fmt!(
            "Dodaje polecenie {command}.",
            "Adds the command {command}.",
            "Fügt den Befehl {command} hinzu."
        ),
        "command.removed" => tr_fmt!(
            "Usuwa polecenie {command}.",
            "Removes the command {command}.",
            "Entfernt den Befehl {command}."
        ),
        "option.added" => tr_fmt!(
            "Dodaje opcję {option} do polecenia {command}.",
            "Adds the option {option} to {command}.",
            "Fügt die Option {option} zu {command} hinzu."
        ),
        "option.removed" => tr_fmt!(
            "Usuwa opcję {option} z polecenia {command}.",
            "Removes the option {option} from {command}.",
            "Entfernt die Option {option} aus {command}."
        ),
        "option.type" => tr_fmt!(
            "Zmienia typ opcji {option} polecenia {command}.",
            "Changes the type of the option {option} of {command}.",
            "Ändert den Typ der Option {option} von {command}."
        ),
        "option.required" => tr_fmt!(
            "Zmienia to, czy opcja {option} polecenia {command} jest wymagana.",
            "Changes whether the option {option} of {command} is required.",
            "Ändert, ob die Option {option} von {command} erforderlich ist."
        ),
        "permission.added" => web!("srv.bots.change.permissionAdded").into(),
        "permission.removed" => web!("srv.bots.change.permissionRemoved").into(),
        _ => web!("srv.bots.change.other").into(),
    }
}
fn fact(b: &mut Vec<Block>, label: &str, value: String) {
    b.push(Block::Row(
        label.into(),
        String::new(),
        Control::Value(value),
    ));
}

impl ChatScene {
    fn bot(&self, id: &str) -> Option<&Entry> {
        let list = self.sheet.bots.list.as_ref()?;
        list.bots.iter().find(|e| e.app.id == id)
    }
    pub(super) fn bots_pane(&self, b: &mut Vec<Block>) {
        let v = &self.sheet.bots;
        if let Some(done) = &v.done {
            b.push(Block::Note(done.clone()));
        }
        let Some(list) = &v.list else {
            b.push(Block::Section(web!("srv.bots.title").into()));
            if self.sheet.waiting(Wait::List(Pane::Bots)) {
                b.push(Block::Note(web!("srv.bots.loading").into()));
            } else {
                b.push(Block::Alert(web!("srv.bots.loadFailed").into()));
                b.push(Block::Head(vec![button(
                    web!("common.retry"),
                    Act::Bots,
                    Tone::Plain,
                )]));
            }
            return;
        };
        if let Some(entry) = v.open.as_deref().and_then(|id| self.bot(id)) {
            b.push(Block::Back(web!("srv.bots.back").into()));
            match &entry.installation {
                None => self.bot_review(&entry.app, &list.channels, b),
                Some(_) => self.bot_manage(entry, &list.channels, b),
            }
            return;
        }
        b.push(Block::Section(format!(
            "{} · {}",
            web!("srv.bots.title"),
            list.bots.len()
        )));
        if list.bots.is_empty() {
            b.push(Block::Note(web!("srv.bots.empty").into()));
        }
        for entry in &list.bots {
            let app = &entry.app;
            let parties = if same(&app.author, &app.operator) {
                tr_fmt!(
                    "Autor i operator: {}",
                    "Made and run by {}",
                    "Erstellt und betrieben von {}",
                    isolate(&app.author.name)
                )
            } else {
                tr_fmt!(
                    "Autor: {}, operator: {}",
                    "Made by {}, run by {}",
                    "Erstellt von {}, betrieben von {}",
                    isolate(&app.author.name),
                    isolate(&app.operator.name)
                )
            };
            let installed = entry.installation.as_ref();
            b.push(Block::Item {
                mark: Mark::Icon("bot"),
                title: isolate(&app.name),
                detail: format!(
                    "{} · {parties} · {} · {}",
                    isolate(&app.description),
                    connection(app, installed.is_some()),
                    state(installed.map(|i| i.state.as_str()))
                ),
                tag: None,
                buttons: vec![button(
                    if installed.is_none() {
                        web!("srv.bots.install")
                    } else {
                        web!("srv.bots.manage")
                    },
                    Act::BotOpen(app.id.clone()),
                    Tone::Plain,
                )],
            });
        }
        b.push(Block::Note(web!("srv.bots.note").into()));
    }
    /// What the owner reads before anything is sent, with the channels
    /// starting unticked.
    fn bot_review(&self, app: &App, channels: &[(String, String)], b: &mut Vec<Block>) {
        b.push(Block::Section(tr_fmt!(
            "Instalacja: {}",
            "Install {}",
            "Installieren: {}",
            isolate(&app.name)
        )));
        b.push(Block::Note(isolate(&app.description)));
        if same(&app.author, &app.operator) {
            fact(b, web!("srv.bots.review.madeAndRunBy"), party(&app.author));
        } else {
            fact(b, web!("srv.bots.review.madeBy"), party(&app.author));
            fact(b, web!("srv.bots.review.runBy"), party(&app.operator));
            let operator = isolate(&app.operator.name);
            b.push(Block::Note(tr_fmt!(
                "Ten bot działa u operatora {operator}, który nie jest jego autorem. Ten, kto go uruchamia, otrzymuje to, co członkowie wpisują w jego poleceniach, więc oceń operatora tak samo jak autora.",
                "{operator} runs this bot and is not its author. Whoever runs it receives what members type into its commands, so judge the operator as well as the author.",
                "{operator} betreibt diesen Bot und ist nicht sein Autor. Wer ihn betreibt, erhält, was Mitglieder in seine Befehle tippen, also prüfe den Betreiber wie den Autor."
            )));
        }
        fact(b, web!("srv.bots.review.version"), app.version.clone());
        b.push(Block::Section(web!("srv.bots.commands").into()));
        for command in &app.commands {
            let mut line = format!(
                "/{}  {}",
                isolate(&command.name),
                isolate(&command.description)
            );
            for o in &command.options {
                line.push_str(&format!(
                    "\n  {} ({}, {}): {}",
                    isolate(&o.name),
                    option_kind(&o.kind),
                    if o.required {
                        web!("srv.bots.option.required")
                    } else {
                        web!("srv.bots.option.optional")
                    },
                    isolate(&o.description)
                ));
            }
            b.push(Block::Note(line));
        }
        b.push(Block::Section(web!("srv.bots.review.sendsTitle").into()));
        let operator = isolate(&app.operator.name);
        b.push(Block::Note(tr_fmt!(
            "Gdy członek użyje polecenia, {operator} otrzymuje to polecenie i to, co członek wpisał po nim, razem z nieprzejrzystymi identyfikatorami tego członka, tego serwera i kanału.",
            "When a member uses a command, {operator} receives the command and what the member typed after it, together with opaque identifiers for that member, this server and the channel.",
            "Wenn ein Mitglied einen Befehl nutzt, erhält {operator} den Befehl und was danach getippt wurde, zusammen mit undurchsichtigen Kennungen für das Mitglied, diesen Server und den Kanal."
        )));
        b.push(Block::Note(web!("srv.bots.review.sendsNot").into()));
        b.push(Block::Note(web!("srv.bots.review.reply").into()));
        b.push(Block::Section(web!("srv.bots.channels").into()));
        b.push(Block::Note(web!("srv.bots.review.channelsHelp").into()));
        self.bot_rooms(channels, b);
        b.push(Block::Head(vec![
            button(web!("common.cancel"), Act::BotBack, Tone::Plain),
            button(web!("srv.bots.install"), Act::BotInstall, Tone::Primary),
        ]));
    }
    fn bot_manage(&self, entry: &Entry, channels: &[(String, String)], b: &mut Vec<Block>) {
        let Some(i) = &entry.installation else { return };
        let app = &entry.app;
        b.push(Block::Section(isolate(&app.name)));
        b.push(Block::Note(explanation(&i.state).into()));
        if !app.enabled {
            b.push(Block::Note(web!("srv.bots.explain.disabled").into()));
        }
        fact(b, web!("srv.bots.review.madeBy"), party(&app.author));
        fact(b, web!("srv.bots.manage.operator"), party(&i.operator));
        fact(b, web!("srv.bots.manage.version"), i.version.clone());
        fact(
            b,
            web!("srv.bots.manage.status"),
            connection(app, true).into(),
        );
        b.push(Block::Head(vec![button(
            web!("srv.bots.uninstall"),
            Act::BotUninstall,
            Tone::Danger,
        )]));
        if !same(&i.operator, &app.operator) {
            b.push(Block::Section(web!("srv.bots.operator.title").into()));
            b.push(Block::Note(web!("srv.bots.operator.help").into()));
            fact(b, web!("srv.bots.operator.new"), party(&app.operator));
            fact(b, web!("srv.bots.operator.accepted"), party(&i.operator));
            b.push(Block::Head(vec![button(
                web!("srv.bots.operator.accept"),
                Act::BotAcceptOperator,
                Tone::Primary,
            )]));
        }
        if let Some(p) = &i.pending {
            let (version, at) = (&i.version, date(&p.expires_at));
            b.push(Block::Section(tr_fmt!(
                "Wersja {} czeka na przyjęcie",
                "Revision {} is waiting",
                "Version {} wartet",
                p.version
            )));
            b.push(Block::Note(if i.state == "awaiting-revision" {
                tr_fmt!(
                    "Używasz wersji {version}. Przestała działać dnia {at}. Przyjmij nowszą wersję, aby przywrócić polecenia.",
                    "You are on revision {version}. It stopped working on {at}. Accept the newer revision to bring the commands back.",
                    "Du nutzt Version {version}. Sie funktioniert seit {at} nicht mehr. Nimm die neuere Version an, um die Befehle zurückzubringen."
                )
            } else {
                tr_fmt!(
                    "Używasz wersji {version}. Przestaje działać dnia {at}; potem bot nie udostępnia tu poleceń, dopóki nie przyjmiesz nowszej wersji.",
                    "You are on revision {version}. It stops working on {at}; after that the bot exposes no commands here until you accept the newer revision.",
                    "Du nutzt Version {version}. Sie funktioniert bis {at}; danach bietet der Bot hier keine Befehle an, bis du die neuere Version annimmst."
                )
            }));
            let mut changes = web!("srv.bots.revision.differences").to_owned();
            for c in &p.difference.changes {
                changes.push_str("\n• ");
                changes.push_str(&difference(c));
            }
            b.push(Block::Note(changes));
            b.push(Block::Head(vec![button(
                tr_fmt!(
                    "Przyjmij wersję {}",
                    "Accept revision {}",
                    "Version {} annehmen",
                    p.version
                ),
                Act::BotAcceptVersion,
                Tone::Primary,
            )]));
        }
        b.push(Block::Section(web!("srv.bots.channels").into()));
        b.push(Block::Note(web!("srv.bots.manage.channelsHelp").into()));
        if self.sheet.bots.rooms.is_empty() {
            b.push(Block::Note(web!("srv.bots.manage.channelsEmpty").into()));
        }
        self.bot_rooms(channels, b);
        b.push(Block::Head(vec![button(
            web!("srv.bots.manage.saveChannels"),
            Act::BotChannels,
            Tone::Primary,
        )]));
    }
    fn bot_rooms(&self, channels: &[(String, String)], b: &mut Vec<Block>) {
        if channels.is_empty() {
            b.push(Block::Note(web!("srv.bots.noChannels").into()));
        }
        for (id, name) in channels {
            let on = self.sheet.bots.rooms.contains(id);
            b.push(Block::Row(
                format!("#{name}"),
                String::new(),
                Control::Switch(on, Some(Act::BotRoom(id.clone()))),
            ));
        }
    }
    pub(super) fn refresh_bots(&mut self) {
        let wait = Wait::List(Pane::Bots);
        if !self.sheet.waiting(wait) {
            self.sheet_send(wait, Op::Admin(Request::Bots(Bot::List)));
        }
    }
    /// A new read of the bots, after a change or on its own.
    pub(super) fn bots_read(&mut self, list: Arc<Catalogue>) {
        let v = &mut self.sheet.bots;
        if let Some((name, change)) = v.sent.take() {
            let name = isolate(&name);
            v.done = Some(match change {
                ChangeSet::Install(_) => {
                    v.open = None;
                    tr_fmt!(
                        "Bot {name} jest zainstalowany.",
                        "{name} is installed.",
                        "{name} ist installiert."
                    )
                }
                ChangeSet::Channels(_) => tr_fmt!(
                    "Zapisano kanały bota {name}.",
                    "Channels of {name} saved.",
                    "Kanäle von {name} gespeichert."
                ),
                ChangeSet::AcceptVersion | ChangeSet::AcceptOperator => tr_fmt!(
                    "Bot {name} został zaktualizowany tym, co przyjęto.",
                    "{name} was updated with what you accepted.",
                    "{name} wurde mit dem Angenommenen aktualisiert."
                ),
                ChangeSet::Remove => {
                    v.open = None;
                    tr_fmt!(
                        "Bot {name} został odinstalowany.",
                        "{name} was uninstalled.",
                        "{name} wurde deinstalliert."
                    )
                }
            });
        }
        // A bot gone from the list closes its view; an installed one shows
        // its channels as saved.
        let entry = v
            .open
            .as_ref()
            .and_then(|id| list.bots.iter().find(|e| &e.app.id == id));
        match entry {
            None => v.open = None,
            Some(e) => {
                if let Some(i) = &e.installation {
                    v.rooms = i.channel_ids.clone();
                }
            }
        }
        v.list = Some(list);
    }
    fn bot_apply(&mut self, change: ChangeSet) {
        let v = &self.sheet.bots;
        let (Some(list), Some(id)) = (v.list.clone(), v.open.clone()) else {
            return;
        };
        let Some(name) = self.bot(&id).map(|e| e.app.name.clone()) else {
            return;
        };
        let v = &mut self.sheet.bots;
        v.sent = Some((name, change.clone()));
        v.done = None;
        self.sheet_send(
            Wait::Write,
            Op::Admin(Request::Bots(Bot::Apply {
                reviewed: list,
                app: id,
                change,
            })),
        );
    }
    pub(super) fn bot_acts(&mut self, act: Act) {
        let busy = self.sheet.busy();
        match act {
            Act::Bots => self.refresh_bots(),
            Act::BotOpen(id) => {
                let rooms = self
                    .bot(&id)
                    .and_then(|e| e.installation.as_ref())
                    .map(|i| i.channel_ids.clone())
                    .unwrap_or_default();
                let v = &mut self.sheet.bots;
                v.open = Some(id);
                v.rooms = rooms;
                v.done = None;
                self.sheet.scroll = 0;
                self.sheet.error.clear();
            }
            Act::BotBack => {
                self.sheet.bots.open = None;
                self.sheet.bots.done = None;
                self.sheet.scroll = 0;
            }
            Act::BotRoom(id) => {
                let rooms = &mut self.sheet.bots.rooms;
                if rooms.contains(&id) {
                    rooms.retain(|r| r != &id)
                } else {
                    rooms.push(id)
                }
            }
            _ if busy => {}
            Act::BotInstall => {
                if self.sheet.bots.rooms.is_empty() {
                    self.sheet.error = web!("srv.bots.review.channelsHelp").into();
                    return;
                }
                let rooms = self.ticked();
                self.bot_apply(ChangeSet::Install(rooms))
            }
            Act::BotChannels => {
                let rooms = self.ticked();
                self.bot_apply(ChangeSet::Channels(rooms))
            }
            Act::BotAcceptVersion => self.bot_apply(ChangeSet::AcceptVersion),
            Act::BotAcceptOperator => self.bot_apply(ChangeSet::AcceptOperator),
            Act::BotUninstall => {
                let Some(name) = self
                    .sheet
                    .bots
                    .open
                    .as_deref()
                    .and_then(|id| self.bot(id))
                    .map(|e| e.app.name.clone())
                else {
                    return;
                };
                self.sheet_ask(
                    web!("srv.bots.uninstall.title"),
                    format!(
                        "{} · {}",
                        isolate(&name),
                        web!("srv.bots.uninstall.description")
                    ),
                    web!("srv.bots.uninstall"),
                    Act::BotUninstall,
                );
            }
            _ => {}
        }
    }
    /// The ticked channels in the server's order, as the web sends them.
    fn ticked(&self) -> Vec<String> {
        let v = &self.sheet.bots;
        v.list.as_ref().map_or_else(Vec::new, |l| {
            l.channels
                .iter()
                .filter(|(id, _)| v.rooms.contains(id))
                .map(|(id, _)| id.clone())
                .collect()
        })
    }
    /// The uninstall card's answer.
    pub(super) fn bot_uninstall(&mut self) {
        self.bot_apply(ChangeSet::Remove)
    }
}
fn date(at: &str) -> &str {
    at.get(..10).unwrap_or(at)
}
