//! The bots pane, as the web's: the instance's bots for the owner, a review
//! before anything is installed, and what an installed bot does here.
use super::form::boxed;
use super::frame::{Frame, Paint};
use super::panes::{Block, Tone, button};
use super::piece::{Drawn, Piece, Said};
use super::prose::Prose;
use super::rows::{DETAIL, End, NAME, Row, Words};
use super::*;
use crate::appearance::rows::{TITLE, px, snap};
use crate::controls::{Place, State};
use stellarr_client::chat_ops::admin::bots::{
    Action as Bot, App, COMMANDS, Catalogue, Change as Difference, ChangeSet, Entry, HISTORY,
    Installation, Party, Use,
};
use stellarr_client::chat_ops::agenda::clock;
use stellarr_ui::text::{LineBox, bidi};

mod calls;

/// What the pane shows besides the list: a bot being installed or managed,
/// the channels ticked for it, and what the last change did.
#[derive(Default)]
pub(super) struct BotView {
    pub(super) list: Option<Arc<Catalogue>>,
    pub(super) open: Option<String>,
    pub(super) rooms: Vec<(Use, String)>,
    /// The bot and the change last sent, said once its answer lands.
    pub(super) sent: Option<(String, ChangeSet)>,
    pub(super) done: Option<String>,
}

/// The channels an installation has, each under what it is for.
fn rooms(i: &Installation) -> Vec<(Use, String)> {
    Use::ALL
        .into_iter()
        .flat_map(|what| i.channels(what).iter().map(move |id| (what, id.clone())))
        .collect()
}
/// Names a manifest's author wrote sit in a run isolated for direction, so
/// a directional character in them cannot reorder what is around them. Text
/// without one needs no isolation, and the marks would take its whole line
/// out of the app's own typeface.
fn isolate(text: &str) -> String {
    if text.lines().any(bidi::directional) {
        format!("\u{2068}{text}\u{2069}")
    } else {
        text.to_owned()
    }
}
fn same(a: &Party, b: &Party) -> bool {
    a.name == b.name && a.url == b.url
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
/// What the channels for one thing are listed under.
fn heading(what: Use) -> &'static str {
    match what {
        Use::Answer => tr!(
            "Kanały, na których można go zawołać",
            "Channels where members can call it",
            "Kanäle, in denen Mitglieder ihn rufen können"
        ),
        Use::Post => web!("srv.bots.messageChannels"),
    }
}
fn option_kind(kind: &str) -> &'static str {
    match kind {
        "integer" => web!("srv.bots.type.integer"),
        "boolean" => web!("srv.bots.type.boolean"),
        _ => web!("srv.bots.type.string"),
    }
}
/// One difference between two revisions of the bot called `slug`, worded for
/// a person.
fn difference(c: &Difference, slug: &str) -> String {
    if let Some(call) = calls::difference(c, slug) {
        return call;
    }
    let form = match (c.what.as_str(), &c.command, &c.option) {
        ("description", None, _) => web_form!("srv.bots.change.description"),
        ("description", _, None) => web_form!("srv.bots.change.descriptionCommand"),
        ("description", ..) => web_form!("srv.bots.change.descriptionOption"),
        ("name", ..) => web_form!("srv.bots.change.name"),
        ("author", ..) => web_form!("srv.bots.change.author"),
        ("command.added", ..) => web_form!("srv.bots.change.commandAdded"),
        ("command.removed", ..) => web_form!("srv.bots.change.commandRemoved"),
        ("option.added", ..) => web_form!("srv.bots.change.optionAdded"),
        ("option.removed", ..) => web_form!("srv.bots.change.optionRemoved"),
        ("option.type", ..) => web_form!("srv.bots.change.optionType"),
        ("option.required", ..) => web_form!("srv.bots.change.optionRequired"),
        ("permission.added", ..) => match c.permission.as_deref() {
            Some("commands.respond") => web_form!("srv.bots.change.mayAnswer"),
            Some("messages.send") => web_form!("srv.bots.change.mayPost"),
            _ => web_form!("srv.bots.change.permissionAdded"),
        },
        ("permission.removed", ..) => match c.permission.as_deref() {
            Some("commands.respond") => web_form!("srv.bots.change.mayNotAnswer"),
            Some("messages.send") => web_form!("srv.bots.change.mayNotPost"),
            _ => web_form!("srv.bots.change.permissionRemoved"),
        },
        _ => web_form!("srv.bots.change.other"),
    };
    let command = isolate(&format!("/{}", c.command.as_deref().unwrap_or("")));
    let option = isolate(c.option.as_deref().unwrap_or(""));
    language::filled(form, &[("command", &command), ("option", &option)])
}
/// `CommandList`: what a member can type, each command over its options, as
/// one note.
fn commands(app: &App) -> Prose {
    let mut list = Prose::list().last();
    for (i, command) in app.commands.iter().enumerate() {
        let name = format!("/{}", isolate(&command.name));
        let words = format!(" {}", isolate(&command.description));
        list.push(
            vec![(name, true), (words, false)],
            0,
            if i == 0 { -4 } else { 10 },
        );
        for o in &command.options {
            let needed = if o.required {
                web!("srv.bots.option.required")
            } else {
                web!("srv.bots.option.optional")
            };
            let words = format!(
                "{} {}, {needed}: {}",
                isolate(&o.name),
                option_kind(&o.kind),
                isolate(&o.description)
            );
            list.push(vec![(words, false)], 14, 2);
        }
    }
    list
}
fn fact(label: &'static str, value: impl Into<String>) -> Block {
    Block::Own(Box::new(Fact {
        label,
        value: value.into(),
        page: None,
    }))
}
/// A name and the address that goes with it, which opens when it is a safe
/// one.
fn party(label: &'static str, p: &Party) -> Block {
    let name = isolate(&p.name);
    let safe = p.url.starts_with("https://");
    Block::Own(Box::new(Fact {
        label,
        value: if safe {
            format!("{name} · ")
        } else {
            format!("{name} · {}", p.url)
        },
        page: safe.then(|| Page {
            url: p.url.clone(),
            of: p.name.clone(),
            what: label,
        }),
    }))
}

