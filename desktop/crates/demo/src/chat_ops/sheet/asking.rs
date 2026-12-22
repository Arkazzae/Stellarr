//! The questions asked over the settings before something goes for good or
//! into other hands, and what their answers do.
use super::*;
use crate::accessibility::Snapshot;
use crate::chat_ops::confirm::{About, Heard, Sign, Words};
use crate::chat_ops::person::Moderation;
use crate::controls::{Answer, Stop};
use picks::Picked;
use stellarr_client::chat_ops::admin::{
    Room,
    access::{NOT_EMPTY, Section},
};
use stellarr_client::chat_ops::moderation::Member;
use stellarr_client::voice::board::Request as Board;

/// The list the server's next owner is picked from.
pub(super) const HEIR: usize = 13;

/// What closes with the answer; the pane tells of a refusal.
fn removal(title: &'static str, detail: &'static str, yes: &'static str) -> Words {
    Words {
        title,
        detail,
        yes,
        busy: "",
        failure: "",
        danger: true,
    }
}
/// A section and what it holds, as the rail lists it.
fn section(c: &Context, id: &str) -> Option<(String, Vec<(String, bool)>)> {
    let section = c.menu.sections.iter().find(|s| s.id == id)?;
    let held = |r: &&Room| r.section_id.as_deref() == Some(id);
    let rooms = c.menu.channels.iter().filter(held);
    let rooms = rooms.map(|r| (r.name.clone(), r.kind == "voice"));
    Some((section.name.clone(), rooms.collect()))
}
/// Told instead of asked: the section has channels, listed when known.
fn blocked(name: String, channels: Option<Vec<(String, bool)>>, act: Act) -> Confirm<Act> {
    let words = Words {
        title: web!("confirm.sectionBlockedTitle"),
        detail: web!("confirm.sectionBlockedDetail"),
        yes: "",
        busy: "",
        failure: "",
        danger: false,
    };
    Confirm::new(words, act).about(About::Section { name, channels })
}
fn ownership_op(change: Handover) -> Op {
    // The question was the confirmation the web asks for, so the phrase the
    // client checks is the change's own.
    let phrase = change.phrase();
    Op::Admin(Request::Ownership(change.verify(&phrase).map(Box::new)))
}

