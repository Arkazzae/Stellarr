//! What the two panes and the step dialogs hold, in the web client's order.
use super::layout::{Flow, Piece, Tone, button_width, date, row};
use super::*;
use stellarr_client::chat_ops::security::{Method, Session};
use stellarr_ui::text::Face;

/// A section: heading, then a bordered card with the content inside.
fn section(f: &mut Flow, heading: &str, body: impl FnOnce(&mut Flow, i32, u32)) {
    f.heading(heading);
    let pad = if f.w < 420 { 14 } else { 20 };
    let at = f.list.len();
    let top = f.y;
    f.y += pad;
    let (x, w) = (f.x + pad, f.w.saturating_sub(2 * pad as u32));
    body(f, x, w);
    f.y += pad;
    f.list.insert(
        at,
        Piece::Card(Rect::new(f.x, top, f.w, (f.y - top) as u32)),
    );
    f.y += 30;
}
fn rule(f: &mut Flow, x: i32, w: u32) {
    f.y += 14;
    f.list.push(Piece::Rule(Rect::new(x, f.y, w, 1)));
    f.y += 15;
}

pub(super) fn method_label(m: &Method) -> (&'static str, String) {
    match m.kind.as_str() {
        "email" => (
            "mail",
            tr_fmt!(
                "Kod mailem na {}",
                "Email code to {}",
                "E-Mail-Code an {}",
                m.email_address.as_deref().unwrap_or_default()
            ),
        ),
        "passkey" => ("key", web!("security.method.passkey").into()),
        _ => ("mobile", web!("security.method.totp").into()),
    }
}

pub(super) fn device_label(agent: &str) -> String {
    match rules::device(agent) {
        (Some(browser), Some(system)) => {
            tr_fmt!("{} na {}", "{} on {}", "{} auf {}", browser, system)
        }
        (Some(name), None) | (None, Some(name)) => name.into(),
        (None, None) => {
            let raw: String = agent.trim().chars().take(60).collect();
            if raw.is_empty() {
                web!("security.device.unknown").into()
            } else {
                raw
            }
        }
    }
}

fn event_label(kind: &str) -> String {
    match kind {
        "login-succeeded" => web!("security.event.loginSucceeded"),
        "login-failed" => web!("security.event.loginFailed"),
        "mfa-succeeded" => web!("security.event.mfaSucceeded"),
        "mfa-failed" => web!("security.event.mfaFailed"),
        "method-added" => web!("security.event.methodAdded"),
        "method-removed" => web!("security.event.methodRemoved"),
        "recovery-codes-regenerated" => web!("security.event.recoveryCodesRegenerated"),
        "recovery-code-used" => web!("security.event.recoveryCodeUsed"),
        "trusted-device-added" => web!("security.event.trustedDeviceAdded"),
        "trusted-device-removed" => web!("security.event.trustedDeviceRemoved"),
        "session-revoked" => web!("security.event.sessionRevoked"),
        "password-changed" => web!("security.event.passwordChanged"),
        "cli-recovery" => web!("security.event.cliRecovery"),
        "policy-changed" => web!("security.event.policyChanged"),
        "identity-linked" => web!("security.event.identityLinked"),
        "identity-unlinked" => web!("security.event.identityUnlinked"),
        "email-changed" => web!("security.event.emailChanged"),
        "desktop-approved" => web!("security.event.desktopApproved"),
        other => {
            return tr_fmt!("Zdarzenie: {}", "Event: {}", "Ereignis: {}", other);
        }
    }
    .into()
}

pub(super) fn way_name(way: Way) -> &'static str {
    match way {
        Way::Totp => web!("security.way.totpShort"),
        Way::Email => web!("security.way.emailShort"),
        Way::Passkey => web!("security.method.passkey"),
    }
}
fn way_glyph(way: Way) -> &'static str {
    match way {
        Way::Totp => "mobile",
        Way::Email => "mail",
        Way::Passkey => "key",
    }
}

impl Pane {
    /// Ways this account can add now, as the web lists them.
    pub(super) fn ways(&self) -> Vec<Way> {
        let Some(v) = &self.view else { return vec![] };
        let mut ways = vec![Way::Totp];
        if v.account.email_code_available && v.me.email.is_some() {
            ways.push(Way::Email)
        }
        if v.account.passkey_available {
            ways.push(Way::Passkey)
        }
        ways
    }
    pub(super) fn others(&self) -> Vec<(usize, &Session)> {
        self.view.as_ref().map_or(vec![], |v| {
            v.sessions
                .iter()
                .enumerate()
                .filter(|(_, s)| !s.current)
                .collect()
        })
    }
}