impl ChatScene {
    pub(super) fn bot(&self, id: &str) -> Option<&Entry> {
        let list = self.sheet.bots.list.as_ref()?;
        list.bots.iter().find(|e| e.app.id == id)
    }
    pub(super) fn bots_pane(&self, b: &mut Vec<Block>) {
        let v = &self.sheet.bots;
        if let Some(done) = &v.done {
            b.push(Block::Note(done.clone()));
        }
        let title = web!("srv.bots.title");
        let Some(list) = &v.list else {
            return self.sheet.unread(title, b);
        };
        if let Some(entry) = v.open.as_deref().and_then(|id| self.bot(id)) {
            return match &entry.installation {
                None => self.bot_review(&entry.app, &list.channels, b),
                Some(_) => self.bot_manage(entry, &list.channels, b),
            };
        }
        let count = list.bots.len().to_string();
        b.push(Block::Counted(title.into(), count));
        if list.bots.is_empty() {
            b.push(Words::empty(web!("srv.bots.empty")));
        }
        let off = self.sheet.busy();
        b.extend(list.bots.iter().map(|entry| bot_row(entry, off)));
        b.push(Block::Foot(web!("srv.bots.note").into(), vec![]));
    }
    /// What the owner reads before anything is sent, with the channels
    /// starting unticked.
    fn bot_review(&self, app: &App, channels: &[(String, String)], b: &mut Vec<Block>) {
        let busy = self.sheet.busy();
        let operator = isolate(&app.operator.name);
        let run_by = [("operator", operator.as_str())];
        b.push(Block::Section(language::filled(
            web_form!("srv.bots.review.title"),
            &[("name", &isolate(&app.name))],
        )));
        b.push(Words::empty(isolate(&app.description)));
        if same(&app.author, &app.operator) {
            b.push(party(web!("srv.bots.review.madeAndRunBy"), &app.author));
        } else {
            b.push(party(web!("srv.bots.review.madeBy"), &app.author));
            b.push(party(web!("srv.bots.review.runBy"), &app.operator));
            b.push(Words::empty(language::filled(
                web_form!("srv.bots.review.differs"),
                &run_by,
            )));
        }
        b.push(fact(web!("srv.bots.review.version"), app.version.as_str()));

        if app.asks(COMMANDS) {
            b.push(Block::Section(web!("srv.bots.commands").into()));
            b.push(Block::Own(Box::new(commands(app))));

            b.push(Block::Section(web!("srv.bots.review.sendsTitle").into()));
            // One that reads the channel learns names and other messages.
            let sends_not = if app.asks(HISTORY) {
                tr!(
                    "Nie otrzymuje profili ani ról członków. Identyfikator członka jest inny na każdym serwerze i zmienia się po ponownym zainstalowaniu bota.",
                    "It does not receive members' profiles or roles. The identifier for a member differs on every server, and it differs again if the bot is reinstalled.",
                    "Es erhält weder Profile noch Rollen der Mitglieder. Die Kennung eines Mitglieds ist auf jedem Server anders und ändert sich noch einmal, wenn der Bot neu installiert wird."
                )
            } else {
                web!("srv.bots.review.sendsNot")
            };
            let sends = Prose::default()
                .last()
                .note(language::filled(
                    web_form!("srv.bots.review.sends"),
                    &run_by,
                ))
                .note(sends_not)
                .note(web!("srv.bots.review.reply"));
            b.push(Block::Own(Box::new(sends)));
        }
        calls::review(app, b);
        if app.may(Use::Post) {
            b.push(Block::Section(web!("srv.bots.review.postsTitle").into()));
            let posts = Prose::default()
                .last()
                .note(web!("srv.bots.review.posts"))
                .note(language::filled(
                    web_form!("srv.bots.review.postsNot"),
                    &run_by,
                ))
                .note(web!("srv.bots.review.postsSeen"));
            b.push(Block::Own(Box::new(posts)));
        }

        for what in Use::ALL.into_iter().filter(|what| app.may(*what)) {
            let help = match what {
                Use::Answer => web!("srv.bots.review.channelsHelp"),
                Use::Post => web!("srv.bots.review.messageChannelsHelp"),
            };
            self.bot_rooms(what, vec![help], channels, b);
        }
        let [commands, messages] = Use::ALL.map(|what| self.ticked(what).len());
        let none = commands + messages == 0;
        let note = if none {
            web!("srv.bots.review.needsChannel").into()
        } else if Use::ALL.into_iter().all(|what| app.may(what)) {
            // The first list is out of sight by now.
            language::filled(
                web_form!("srv.bots.review.chosen"),
                &[
                    ("commands", &commands.to_string()),
                    ("messages", &messages.to_string()),
                ],
            )
        } else {
            String::new()
        };
        let install = button(web!("srv.bots.install"), Act::BotInstall, Tone::Plain);
        b.push(Block::Foot(
            note,
            vec![
                button(web!("common.cancel"), Act::BotBack, Tone::Plain).off(busy),
                install.off(busy || none),
            ],
        ));
    }
    fn bot_manage(&self, entry: &Entry, channels: &[(String, String)], b: &mut Vec<Block>) {
        let Some(i) = &entry.installation else { return };
        let busy = self.sheet.busy();
        let app = &entry.app;
        let accept = |label: &str, act: Act| {
            Block::Foot(
                String::new(),
                vec![button(label, act, Tone::Plain).off(busy)],
            )
        };
        b.push(Block::Section(isolate(&app.name)));
        b.push(Words::empty(explanation(&i.state)));
        if !app.enabled {
            b.push(Words::empty(web!("srv.bots.explain.disabled")));
        }
        b.push(party(web!("srv.bots.review.madeBy"), &app.author));
        b.push(party(web!("srv.bots.manage.operator"), &i.operator));
        b.push(fact(web!("srv.bots.manage.version"), i.version.as_str()));
        b.push(fact(web!("srv.bots.manage.status"), connection(app, true)));
        let uninstall = button(web!("srv.bots.uninstall"), Act::BotUninstall, Tone::Danger).said(
            language::filled(web_form!("srv.bots.uninstallLabel"), &[("name", &app.name)]),
        );
        b.push(Block::Foot(
            String::new(),
            vec![
                button(web!("srv.bots.back"), Act::BotBack, Tone::Plain).off(busy),
                uninstall.off(busy),
            ],
        ));
        if !same(&i.operator, &app.operator) {
            b.push(Block::Section(web!("srv.bots.operator.title").into()));
            b.push(Words::empty(web!("srv.bots.operator.help")));
            b.push(party(web!("srv.bots.operator.new"), &app.operator));
            b.push(party(web!("srv.bots.operator.accepted"), &i.operator));
            b.push(accept(
                web!("srv.bots.operator.accept"),
                Act::BotAcceptOperator,
            ));
        }
        if let Some(p) = &i.pending {
            let newer = [("version", p.version.as_str())];
            b.push(Block::Section(language::filled(
                web_form!("srv.bots.revision.title"),
                &newer,
            )));
            let form = if i.state == "awaiting-revision" {
                web_form!("srv.bots.revision.stopped")
            } else {
                web_form!("srv.bots.revision.stops")
            };
            let mut waits = Prose::default()
                .note(language::filled(
                    form,
                    &[
                        ("version", &i.version),
                        ("date", &clock::short_date(&p.expires_at)),
                    ],
                ))
                .note(web!("srv.bots.revision.differences"));
            for (n, c) in p.difference.changes.iter().enumerate() {
                let line = format!("• {}", difference(c, &app.slug));
                waits.push(vec![(line, false)], 0, if n == 0 { 10 } else { 0 });
            }
            b.push(Block::Own(Box::new(waits)));
            let label = language::filled(web_form!("srv.bots.revision.accept"), &newer);
            b.push(accept(&label, Act::BotAcceptVersion));
        }
        calls::manage(app, &i.permissions, b);
        for what in Use::ALL.into_iter().filter(|what| i.may(*what)) {
            let ticked = self.ticked(what);
            let (help, empty) = match what {
                Use::Answer => (
                    web!("srv.bots.manage.channelsHelp"),
                    web!("srv.bots.manage.channelsEmpty"),
                ),
                Use::Post => (
                    web!("srv.bots.manage.messageChannelsHelp"),
                    web!("srv.bots.manage.messageChannelsEmpty"),
                ),
            };
            let notes = if ticked.is_empty() {
                vec![help, empty]
            } else {
                vec![help]
            };
            self.bot_rooms(what, notes, channels, b);
            let saved = i.channels(what);
            let changed = channels
                .iter()
                .any(|(id, _)| saved.contains(id) != ticked.contains(id));
            let save = button(
                web!("srv.bots.manage.saveChannels"),
                Act::BotChannels(what),
                Tone::Plain,
            );
            b.push(Block::Foot(String::new(), vec![save.off(busy || !changed)]));
        }
    }
    /// The channels it may do one thing in, each with a checkbox.
    fn bot_rooms(
        &self,
        what: Use,
        said: Vec<&'static str>,
        channels: &[(String, String)],
        b: &mut Vec<Block>,
    ) {
        b.push(Block::Section(heading(what).into()));
        let mut notes = Prose::default();
        for text in said {
            notes = notes.note(text);
        }
        if channels.is_empty() {
            notes = notes.note(web!("srv.bots.noChannels"));
        }
        b.push(Block::Own(Box::new(notes)));
        b.extend(channels.iter().map(|(id, name)| {
            Block::Own(Box::new(Tick {
                what,
                id: id.clone(),
                name: format!("#{name}"),
                on: self.bot_room(what, id),
                off: self.sheet.busy(),
                rest: 0,
            }))
        }));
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
            let form = match change {
                ChangeSet::Install(_) => web_form!("srv.bots.done.installed"),
                ChangeSet::Channels(..) => web_form!("srv.bots.done.channels"),
                ChangeSet::AcceptVersion | ChangeSet::AcceptOperator => {
                    web_form!("srv.bots.done.accepted")
                }
                ChangeSet::Remove => web_form!("srv.bots.done.uninstalled"),
            };
            if matches!(change, ChangeSet::Install(_) | ChangeSet::Remove) {
                v.open = None;
            }
            v.done = Some(language::filled(form, &[("name", &isolate(&name))]));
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
                    v.rooms = rooms(i);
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
            Act::BotOpen(id) => {
                let rooms = self
                    .bot(&id)
                    .and_then(|e| e.installation.as_ref())
                    .map(rooms)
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
            Act::Visit(url) => self.action = Some(Action::OpenWeb(url)),
            _ if busy => {}
            Act::BotRoom(what, id) => {
                let room = (what, id);
                let rooms = &mut self.sheet.bots.rooms;
                if rooms.contains(&room) {
                    rooms.retain(|r| r != &room)
                } else {
                    rooms.push(room)
                }
            }
            Act::BotInstall => {
                let open = self.sheet.bots.open.as_deref();
                let Some(entry) = open.and_then(|id| self.bot(id)) else {
                    return;
                };
                let uses = Use::ALL.into_iter().filter(|what| entry.app.may(*what));
                let chosen: Vec<_> = uses.map(|what| (what, self.ticked(what))).collect();
                if chosen.iter().any(|(_, rooms)| !rooms.is_empty()) {
                    self.bot_apply(ChangeSet::Install(chosen))
                }
            }
            Act::BotChannels(what) => {
                let rooms = self.ticked(what);
                self.bot_apply(ChangeSet::Channels(what, rooms))
            }
            Act::BotAcceptVersion => self.bot_apply(ChangeSet::AcceptVersion),
            Act::BotAcceptOperator => self.bot_apply(ChangeSet::AcceptOperator),
            _ => {}
        }
    }
    fn bot_room(&self, what: Use, id: &str) -> bool {
        let rooms = &self.sheet.bots.rooms;
        rooms.iter().any(|(of, room)| *of == what && room == id)
    }
    /// The channels ticked for one thing, in the server's order, as the web
    /// sends them.
    fn ticked(&self, what: Use) -> Vec<String> {
        self.sheet.bots.list.as_ref().map_or_else(Vec::new, |l| {
            l.channels
                .iter()
                .filter(|(id, _)| self.bot_room(what, id))
                .map(|(id, _)| id.clone())
                .collect()
        })
    }
    /// "Yes" to taking the open bot off.
    pub(super) fn bot_uninstall(&mut self) {
        self.bot_apply(ChangeSet::Remove)
    }
}
/// A bot in the list, with who made and runs it and how it is doing.
fn bot_row(entry: &Entry, off: bool) -> Block {
    let app = &entry.app;
    let author = isolate(&app.author.name);
    let parties = if same(&app.author, &app.operator) {
        language::filled(web_form!("srv.bots.byBoth"), &[("name", &author)])
    } else {
        language::filled(
            web_form!("srv.bots.by"),
            &[
                ("author", &author),
                ("operator", &isolate(&app.operator.name)),
            ],
        )
    };
    let installed = entry.installation.as_ref();
    let (label, said) = if installed.is_none() {
        (web!("srv.bots.install"), web_form!("srv.bots.installLabel"))
    } else {
        (web!("srv.bots.manage"), web_form!("srv.bots.manageLabel"))
    };
    let open = button(label, Act::BotOpen(app.id.clone()), Tone::Plain);
    Block::Own(Box::new(Row {
        title: isolate(&app.name),
        detail: format!(
            "{}\n{parties} · {} · {}",
            isolate(&app.description),
            connection(app, installed.is_some()),
            state(installed.map(|i| i.state.as_str()))
        ),
        ends: vec![End::Button(
            open.said(language::filled(said, &[("name", &app.name)]))
                .off(off),
        )],
        fold: Some(0),
        ..Row::default()
    }))
}

