use super::*;
use stellarr_client::{
    chat_ops::{admin::Panel, agenda::View},
    live::{Changes, Page, Read, Target},
};

impl ChatScene {
    pub fn invalidate(&mut self, c: Changes) {
        // At connect and after a reconnect, when events may have been missed.
        if c.account_queue {
            self.want_scheduled();
            self.delivery_again();
        }
        let p = &mut self.pending_changes;
        p.account_queue |= c.account_queue;
        p.commands |= c.commands;
        p.events |= c.events;
        p.inbox |= c.inbox;
        p.outcome |= c.outcome;
        p.emoji |= c.emoji;
        p.activity |= c.activity;
        if c.activity {
            self.activity_changed();
        }
        if c.board {
            self.shell.board.asked = false;
        }
    }

    // Never reuse a foreground operation: the menu may represent a write, an
    // editor with unsaved fields or a confirmation. Re-evaluate once it settles.
    pub fn refresh_open_views(
        &mut self,
        client: &stellarr_client::Client,
        user: &str,
        server: &str,
        channels: &[String],
    ) {
        let changes = self.pending_changes;
        let quiet = !self.scheduled_stale && !self.delivery_wanted() && !self.board_wanted();
        if changes == Changes::default() && quiet {
            return;
        }
        let busy = self.tools.busy || self.social.refresh_pending();
        let reads = self.reads(user, server, channels, busy);
        if reads.is_empty() || client.command(stellarr_client::Command::Refresh(reads)) {
            self.refresh_sent(changes, busy);
        }
    }
    /// What the reads just sent answer for. The background ones go once;
    /// a busy dialog keeps the changes its own lists still have to read.
    pub(in crate::chat_ops) fn refresh_sent(&mut self, changes: Changes, busy: bool) {
        self.scheduled_stale = false;
        self.shell.board.asked |= self.board_wanted();
        self.delivery_asked();
        if busy {
            self.pending_changes.inbox = self.tools.busy && changes.inbox;
        } else {
            self.pending_changes = Changes::default();
        }
    }

    pub(in crate::chat_ops) fn reads(
        &self,
        user: &str,
        server: &str,
        channels: &[String],
        busy: bool,
    ) -> Vec<Read> {
        let mut reads = vec![];
        let mut add = |target: Target, nonce: &str| {
            if target.affected(self.pending_changes) {
                reads.push(Read {
                    target,
                    nonce: nonce.into(),
                    user: user.into(),
                    server: server.into(),
                    channel: channels.get(self.active).cloned().unwrap_or_default(),
                });
            }
        };
        if !busy {
            if let Some(target) = &self.tools.watch {
                add(target.clone(), &self.tools.nonce);
            }
            if let Some((i, token)) = self.suggestions.request
                && i == self.active
            {
                add(Target::Suggestions(token), "");
            }
            if let Some((target, nonce)) = self.social.watch() {
                add(target, nonce);
            }
            if self.emoji.is_open() {
                add(Target::Emoji, "");
            }
            // The rail counts them; an open list of them tells it as well.
            if self.tools.watch != Some(Target::Events) {
                add(Target::Events, "");
            }
        }
        if let Some(target) = self.activity_watch() {
            add(target, activities::WATCH);
        }
        // A badge-only read has no authority to open or replace a menu.
        if !self.tools.busy && (busy || !matches!(self.tools.watch, Some(Target::Inbox(_)))) {
            add(Target::Inbox(None), "");
        }
        // What the instance can send this account, once per opened settings.
        if self.delivery_wanted() {
            reads.push(Read {
                target: Target::Delivery,
                nonce: String::new(),
                user: user.into(),
                server: server.into(),
                channel: channels.get(self.active).cloned().unwrap_or_default(),
            });
        }
        // The server's sounds, for the soundboard: when it opens, when the
        // server's change while it is open, and once per call.
        if self.board_wanted() {
            reads.push(Read {
                target: Target::Soundboard,
                nonce: String::new(),
                user: user.into(),
                server: server.into(),
                channel: channels.get(self.active).cloned().unwrap_or_default(),
            });
        }
        // The author's scheduled messages, everywhere, feed the bars over
        // the fields and every scheduled list. The hub sends each changed
        // row, so they are read at connect and after a reconnect, or when a
        // list opens before they were; never on a timer.
        if self.scheduled_stale {
            reads.push(Read {
                target: Target::AccountQueue,
                nonce: String::new(),
                user: user.into(),
                server: server.into(),
                channel: channels.get(self.active).cloned().unwrap_or_default(),
            });
        }
        reads
    }