impl ChatScene {
    pub(super) fn login_page(&self, f: &mut Flow) {
        let a = &self.account;
        let Some(v) = &a.view else { return };
        let acc = &v.account;
        let on = acc.methods.iter().any(|m| !m.pending);
        section(f, web!("security.twoStep.title"), |f, x, w| {
            let (title, lead) = if on {
                (
                    web!("security.twoStep.onTitle"),
                    web!("security.twoStep.onLead"),
                )
            } else if acc.mfa_required {
                (
                    web!("security.twoStep.requiredTitle"),
                    web!("security.twoStep.requiredLead"),
                )
            } else if acc.has_password {
                (
                    web!("security.twoStep.offTitle"),
                    web!("security.twoStep.offLead"),
                )
            } else {
                (
                    web!("security.twoStep.offTitleNoPassword"),
                    web!("security.twoStep.offLeadNoPassword"),
                )
            };
            // `.sec-hero b`, 15/600.
            f.y = f.para_in(x, f.y, w, title, Face::new(15, 600), INK) + 4;
            f.y = f.para(x, f.y, w, lead, 13, DIM) + 16;
            if on {
                for (i, m) in acc.methods.iter().enumerate().filter(|(_, m)| !m.pending) {
                    let (glyph, kind) = method_label(m);
                    let title = if m.name.is_empty() || m.name == kind {
                        kind
                    } else {
                        format!("{kind} · {}", m.name)
                    };
                    let added = date(&m.created_at);
                    let detail = match &m.last_used_at {
                        Some(used) => tr_fmt!(
                            "Dodana {added}, ostatnio użyta {}",
                            "Added {added}, last used {}",
                            "Hinzugefügt am {added}, zuletzt verwendet am {}",
                            date(used)
                        ),
                        None => {
                            tr_fmt!("Dodana {added}", "Added {added}", "Hinzugefügt am {added}")
                        }
                    };
                    let remove = (
                        Target::Remove(i),
                        web!("security.method.remove"),
                        Tone::Danger,
                    );
                    row(
                        f,
                        x,
                        w,
                        glyph,
                        (&title, 550),
                        (&detail, 12),
                        DIM,
                        Some(remove),
                    );
                    rule(f, x, w);
                }
                let n = acc.remaining_recovery_codes;
                let (detail, color) = if n == 0 {
                    (web!("security.codes.none").to_owned(), RED)
                } else if n <= 3 {
                    let text = tr_fmt!(
                        "Zostało już niewiele: {n}. Wygeneruj nowe, zanim się skończą.",
                        "Only {n} left. Make new ones before they run out.",
                        "Nur noch {n}. Machen Sie neue, bevor sie ausgehen."
                    );
                    (text, RED)
                } else {
                    let text = tr_fmt!(
                        "Zostało: {n}. Każdy kod wpuszcza raz, gdy nie masz pod ręką drugiego kroku.",
                        "{n} left. Each lets you in once, when your second step is not at hand.",
                        "Noch {n} übrig. Jeder Code ermöglicht eine einmalige Anmeldung, wenn der zweite Faktor nicht verfügbar ist."
                    );
                    (text, DIM)
                };
                let regenerate = (
                    Target::Regenerate,
                    web!("security.codes.regenerate"),
                    Tone::Plain,
                );
                let title = web!("security.codes.title");
                row(
                    f,
                    x,
                    w,
                    "list",
                    (title, 550),
                    (&detail, 12),
                    color,
                    Some(regenerate),
                );
                rule(f, x, w);
                // The label and the ways share a line, as on the web.
                let label = web!("security.twoStep.addAnother");
                let lead = stellarr_ui::text::width(label, 13) as i32 + 12;
                f.list.push(Piece::Text(
                    x,
                    f.y + 8,
                    label.into(),
                    Face::regular(13),
                    DIM,
                ));
                let mut cx = x + lead;
                for way in a.ways() {
                    let label = way_name(way);
                    let bw = button_width(label) + 24;
                    if cx > x && cx + bw as i32 > x + w as i32 {
                        cx = x;
                        f.y += 40;
                    }
                    let r = Rect::new(cx, f.y, bw, 32);
                    f.button(r, Target::Way(way), "", Tone::Plain);
                    f.list
                        .push(Piece::Icon(way_glyph(way), r.x + 10, r.y + 7, 18, LILAC));
                    f.list.push(Piece::Text(
                        r.x + 34,
                        r.y + 7,
                        label.into(),
                        Face::regular(14),
                        INK,
                    ));
                    cx += bw as i32 + 8;
                }
                f.y += 32;
            } else {
                let ways = a.ways();
                let n = ways.len() as u32;
                let across = w >= n * 170 + (n - 1) * 12;
                let cw = if across { (w - (n - 1) * 12) / n } else { w };
                let top = f.y;
                let mut bottom = top;
                for (i, way) in ways.into_iter().enumerate() {
                    let (cx, cy) = if across {
                        (x + (i as u32 * (cw + 12)) as i32, top)
                    } else {
                        (x, bottom + if i > 0 { 10 } else { 0 })
                    };
                    let detail = match way {
                        Way::Totp => web!("security.way.totpDetail").to_owned(),
                        Way::Email => tr_fmt!(
                            "Kod przyjdzie na {}.",
                            "A code sent to {}.",
                            "Ein Code an {} geschickt.",
                            v.me.email.as_deref().unwrap_or_default()
                        ),
                        Way::Passkey => web!("security.way.passkeyDetail").to_owned(),
                    };
                    let at = f.list.len();
                    f.list
                        .push(Piece::Icon(way_glyph(way), cx + 14, cy + 14, 20, LILAC));
                    let name = match way {
                        Way::Email => web!("security.way.email"),
                        _ => way_name(way),
                    };
                    // `.sec-way b`, 14/600.
                    let y = f.para_in(cx + 14, cy + 42, cw - 28, name, Face::new(14, 600), INK);
                    // `.sec-way span`, 12 px.
                    let end = f.para(cx + 14, y + 2, cw - 28, &detail, 12, DIM) + 12;
                    let r = Rect::new(cx, cy, cw, (end - cy) as u32);
                    f.list.insert(
                        at,
                        Piece::Button(r, Target::Way(way), String::new(), Tone::Plain),
                    );
                    // Read out under the web card's name, with its sentence
                    // only where it holds no address: the e-mail card's
                    // names the account's e-mail.
                    let spoken = match way {
                        Way::Totp => web!("security.method.totp"),
                        Way::Email => web!("security.way.email"),
                        Way::Passkey => web!("security.method.passkey"),
                    };
                    f.list
                        .push(Piece::Said(Said::Name(Target::Way(way)), spoken.into()));
                    f.list
                        .push(Piece::Said(Said::About(Target::Way(way)), detail));
                    bottom = bottom.max(end);
                }
                if across {
                    // Equal heights read as one choice.
                    for p in &mut f.list {
                        if let Piece::Button(r, Target::Way(_), ..) = p {
                            r.height = (bottom - top) as u32;
                        }
                    }
                }
                f.y = bottom;
            }
        });
        section(f, web!("account.passwordAndEmail"), |f, x, w| {
            // The address is `.sec-value`, 14 px; without one the line is
            // mostly the 12 px note under it.
            let (detail, small, color) = match &v.me.email {
                Some(email) => (email.clone(), 14, BODY),
                None => (
                    format!(
                        "{} {}",
                        web!("account.emailNotSet"),
                        web!("account.emailMissingDetail")
                    ),
                    12,
                    DIM,
                ),
            };
            let change = (
                Target::Edit(Editing::Email),
                web!("account.changeEmail"),
                Tone::Plain,
            );
            row(
                f,
                x,
                w,
                "mail",
                (web!("account.email"), 550),
                (&detail, small),
                color,
                Some(change),
            );
            match a.editing {
                Some(Editing::Email) => {
                    f.y += 14;
                    let hint = web!("account.newEmail");
                    f.list.push(Piece::Field(
                        Rect::new(x, f.y, w, 40),
                        Target::Input(0),
                        hint.into(),
                    ));
                    f.y += 48;
                    if acc.has_password {
                        let hint = web!("account.currentPassword");
                        f.list.push(Piece::Field(
                            Rect::new(x, f.y, w, 40),
                            Target::Input(1),
                            hint.into(),
                        ));
                        f.y += 48;
                    } else {
                        f.y = f.para(x, f.y, w, web!("account.emailNoPasswordNote"), 13, DIM) + 6;
                    }
                    f.y = f.para(x, f.y, w, web!("account.emailLinkNote"), 13, DIM) + 10;
                    self.editor_buttons(f, x, w, web!("account.changeEmail"));
                    let have = tr!(
                        "Mam już link z poczty",
                        "I already have the link",
                        "Ich habe den Link schon"
                    );
                    f.button(
                        Rect::new(x, f.y + 6, button_width(have), 32),
                        Target::Edit(Editing::Link),
                        have,
                        Tone::Quiet,
                    );
                    f.y += 38;
                }
                Some(Editing::Link) => {
                    f.y += 14;
                    let hint = tr!(
                        "Wklej link potwierdzający z maila",
                        "Paste the confirmation link from the email",
                        "Bestätigungslink aus der E-Mail einfügen"
                    );
                    f.list.push(Piece::Field(
                        Rect::new(x, f.y, w, 40),
                        Target::Input(0),
                        hint.into(),
                    ));
                    f.y += 50;
                    self.editor_buttons(f, x, w, web!("auth.mfa.submit"));
                }
                _ => {}
            }
            rule(f, x, w);
            let (title, detail, label) = if acc.has_password {
                (
                    web!("account.password"),
                    web!("account.passwordDetail"),
                    web!("account.changePassword"),
                )
            } else {
                (
                    web!("account.password"),
                    web!("account.noPasswordDetail"),
                    web!("account.setPassword"),
                )
            };
            let edit = (Target::Edit(Editing::Password), label, Tone::Plain);
            row(f, x, w, "lock", (title, 550), (detail, 12), DIM, Some(edit));
            if a.editing == Some(Editing::Password) {
                f.y += 14;
                let mut fields = vec![];
                if acc.has_password {
                    fields.push((0, web!("account.currentPassword")));
                }
                fields.push((1, web!("account.newPassword")));
                for (i, hint) in fields {
                    f.list.push(Piece::Field(
                        Rect::new(x, f.y, w, 40),
                        Target::Input(i),
                        hint.into(),
                    ));
                    f.y += 48;
                }
                let (score, hint) = rules::strength(&a.fields[1].body, &v.me.username);
                f.list.push(Piece::Meter(Rect::new(x, f.y, w, 4), score));
                f.y += 10;
                let verdict = match (score, hint) {
                    (0, None) => web!("auth.strength.empty").to_owned(),
                    (0, _) => format!(
                        "{} · {}",
                        web!("auth.strength.tooShort"),
                        web!("auth.strength.short")
                    ),
                    (1, Some(rules::Hint::Guessable)) => format!(
                        "{} · {}",
                        web!("auth.strength.weak"),
                        web!("auth.strength.guessable")
                    ),
                    (1, _) => format!(
                        "{} · {}",
                        web!("auth.strength.weak"),
                        web!("auth.strength.length")
                    ),
                    (2, _) => web!("auth.strength.good").to_owned(),
                    _ => web!("auth.strength.strong").to_owned(),
                };
                f.y = f.para(x, f.y, w, &verdict, 13, DIM) + 10;
                let hint = web!("account.repeatNewPassword");
                f.list.push(Piece::Field(
                    Rect::new(x, f.y, w, 40),
                    Target::Input(2),
                    hint.into(),
                ));
                f.y += 48;
                let reveal = if a.shown {
                    web!("auth.password.hideShort")
                } else {
                    web!("auth.password.showShort")
                };
                f.button(
                    Rect::new(x, f.y, button_width(reveal), 30),
                    Target::Reveal,
                    reveal,
                    Tone::Quiet,
                );
                f.y += 40;
                let label = if acc.has_password {
                    web!("account.changePassword")
                } else {
                    web!("account.setPassword")
                };
                self.editor_buttons(f, x, w, label);
            }
        });
        if acc.identity_providers.is_empty() && acc.identities.is_empty() {
            return;
        }
        section(f, web!("security.identities.title"), |f, x, w| {
            let mut first = true;
            let mut separate = |f: &mut Flow| {
                if !first {
                    rule(f, x, w)
                }
                first = false;
            };
            // As the web lists them: what is linked, oldest first, then each
            // provider here the account is not linked to yet. A button's
            // words name the row it is on for a screen reader.
            for (i, identity) in acc.identities.iter().enumerate() {
                separate(f);
                let detail = tr_fmt!(
                    "Połączone {}",
                    "Linked {}",
                    "Verknüpft am {}",
                    date(&identity.created_at)
                );
                let unlink = (
                    Target::Unlink(i),
                    web!("security.identities.unlink"),
                    Tone::Plain,
                );
                row(
                    f,
                    x,
                    w,
                    "link",
                    (&identity.name, 550),
                    (&detail, 12),
                    DIM,
                    Some(unlink),
                );
                let spoken = tr_fmt!(
                    "Odłącz {}",
                    "Unlink {}",
                    "Verknüpfung mit {} aufheben",
                    identity.name
                );
                f.list
                    .push(Piece::Said(Said::Name(Target::Unlink(i)), spoken));
            }
            for (i, provider) in acc.identity_providers.iter().enumerate() {
                if acc
                    .identities
                    .iter()
                    .any(|identity| identity.provider_id.as_deref() == Some(provider.id.as_str()))
                {
                    continue;
                }
                separate(f);
                let link = (
                    Target::Link(i),
                    web!("security.identities.connect"),
                    Tone::Plain,
                );
                let detail = web!("security.identities.notLinked");
                row(
                    f,
                    x,
                    w,
                    "link",
                    (&provider.display_name, 550),
                    (detail, 12),
                    DIM,
                    Some(link),
                );
                let spoken = tr_fmt!(
                    "Połącz z {}",
                    "Link {}",
                    "{} verknüpfen",
                    provider.display_name
                );
                f.list
                    .push(Piece::Said(Said::Name(Target::Link(i)), spoken));
            }
        });
    }

