//! The server's webhooks, the web's `WebhooksPane`: their names, channels and
//! dates, a new address the one time it is given, and the form of a new one.
use super::frame::{Frame, Paint};
use super::panes::{Block, Control, Tone, button};
use super::piece::{Drawn, Piece};
use super::rows::{End, Row, Words};
use super::*;
use crate::controls::{Place, State, Well};
use stellarr_client::chat_ops::agenda::clock;
use stellarr_ui::text::{Face, in_input, mono};

/// The longest webhook name the server takes, in bytes.
const HOOK_NAME_BYTES: usize = 64;
/// The picked-value slot of a new webhook's channel.
pub(super) const HOOK_ROOM: usize = 10;

fn name_bytes(form: &str) -> String {
    language::filled(form, &[("bytes", &HOOK_NAME_BYTES.to_string())])
}

impl HookList {
    /// The channel it posts to, by its name.
    fn room(&self, id: &str) -> String {
        let room = self.rooms.iter().find(|r| r.id == id);
        let name = room.map_or(web!("srv.webhooks.channelUnknown"), |r| r.name.as_str());
        format!("#{name}")
    }
    /// Whether another one can be made.
    pub(super) fn creatable(&self) -> bool {
        self.enabled && self.list.len() < self.limit && !self.rooms.is_empty()
    }
}

