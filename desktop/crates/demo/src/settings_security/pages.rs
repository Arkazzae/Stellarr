//! What the two panes and the step dialogs hold, in the web client's order.
use super::layout::{Flow, Piece, Tone, date};
use super::*;
use crate::appearance::rows::{DETAIL, NAME, NOTE, SMALL, TITLE, Words, px};
use crate::controls::Place;
use stellarr_client::chat_ops::security::{Identity, Method};
use stellarr_ui::text::{Face, centred};

/// Below this many recovery codes the pane asks for new ones.
const FEW_CODES: u32 = 3;

/// The method's own name, or what it is where it has none.
pub(super) fn method_name(m: &Method) -> String {
    if m.kind == "email" {
        return tr_fmt!(
            "Kod mailem na {}",
            "Email code to {}",
            "E-Mail-Code an {}",
            m.email_address.as_deref().unwrap_or_default()
        );
    }
    if m.name.is_empty() {
        return method_kind(m).into();
    }
    m.name.clone()
}
fn method_kind(m: &Method) -> &'static str {
    match m.kind.as_str() {
        "email" => web!("security.way.email"),
        "passkey" => web!("security.method.passkey"),
        _ => web!("security.method.totp"),
    }
}
pub(super) fn method_glyph(m: &Method) -> &'static str {
    match m.kind.as_str() {
        "email" => "mail",
        "passkey" => "key",
        _ => "mobile",
    }
}
pub(super) fn method_added(m: &Method) -> String {
    let added = date(&m.created_at);
    tr_fmt!("Dodana {added}", "Added {added}", "Hinzugefügt am {added}")
}
/// Under a method: what kind it is, where its name does not say so, and
/// when it was added and last used.
fn method_line(m: &Method) -> String {
    let dates = match &m.last_used_at {
        Some(used) => {
            let (added, used) = (date(&m.created_at), date(used));
            tr_fmt!(
                "Dodana {added}, ostatnio użyta {used}",
                "Added {added}, last used {used}",
                "Hinzugefügt am {added}, zuletzt verwendet am {used}"
            )
        }
        None => method_added(m),
    };
    if m.kind != "email" && !m.name.is_empty() {
        format!("{} · {dates}", method_kind(m))
    } else {
        dates
    }
}
pub(super) fn linked(identity: &Identity) -> String {
    let date = date(&identity.created_at);
    tr_fmt!("Połączone {date}", "Linked {date}", "Verknüpft am {date}")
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
/// A way's full name, on its card and to a screen reader.
fn way_title(way: Way) -> &'static str {
    match way {
        Way::Totp => web!("security.method.totp"),
        Way::Email => web!("security.way.email"),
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
}

/// A button's words on a control that repeats, and the row it is on.
fn named(out: &mut Vec<Piece>, target: Target, name: String) {
    out.push(Piece::Said(Said::Name(target), name));
}

impl ChatScene {
    /// A small button's width on the sheet.
    fn small(label: &str, tone: Tone) -> u32 {
        tone.width(label, Place::Sheet, 32)
    }
    /// `.sec-row` with its button, if it has one.
    fn sec_row(
        f: &mut Rows,
        out: &mut Vec<Piece>,
        copy: &[(&str, Words)],
        action: Option<(Target, &str, Tone)>,
    ) {
        let r = f.row(
            copy,
            action.map(|(_, label, tone)| Self::small(label, tone)),
        );
        if let (Some(r), Some((target, label, tone))) = (r, action) {
            out.push(Piece::Button(r, target, label.to_owned(), tone));
        }
    }
    /// `.acc-security-item` with its button, if it has one, which is read
    /// out with the row it acts on.
    fn acc_item(
        f: &mut Rows,
        out: &mut Vec<Piece>,
        title: &str,
        detail: &str,
        action: Option<(Target, &str)>,
    ) {
        let copy = [(title, NAME), (detail, DETAIL)];
        let w = action.map(|(_, label)| Self::small(label, Tone::Plain));
        if let (Some(r), Some((target, label))) = (f.item(&copy, w), action) {
            out.push(Piece::Button(r, target, label.to_owned(), Tone::Plain));
            out.push(Piece::Said(Said::About(target), title.to_owned()));
        }
    }
    /// `.sec-answer`: how a change went, under what it changed.
    fn sec_answer(&self, f: &mut Rows, spot: Spot, foot: i32) {
        let Some(note) = self.account.note.filter(|n| n.0 == spot) else {
            return;
        };
        let color = if note.1 { RED } else { LILAC };
        f.say(&self.answer(note), NOTE.tint(color));
        f.skip(foot);
    }

    pub(super) fn login_page(&self, f: &mut Rows, out: &mut Vec<Piece>) {
        f.group(web!("security.twoStep.title"), |f| self.two_step(f, out));
        f.group(web!("account.passwordAndEmail"), |f| {
            self.password_item(f, out);
            f.rule();
            self.email_item(f, out);
        });
        let Some(v) = &self.account.view else { return };
        let acc = &v.account;
        if acc.identity_providers.is_empty() && acc.identities.is_empty() {
            return;
        }
        f.group(web!("security.identities.title"), |f| {
            self.identity_rows(f, out)
        });
    }

    /// The second step: what the account is protected by, and what to do
    /// about it.
    fn two_step(&self, f: &mut Rows, out: &mut Vec<Piece>) {
        let a = &self.account;
        let view = a.view.as_ref().filter(|_| !a.unread);
        let Some(v) = view else {
            let text = if a.unread {
                web!("security.loadFailed")
            } else {
                web!("common.loading")
            };
            f.skip(20);
            f.say(text, NOTE);
            f.skip(20);
            return;
        };
        let acc = &v.account;
        let on = acc.methods.iter().any(|m| !m.pending);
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
        let pad = if f.phone() { 16 } else { 18 };
        f.skip(pad);
        f.say(title, Words::new(15, 600, 160, INK));
        f.skip(4);
        f.say(lead, NOTE);
        f.skip(pad);
        if !on {
            self.way_cards(f, out, &v.me.email);
            f.skip(if f.phone() { 16 } else { 20 });
            self.sec_answer(f, Spot::Steps, 16);
            return;
        }
        f.line_across();
        for (i, m) in acc.methods.iter().enumerate().filter(|(_, m)| !m.pending) {
            let name = method_name(m);
            let copy = [(name.as_str(), TITLE), (&method_line(m), SMALL)];
            let remove = Target::Remove(i);
            let label = web!("security.method.remove");
            Self::sec_row(f, out, &copy, Some((remove, label, Tone::Plain)));
            let spoken = tr_fmt!("Usuń metodę {name}", "Remove {name}", "{name} entfernen");
            named(out, remove, spoken);
            out.push(Piece::Said(Said::About(remove), name));
            f.rule();
        }
        let n = acc.remaining_recovery_codes;
        let (line, color) = if n == 0 {
            (web!("security.codes.none").to_owned(), RED)
        } else if n <= FEW_CODES {
            let text = tr_fmt!(
                "Zostało już niewiele: {n}. Wygeneruj nowe, zanim się skończą.",
                "Only {n} left. Make new ones before they run out.",
                "Nur noch {n}. Machen Sie neue, bevor sie ausgehen."
            );
            (text, self.appearance.tones.warn_text)
        } else {
            let text = tr_fmt!(
                "Zostało: {n}. Każdy kod wpuszcza raz, gdy nie masz pod ręką drugiego kroku.",
                "{n} left. Each lets you in once, when your second step is not at hand.",
                "Noch {n} übrig. Jeder Code ermöglicht eine einmalige Anmeldung, wenn der zweite Faktor nicht verfügbar ist."
            );
            (text, DIM)
        };
        let copy = [
            (web!("security.codes.title"), TITLE),
            (line.as_str(), SMALL.tint(color)),
        ];
        // Running out makes it the thing to do.
        let tone = if n <= FEW_CODES {
            Tone::Primary
        } else {
            Tone::Plain
        };
        let label = web!("security.codes.regenerate");
        Self::sec_row(f, out, &copy, Some((Target::Regenerate, label, tone)));
        f.rule();
        self.more_ways(f, out);
        self.sec_answer(f, Spot::Steps, 16);
    }
    /// `.sec-add`: the ways not set up yet, on one line with what they are.
    fn more_ways(&self, f: &mut Rows, out: &mut Vec<Piece>) {
        f.skip(14);
        let label = web!("security.twoStep.addAnother");
        let how = Words::new(13, 400, 160, DIM);
        let lead = how.face().width(label);
        // The words stand in the middle of the buttons beside them.
        let y = f.fine() + (px(32) - how.line()) / 2;
        f.set(f.x(), y, f.w(), label, how);
        let (x, end) = (f.x(), f.x() + f.w() as i32);
        let mut at = x + lead as i32 + 4 + 8;
        for way in self.account.ways() {
            let label = way_name(way);
            let tone = Tone::With(way_glyph(way));
            let w = Self::small(label, tone);
            if at > x && at + w as i32 > end {
                at = x;
                f.skip(32 + 8);
            }
            let r = Rect::new(at, f.y(), w, 32);
            out.push(Piece::Button(r, Target::Way(way), label.to_owned(), tone));
            let way_named = way_title(way);
            let spoken = tr_fmt!(
                "Dodaj metodę: {way_named}",
                "Add a method: {way_named}",
                "Eine Methode hinzufügen: {way_named}"
            );
            named(out, Target::Way(way), spoken);
            at += w as i32 + 8;
        }
        f.skip(32 + 16);
    }
    /// `.sec-ways`: a card for each way to prove it is you, as many side by
    /// side as fit at 180 px or more, those on one line equally tall.
    fn way_cards(&self, f: &mut Rows, out: &mut Vec<Piece>, email: &Option<String>) {
        const GAP: u32 = 10;
        let detail = Words::new(12, 400, 145, DIM);
        let ways = self.account.ways();
        let (x, w) = (f.x(), f.w());
        let across = ((w + GAP) / (180 + GAP)).clamp(1, ways.len().max(1) as u32);
        let top = f.fine();
        let mut y = top;
        for (row, line) in ways.chunks(across as usize).enumerate() {
            if row > 0 {
                y += px(GAP as i32);
            }
            let place = |i: u32| x + (i * (w + GAP) / across) as i32;
            let cells: Vec<_> = line
                .iter()
                .enumerate()
                .map(|(i, &way)| {
                    let left = place(i as u32);
                    let wide = place(i as u32 + 1) - GAP as i32 - left;
                    let text = match way {
                        Way::Totp => web!("security.way.totpDetail").to_owned(),
                        Way::Email => tr_fmt!(
                            "Kod przyjdzie na {}.",
                            "A code sent to {}.",
                            "Ein Code an {} geschickt.",
                            email.as_deref().unwrap_or_default()
                        ),
                        Way::Passkey => web!("security.way.passkeyDetail").to_owned(),
                    };
                    (way, left, wide as u32, text)
                })
                .collect();
            // Border and padding, the icon, the name and the sentence.
            let tall = |wide: u32, name: &str, text: &str| {
                let room = wide.saturating_sub(32);
                px(15 + 20 + 6) + NAME.tall(name, room) + px(6) + detail.tall(text, room) + px(15)
            };
            let height = cells
                .iter()
                .map(|(way, _, wide, text)| tall(*wide, way_title(*way), text))
                .max()
                .unwrap_or(0);
            let foot = (y + height + 32) >> 6;
            let from = (y + 32) >> 6;
            for (way, left, wide, text) in cells {
                let target = Target::Way(way);
                let r = Rect::new(left, from, wide, (foot - from) as u32);
                out.push(Piece::Button(r, target, String::new(), Tone::Card));
                out.push(Piece::Icon(
                    way_glyph(way),
                    left + 16,
                    (y + px(15) + 32) >> 6,
                    20,
                    LILAC,
                ));
                let (name, room) = (way_title(way), wide.saturating_sub(32));
                let mut at = y + px(15 + 20 + 6);
                for (words, how, gap) in [(name, NAME, 6), (text.as_str(), detail, 0)] {
                    for (line_y, line) in how.lines(words, at, room) {
                        let color = if gap > 0 { INK } else { DIM };
                        out.push(Piece::Text(
                            left + 16,
                            line_y,
                            line.to_owned(),
                            how.face(),
                            color,
                        ));
                    }
                    at += how.tall(words, room) + px(gap);
                }
                // Read out under the card's name, with its sentence only
                // where that holds no address.
                named(out, target, name.to_owned());
                out.push(Piece::Said(Said::About(target), text));
            }
            y += height;
        }
        f.resume(y);
    }

    fn password_item(&self, f: &mut Rows, out: &mut Vec<Piece>) {
        let a = &self.account;
        let has = a.has_password();
        let open = a.editing == Some(Editing::Password);
        let (detail, label) = if has {
            (
                web!("account.passwordDetail"),
                web!("account.changePassword"),
            )
        } else {
            (
                web!("account.noPasswordDetail"),
                web!("account.setPassword"),
            )
        };
        let edit = (Target::Edit(Editing::Password), label, Tone::Plain);
        let copy = [(web!("account.password"), TITLE), (detail, SMALL)];
        Self::sec_row(f, out, &copy, (!open).then_some(edit));
        if open {
            f.skip(2);
            if has {
                self.field(f, out, Target::Input(0), web!("account.currentPassword"));
                f.skip(14);
            }
            // The two new ones side by side, or one under the other on a
            // phone, their notes under each.
            let (x, w, top) = (f.x(), f.w(), f.fine());
            let half = if f.phone() { w } else { (w - 16) / 2 };
            let min = (web!("account.passwordMinLength"), DIM);
            let left = self.field_at(
                f,
                out,
                (x, top, half),
                Target::Input(1),
                web!("account.newPassword"),
                Some(min),
            );
            let (right, top) = if f.phone() {
                (x, left + px(14))
            } else {
                (x + (w - half) as i32, top)
            };
            let problem = a
                .mismatch()
                .then_some((web!("account.passwordMismatch"), RED));
            let end = self.field_at(
                f,
                out,
                (right, top, half),
                Target::Input(2),
                web!("account.repeatNewPassword"),
                problem,
            );
            f.resume(left.max(end) + px(14));
            self.form_buttons(f, out, label);
        }
        self.sec_answer(f, Spot::Password, 14);
    }
    fn email_item(&self, f: &mut Rows, out: &mut Vec<Piece>) {
        let a = &self.account;
        let email = self.account_email();
        let empty = email.is_empty();
        let value = Words::new(14, 400, 160, if empty { BODY } else { INK });
        let (shown, detail, tint, label) = if empty {
            (
                web!("account.emailNotSet"),
                web!("account.emailMissingDetail"),
                self.appearance.tones.warn_text,
                web!("account.addEmail"),
            )
        } else {
            (
                email,
                web!("account.recoveryEmailDetail"),
                DIM,
                web!("account.changeEmail"),
            )
        };
        let open = matches!(a.editing, Some(Editing::Email | Editing::Link));
        let copy = [
            (web!("account.email"), TITLE),
            (shown, value),
            (detail, SMALL.tint(tint)),
        ];
        let edit = (Target::Edit(Editing::Email), label, Tone::Plain);
        Self::sec_row(f, out, &copy, (!open).then_some(edit));
        match a.editing {
            Some(Editing::Email) => {
                f.skip(2);
                self.field(f, out, Target::Input(0), web!("account.newEmail"));
                f.skip(14);
                if a.has_password() {
                    self.field(f, out, Target::Input(1), web!("account.currentPassword"));
                } else {
                    f.say(web!("account.emailNoPasswordNote"), NOTE);
                }
                f.skip(14);
                f.say(web!("account.emailLinkNote"), NOTE);
                f.skip(14);
                // The link opens in the browser on the web. Here it can be
                // pasted too, for whoever reads mail on another device.
                let have = tr!(
                    "Mam już link z poczty",
                    "I already have the link",
                    "Ich habe den Link schon"
                );
                let send = web!("account.sendEmailLink");
                let wide = |label, tone: Tone| tone.width(label, Place::Sheet, 36);
                let w = wide(have, Tone::Quiet).min(f.w());
                let others = wide(send, Tone::Primary) + wide(web!("common.cancel"), Tone::Quiet);
                let r = Rect::new(f.x(), f.y(), w, 36);
                if w + others + 16 > f.w() {
                    f.skip(36 + 8);
                }
                let link = Target::Edit(Editing::Link);
                out.push(Piece::Button(r, link, have.into(), Tone::Quiet));
                self.form_buttons(f, out, send);
            }
            Some(Editing::Link) => {
                f.skip(2);
                let label = tr!(
                    "Link potwierdzający z maila",
                    "Confirmation link from the email",
                    "Bestätigungslink aus der E-Mail"
                );
                self.field(f, out, Target::Input(0), label);
                f.skip(14);
                self.form_buttons(f, out, web!("auth.mfa.submit"));
            }
            _ => {}
        }
        self.sec_answer(f, Spot::Email, 14);
    }
    /// `.sec-field.full`.
    fn field(&self, f: &mut Rows, out: &mut Vec<Piece>, target: Target, label: &str) {
        let at = (f.x(), f.fine(), f.w());
        let end = self.field_at(f, out, at, target, label, None);
        f.resume(end);
    }
    /// `.sec-field`: a label over its field, and a line under it. Gives
    /// where it ends, in 64ths.
    fn field_at(
        &self,
        f: &mut Rows,
        out: &mut Vec<Piece>,
        (x, y, w): (i32, i32, u32),
        target: Target,
        label: &str,
        under: Option<(&str, Color)>,
    ) -> i32 {
        let y = f.set(x, y, w, label, Words::new(13, 500, 160, INK)) + px(6);
        // `.set-input` is a line at 1.6 with 11 px and a border on each
        // side, 14 px or, against the zoom of a phone, 16.
        let size = if f.phone() { 16 } else { 14 };
        let tall = Words::new(size, 400, 160, INK).line() + px(24);
        let top = (y + 32) >> 6;
        let r = Rect::new(x, top, w, (tall >> 6) as u32);
        out.push(Piece::Field(r, target, label.to_owned()));
        let y = y + tall;
        match under {
            Some((text, color)) => f.set(x, y + px(6), w, text, Words::new(12, 400, 160, color)),
            None => y,
        }
    }
    /// `.sec-form-actions`, and the form's foot under them.
    fn form_buttons(&self, f: &mut Rows, out: &mut Vec<Piece>, save: &str) {
        let running = self.account.running.is_some() && self.account.step.is_none();
        let save = if running { web!("common.saving") } else { save };
        let cancel = web!("common.cancel");
        let end = f.x() + f.w() as i32;
        let w = Tone::Primary.width(save, Place::Sheet, 36);
        let r = Rect::new(end - w as i32, f.y(), w, 36);
        let cw = Tone::Quiet.width(cancel, Place::Sheet, 36);
        let c = Rect::new(r.x - 8 - cw as i32, r.y, cw, 36);
        out.push(Piece::Button(c, Target::Cancel, cancel.into(), Tone::Quiet));
        out.push(Piece::Button(r, Target::Save, save.into(), Tone::Primary));
        f.skip(36 + 18);
    }

    /// The providers: what is linked, oldest first, then each one here the
    /// account is not linked to yet. A button's words name the row it is on
    /// for a screen reader.
    fn identity_rows(&self, f: &mut Rows, out: &mut Vec<Piece>) {
        let Some(v) = &self.account.view else { return };
        let acc = &v.account;
        let mut first = true;
        let mut separate = |f: &mut Rows| {
            if !std::mem::take(&mut first) {
                f.rule()
            }
        };
        for (i, identity) in acc.identities.iter().enumerate() {
            separate(f);
            let copy = [(identity.name.as_str(), TITLE), (&linked(identity), SMALL)];
            let unlink = Target::Unlink(i);
            let label = web!("security.identities.unlink");
            Self::sec_row(f, out, &copy, Some((unlink, label, Tone::Plain)));
            let spoken = tr_fmt!(
                "Odłącz {}",
                "Unlink {}",
                "Verknüpfung mit {} aufheben",
                identity.name
            );
            named(out, unlink, spoken);
        }
        for (i, provider) in acc.identity_providers.iter().enumerate() {
            let id = Some(provider.id.as_str());
            if acc
                .identities
                .iter()
                .any(|n| n.provider_id.as_deref() == id)
            {
                continue;
            }
            separate(f);
            let copy = [
                (provider.display_name.as_str(), TITLE),
                (web!("security.identities.notLinked"), SMALL),
            ];
            let link = Target::Link(i);
            let label = web!("security.identities.connect");
            Self::sec_row(f, out, &copy, Some((link, label, Tone::Plain)));
            let spoken = tr_fmt!(
                "Połącz z {}",
                "Link {}",
                "{} verknüpfen",
                provider.display_name
            );
            named(out, link, spoken);
        }
        self.sec_answer(f, Spot::Links, 14);
    }

    /// Where the account is open and what happened to it. Until the first
    /// answer there is nothing to say, as on the web.
    pub(super) fn sessions_page(&self, f: &mut Rows, out: &mut Vec<Piece>) {
        let a = &self.account;
        if a.unread {
            f.skip(-4);
            f.loose(web!("security.loadFailed"), NOTE);
            f.skip(14);
        }
        if let Some(note) = a.note.filter(|n| n.0 == Spot::Steps) {
            f.skip(8);
            f.loose(&self.answer(note), NOTE.tint(RED));
        }
        let Some(v) = &a.view else { return };
        let acc = &v.account;
        if !v.sessions.is_empty() {
            f.group(web!("security.sessions.title"), |f| {
                for (i, s) in v.sessions.iter().enumerate() {
                    if i > 0 {
                        f.rule()
                    }
                    let ip = &s.ip_address;
                    let device = device_label(&s.device);
                    if s.current {
                        let detail = tr_fmt!(
                            "To urządzenie, {ip}",
                            "This device, {ip}",
                            "Dieses Gerät, {ip}"
                        );
                        Self::acc_item(f, out, &device, &detail, None);
                        continue;
                    }
                    let seen = date(&s.last_seen_at);
                    let detail = tr_fmt!(
                        "Ostatnio aktywna {seen}, {ip}",
                        "Last active {seen}, {ip}",
                        "Letzte {seen}, {ip}"
                    );
                    let leave = (Target::Revoke(i), web!("security.sessions.signOut"));
                    Self::acc_item(f, out, &device, &detail, Some(leave));
                }
                if v.sessions.iter().any(|s| !s.current) {
                    f.rule();
                    f.skip(16);
                    let label = web!("security.sessions.signOutOthers");
                    let w = Self::small(label, Tone::Plain);
                    let r = Rect::new(f.x(), f.y(), w, 32);
                    let all = Target::RevokeOthers;
                    out.push(Piece::Button(r, all, label.into(), Tone::Plain));
                    f.skip(32 + 16);
                }
            });
        }
        // Trusted devices mean something only once there is a second step
        // to skip.
        let trusted = &acc.trusted_devices;
        let second = acc.methods.iter().any(|m| !m.pending);
        let empty = |f: &mut Rows, text: &str| {
            f.skip(16);
            f.say(text, Words::new(13, 400, 160, BODY));
            f.skip(16);
        };
        if second || !trusted.is_empty() {
            f.group(web!("security.devices.title"), |f| {
                if trusted.is_empty() {
                    empty(f, web!("security.devices.empty"));
                }
                for (i, d) in trusted.iter().enumerate() {
                    if i > 0 {
                        f.rule()
                    }
                    let detail = tr_fmt!(
                        "Zaufane do {}",
                        "Trusted until {}",
                        "Vertrauenswürdig bis {}",
                        date(&d.expires_at)
                    );
                    let stop = (Target::Untrust(i), web!("security.devices.revoke"));
                    Self::acc_item(f, out, &device_label(&d.device), &detail, Some(stop));
                }
            });
        }
        f.group(web!("security.history.title"), |f| {
            if acc.recent_events.is_empty() {
                empty(f, web!("security.history.empty"));
                return;
            }
            f.skip(6);
            for (i, e) in acc.recent_events.iter().enumerate() {
                if i > 0 {
                    f.rule()
                }
                f.skip(10);
                f.say(&event_label(&e.kind), Words::new(14, 400, 160, INK));
                f.skip(2);
                let device = device_label(&e.device);
                let line = format!("{}, {device} ({})", date(&e.created_at), e.ip_address);
                f.say(&line, Words::new(13, 400, 160, DIM));
                f.skip(10);
            }
            f.skip(12);
        });
    }

    /// The question card: what is asked, what it costs, what it is about and
    /// two answers of one width. A phone has it at its foot, and a narrow one
    /// puts the answers under each other with the harmless one last.
    fn confirm_pieces(&self, confirm: &Confirm) -> (Rect, Vec<Piece>) {
        let g = &self.geometry;
        let sheet = g.w < 768;
        let (w, side, pad) = if sheet {
            (g.w.saturating_sub(24).min(520), 19, 21)
        } else {
            (g.w.saturating_sub(48).min(440), 25, 25)
        };
        let x = ((g.w - w) / 2) as i32;
        let (fx, fw) = (x + side, w.saturating_sub(2 * side as u32));
        let mut list = vec![
            Piece::Said(Said::Title, confirm.title.clone()),
            Piece::Said(Said::Lead, confirm.detail.clone()),
        ];
        let mut y = pad;
        let mut say = |text: &str, face: Face, line: i32, color, gap: i32| {
            for row in face.wrap(text, fw) {
                let at = y + centred(face.size(), line as u32);
                list.push(Piece::Text(fx, at, row.to_owned(), face, color));
                y += line;
            }
            y += gap;
        };
        say(&confirm.title, Face::new(20, 700), 25, INK, 6);
        say(&confirm.detail, Face::new(14, 400), 21, BODY, 0);
        if let Some((name, detail, glyph)) = &confirm.subject {
            y += 16;
            let r = Rect::new(fx, y, fw, 59);
            list.push(Piece::Subject(r, glyph, name.clone(), detail.clone()));
            y += 59;
        }
        y += 24;
        let answer = if confirm.removes {
            Tone::Destroy
        } else {
            Tone::Primary
        };
        let cancel = web!("common.cancel");
        let (yes, no) = if g.w <= 560 {
            let yes = Rect::new(fx, y, fw, 46);
            y += 100;
            (yes, Rect::new(fx, yes.y + 54, fw, 46))
        } else {
            let half = fw.saturating_sub(10) / 2;
            let no = Rect::new(fx, y, half, 40);
            y += 40;
            (Rect::new(fx + (fw - half) as i32, no.y, half, 40), no)
        };
        list.push(Piece::Button(
            no,
            Target::Secondary,
            cancel.into(),
            Tone::Plain,
        ));
        list.push(Piece::Button(
            yes,
            Target::Primary,
            confirm.action.clone(),
            answer,
        ));
        let h = (y + if sheet { 17 } else { pad }) as u32;
        let top = if sheet {
            (g.h.saturating_sub(h + 12)) as i32
        } else {
            (g.h.saturating_sub(h) / 2) as i32
        };
        super::shift(&mut list, top);
        (Rect::new(x, top, w, h), list)
    }

    /// The step dialog: its frame and what it holds, or nothing.
    pub(super) fn step_pieces(&self) -> Option<(Rect, Vec<Piece>)> {
        let a = &self.account;
        let step = a.step.as_ref()?;
        let g = &self.geometry;
        let w = g.w.saturating_sub(32).min(480);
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
                Rect::new(fx, f.y, fw, 44),
                Target::Step(i),
                hint.into(),
            ));
            f.y += 54;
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
        let place = self.step_place();
        let actions = |f: &mut Flow, primary: Option<(&str, Tone)>, secondary: Option<&str>| {
            // A question's answers share the row; a step's stand at its end.
            let half = (place == Place::Dialog).then(|| fw.saturating_sub(10) / 2);
            let h = if half.is_some() { 40 } else { 44 };
            let mut end = fx + fw as i32;
            let list = [
                primary.map(|(label, tone)| (Target::Primary, label, tone)),
                secondary.map(|label| (Target::Secondary, label, Tone::Plain)),
            ];
            for (target, label, tone) in list.into_iter().flatten() {
                let bw = half.unwrap_or_else(|| tone.width(label, place, h));
                let r = Rect::new(end - bw as i32, f.y + 4, bw, h);
                f.button(r, target, label, tone);
                end = r.x - 10;
            }
            f.y += h as i32 + 8;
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
                        Rect::new(fx, f.y, fw, 44),
                        Target::Choice(i),
                        &label,
                        Tone::Primary,
                    );
                    f.y += 54;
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
            Step::Confirm(confirm) => return Some(self.confirm_pieces(confirm)),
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
                        Rect::new(fx, f.y, Tone::Primary.width(label, place, 44), 44),
                        Target::Send,
                        label,
                        Tone::Primary,
                    );
                    f.y += 56;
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
                            Rect::new(fx, f.y, fw, 44),
                            Target::Choice(i),
                            label,
                            Tone::Quiet,
                        );
                        f.y += 48;
                    }
                    if c.key {
                        let label = web!("auth.mfa.usePasskey");
                        f.button(
                            Rect::new(fx, f.y, fw, 44),
                            Target::Passkey,
                            label,
                            Tone::Quiet,
                        );
                        f.y += 48;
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
                    f.button(r, Target::Way(way), "", Tone::Card);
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
                    let cw = Tone::Plain.width(copy, place, 44);
                    let key = rules::grouped(secret.reveal());
                    let end = f.para(fx, f.y + 12, fw.saturating_sub(cw + 12), &key, 15, INK);
                    f.button(
                        Rect::new(fx + fw as i32 - cw as i32, f.y, cw, 44),
                        Target::Copy,
                        copy,
                        Tone::Plain,
                    );
                    f.y = end.max(f.y + 47) + 14;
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
                    Rect::new(fx, f.y, Tone::Plain.width(copy, place, 44), 44),
                    Target::Copy,
                    copy,
                    Tone::Plain,
                );
                f.y += 60;
                let label = web!("auth.codes.saved");
                let lines = wrap(label, 14, fw.saturating_sub(30)).count().max(1) as i32;
                f.list.push(Piece::Check(
                    Rect::new(fx, f.y, fw, (lines * 20 + 4) as u32),
                    Target::Saved,
                    codes.saved,
                    label.into(),
                ));
                f.y += lines * 20 + 16;
                let done = (web!("security.codesDone"), Tone::Primary);
                actions(&mut f, Some(done), None);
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
