//! Inviting people to the server, as the web's dialog: the friends to send
//! an invitation to, then the server's link for everyone else. Friends
//! already on the server stay on the list, marked, so their absence does not
//! read as having no such friend.
use super::panes::{Block, Mark, Tone, button};
use super::*;
use stellarr_client::chat_ops::servers::{Expiry, invite_expiry};
use stellarr_client::social::User;

/// How long "Copied" stays on the copy button, in milliseconds.
const COPIED_FOR: u64 = 1400;

/// What the invite dialog keeps while it is open. Closing forgets it.
#[derive(Default)]
pub(super) struct Inviting {
    /// Friends invited since the dialog opened.
    pub(super) sent: Vec<String>,
    /// The friend whose invitation is on its way.
    pub(super) sending: Option<String>,
    /// Making the link failed.
    pub(super) failed: bool,
    /// When "Copied" turns back to "Copy" once the link was copied, in
    /// scene time: zero until the scene next moves on and names it.
    pub(super) copied: Option<u64>,
    /// When the dialog opened; the link's lifetime counts from then.
    opened: Option<std::time::SystemTime>,
}

/// A presence in words, as the friends list says it.
pub(super) fn presence(u: &User) -> &'static str {
    match u.presence.as_str() {
        "online" => web!("presence.online"),
        "idle" => web!("presence.idle"),
        "dnd" => web!("presence.dnd"),
        _ => web!("presence.offline"),
    }
}

/// How long the link has left, in the web's words.
fn lifetime(left: Expiry) -> String {
    let later = |n: u64, pl: [&str; 3], en: [&str; 2], de: [&str; 2]| {
        let n = language::counted(n, pl, en, de);
        let time = tr_fmt!("za {n}", "in {n}", "in {n}");
        tr_fmt!(
            "Link wygasa {time}.",
            "The link expires {time}.",
            "Der Link läuft {time} ab."
        )
    };
    match left {
        Expiry::Never => web!("invite.expiresNever").into(),
        Expiry::Expired => web!("invite.expired").into(),
        Expiry::Minutes(n) => later(
            n,
            ["minutę", "minuty", "minut"],
            ["minute", "minutes"],
            ["Minute", "Minuten"],
        ),
        Expiry::Hours(n) => later(
            n,
            ["godzinę", "godziny", "godzin"],
            ["hour", "hours"],
            ["Stunde", "Stunden"],
        ),
        Expiry::Days(n) => later(
            n,
            ["dzień", "dni", "dni"],
            ["day", "days"],
            ["Tag", "Tagen"],
        ),
    }
}