impl ChatScene {
    pub(super) fn webhooks_pane(&self, b: &mut Vec<Block>) {
        let s = &self.sheet;
        let title = web!("srv.webhooks.title");
        let Some(h) = &s.hooks else {
            return s.unread(title, b);
        };
        let busy = s.busy();
        if !h.enabled {
            b.push(Block::Note(web!("srv.webhooks.off").into()));
        }
        if let Some(i) = &s.issued {
            let name = ("name", i.hook.name.as_str());
            let heading = if i.rotated {
                web_form!("srv.webhooks.issued.rotated")
            } else {
                web_form!("srv.webhooks.issued.created")
            };
            b.push(Block::Section(language::filled(heading, &[name])));
            let room = h.room(&i.hook.channel_id);
            b.push(Block::Own(Box::new(Address {
                url: masked(i.secret.reveal()),
                note: language::filled(
                    web_form!("srv.webhooks.issued.once"),
                    &[name, ("channel", &room)],
                ),
            })));
            let (label, mark) = if i.copied {
                (web!("invite.copied"), "tick")
            } else {
                (web!("srv.webhooks.issued.copy"), "copy")
            };
            b.push(Block::Foot(
                String::new(),
                vec![
                    button(label, Act::CopyHook, Tone::Plain).icon(mark, 14),
                    button(web!("common.close"), Act::CloseIssued, Tone::Plain),
                ],
            ));
        }
        let count = language::filled(
            web_form!("srv.webhooks.count"),
            &[
                ("count", &h.list.len().to_string()),
                ("limit", &h.limit.to_string()),
            ],
        );
        b.push(Block::Section(format!("{title} · {count}")));
        if h.list.is_empty() {
            b.push(Words::empty(web!("srv.webhooks.empty")));
        }
        for hook in &h.list {
            let row = if s.renaming.as_deref() == Some(hook.id.as_str()) {
                self.hook_renamed(hook, busy)
            } else {
                hook_row(hook, h.room(&hook.channel_id), busy)
            };
            b.push(Block::Own(Box::new(row)));
        }
        b.push(Block::Foot(web!("srv.webhooks.note").into(), vec![]));

        b.push(Block::Section(web!("srv.webhooks.new").into()));
        if h.list.len() >= h.limit {
            b.push(Block::Note(language::filled(
                web_form!("srv.webhooks.limitReached"),
                &[("limit", &h.limit.to_string())],
            )));
        }
        if h.rooms.is_empty() {
            b.push(Block::Note(web!("srv.webhooks.noChannels").into()));
        }
        let ready = h.creatable();
        b.push(Block::Row(
            web!("srv.webhooks.name").into(),
            name_bytes(web_form!("srv.webhooks.nameHelp")),
            if ready {
                Control::Input(LOOSE, "")
            } else {
                Control::Locked(LOOSE)
            },
        ));
        if self.hook_name_wrong(0) {
            b.push(Block::Alert(name_bytes(web_form!("srv.webhooks.err.name"))));
        }
        let room = h.rooms.get(s.hook_room);
        b.push(Block::Row(
            web!("srv.webhooks.channel").into(),
            String::new(),
            Control::Choice(
                HOOK_ROOM,
                room.map_or_else(String::new, |r| format!("#{}", r.name)),
            ),
        ));
        let create = button(web!("srv.webhooks.create"), Act::CreateHook, Tone::Plain)
            .icon("plus", 15)
            .off(busy || !ready || self.hook_name(0).is_none());
        b.push(Block::Foot(String::new(), vec![create]));
    }
    /// The row of the webhook being renamed.
    fn hook_renamed(&self, hook: &webhooks::Hook, busy: bool) -> Row {
        let name = language::filled(
            web_form!("srv.webhooks.renameField"),
            &[("name", &hook.name)],
        );
        let save = button(web!("common.save"), Act::SaveRename, Tone::Plain);
        let cancel = button(web!("common.cancel"), Act::CancelRename, Tone::Plain);
        Row {
            field: Some((LOOSE + 1, name)),
            detail: if self.hook_name_wrong(1) {
                name_bytes(web_form!("srv.webhooks.err.name"))
            } else {
                String::new()
            },
            ends: vec![
                End::Button(save.off(busy || self.hook_name(1).is_none())),
                End::Button(cancel.off(busy)),
            ],
            fold: Some(0),
            ..Row::default()
        }
    }
    /// The webhook name the server takes: 1 to 64 bytes, no control
    /// characters.
    fn hook_name(&self, slot: usize) -> Option<String> {
        let name = self.sheet.loose.get(slot)?.body.trim();
        (!name.is_empty() && name.len() <= HOOK_NAME_BYTES && !name.chars().any(char::is_control))
            .then(|| name.to_owned())
    }
    /// What is typed is a name, but not one the server takes.
    fn hook_name_wrong(&self, slot: usize) -> bool {
        let typed = self.sheet.loose.get(slot);
        typed.is_some_and(|d| !d.body.trim().is_empty()) && self.hook_name(slot).is_none()
    }
    pub(super) fn hook(&self, id: &str) -> Option<webhooks::Hook> {
        let h = self.sheet.hooks.as_ref()?;
        h.list.iter().find(|x| x.id == id).cloned()
    }
    pub(super) fn hook_acts(&mut self, act: Act) {
        let busy = self.sheet.busy();
        match act {
            Act::CreateHook if !busy => {
                let hooks = self.sheet.hooks.as_ref().filter(|h| h.creatable());
                let room = hooks.and_then(|h| h.rooms.get(self.sheet.hook_room));
                let (Some(room), Some(name)) = (room.map(|r| r.id.clone()), self.hook_name(0))
                else {
                    return;
                };
                self.sheet.issued = None;
                self.sheet_send(
                    Wait::Write,
                    Op::Admin(Request::Webhooks(webhooks::Action::Create(room, name))),
                );
            }
            Act::RenameHook(id) if !busy => {
                let Some(hook) = self.hook(&id) else { return };
                let s = &mut self.sheet;
                s.loose.resize_with(2, Draft::default);
                s.loose[1] = Draft::default();
                s.loose[1].insert(&hook.name);
                s.renaming = Some(id);
                s.focus = Some(Hit::Field(LOOSE + 1));
            }
            Act::CancelRename if !busy => {
                self.sheet.renaming = None;
                self.sheet.focus = None;
            }
            Act::SaveRename if !busy => {
                let Some(hook) = self.sheet.renaming.clone().and_then(|id| self.hook(&id)) else {
                    return;
                };
                let Some(name) = self.hook_name(1) else {
                    return;
                };
                if name == hook.name {
                    self.sheet.renaming = None;
                    return;
                }
                self.sheet_send(
                    Wait::Write,
                    Op::Admin(Request::Webhooks(webhooks::Action::Rename(hook, name))),
                );
            }
            Act::RotateHook(id) => {
                let Some(hook) = self.hook(&id) else { return };
                self.sheet_ask(
                    web!("srv.webhooks.rotate.title"),
                    format!(
                        "{} · {}",
                        hook.name,
                        web!("srv.webhooks.rotate.description")
                    ),
                    web!("srv.webhooks.rotate.confirm"),
                    Act::RotateHook(id),
                );
            }
            Act::DeleteHook(id) => {
                let Some(hook) = self.hook(&id) else { return };
                self.sheet_ask(
                    web!("srv.webhooks.delete.title"),
                    format!(
                        "{} · {}",
                        hook.name,
                        web!("srv.webhooks.delete.description")
                    ),
                    web!("common.remove"),
                    Act::DeleteHook(id),
                );
            }
            // The address leaves only by an explicit copy, and not while the
            // screen is shared.
            Act::CopyHook => {
                let sharing = self
                    .voice
                    .as_ref()
                    .is_some_and(|v| v.source() == Some(stellarr_client::voice::Source::Screen));
                let Some(i) = &mut self.sheet.issued else {
                    return;
                };
                if sharing {
                    self.sheet.error = tr!(
                        "Zakończ udostępnianie ekranu, aby skopiować adres.",
                        "Stop sharing your screen to copy the URL.",
                        "Beende die Bildschirmfreigabe, um die URL zu kopieren."
                    )
                    .into();
                    return;
                }
                i.copied = true;
                self.action = Some(Action::Copy(i.secret.reveal().to_owned()));
            }
            Act::CloseIssued => self.sheet.issued = None,
            _ => {}
        }
    }
}
/// A webhook with what can be done with it.
fn hook_row(hook: &webhooks::Hook, room: String, busy: bool) -> Row {
    let name = [("name", hook.name.as_str())];
    let made = clock::short_date(&hook.created_at);
    let act = |label: &'static str, act: Act, tone: Tone, said: &str| {
        End::Button(
            button(label, act, tone)
                .said(language::filled(said, &name))
                .off(busy),
        )
    };
    Row {
        title: hook.name.clone(),
        detail: match &hook.rotated_at {
            None => language::filled(
                web_form!("srv.webhooks.meta"),
                &[("channel", &room), ("date", &made)],
            ),
            Some(at) => language::filled(
                web_form!("srv.webhooks.metaRotated"),
                &[
                    ("channel", &room),
                    ("date", &made),
                    ("rotated", &clock::short_date(at)),
                ],
            ),
        },
        ends: vec![
            act(
                web!("srv.webhooks.rename"),
                Act::RenameHook(hook.id.clone()),
                Tone::Plain,
                web_form!("srv.webhooks.renameLabel"),
            ),
            act(
                web!("srv.webhooks.rotate"),
                Act::RotateHook(hook.id.clone()),
                Tone::Plain,
                web_form!("srv.webhooks.rotateLabel"),
            ),
            act(
                web!("common.remove"),
                Act::DeleteHook(hook.id.clone()),
                Tone::Danger,
                web_form!("srv.webhooks.deleteLabel"),
            ),
        ],
        fold: Some(0),
        ..Row::default()
    }
}
/// The issued address with its secret part hidden: it is copied, not shown,
/// so it stays out of screenshots and the accessibility tree.
fn masked(url: &str) -> String {
    let keep = url.rfind('/').map_or(0, |i| i + 1);
    format!("{}{}", &url[..keep], "•".repeat(12))
}
/// The new address in a field that cannot be typed in, over what it means.
struct Address {
    url: String,
    note: String,
}
impl Piece for Address {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let field = Rect::new(at.x, at.y + 16, at.width, 42);
        f.paint
            .push(Paint::Own(field, Box::new(Url(self.url.clone()))));
        // `.fld-note`: 13 px at 1.5, 10 px over what follows.
        let face = Face::regular(13);
        let high = 20 * face.line_count(&self.note, at.width.max(1));
        let note = Rect::new(at.x, field.y + 42 + 16, at.width, high);
        f.paint.push(Paint::Faced(note, self.note, face, 20, DIM));
        16 + 42 + 16 + high + 10
    }
    #[cfg(test)]
    fn words(&self) -> String {
        format!("{} | {}", self.url, self.note)
    }
}
struct Url(String);
impl Drawn for Url {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State) {
        c.kit(Place::Sheet, PANEL).field(s, r, Well::Set, at, false);
        let inner = Rect::new(r.x + 14, r.y, r.width.saturating_sub(28), r.height);
        s.with_clip(inner, |s| {
            mono::draw(s, inner.x, r.y + in_input(13, r.height), &self.0, 13, INK);
        });
    }
}

#[cfg(test)]
mod tests;