/// One thing about a bot: what it is over what it says, with the page it
/// leads to at its end.
struct Fact {
    label: &'static str,
    value: String,
    page: Option<Page>,
}
struct Page {
    url: String,
    /// Whose it is, for a reader, and what they are to the bot.
    of: String,
    what: &'static str,
}
impl Piece for Fact {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        // 14 px, the label's 22, 2 more and the lines at 17.
        let r = Rect::new(at.x, at.y + 14, at.width, 22);
        f.paint
            .push(Paint::Faced(r, self.label.into(), NAME, 22, INK));
        let top = at.y + 38;
        let lines = DETAIL.line_count(&self.value, at.width.max(1)).max(1);
        let r = Rect::new(at.x, top, at.width, 17 * lines);
        let end = DETAIL.width(&self.value);
        f.paint.push(Paint::Faced(r, self.value, DETAIL, 17, DIM));
        let mut high = 17 * lines;
        if let Some(page) = self.page {
            let wide = DETAIL.width(&page.url);
            // On the name's line, or on one of its own.
            let (x, y) = if lines == 1 && end + wide <= at.width {
                (at.x + end as i32, top)
            } else {
                high += 17;
                (at.x, top + 17 * lines as i32)
            };
            let r = Rect::new(x, y, wide.min(at.width), 17);
            let act = Act::Visit(page.url.clone());
            f.targets.push((r, Hit::Act(act), true));
            f.paint.push(Paint::Own(r, Box::new(page)));
        }
        38 + high + 14
    }
    #[cfg(test)]
    fn words(&self) -> String {
        let url = self.page.as_ref().map_or("", |p| &p.url);
        format!("{} | {}{url}", self.label, self.value)
    }
}
impl Drawn for Page {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State) {
        let y = LineBox::centred_in(12, 12 * 145, r.y, 17);
        let url = crate::shell::ellipsize_face(&self.url, DETAIL, r.width);
        DETAIL.draw(s, r.x, y, &url, DIM);
        if at.hot {
            s.fill(Rect::new(r.x, r.y + 15, r.width, 1), DIM);
        }
        if at.focus {
            c.kit(Place::Sheet, CARD).ring(s, r, 3);
        }
    }
    fn said(&self) -> Said {
        Said {
            name: self.of.clone(),
            detail: self.what.into(),
            ..Said::default()
        }
    }
}
/// A channel with a checkbox, which the whole row ticks.
struct Tick {
    what: Use,
    id: String,
    name: String,
    on: bool,
    off: bool,
    /// How far its top is from the pixel it is drawn on, in 64ths of one.
    rest: i32,
}
impl Tick {
    /// `.sec-row`: 14 px over and under the name's line.
    const TALL: i32 = px(28) + TITLE.line();
}
impl Piece for Tick {
    fn place(mut self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        self.rest = f.rest;
        let row = boxed(at.x, px(at.y) + f.rest, at.width, Self::TALL);
        let act = Act::BotRoom(self.what, self.id.clone());
        f.targets.push((row, Hit::Act(act), true));
        f.paint.push(Paint::Own(row, self));
        f.spare = Self::TALL - px(row.height as i32);
        row.height
    }
    fn under_rule(&self) -> bool {
        true
    }
    #[cfg(test)]
    fn words(&self) -> String {
        self.name.clone()
    }
}
impl Drawn for Tick {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State) {
        let top = px(r.y) + self.rest;
        let mark = Rect::new(r.x, snap(top + (Self::TALL - px(13)) / 2), 13, 13);
        let at = State {
            off: self.off,
            ..at
        };
        c.kit(Place::Sheet, CARD).check(s, mark, self.on, at);
        let room = r.width.saturating_sub(29);
        let name = crate::shell::ellipsize_face(&self.name, TITLE.face(), room);
        let y = TITLE.at(top + px(14));
        TITLE.face().draw(s, r.x + 29, y, &name, INK);
    }
    fn said(&self) -> Said {
        Said {
            name: self.name.clone(),
            detail: heading(self.what).into(),
            ticked: Some(self.on),
            off: self.off,
            ..Said::default()
        }
    }
}

#[cfg(test)]
mod tests;
