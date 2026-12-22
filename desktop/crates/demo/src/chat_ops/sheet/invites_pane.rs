//! The server's invite links, the web's `InvitesPane`.
use super::panes::{Block, Tone, button};
use super::rows::{End, Row, Words};
use super::*;
use stellarr_client::chat_ops::servers::{Expiry, invite_expiry};

/// "never expires", "expired" or "expires in 6 days", counted in the
/// coarsest unit that fits.
fn expiry(left: Expiry) -> String {
    let time = match left {
        Expiry::Never => return web!("settings.expiresNever").into(),
        Expiry::Expired => return web!("settings.expired").into(),
        Expiry::Minutes(n) => tr_fmt!("za {n} min", "in {n} min.", "in {n} Min."),
        Expiry::Hours(n) => tr_fmt!("za {n} godz.", "in {n} hr.", "in {n} Std."),
        Expiry::Days(n) => {
            let n = language::counted(
                n,
                ["dzień", "dni", "dni"],
                ["day", "days"],
                ["Tag", "Tagen"],
            );
            tr_fmt!("za {n}", "in {n}", "in {n}")
        }
    };
    language::filled(web_form!("settings.expires"), &[("time", &time)])
}
/// What people tell a link by: its code where the link works only on this
/// device, or `invite/abc123` without the host.
fn short(url: &str) -> (Option<String>, String) {
    let code = crate::login::local_invite(url);
    let shown = code.clone().unwrap_or_else(|| {
        let at = url.find("/invite/").map_or(0, |i| i + 1);
        url[at..].to_owned()
    });
    (code, shown)
}
fn uses(invite: &Invite) -> String {
    let used = invite.uses.to_string();
    match invite.max_uses {
        None => language::filled(web_form!("srv.invites.usesUnlimited"), &[("used", &used)]),
        Some(max) => language::filled(
            web_form!("srv.invites.uses"),
            &[("used", &used), ("max", &max.to_string())],
        ),
    }
}

impl ChatScene {
    pub(super) fn invites(&self, b: &mut Vec<Block>) {
        let title = web!("srv.invites.title");
        let Some(list) = &self.sheet.invites else {
            return self.sheet.unread(title, b);
        };
        let busy = self.sheet.busy();
        b.push(Block::Counted(title.into(), list.len().to_string()));
        self.sheet.refused(b);
        if list.is_empty() {
            b.push(Words::empty(web!("srv.invites.empty")));
        }
        let now = std::time::SystemTime::now();
        for invite in list {
            let (code, shown) = short(&invite.url);
            let given = code.clone().unwrap_or_else(|| invite.url.clone());
            let copied = self.sheet.copied.as_ref() == Some(&given);
            let copy = button(
                if copied {
                    web!("invite.copied")
                } else if code.is_some() {
                    web!("invite.copyCode")
                } else {
                    web!("srv.invites.copy")
                },
                Act::Copy(given),
                Tone::Plain,
            )
            .icon(if copied { "tick" } else { "copy" }, 14)
            .said(language::filled(
                web_form!("settings.copyInvite"),
                &[("url", &shown)],
            ));
            let revoke = button(
                web!("settings.revoke"),
                Act::Revoke(invite.id.clone()),
                Tone::Danger,
            )
            .said(language::filled(
                web_form!("settings.revokeInvite"),
                &[("url", &shown)],
            ))
            .off(busy);
            b.push(Block::Own(Box::new(Row {
                title: shown,
                code: true,
                detail: language::filled(
                    web_form!("srv.invites.meta"),
                    &[
                        ("name", &invite.created_by_name),
                        ("uses", &uses(invite)),
                        (
                            "expiry",
                            &expiry(invite_expiry(invite.expires_at.as_deref(), now)),
                        ),
                    ],
                ),
                ends: vec![End::Button(copy), End::Button(revoke)],
                fold: Some(0),
                ..Row::default()
            })));
        }
        let new = button(web!("settings.newInvite"), Act::CreateInvite, Tone::Plain);
        b.push(Block::Foot(
            web!("srv.invites.note").into(),
            vec![new.icon("plus", 15).off(busy)],
        ));
    }
}

#[cfg(test)]
mod tests;