impl ChatScene {
    /// Asks before `act`, which "yes" then carries out.
    pub(super) fn ask_in_sheet(&mut self, act: Act) {
        self.sheet.confirm = self.sheet_question(act);
    }
    fn sheet_question(&self, act: Act) -> Option<Confirm<Act>> {
        let s = &self.sheet;
        let c = s.context.as_deref()?;
        let person = |id: &str, name: &str| {
            let member = self.shell.members.iter().find(|m| m.id == id);
            About::person(id, name, member.map_or("", |m| m.username.as_str()))
        };
        let thing = |name: &str, detail: String, sign| About::Thing {
            name: name.into(),
            detail,
            sign,
        };
        let ask = |words| Confirm::new(words, act.clone());
        Some(match &act {
            Act::Kick(id, name) => ask(Words::kick()).about(person(id, name)),
            Act::Ban(id, name) => ask(Words::ban()).about(person(id, name)).reason(""),
            Act::DeleteChannel(id) => {
                let room = c.menu.channels.iter().find(|r| r.id == *id)?;
                let held = |s: &&Section| room.section_id.as_ref() == Some(&s.id);
                let section = c.menu.sections.iter().find(held).map(|s| s.name.as_str());
                let voice = room.kind == "voice";
                ask(Words::delete_channel()).about(About::channel(&room.name, voice, section))
            }
            Act::DeleteSection(id) => {
                let (name, channels) = section(c, id)?;
                if !channels.is_empty() {
                    return Some(blocked(name, Some(channels), act.clone()));
                }
                let words = Words {
                    busy: web!("confirm.deleting"),
                    failure: web!("section.deleteFailed"),
                    ..removal(
                        web!("confirm.deleteSectionTitle"),
                        web!("section.deleteWarning"),
                        web!("section.delete"),
                    )
                };
                let channels = Some(channels);
                ask(words).about(About::Section { name, channels })
            }
            Act::DeleteServer => {
                let words = Words {
                    busy: web!("confirm.deleting"),
                    failure: web!("srv.delete.failed"),
                    ..removal(
                        web!("srv.delete.title"),
                        web!("srv.delete.detail"),
                        web!("srv.delete.button"),
                    )
                };
                let name = c.menu.server.name.clone();
                let people = roles::people(c.members.len());
                let detail = format!("{people} · {}", channels::rooms(c.menu.channels.len()));
                let asked = ask(words).name(&name);
                asked.about(About::Server { name, detail })
            }
            Act::HandOver(_) => {
                let yes = web!("srv.transfer.confirm");
                let words = Words {
                    title: web!("srv.transfer.title"),
                    detail: web!("srv.transfer.detail"),
                    yes,
                    busy: yes,
                    failure: web!("srv.transfer.failed"),
                    danger: false,
                };
                ask(words).heir()
            }
            Act::DeleteRole(id) => {
                let role = s.role(id)?;
                let words = removal(
                    web!("srv.roles.deleteTitle"),
                    "",
                    web!("settings.deleteRole"),
                );
                let about = About::Role {
                    name: role.name.clone(),
                    mark: roles::mark(role),
                    color: panes::tint(&role.color).unwrap_or(BRAND),
                };
                ask(words).telling(roles::after_delete(c, id)).about(about)
            }
            Act::DeleteEmoji(e) => {
                let words = removal(
                    web!("settings.emojiDeleteTitle"),
                    web!("settings.emojiDeleteDescription"),
                    web!("common.remove"),
                );
                let code = format!(":{}:", e.shortcode);
                let sign = Sign::Emoji(e.shortcode.clone());
                ask(words).about(thing(&code, String::new(), sign))
            }
            Act::RemoveSound(id, _) => {
                let sound = s.board.as_ref()?.sounds.iter().find(|s| s.id == *id)?;
                let words = removal(
                    web!("settings.deleteSoundTitle"),
                    web!("settings.deleteSoundDescription"),
                    web!("common.remove"),
                );
                let long = sounds::seconds(sound.trim_end_seconds - sound.trim_start_seconds);
                let sign = Sign::Glyph(sound.glyph.clone());
                ask(words).about(thing(&sound.name, long, sign))
            }
            Act::RotateHook(id) => {
                let words = removal(
                    web!("srv.webhooks.rotate.title"),
                    web!("srv.webhooks.rotate.description"),
                    web!("srv.webhooks.rotate.confirm"),
                );
                let name = self.hook(id)?.name;
                ask(words).about(thing(&name, String::new(), Sign::Icon("plug")))
            }
            Act::DeleteHook(id) => {
                let words = removal(
                    web!("srv.webhooks.delete.title"),
                    web!("srv.webhooks.delete.description"),
                    web!("common.remove"),
                );
                let name = self.hook(id)?.name;
                ask(words).about(thing(&name, String::new(), Sign::Icon("plug")))
            }
            Act::BotUninstall => {
                let words = removal(
                    web!("srv.bots.uninstall.title"),
                    web!("srv.bots.uninstall.description"),
                    web!("srv.bots.uninstall"),
                );
                let name = &self.bot(s.bots.open.as_deref()?)?.app.name;
                ask(words).about(thing(name, String::new(), Sign::Icon("bot")))
            }
            _ => return None,
        })
    }