    pub fn refreshed(
        &mut self,
        channels: &[String],
        read: Read,
        result: Result<Page, &'static str>,
    ) {
        if let Ok(Page::Agenda(View::Inbox(page))) = &result {
            self.inbox_unread = page.unread_count;
            if read.target == Target::Inbox(None) {
                self.notices = Some(Box::new(page.clone()))
            }
        }
        if read.target == Target::Delivery {
            match result {
                Ok(Page::Delivery(can)) => self.delivery_read(Ok(can)),
                _ => self.delivery_read(Err(())),
            }
            return;
        }
        // The soundboard is the server's, whichever channel is open.
        if read.target == Target::Soundboard {
            match result {
                Ok(Page::Soundboard(board)) => self.take_sounds(Ok(board)),
                Ok(_) => {}
                Err(error) => self.take_sounds(Err(error)),
            }
            return;
        }
        // The author's own list holds for every channel and conversation.
        if read.target == Target::AccountQueue && read.nonce.is_empty() {
            match result {
                Ok(Page::Agenda(View::AccountQueue(rows))) => self.take_scheduled(rows),
                Err(error) => self.scheduled_unread(error),
                Ok(_) => {}
            }
            return;
        }
        if let Ok(Page::Agenda(View::Events(rows))) = &result {
            self.rail_events(rows)
        }
        if channels
            .get(self.active)
            .map(String::as_str)
            .unwrap_or_default()
            != read.channel
        {
            return;
        }
        if read.nonce == activities::WATCH
            && let Target::Activities(place) = &read.target
        {
            let result = match result {
                Ok(Page::Activities(library)) => Ok(library),
                Ok(_) => return,
                Err(e) => Err(e),
            };
            self.activity_listed(place, result);
            return;
        }
        match (&read.target, result) {
            (Target::Suggestions(token), Ok(Page::Admin(Panel::Commands(list)))) => {
                self.receive_commands(*token, list)
            }
            (Target::Inbox(None), Ok(Page::Agenda(View::Inbox(page)))) if read.nonce.is_empty() => {
                self.inbox_behind(page)
            }
            (Target::Emoji, Ok(Page::Emoji(names))) => {
                if read.nonce.is_empty() {
                    self.emoji.refresh(names)
                } else {
                    self.social.refresh_emoji(&read.nonce, names)
                }
            }
            (_, result)
                if !self.tools.busy
                    && self.tools.nonce == read.nonce
                    && !read.nonce.is_empty()
                    && self.tools.watch.as_ref() == Some(&read.target) =>
            {
                let first = self.tools.first;
                match result {
                    Ok(Page::Agenda(view)) => {
                        self.hear_events(&view);
                        agenda::show(&mut self.tools, view, self.geometry.w);
                        self.sync_events();
                        self.tools.watch = Some(read.target);
                        self.inbox_answered();
                    }
                    Ok(Page::Admin(panel)) => self.admin_result(panel),
                    Ok(Page::Emoji(names)) => {
                        if let Some(m) = self.tools.message.clone() {
                            self.reactions(m, names)
                        }
                    }
                    Err(error) => {
                        self.tools.error = error.into();
                        self.inbox_failed();
                        return;
                    }
                    _ => return,
                }
                self.tools.nonce = read.nonce;
                self.tools.first =
                    first.min(self.tools.choices.len().saturating_sub(self.tools_rect().2));
                self.tools.selected = self.tools.first;
            }
            _ => {}
        }
    }
    pub(super) fn reactions(&mut self, m: Arc<Wire>, emoji: Vec<String>) {
        let items = emoji.iter().map(|e| react(&m, e)).collect();
        self.tools.show(
            if emoji.is_empty() {
                tr!(
                    "Brak emoji serwera",
                    "No server emoji",
                    "Keine Server-Emoji"
                )
            } else {
                web!("emoji.server")
            },
            "",
            items,
        );
        self.tools.watch = Some(Target::Reactions(m.id.clone()));
        self.tools.message = Some(m);
    }
}

