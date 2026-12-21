//! The server's roles, their editor and what each permission is called.
use super::panes::{Block, Control, Mark, Tone, button, edit, hex};
use super::*;

pub(super) const SWATCHES: [&str; 9] = [
    "#8b7cf6", "#9146ff", "#e93d82", "#e5484d", "#f76b15", "#1db954", "#12a594", "#1a9fff",
    "#58a6ff",
];

impl ChatScene {
    pub(super) fn role_editor(&self, c: &Context, id: Option<&str>, b: &mut Vec<Block>) {
        let role = id.and_then(|id| c.roles.iter().find(|r| r.id == id));
        let locked = role.is_some_and(|r| r.is_owner);
        b.push(Block::Back(web!("srv.roles.back").into()));
        if locked {
            b.push(Block::Note(web!("srv.roles.ownerLock").into()))
        } else if role.is_some_and(|r| r.is_system) {
            b.push(Block::Note(web!("srv.roles.defaultLock").into()))
        }
        let f = &self.sheet.form;
        b.push(Block::Section(if f.value(0).is_empty() {
            web!("settings.newRole").into()
        } else {
            f.value(0).into()
        }));
        b.push(Block::Row(
            web!("srv.name").into(),
            web!("srv.roles.nameDetail").into(),
            if locked {
                Control::Value(f.value(0).into())
            } else {
                Control::Input(0, "")
            },
        ));
        let mut swatches: Vec<_> = SWATCHES
            .iter()
            .map(|h| {
                (
                    hex(h).unwrap_or(BRAND),
                    Act::Color(h),
                    h.eq_ignore_ascii_case(&f.color),
                )
            })
            .collect();
        if !SWATCHES.iter().any(|h| h.eq_ignore_ascii_case(&f.color))
            && let Some(own) = hex(&f.color)
        {
            swatches.push((own, Act::Color(""), true))
        }
        b.push(Block::Row(
            web!("srv.roles.color").into(),
            web!("srv.roles.colorDetail").into(),
            if locked {
                Control::Value(f.color.clone())
            } else {
                Control::Swatches(swatches)
            },
        ));
        if let Some(r) = role {
            let holders = c
                .members
                .iter()
                .filter(|m| m.role_id == r.id || m.role_ids.contains(&r.id))
                .count();
            b.push(Block::Row(
                web!("srv.roles.people").into(),
                web!("srv.roles.giveInMembers").into(),
                Control::Value(if holders == 0 {
                    web!("srv.roles.nobody").into()
                } else {
                    language::counted(
                        holders as u32,
                        ["osoba", "osoby", "osób"],
                        ["person", "people"],
                        ["Person", "Personen"],
                    )
                }),
            ));
        }
        b.push(Block::Section(web!("srv.roles.permissions").into()));
        for (caption, keys) in groups() {
            b.push(Block::Row(
                caption.into(),
                String::new(),
                Control::Value(String::new()),
            ));
            for key in keys {
                let (label, detail) = permission(key);
                b.push(Block::Row(
                    label.into(),
                    detail.into(),
                    Control::Switch(
                        locked || f.perms.iter().any(|p| p == key),
                        (!locked).then_some(Act::Permission(key)),
                    ),
                ))
            }
        }
        if let Some(r) = role.filter(|r| !r.is_owner && !r.is_system) {
            b.push(Block::Section(web!("srv.roles.deleteSection").into()));
            b.push(Block::Item {
                mark: Mark::None,
                title: web!("srv.roles.deleteRow").into(),
                detail: String::new(),
                tag: None,
                buttons: vec![button(
                    web!("common.remove"),
                    Act::DeleteRole(r.id.clone()),
                    Tone::Danger,
                )],
            })
        }
    }
}
pub(super) fn roles(c: &Context, b: &mut Vec<Block>) {
    let count = |id: &str| {
        c.members
            .iter()
            .filter(|m| m.role_id == id || m.role_ids.iter().any(|r| r == id))
            .count() as u32
    };
    let row = |r: &stellarr_client::chat_ops::admin::Role, detail: String| Block::Item {
        mark: Mark::Color(hex(&r.color).unwrap_or(BRAND)),
        title: r.name.clone(),
        detail,
        tag: None,
        buttons: vec![button(edit(), Act::Role(Some(r.id.clone())), Tone::Plain)],
    };
    let people = |n| {
        language::counted(
            n,
            ["osoba", "osoby", "osób"],
            ["person", "people"],
            ["Person", "Personen"],
        )
    };
    if let Some(fallback) = c.roles.iter().find(|r| r.is_system && !r.is_owner) {
        b.push(Block::Section(web!("srv.roles.default").into()));
        b.push(row(fallback, web!("srv.roles.defaultDetail").into()));
    }
    b.push(Block::Section(web!("server.roles").into()));
    for r in c.roles.iter().filter(|r| !r.is_system || r.is_owner) {
        b.push(row(
            r,
            if r.is_owner {
                web!("srv.roles.summaryOwner").into()
            } else {
                people(count(&r.id))
            },
        ));
    }
    b.push(Block::Note(web!("srv.roles.note").into()));
    b.push(Block::Head(vec![button(
        web!("settings.newRole"),
        Act::Role(None),
        Tone::Plain,
    )]));
}
/// The web's permission groups, in its order.
fn groups() -> [(&'static str, &'static [&'static str]); 7] {
    [
        (
            web!("srv.roles.groupServer"),
            &["manageServer", "manageChannels", "viewChannel"],
        ),
        (
            web!("srv.roles.groupPeople"),
            &["manageRoles", "manageMembers", "createInvite"],
        ),
        (
            web!("srv.roles.groupModeration"),
            &[
                "manageMessages",
                "moderateMembers",
                "manageBans",
                "viewAuditLog",
            ],
        ),
        (
            web!("srv.roles.groupText"),
            &[
                "sendMessages",
                "attachFiles",
                "addReactions",
                "mentionEveryone",
            ],
        ),
        (web!("srv.roles.groupVoice"), &["connect"]),
        (
            web!("srv.roles.groupEvents"),
            &["createEvents", "manageEvents"],
        ),
        (web!("srv.roles.groupAdvanced"), &["administrator"]),
    ]
}
pub(super) fn permission(key: &str) -> (&'static str, &'static str) {
    match key {
        "manageServer" => (
            web!("settings.permission.manageServer"),
            web!("srv.perm.manageServer"),
        ),
        "manageChannels" => (
            web!("settings.permission.manageChannels"),
            web!("srv.perm.manageChannels"),
        ),
        "viewChannel" => (
            web!("settings.permission.viewChannel"),
            web!("srv.perm.viewChannel"),
        ),
        "manageRoles" => (
            web!("settings.permission.manageRoles"),
            web!("srv.perm.manageRoles"),
        ),
        "manageMembers" => (
            web!("settings.permission.manageMembers"),
            web!("srv.perm.manageMembers"),
        ),
        "createInvite" => (
            web!("settings.permission.createInvite"),
            web!("srv.perm.createInvite"),
        ),
        "manageMessages" => (
            web!("settings.permission.manageMessages"),
            web!("srv.perm.manageMessages"),
        ),
        "moderateMembers" => (
            web!("settings.permission.moderateMembers"),
            web!("srv.perm.moderateMembers"),
        ),
        "manageBans" => (
            web!("settings.permission.manageBans"),
            web!("srv.perm.manageBans"),
        ),
        "viewAuditLog" => (
            web!("settings.permission.viewAuditLog"),
            web!("srv.perm.viewAuditLog"),
        ),
        "sendMessages" => (
            web!("settings.permission.sendMessages"),
            web!("srv.perm.sendMessages"),
        ),
        "attachFiles" => (
            web!("settings.permission.attachFiles"),
            web!("srv.perm.attachFiles"),
        ),
        "addReactions" => (
            web!("settings.permission.addReactions"),
            web!("srv.perm.addReactions"),
        ),
        "mentionEveryone" => (
            web!("settings.permission.mentionEveryone"),
            web!("srv.perm.mentionEveryone"),
        ),
        "connect" => (
            web!("settings.permission.connect"),
            web!("srv.perm.connect"),
        ),
        "createEvents" => (
            web!("settings.permission.createEvents"),
            web!("srv.perm.createEvents"),
        ),
        "manageEvents" => (
            web!("settings.permission.manageEvents"),
            web!("srv.perm.manageEvents"),
        ),
        _ => (
            web!("settings.permission.administrator"),
            web!("srv.perm.administrator"),
        ),
    }
}
/// A permission by its name in the app's language, or as the server calls it
/// when this client does not know it.
pub(super) fn permission_name(key: &str) -> &str {
    let known = groups().iter().any(|(_, keys)| keys.contains(&key));
    if known { permission(key).0 } else { key }
}