    /// An open question takes every input.
    pub(super) fn sheet_question_event(&mut self, e: &Event) -> bool {
        let Some(mut asked) = self.sheet.confirm.take() else {
            return false;
        };
        let heard = self.hear_confirm(&mut asked, e);
        self.sheet.confirm = Some(asked);
        match heard {
            Heard::Used => {}
            Heard::List => self.pick(HEIR),
            Heard::Answered(Answer::No) => self.sheet.confirm = None,
            Heard::Answered(Answer::Yes) => self.sheet_agreed(),
        }
        true
    }
    /// "Yes". A question whose deed takes a while stays for its answer; the
    /// others go, and what they asked about goes from the pane with them.
    fn sheet_agreed(&mut self) {
        let Some(asked) = &self.sheet.confirm else {
            return;
        };
        let (deed, reason) = (asked.deed.clone(), asked.typed().to_owned());
        if asked.stays() {
            let op = self.sheet_deed_op(&deed, reason);
            if let Some(asked) = &mut self.sheet.confirm {
                match &op {
                    Some(_) => asked.start(),
                    None => asked.refuse(),
                }
            }
            if let Some(op) = op {
                self.sheet_send(Wait::Deed, op)
            }
            return;
        }
        self.sheet.confirm = None;
        let (op, refusal) = match &deed {
            Act::BotUninstall => return self.bot_uninstall(),
            Act::DeleteEmoji(e) => (
                Op::Admin(Request::Assets(Assets::DeleteEmoji(e.clone()))),
                Some(web!("settings.emojiRemoveFailed")),
            ),
            Act::DeleteRole(id) => {
                self.sheet.role = None;
                self.sheet.form = Form::default();
                (
                    Op::Moderate(Task::DeleteRole(id.clone())),
                    Some(web!("settings.roleActionFailed")),
                )
            }
            Act::RemoveSound(id, _) => {
                if self
                    .sheet
                    .playing
                    .as_ref()
                    .is_some_and(|p| p.id.as_ref() == Some(id))
                {
                    self.stop_sound();
                }
                (
                    Op::Board(Box::new(Board::Remove(id.clone()))),
                    Some(web!("settings.soundDeleteFailed")),
                )
            }
            Act::RotateHook(id) | Act::DeleteHook(id) => {
                let Some(hook) = self.hook(id) else { return };
                let change = match deed {
                    Act::RotateHook(_) => webhooks::Action::Rotate(hook),
                    _ => webhooks::Action::Delete(hook),
                };
                // The client's own words say more: the hook may be gone.
                (Op::Admin(Request::Webhooks(change)), None)
            }
            _ => return,
        };
        self.apply_locally(&deed);
        self.sheet_send(Wait::Write, op);
        self.sheet.refusal = refusal;
    }
    /// What a question that stays sends. Handing the server over reads its
    /// people first: the server takes only someone it still lists.
    fn sheet_deed_op(&self, deed: &Act, reason: String) -> Option<Op> {
        let c = self.sheet.context.as_deref()?;
        Some(match deed {
            Act::Kick(id, _) => return self.moderation_op(id, Moderation::Kick),
            Act::Ban(id, _) => return self.moderation_op(id, Moderation::Ban(reason)),
            Act::DeleteChannel(id) => Op::Moderate(Task::DeleteChannel(id.clone())),
            Act::DeleteSection(id) => {
                let section = c.menu.sections.iter().find(|s| s.id == *id)?;
                Op::Admin(Request::Access(Access::Delete(section.clone())))
            }
            Act::DeleteServer => ownership_op(Handover::Delete(ServerKey {
                id: c.menu.server.id.clone(),
                name: c.menu.server.name.clone(),
            })),
            Act::HandOver(Some(_)) => Op::Admin(Request::Ownership(None)),
            _ => return None,
        })
    }
    /// Takes the answer to the deed the open question waits for. What it
    /// leaves is heard as any other write's.
    pub(super) fn deed_answered(&mut self, result: ResultView) -> Option<ResultView> {
        let Some(asked) = self.sheet.confirm.as_mut().filter(|q| q.runs()) else {
            return Some(result);
        };
        match result {
            ResultView::Error(e) => {
                asked.refuse();
                if let Act::DeleteSection(id) = &asked.deed
                    && e == NOT_EMPTY
                    && let Some((name, _)) =
                        self.sheet.context.as_ref().and_then(|c| section(c, id))
                {
                    // Somebody put a channel there meanwhile.
                    *asked = blocked(name, None, asked.deed.clone());
                }
                self.reload_sheet();
                None
            }
            ResultView::Admin(Panel::Ownership(ownership::View::Review(people))) => {
                let id = match &asked.deed {
                    Act::HandOver(Some(id)) => id.as_str(),
                    _ => "",
                };
                let Some(heir) = people.people.into_iter().find(|m| m.user.id == id) else {
                    asked.refuse();
                    self.reload_sheet();
                    return None;
                };
                let change = Handover::Transfer(people.server, heir);
                self.sheet_send(Wait::Deed, ownership_op(change));
                None
            }
            result => {
                if let Some(asked) = self.sheet.confirm.take() {
                    self.apply_locally(&asked.deed)
                }
                Some(result)
            }
        }
    }
    /// Takes a confirmed removal off the pane before it is read again. A
    /// refusal reads it again too, which puts back what the server kept.
    pub(super) fn apply_locally(&mut self, act: &Act) {
        let s = &mut self.sheet;
        let c = s.context.as_deref_mut();
        match act {
            Act::Kick(id, _) | Act::Ban(id, _) => {
                if let Some(c) = c {
                    c.members.retain(|m| m.user.id != *id)
                }
            }
            Act::Assign(user, role) => {
                let member = c.and_then(|c| c.members.iter_mut().find(|m| m.user.id == *user));
                if let Some(m) = member {
                    m.role_id.clone_from(role);
                    m.role_ids = vec![role.clone()];
                }
            }
            Act::DeleteRole(id) => {
                if let Some(c) = c {
                    c.roles.retain(|r| r.id != *id)
                }
            }
            Act::Revoke(id) => {
                if let Some(list) = &mut s.invites {
                    list.retain(|i| i.id != *id)
                }
            }
            Act::Unban(id, _) => {
                if let Some(list) = &mut s.bans {
                    list.retain(|b| b.user_id != *id)
                }
            }
            Act::DeleteEmoji(e) => {
                if let Some(list) = &mut s.emoji {
                    list.retain(|x| x.id != e.id)
                }
            }
            Act::RemoveSound(id, _) => {
                if let Some(board) = &mut s.board {
                    Arc::make_mut(board).sounds.retain(|x| x.id != *id)
                }
            }
            Act::DeleteHook(id) => {
                if let Some(h) = &mut s.hooks {
                    h.list.retain(|x| x.id != *id)
                }
                if s.issued.as_ref().is_some_and(|i| i.hook.id == *id) {
                    s.issued = None;
                }
            }
            _ => {}
        }
    }