impl ChatScene {
    /// Opens a short dialog of its own, leaving whatever the sheet held.
    /// False while a list dialog waits for its answer.
    pub(super) fn open_dialog(&mut self, scope: Scope) -> bool {
        if self.tools.busy {
            self.notice(wait_first());
            return false;
        }
        let mut queue = std::mem::take(&mut self.sheet.queue);
        let mut moved_from = self.sheet.moved_from;
        if self.sheet.chat != self.active {
            queue.clear();
            moved_from = None;
        }
        // What an earlier dialog sent answers that dialog, never this one.
        for wait in &mut queue {
            if !matches!(wait, Wait::Load | Wait::List(_)) {
                *wait = Wait::Stale;
            }
        }
        self.close_sound();
        self.stop_sound();
        // The web's `Modal` starts on its first control, the way out.
        self.sheet = Sheet {
            open: true,
            focus: Some(Hit::Close),
            scope,
            pane: Pane::Room,
            chat: self.active,
            moved_from,
            queue,
            kind: "text",
            ..Sheet::default()
        };
        self.tools = Tools::default();
        self.appearance.open = false;
        self.shell.drawer = false;
        self.shell.menu = None;
        true
    }
    /// The rail's and the channel menu's invite: friends to invite and the
    /// server's link, for whoever manages the server, as on the web. False
    /// without that right.
    pub(crate) fn open_invite(&mut self) -> bool {
        if self.live.is_none() || !self.can("manageServer") {
            return false;
        }
        if self.open_dialog(Scope::Invite) {
            self.sheet.inviting.opened = Some(std::time::SystemTime::now());
            self.read_invites();
            self.flush_sheet();
        }
        true
    }
    fn read_invites(&mut self) {
        let wait = Wait::List(Pane::Invites);
        if !self.sheet.waiting(wait) {
            self.sheet_send(wait, Op::Moderate(Task::Invites));
        }
    }
    /// The friends, those not on the server first, then by name.
    pub(super) fn invitable(&self) -> Vec<(&User, bool)> {
        let mut people: Vec<_> = self
            .social
            .list
            .friends
            .iter()
            .map(|f| {
                let member = self.shell.members.iter().any(|m| m.id == f.user.id);
                (&f.user, member)
            })
            .collect();
        people.sort_by(|(a, x), (b, y)| {
            x.cmp(y).then_with(|| {
                a.display_name
                    .to_lowercase()
                    .cmp(&b.display_name.to_lowercase())
            })
        });
        people
    }
    /// How long the server's first link has left, counted from when the
    /// dialog opened.
    pub(super) fn invite_lifetime(&self) -> String {
        let link = self.sheet.invites.as_ref().and_then(|l| l.first());
        let opened = self.sheet.inviting.opened;
        let now = opened.unwrap_or_else(std::time::SystemTime::now);
        let expires = link.and_then(|l| l.expires_at.as_deref());
        lifetime(invite_expiry(expires, now))
    }
    /// The dialog's title, with the server's name.
    pub(super) fn invite_title(&self) -> String {
        let server = self
            .shell
            .servers
            .get(self.shell.server)
            .cloned()
            .unwrap_or_default();
        tr_fmt!(
            "Zaproś znajomych na serwer {server}",
            "Invite friends to {server}",
            "Freunde auf den Server {server} einladen"
        )
    }
    pub(super) fn invite_detail(&self) -> &'static str {
        if self.social.list.friends.is_empty() {
            web!("invite.subtitleAlone")
        } else {
            web!("invite.subtitle")
        }
    }
    pub(super) fn invite_blocks(&self) -> Vec<Block> {
        let s = &self.sheet;
        let v = &s.inviting;
        let people = self.invitable();
        let link = s.invites.as_ref().and_then(|l| l.first());
        let mut b = vec![];
        if !people.is_empty() {
            b.push(Block::Search);
            if !s.error.is_empty() {
                b.push(Block::Alert(s.error.clone()));
            }
            let needle = s.query.body.trim().to_lowercase();
            let shown: Vec<_> = people
                .iter()
                .filter(|(u, _)| {
                    needle.is_empty() || u.display_name.to_lowercase().contains(&needle)
                })
                .collect();
            if shown.is_empty() {
                b.push(Block::Item {
                    mark: Mark::None,
                    title: web!("invite.noMatches").into(),
                    detail: web!("invite.noMatchesDetail").into(),
                    tag: None,
                    buttons: vec![],
                });
            }
            for (u, member) in shown {
                let sent = v.sent.contains(&u.id);
                let sending = v.sending.as_deref() == Some(u.id.as_str());
                let label = if sent {
                    web!("invite.sent")
                } else if sending {
                    web!("invite.sending")
                } else {
                    web!("invite.button")
                };
                let tone = if sent {
                    Tone::Sent
                } else {
                    Tone::Soft(link.is_some() && !sending)
                };
                b.push(Block::Item {
                    mark: Mark::Person(u.id.clone(), u.presence.clone()),
                    title: u.display_name.clone(),
                    detail: presence(u).into(),
                    tag: member.then(|| web!("invite.alreadyMember").into()),
                    buttons: if *member {
                        vec![]
                    } else {
                        vec![button(label, Act::SendInvite(u.id.clone()), tone)]
                    },
                });
            }
        }
        let code = link.and_then(|l| crate::login::local_invite(&l.url));
        b.push(Block::Section(
            if code.is_some() {
                web!("auth.invite.codeLabel")
            } else if people.is_empty() {
                web!("invite.linkField")
            } else {
                web!("invite.linkLabel")
            }
            .into(),
        ));
        match (link, &s.invites) {
            (_, None) => b.push(Block::Note(web!("common.loading").into())),
            (None, Some(_)) => b.push(Block::Foot(
                web!("invite.noLink").into(),
                vec![
                    button(web!("settings.newInvite"), Act::CreateInvite, Tone::Primary)
                        .off(s.waiting(Wait::Mint)),
                ],
            )),
            (Some(l), _) => {
                let shown = code.clone().unwrap_or_else(|| l.url.clone());
                let copied = v.copied.is_some();
                b.push(Block::Item {
                    mark: Mark::Icon("link"),
                    title: shown.clone(),
                    detail: String::new(),
                    tag: None,
                    buttons: vec![button(
                        if copied {
                            web!("invite.copied")
                        } else {
                            web!("invite.copy")
                        },
                        Act::Copy(shown),
                        Tone::Primary,
                    )],
                });
                let left = self.invite_lifetime();
                let note = if code.is_some() {
                    web!("auth.setup.localInvite")
                } else {
                    web!("invite.linkNote")
                };
                b.push(Block::Note(format!("{left} {note}")));
            }
        }
        if v.failed {
            b.push(Block::Alert(web!("invite.createFailed").into()));
        }
        b
    }
    pub(super) fn invite_acts(&mut self, act: Act) {
        let link = self
            .sheet
            .invites
            .as_ref()
            .and_then(|l| l.first())
            .map(|l| l.id.clone());
        match act {
            Act::SendInvite(user) => {
                let v = &self.sheet.inviting;
                let Some(link) = link else { return };
                if v.sending.is_some() || v.sent.contains(&user) {
                    return;
                }
                self.sheet.error.clear();
                self.sheet.inviting.sending = Some(user.clone());
                self.sheet_send(Wait::Send, Op::Moderate(Task::SendInvite(link, user)));
            }
            Act::CreateInvite if link.is_none() && !self.sheet.waiting(Wait::Mint) => {
                self.sheet.inviting.failed = false;
                self.sheet_send(Wait::Mint, Op::Moderate(Task::CreateInvite));
            }
            Act::Copy(text) => {
                self.sheet.inviting.copied = Some(0);
                self.action = Some(Action::Copy(text));
            }
            _ => {}
        }
    }
    /// An invitation sent, or a link made, for the invite dialog.
    pub(super) fn invite_read(&mut self, wait: Wait, result: ResultView) {
        let v = &mut self.sheet.inviting;
        match (wait, result) {
            (Wait::Send, ResultView::Error(_)) => {
                v.sending = None;
                self.sheet.error = web!("invite.sendFailed").into();
                // The link may have been revoked meanwhile.
                self.read_invites();
            }
            (Wait::Send, _) => {
                if let Some(id) = v.sending.take() {
                    v.sent.push(id);
                }
            }
            (Wait::Mint, ResultView::Moderated(Moderated::Created(invite))) => {
                self.sheet
                    .invites
                    .get_or_insert_with(Vec::new)
                    .insert(0, invite);
            }
            (Wait::Mint, _) => v.failed = true,
            _ => {}
        }
    }
    /// Puts the copy button's label back once "Copied" has been seen. The
    /// frame that first shows it starts the wait, see [Self::invite_deadline].
    pub(crate) fn invite_tick(&mut self, now: u64) {
        let v = &mut self.sheet.inviting;
        match v.copied {
            Some(0) => v.copied = Some(now + COPIED_FOR),
            Some(until) if now >= until => v.copied = None,
            _ => {}
        }
    }
    /// When the copy button's label next changes, so an idle window wakes
    /// for that frame alone.
    pub(crate) fn invite_deadline(&self) -> Option<u64> {
        self.sheet.inviting.copied
    }
}