    fn editor_buttons(&self, f: &mut Flow, x: i32, w: u32, save: &str) {
        let cancel = web!("common.cancel");
        let sw = button_width(save);
        let cw = button_width(cancel);
        let right = x + w as i32;
        f.button(
            Rect::new(right - sw as i32, f.y, sw, 36),
            Target::Save,
            save,
            Tone::Primary,
        );
        f.button(
            Rect::new(right - sw as i32 - 8 - cw as i32, f.y, cw, 36),
            Target::Cancel,
            cancel,
            Tone::Plain,
        );
        f.y += 40;
    }

    pub(super) fn sessions_page(&self, f: &mut Flow) {
        let a = &self.account;
        let Some(v) = &a.view else { return };
        let acc = &v.account;
        section(f, web!("security.sessions.title"), |f, x, w| {
            let mut sessions: Vec<_> = v.sessions.iter().enumerate().collect();
            sessions.sort_by_key(|(_, s)| !s.current);
            for (n, (i, s)) in sessions.iter().enumerate() {
                if n > 0 {
                    rule(f, x, w)
                }
                let ip = &s.ip_address;
                let (detail, action) = if s.current {
                    let detail = tr_fmt!(
                        "To urządzenie, {ip}",
                        "This device, {ip}",
                        "Dieses Gerät, {ip}"
                    );
                    (detail, None)
                } else {
                    let seen = date(&s.last_seen_at);
                    let detail = tr_fmt!(
                        "Ostatnio aktywna {seen}, {ip}",
                        "Last active {seen}, {ip}",
                        "Letzte {seen}, {ip}"
                    );
                    let out = (
                        Target::Revoke(*i),
                        web!("security.sessions.signOut"),
                        Tone::Danger,
                    );
                    (detail, Some(out))
                };
                let glyph = if s.current { "check" } else { "globe" };
                let color = if s.current { MINT } else { DIM };
                row(
                    f,
                    x,
                    w,
                    glyph,
                    (&device_label(&s.device), 600),
                    (&detail, 13),
                    color,
                    action,
                );
            }
            if !a.others().is_empty() {
                rule(f, x, w);
                let label = web!("security.sessions.signOutOthers");
                f.button(
                    Rect::new(x, f.y, button_width(label), 34),
                    Target::RevokeOthers,
                    label,
                    Tone::Danger,
                );
                f.y += 34;
            }
        });
        if !acc.trusted_devices.is_empty() || acc.methods.iter().any(|m| !m.pending) {
            section(f, web!("security.devices.title"), |f, x, w| {
                if acc.trusted_devices.is_empty() {
                    f.y = f.para(x, f.y, w, web!("security.devices.empty"), 13, DIM);
                }
                for (i, d) in acc.trusted_devices.iter().enumerate() {
                    if i > 0 {
                        rule(f, x, w)
                    }
                    let title = if d.name.is_empty() {
                        device_label(&d.device)
                    } else {
                        d.name.clone()
                    };
                    let detail = tr_fmt!(
                        "Zaufane do {}",
                        "Trusted until {}",
                        "Vertrauenswürdig bis {}",
                        date(&d.expires_at)
                    );
                    let stop = (
                        Target::Untrust(i),
                        web!("security.devices.revoke"),
                        Tone::Plain,
                    );
                    row(
                        f,
                        x,
                        w,
                        "shield",
                        (&title, 600),
                        (&detail, 13),
                        DIM,
                        Some(stop),
                    );
                }
            });
        }
        section(f, web!("security.history.title"), |f, x, w| {
            if acc.recent_events.is_empty() {
                f.y = f.para(x, f.y, w, web!("security.history.empty"), 13, DIM);
            }
            for (i, e) in acc.recent_events.iter().enumerate() {
                if i > 0 {
                    f.y += 12;
                }
                let place = format!("{} ({})", device_label(&e.device), e.ip_address);
                let detail = format!("{}, {place}", date(&e.created_at));
                row(
                    f,
                    x,
                    w,
                    "history",
                    (&event_label(&e.kind), 400),
                    (&detail, 13),
                    DIM,
                    None,
                );
            }
        });
    }