    /// Who the server can be handed to, by name and role.
    pub(super) fn heirs(&self) -> Vec<Picked> {
        let Some(c) = &self.sheet.context else {
            return vec![];
        };
        let chosen = match self.sheet.confirm.as_ref().map(|q| &q.deed) {
            Some(Act::HandOver(id)) => id.as_deref(),
            _ => None,
        };
        let owner = c.owner().map(|m| m.user.id.as_str());
        let role = |id: &str| c.roles.iter().find(|r| r.id == id);
        let heir = |m: &Member| Picked {
            on: chosen == Some(m.user.id.as_str()),
            label: m.user.display_name.clone(),
            detail: role(&m.role_id).map_or_else(String::new, |r| r.name.clone()),
            value: m.user.id.clone(),
        };
        let others = c.members.iter();
        let others = others.filter(|m| Some(m.user.id.as_str()) != owner && m.user.id != "system");
        others.map(heir).collect()
    }
    pub(super) fn heir_picked(&mut self, id: &str) {
        let heir = self.heirs().into_iter().find(|o| o.value == id);
        if let (Some(heir), Some(asked)) = (heir, &mut self.sheet.confirm) {
            asked.deed = Act::HandOver(Some(heir.value));
            asked.picked(heir.label, heir.detail);
        }
    }

    /// The question over the sheet, and the list open on it. Asked for in
    /// every frame, the sheet closed too: it leaves as it came.
    pub(super) fn paint_sheet_question(&self, s: &mut Surface) {
        let asked = self.sheet.confirm.as_ref().filter(|_| self.sheet.open);
        let picking = self.open_pick().is_some_and(|(slot, _)| slot == HEIR);
        self.paint_confirm(s, "settings question", asked, picking);
        if picking && asked.is_some() {
            self.draw_picks(s, None);
        }
    }
    pub(super) fn sheet_question_cursor(&self) -> Option<Cursor> {
        let window = (self.geometry.w, self.geometry.h);
        let asked = self.sheet.confirm.as_ref()?;
        Some(asked.cursor(window, self.pointer))
    }
    /// The open question for a reader. False without one.
    pub(super) fn accessible_sheet_question(&self, tree: &mut Snapshot) -> bool {
        let Some(asked) = &self.sheet.confirm else {
            return false;
        };
        let lit = self.open_pick().filter(|(slot, _)| *slot == HEIR);
        let lit = lit.and_then(|(_, i)| self.heirs().into_iter().nth(i));
        let open = lit.as_ref().map(|o| o.label.as_str());
        asked.read(tree, (self.geometry.w, self.geometry.h), open);
        true
    }
    /// A reader moved to an answer.
    pub(crate) fn sheet_question_focus(&mut self, stop: Stop) -> bool {
        let asked = self.sheet.confirm.as_mut();
        asked.is_some_and(|asked| asked.stand(stop))
    }
}