#[test]
fn refresh_without_replaying_writes_or_replacing_drafts() {
    use stellarr_client::chat_ops::agenda::Inbox;
    let mut c = ChatScene::connected(980, 700, "server".into(), "me".into(), vec!["room".into()]);
    let channels = ["id".to_string()];
    let page = |n| {
        View::Inbox(Inbox {
            items: vec![],
            unread_count: n,
            next_before_sequence: None,
        })
    };
    c.invalidate(Changes {
        inbox: true,
        events: true,
        outcome: true,
        ..Default::default()
    });
    let badge = c.reads("me", "server", &channels, false).pop().unwrap();
    c.refreshed(&channels, badge, Ok(Page::Agenda(page(7))));
    assert!(!c.tools.is_open());
    assert_eq!(c.inbox_unread, 7);
    // The bell's read filled the inbox, so opening it asks for nothing.
    c.open_notifications();
    assert!(c.take_action().is_none() && !c.tools.busy);
    let unread = |c: &ChatScene| c.tools.agenda.as_ref()?.inbox.as_ref().map(|i| i.unread);
    assert_eq!(unread(&c), Some(7));
    // The open inbox's own read; the scheduled count is read beside it.
    let reads = c.reads("me", "server", &channels, false);
    assert!(reads.iter().any(|r| r.target == Target::AccountQueue));
    let menu = reads
        .into_iter()
        .find(|r| matches!(r.target, Target::Inbox(_)))
        .unwrap();
    c.refreshed(&channels, menu.clone(), Ok(Page::Agenda(page(3))));
    assert_eq!(unread(&c), Some(3));
    c.event(crate::Event::Tab { reverse: false }, 0);
    c.event(crate::Event::Key(crate::Key::Enter), 0);
    assert!(matches!(
        c.take_action(),
        Some(Action::Chat(
            _,
            Op::Agenda(stellarr_client::chat_ops::agenda::Request::ReadAll)
        ))
    ));
    c.refreshed(&channels, menu.clone(), Ok(Page::Agenda(page(2))));
    assert!(c.tools.busy);
    assert!(c.take_action().is_none());
    c.tools = Default::default();
    agenda::choose(&mut c.tools, agenda::Step::Delete("n1".into()), 980);
    c.tools.edit.body = "draft".into();
    c.refreshed(&channels, menu, Ok(Page::Agenda(page(0))));
    assert_eq!(c.tools.edit.body, "draft");
    assert_eq!(c.inbox_unread, 0);
    c.admin_result(Panel::Interaction("abc".into(), "pending".into()));
    let outcome = c
        .reads("me", "server", &channels, false)
        .into_iter()
        .find(|r| r.target == Target::Outcome("abc".into()))
        .unwrap();
    c.refreshed(
        &channels,
        outcome.clone(),
        Ok(Page::Admin(Panel::Interaction(
            "abc".into(),
            "answered".into(),
        ))),
    );
    assert_eq!(c.tools.title, "Bot odpowiedział");
    c.refreshed(
        &channels,
        outcome,
        Ok(Page::Admin(Panel::Interaction(
            "abc".into(),
            "pending".into(),
        ))),
    );
    assert_eq!(c.tools.title, "Bot odpowiedział");
    assert!(c.take_action().is_none());
}
