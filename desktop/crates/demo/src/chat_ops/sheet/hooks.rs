//! The server's webhooks: their addresses, names and channels.
use super::panes::{Block, Control, Mark, Tone, button, date};
use super::*;

/// The longest webhook name the server takes, in bytes.
const HOOK_NAME_BYTES: usize = 64;
/// The picked-value slot of a new webhook's channel.
pub(super) const HOOK_ROOM: usize = 10;

impl ChatScene {
    pub(super) fn webhooks_pane(&self, b: &mut Vec<Block>) {
        let s = &self.sheet;
        let Some(h) = &s.hooks else {
            return s.unread(web!("srv.webhooks.title"), b);
        };
        let channel = |id: &str| {
            h.rooms.iter().find(|r| r.id == id).map_or_else(
                || format!("#{}", web!("srv.webhooks.channelUnknown")),
                |r| format!("#{}", r.name),
            )
        };
        if !h.enabled {
            b.push(Block::Note(web!("srv.webhooks.off").into()));
        }
        if let Some(i) = &s.issued {
            let name = &i.hook.name;
            b.push(Block::Section(if i.rotated {
                tr_fmt!(
                    "Nowy adres webhooka {name}",
                    "New URL for {name}",
                    "Neue URL für {name}"
                )
            } else {
                tr_fmt!(
                    "Webhook {name} jest gotowy",
                    "{name} is ready",
                    "{name} ist bereit"
                )
            }));
            b.push(Block::Row(
                web!("srv.webhooks.issued.url").into(),
                String::new(),
                Control::Value(masked(i.secret.reveal())),
            ));
            let room = channel(&i.hook.channel_id);
            b.push(Block::Note(tr_fmt!(
                "Ten adres pokazujemy tylko raz i nie pokażemy go ponownie, więc skopiuj go teraz. Każdy, kto go ma, może pisać na kanale {room} jako {name}.",
                "This is the only time the URL is shown: it will not be shown again, so copy it now. Anyone who has it can post to {room} as {name}.",
                "Die URL wird nur dieses eine Mal gezeigt, kopiere sie jetzt. Wer sie hat, kann in {room} als {name} posten."
            )));
            b.push(Block::Head(vec![
                button(
                    if i.copied {
                        web!("invite.copied")
                    } else {
                        web!("srv.webhooks.issued.copy")
                    },
                    Act::CopyHook,
                    Tone::Plain,
                ),
                button(web!("common.close"), Act::CloseIssued, Tone::Plain),
            ]));
        }
        b.push(Block::Section(format!(
            "{} · {}",
            web!("srv.webhooks.title"),
            tr_fmt!("{} z {}", "{} of {}", "{} von {}", h.list.len(), h.limit)
        )));
        if h.list.is_empty() {
            b.push(Block::Note(web!("srv.webhooks.empty").into()));
        }
        for hook in &h.list {
            if s.renaming.as_deref() == Some(hook.id.as_str()) {
                b.push(Block::Row(
                    hook.name.clone(),
                    tr_fmt!(
                        "Nowa nazwa dla: {}",
                        "New name for {}",
                        "Neuer Name für {}",
                        hook.name
                    ),
                    Control::Input(LOOSE + 1, ""),
                ));
                b.push(Block::Row(
                    String::new(),
                    String::new(),
                    Control::Buttons(vec![
                        button(web!("common.cancel"), Act::CancelRename, Tone::Plain),
                        button(web!("common.save"), Act::SaveRename, Tone::Plain),
                    ]),
                ));
                continue;
            }
            let room = channel(&hook.channel_id);
            let made = date(&hook.created_at);
            b.push(Block::Item {
                mark: Mark::Icon("plug"),
                title: hook.name.clone(),
                detail: match &hook.rotated_at {
                    None => tr_fmt!(
                        "{room} · utworzony {made}",
                        "{room} · made {made}",
                        "{room} · erstellt {made}"
                    ),
                    Some(at) => {
                        let at = date(at);
                        tr_fmt!(
                            "{room} · utworzony {made} · adres wymieniony {at}",
                            "{room} · made {made} · URL replaced {at}",
                            "{room} · erstellt {made} · URL ersetzt {at}"
                        )
                    }
                },
                tag: None,
                buttons: vec![
                    button(
                        web!("srv.webhooks.rename"),
                        Act::RenameHook(hook.id.clone()),
                        Tone::Plain,
                    ),
                    button(
                        web!("srv.webhooks.rotate"),
                        Act::RotateHook(hook.id.clone()),
                        Tone::Plain,
                    ),
                    button(
                        web!("common.remove"),
                        Act::DeleteHook(hook.id.clone()),
                        Tone::Danger,
                    ),
                ],
            });
        }
        b.push(Block::Note(web!("srv.webhooks.note").into()));
        b.push(Block::Section(web!("srv.webhooks.new").into()));
        let full = h.list.len() >= h.limit;
        if full {
            b.push(Block::Note(tr_fmt!(
                "Ten serwer osiągnął limit {} webhooków. Usuń jeden, aby utworzyć kolejny.",
                "This server has reached its limit of {} webhooks. Delete one to make another.",
                "Dieser Server hat sein Limit von {} Webhooks erreicht. Lösche einen, um einen neuen zu erstellen.",
                h.limit
            )));
        }
        if h.rooms.is_empty() {
            b.push(Block::Note(web!("srv.webhooks.noChannels").into()));
        }
        if !h.enabled || full || h.rooms.is_empty() {
            return;
        }
        b.push(Block::Row(
            web!("srv.webhooks.name").into(),
            tr_fmt!(
                "Widoczna jako autor wysyłanych wiadomości. Do {} bajtów.",
                "Shown as the author of what it posts. Up to {} bytes.",
                "Wird als Absender angezeigt. Bis zu {} Bytes.",
                HOOK_NAME_BYTES
            ),
            Control::Input(LOOSE, ""),
        ));
        b.push(Block::Row(
            web!("srv.webhooks.channel").into(),
            String::new(),
            Control::Choice(
                HOOK_ROOM,
                h.rooms
                    .get(s.hook_room)
                    .map_or_else(String::new, |r| format!("#{}", r.name)),
            ),
        ));
        b.push(Block::Head(vec![button(
            web!("srv.webhooks.create"),
            Act::CreateHook,
            Tone::Plain,
        )]));
    }
    /// The webhook name the server takes: 1 to 64 bytes, no control
    /// characters.
    fn hook_name(&self, slot: usize) -> Option<String> {
        let name = self.sheet.loose.get(slot)?.body.trim();
        (!name.is_empty() && name.len() <= HOOK_NAME_BYTES && !name.chars().any(char::is_control))
            .then(|| name.to_owned())
    }
    pub(super) fn hook(&self, id: &str) -> Option<webhooks::Hook> {
        let h = self.sheet.hooks.as_ref()?;
        h.list.iter().find(|x| x.id == id).cloned()
    }
    pub(super) fn hook_acts(&mut self, act: Act) {
        let busy = self.sheet.busy();
        let name_error = || {
            tr_fmt!(
                "Podaj nazwę do {} bajtów, bez znaków sterujących.",
                "Give it a name of at most {} bytes, without control characters.",
                "Gib einen Namen mit höchstens {} Bytes ohne Steuerzeichen an.",
                HOOK_NAME_BYTES
            )
        };
        match act {
            Act::CreateHook if !busy => {
                let Some(h) = &self.sheet.hooks else { return };
                let Some(room) = h.rooms.get(self.sheet.hook_room).map(|r| r.id.clone()) else {
                    self.sheet.error = web!("srv.webhooks.err.channel").into();
                    return;
                };
                let Some(name) = self.hook_name(0) else {
                    self.sheet.error = name_error();
                    self.sheet.focus = Some(Hit::Field(LOOSE));
                    return;
                };
                self.sheet.issued = None;
                self.sheet_send(
                    Wait::Write,
                    Op::Admin(Request::Webhooks(webhooks::Action::Create(room, name))),
                );
            }
            Act::RenameHook(id) => {
                let Some(hook) = self.hook(&id) else { return };
                let s = &mut self.sheet;
                s.loose.resize_with(2, Draft::default);
                s.loose[1] = Draft::default();
                s.loose[1].insert(&hook.name);
                s.renaming = Some(id);
                s.focus = Some(Hit::Field(LOOSE + 1));
            }
            Act::CancelRename => {
                self.sheet.renaming = None;
                self.sheet.focus = None;
            }
            Act::SaveRename if !busy => {
                let Some(hook) = self.sheet.renaming.clone().and_then(|id| self.hook(&id)) else {
                    return;
                };
                let Some(name) = self.hook_name(1) else {
                    self.sheet.error = name_error();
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
/// The issued address with its secret part hidden: it is copied, not shown,
/// so it stays out of screenshots and the accessibility tree.
fn masked(url: &str) -> String {
    let keep = url.rfind('/').map_or(0, |i| i + 1);
    format!("{}{}", &url[..keep], "•".repeat(12))
}