    /// The step dialog: its frame and what it holds, or nothing.
    pub(super) fn step_pieces(&self) -> Option<(Rect, Vec<Piece>)> {
        let a = &self.account;
        let step = a.step.as_ref()?;
        let g = &self.geometry;
        let w = g.w.saturating_sub(32).min(460);
        let x = ((g.w - w) / 2) as i32;
        let mut f = Flow::new(x + 24, 24 - a.step_scroll, w.saturating_sub(48));
        let (fx, fw) = (f.x, f.w);
        let title = |f: &mut Flow, text: &str| {
            f.list.push(Piece::Said(Said::Title, text.to_owned()));
            f.y = f.para(fx, f.y, fw, text, 18, INK) + 8;
        };
        let lead = |f: &mut Flow, text: &str| {
            f.list.push(Piece::Said(Said::Lead, text.to_owned()));
            f.y = f.para(fx, f.y, fw, text, 14, BODY) + 14;
        };
        let error = |f: &mut Flow, text: Option<&'static str>| {
            if let Some(text) = text {
                let text = language::worker_message(text);
                f.list.push(Piece::Said(Said::Problem, text.to_owned()));
                f.y = f.para(fx, f.y, fw, text, 13, RED) + 10;
            }
        };
        let field = |f: &mut Flow, i: usize, hint: &str| {
            f.list.push(Piece::Field(
                Rect::new(fx, f.y, fw, 40),
                Target::Step(i),
                hint.into(),
            ));
            f.y += 50;
        };
        let cells = |f: &mut Flow, count: usize| {
            let h = if count == 0 { 44 } else { 52 };
            let cw = if count == 0 { fw } else { fw.min(6 * 52 + 40) };
            f.list.push(Piece::Cells(
                Rect::new(fx, f.y, cw, h),
                Target::Step(0),
                count,
            ));
            f.y += h as i32 + 12;
        };
        let actions = |f: &mut Flow, primary: Option<(&str, Tone)>, secondary: Option<&str>| {
            let right = fx + fw as i32;
            let mut end = right;
            if let Some((label, tone)) = primary {
                let bw = button_width(label);
                f.button(
                    Rect::new(end - bw as i32, f.y + 4, bw, 38),
                    Target::Primary,
                    label,
                    tone,
                );
                end -= bw as i32 + 8;
            }
            if let Some(label) = secondary {
                let bw = button_width(label);
                f.button(
                    Rect::new(end - bw as i32, f.y + 4, bw, 38),
                    Target::Secondary,
                    label,
                    Tone::Plain,
                );
            }
            f.y += 46;
        };
        // The web's box that remembers this device with the new method.
        let remember = |f: &mut Flow| {
            let Some(days) = a.trust else { return };
            let label = tr_fmt!(
                "Nie pytaj o kod na tym urządzeniu przez {} dni",
                "Don't ask for a code on this device for {} days",
                "Auf diesem Gerät {} Tage lang nicht nach einem Code fragen",
                days
            );
            let lines = wrap(&label, 14, fw.saturating_sub(30)).count().max(1) as i32;
            f.list.push(Piece::Check(
                Rect::new(fx, f.y, fw, (lines * 20 + 4) as u32),
                Target::Remember,
                a.remember,
                label,
            ));
            f.y += lines * 20 + 16;
        };
        let cancel = Some(web!("common.cancel"));
        match step {
            Step::Waiting => {
                lead(&mut f, tr!("Chwileczkę…", "One moment…", "Einen Moment…"));
            }
            Step::Provider(names) => {
                title(&mut f, web!("security.provider.title"));
                if names.is_empty() {
                    lead(&mut f, web!("security.provider.none"));
                } else {
                    lead(&mut f, web!("security.provider.description"));
                }
                for (i, name) in names.iter().enumerate() {
                    let label = tr_fmt!(
                        "Zaloguj się przez dostawcę {}",
                        "Continue with {}",
                        "Weiter mit {}",
                        name
                    );
                    f.button(
                        Rect::new(fx, f.y, fw, 38),
                        Target::Choice(i),
                        &label,
                        Tone::Primary,
                    );
                    f.y += 46;
                }
                actions(&mut f, None, cancel);
            }
            Step::Browser(linking) => {
                match linking {
                    Some(name) => {
                        let heading = tr_fmt!("Połącz z {}", "Link {}", "{} verknüpfen", name);
                        title(&mut f, &heading);
                        lead(
                            &mut f,
                            tr!(
                                "W przeglądarce zaloguj się u dostawcy, wybierz „Mam konto na serwerze …” i zaloguj się hasłem. Potem wybierz „Wróć do Stellarr” i „Zatwierdź logowanie”.",
                                "In the browser, log in with the provider, choose “I have an account on …” and log in with your password. Then choose “Back to Stellarr” and “Approve sign-in”.",
                                "Melden Sie sich im Browser beim Anbieter an, wählen Sie „Ich habe ein Konto bei …“ und melden Sie sich mit Ihrem Passwort an. Wählen Sie dann „Zurück zu Stellarr“ und „Anmeldung genehmigen“."
                            ),
                        );
                    }
                    None => {
                        title(&mut f, web!("security.provider.title"));
                        lead(
                            &mut f,
                            tr!(
                                "W przeglądarce zaloguj się u dostawcy i wybierz „Zatwierdź logowanie”. Masz na to dwie minuty.",
                                "In the browser, log in with your provider and choose “Approve sign-in”. You have two minutes.",
                                "Melden Sie sich im Browser bei Ihrem Anbieter an und wählen Sie „Anmeldung genehmigen“. Sie haben dafür zwei Minuten."
                            ),
                        );
                    }
                }
                actions(&mut f, None, cancel);
            }
            Step::Confirm(confirm) => {
                title(&mut f, &confirm.title);
                lead(&mut f, &confirm.detail);
                actions(&mut f, Some((&confirm.action, Tone::Danger)), cancel);
            }
            Step::Password(problem) => {
                title(&mut f, web!("security.password.title"));
                lead(
                    &mut f,
                    tr!(
                        "Wpisz hasło, żeby potwierdzić tę zmianę.",
                        "Enter your password to confirm this change.",
                        "Geben Sie Ihr Passwort ein, um diese Änderung zu bestätigen."
                    ),
                );
                field(&mut f, 0, web!("account.password"));
                error(&mut f, *problem);
                actions(
                    &mut f,
                    Some((web!("security.password.submit"), Tone::Primary)),
                    cancel,
                );
            }
            Step::Challenge(c) => {
                let recovery = c.chosen + 1 == c.methods.len();
                let email = c.methods.get(c.chosen).is_some_and(|m| m.1);
                if recovery {
                    title(&mut f, web!("auth.mfa.recoveryTitle"));
                    lead(&mut f, web!("auth.mfa.recoveryDescription"));
                } else if email {
                    title(&mut f, web!("auth.mfa.emailTitle"));
                    lead(
                        &mut f,
                        if c.sent {
                            web!("auth.mfa.emailSent")
                        } else {
                            tr!(
                                "Wyślemy 6 cyfr na adres przypisany do konta.",
                                "We will send 6 digits to the address on your account.",
                                "Wir senden 6 Ziffern an die Adresse Ihres Kontos."
                            )
                        },
                    );
                } else {
                    title(&mut f, web!("auth.mfa.totpTitle"));
                    lead(&mut f, web!("auth.mfa.totpDescription"));
                }
                if email && !c.sent {
                    let label = web!("auth.mfa.sendEmail");
                    f.button(
                        Rect::new(fx, f.y, button_width(label), 36),
                        Target::Send,
                        label,
                        Tone::Primary,
                    );
                    f.y += 48;
                } else {
                    cells(&mut f, if recovery { 0 } else { 6 });
                }
                error(&mut f, c.error);
                if c.methods.len() > 1 || c.key {
                    f.y = f.para(fx, f.y, fw, web!("auth.mfa.otherWays"), 13, DIM) + 6;
                    for (i, (label, _)) in c.methods.iter().enumerate() {
                        if i == c.chosen {
                            continue;
                        }
                        f.button(
                            Rect::new(fx, f.y, fw, 34),
                            Target::Choice(i),
                            label,
                            Tone::Quiet,
                        );
                        f.y += 38;
                    }
                    if c.key {
                        let label = web!("auth.mfa.usePasskey");
                        f.button(
                            Rect::new(fx, f.y, fw, 34),
                            Target::Passkey,
                            label,
                            Tone::Quiet,
                        );
                        f.y += 38;
                    }
                    f.y += 6;
                }
                let submit = (!email || c.sent).then_some((web!("auth.mfa.submit"), Tone::Primary));
                actions(&mut f, submit, cancel);
            }
            Step::Choose { email, passkey } => {
                title(&mut f, web!("auth.enroll.voluntaryTitle"));
                lead(&mut f, web!("auth.enroll.voluntaryDescription"));
                let mut ways = vec![Way::Totp];
                if *email {
                    ways.push(Way::Email)
                }
                if *passkey {
                    ways.push(Way::Passkey)
                }
                for way in ways {
                    let r = Rect::new(fx, f.y, fw, 44);
                    f.button(r, Target::Way(way), "", Tone::Plain);
                    f.list
                        .push(Piece::Icon(way_glyph(way), r.x + 12, r.y + 12, 20, LILAC));
                    let name = match way {
                        Way::Totp => web!("auth.enroll.totpName"),
                        Way::Email => web!("auth.enroll.emailName"),
                        Way::Passkey => web!("auth.enroll.passkeyName"),
                    };
                    f.list.push(Piece::Text(
                        r.x + 44,
                        r.y + 12,
                        name.into(),
                        Face::regular(15),
                        INK,
                    ));
                    f.y += 52;
                }
                actions(&mut f, None, cancel);
            }
            Step::Passkey => {
                title(&mut f, web!("auth.enroll.createPasskey"));
                lead(
                    &mut f,
                    tr!(
                        "System zapyta, gdzie zapisać klucz: na tym urządzeniu albo na kluczu sprzętowym.",
                        "Your system will ask where to keep the key: on this device or on a security key.",
                        "Ihr System fragt, wo der Schlüssel gespeichert wird: auf diesem Gerät oder auf einem Sicherheitsschlüssel."
                    ),
                );
                field(&mut f, 1, web!("auth.enroll.name"));
                f.y = f.para(fx, f.y - 4, fw, web!("auth.enroll.nameHint"), 13, DIM) + 12;
                remember(&mut f);
                actions(
                    &mut f,
                    Some((web!("auth.enroll.createPasskey"), Tone::Primary)),
                    cancel,
                );
            }
            Step::Key(origin) => {
                title(&mut f, web!("auth.mfa.passkeyTitle"));
                lead(
                    &mut f,
                    tr!(
                        "Użyj Windows Hello albo podłącz klucz sprzętowy. Jeśli klucz ma PIN, wpisz go poniżej.",
                        "Use Windows Hello or plug in a security key. If the key has a PIN, enter it below.",
                        "Verwenden Sie Windows Hello oder stecken Sie einen Sicherheitsschlüssel ein. Hat der Schlüssel eine PIN, geben Sie sie unten ein."
                    ),
                );
                f.y = f.para(fx, f.y - 6, fw, origin, 13, DIM) + 10;
                field(&mut f, 0, "PIN");
                actions(
                    &mut f,
                    Some((web!("auth.mfa.usePasskey"), Tone::Primary)),
                    cancel,
                );
            }
            Step::Enter(enter) => {
                if let Some(secret) = &enter.secret {
                    title(&mut f, web!("auth.enroll.totpName"));
                    lead(&mut f, web!("auth.enroll.scan"));
                    if enter.qr.is_some() {
                        let side = fw.min(196);
                        f.list.push(Piece::Qr(Rect::new(fx, f.y, side, side)));
                        f.y += side as i32 + 14;
                    }
                    f.y = f.para(fx, f.y, fw, web!("auth.enroll.key"), 13, DIM) + 4;
                    let copy = if a.copied {
                        web!("auth.enroll.copied")
                    } else {
                        web!("auth.enroll.copy")
                    };
                    let cw = button_width(copy);
                    let key = rules::grouped(secret.reveal());
                    let end = f.para(fx, f.y + 6, fw.saturating_sub(cw + 12), &key, 15, INK);
                    f.button(
                        Rect::new(fx + fw as i32 - cw as i32, f.y, cw, 32),
                        Target::Copy,
                        copy,
                        Tone::Plain,
                    );
                    f.y = end.max(f.y + 32) + 14;
                } else {
                    title(&mut f, web!("auth.mfa.emailTitle"));
                    lead(&mut f, web!("auth.mfa.emailSent"));
                }
                field(&mut f, 1, web!("auth.enroll.name"));
                f.y = f.para(fx, f.y - 4, fw, web!("auth.enroll.nameHint"), 13, DIM) + 12;
                // Above the code, which goes as soon as its last digit is in.
                remember(&mut f);
                f.y = f.para(fx, f.y, fw, web!("auth.enroll.codeHint"), 13, DIM) + 6;
                cells(&mut f, 6);
                error(&mut f, enter.error);
                actions(
                    &mut f,
                    Some((web!("auth.enroll.confirm"), Tone::Primary)),
                    cancel,
                );
            }
            Step::Codes(codes) => {
                title(&mut f, web!("auth.codes.title"));
                lead(&mut f, web!("auth.codes.description"));
                let half = fw.saturating_sub(12) / 2;
                let top = f.y;
                for (i, code) in codes.codes.iter().enumerate() {
                    let cx = fx + if i % 2 == 0 { 0 } else { half as i32 + 12 };
                    let cy = top + (i / 2) as i32 * 28;
                    f.list.push(Piece::Text(
                        cx,
                        cy + 1,
                        code.reveal().to_owned(),
                        Face::regular(15),
                        INK,
                    ));
                }
                f.y = top + codes.codes.len().div_ceil(2) as i32 * 28 + 10;
                let copy = if a.copied {
                    web!("auth.codes.copied")
                } else {
                    web!("auth.codes.copy")
                };
                f.button(
                    Rect::new(fx, f.y, button_width(copy), 34),
                    Target::Copy,
                    copy,
                    Tone::Plain,
                );
                f.y += 46;
                let label = web!("auth.codes.saved");
                let lines = wrap(label, 14, fw.saturating_sub(30)).count().max(1) as i32;
                f.list.push(Piece::Check(
                    Rect::new(fx, f.y, fw, (lines * 20 + 4) as u32),
                    Target::Saved,
                    codes.saved,
                    label.into(),
                ));
                f.y += lines * 20 + 16;
                let tone = if codes.saved {
                    Tone::Primary
                } else {
                    Tone::Off
                };
                actions(&mut f, Some((web!("security.codesDone"), tone)), None);
            }
        }
        let h = (f.y + 8 + a.step_scroll) as u32;
        let max = g.h.saturating_sub(32);
        let dialog_h = h.min(max);
        let top = ((g.h - dialog_h) / 2) as i32;
        let mut list = f.list;
        super::shift(&mut list, top);
        Some((Rect::new(x, top, w, dialog_h), list))
    }
}
