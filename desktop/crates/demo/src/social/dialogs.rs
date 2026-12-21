//! The encryption steps as modal cards over the conversation, laid out like
//! `EncryptionDialogs` on web: a header with the title, its sentence and a
//! close button (the safety code adds the mascot and reads down the middle),
//! a body with the one field, code or note the step is about, and a foot
//! with cancel and the step's own button.
//!
//! The cards only draw [`Security`]: the state, the one secret field
//! `Panel::field` and every rule about clearing it stay where they were.
use super::*;
use stellarr_client::social::Moment;
use stellarr_ui::icons::draw as icon;

const SCRIM: Color = Color::rgba(0, 0, 0, 140);
/// As `.enc-dialog .am-card` on web.
const CARD: u32 = 448;
const PIN: usize = 6;

/// What a card holds between its header and its foot.
enum Body {
    /// The masked field, as six boxes for an old PIN.
    Field {
        label: &'static str,
        pin: bool,
    },
    /// The safety code in groups of five under the two faces.
    Code(String),
    /// A new recovery code and the box that says it was saved.
    Recovery(String),
    Note(&'static str),
}
struct Card {
    sticker: bool,
    title: String,
    detail: String,
    body: Body,
    /// The link under the field that switches between code and PIN.
    switch: Option<&'static str>,
    /// Cancel first, then the step's button: its label, look and whether it
    /// can be pressed.
    foot: Vec<(Button, &'static str, Color, bool)>,
}

/// A step's title, its words, and the code it shows with that code's name.
pub(super) type Words = (String, String, Option<(&'static str, String)>);

impl Panel {
    /// Whether the open step has a field for typing.
    pub(super) fn pin(&self) -> bool {
        matches!(self.security, Some(Security::Renew(true)))
    }
    fn card(&self) -> Option<Card> {
        let security = self.security.as_ref()?;
        let name = self.current().map_or("", |c| c.peer.display_name.as_str());
        let cancel = (Button::Back, web!("common.cancel"), OVER, true);
        let field = |label| Body::Field { label, pin: false };
        let recovery = web!("e2ee.recovery.label");
        let mut card = Card {
            sticker: false,
            title: String::new(),
            detail: String::new(),
            body: Body::Note(""),
            switch: None,
            foot: vec![cancel],
        };
        let primary = |label, ready| (Button::Submit, label, BRAND, ready);
        let filled = !self.field.body.is_empty();
        match security {
            Security::Unlock => {
                card.title = web!("e2ee.unlock.title").into();
                card.detail = if self.rotate {
                    tr!(
                        "Kod odzyskiwania odblokuje rozmowę nowym kluczem.",
                        "The recovery code unlocks the chat with a new key.",
                        "Der Wiederherstellungscode entsperrt den Chat mit neuem Schlüssel."
                    )
                } else {
                    web!("e2ee.unlock.detail")
                }
                .into();
                card.body = field(recovery);
                let label = if self.pending {
                    web!("e2ee.unlock.working")
                } else {
                    web!("e2ee.unlock.submit")
                };
                card.foot.push(primary(label, filled && !self.pending));
            }
            Security::History => {
                card.title = tr!("Historia E2EE", "E2EE history", "E2EE-Verlauf").into();
                card.detail = tr!(
                    "Odczytaj dawne szyfrowane wiadomości kodem odzyskiwania. Tylko do odczytu.",
                    "Read earlier encrypted messages with the recovery code. Read only.",
                    "Frühere verschlüsselte Nachrichten mit dem Wiederherstellungscode lesen. Nur lesen."
                )
                .into();
                card.body = field(recovery);
                card.foot
                    .push(primary(tr!("Otwórz", "Open", "Öffnen"), filled));
            }
            Security::Renew(pin) => {
                card.title = tr!(
                    "Zmień kod odzyskiwania",
                    "Change the recovery code",
                    "Wiederherstellungscode ändern"
                )
                .into();
                card.detail = if *pin {
                    web!("e2ee.migrate.unlock").into()
                } else {
                    tr!(
                        "Wpisz obecny kod odzyskiwania. Liczba prób jest ograniczona.",
                        "Enter the current recovery code. Attempts are limited.",
                        "Aktuellen Wiederherstellungscode eingeben. Die Versuche sind begrenzt."
                    )
                    .into()
                };
                card.body = Body::Field {
                    label: if *pin {
                        web!("e2ee.pin.label")
                    } else {
                        recovery
                    },
                    pin: *pin,
                };
                card.switch = Some(if *pin {
                    tr!(
                        "Mam kod odzyskiwania",
                        "I have a recovery code",
                        "Ich habe einen Wiederherstellungscode"
                    )
                } else {
                    tr!(
                        "Mam jeszcze sześciocyfrowy PIN",
                        "I still have a six-digit PIN",
                        "Ich habe noch eine sechsstellige PIN"
                    )
                });
                let ready = if *pin {
                    self.field.body.len() == PIN
                } else {
                    filled
                };
                card.foot
                    .push(primary(web!("shell.createServerNext"), ready));
            }
            Security::Password(_) => {
                card.title = tr!(
                    "Zastąp kopię E2EE",
                    "Replace the E2EE backup",
                    "E2EE-Sicherung ersetzen"
                )
                .into();
                card.detail = tr!(
                    "Hasło konta potwierdza zmianę. Konto bez hasła zostawia pole puste. Stary kod przestanie działać.",
                    "The account password confirms the change. An account without one leaves it empty. The old code stops working.",
                    "Das Kontopasswort bestätigt die Änderung. Ohne Passwort bleibt das Feld leer. Der alte Code wird ungültig."
                )
                .into();
                card.body = field(web!("e2ee.password.label"));
                card.foot
                    .push(primary(tr!("Zmień", "Change", "Ändern"), true));
            }
            Security::Backup(code) | Security::Replacement(code, ..) => {
                let legacy = matches!(security, Security::Replacement(_, _, true));
                card.title = web!("e2ee.setup.title").into();
                card.detail = if legacy {
                    web!("e2ee.migrate.detail")
                } else {
                    web!("e2ee.setup.detail")
                }
                .into();
                card.body = Body::Recovery(code.reveal().into());
                card.foot
                    .push((Button::Confirm, web!("e2ee.setup.done"), BRAND, self.saved));
            }
            Security::Migration(_) => {
                card.title = tr!(
                    "Zmieni się tożsamość E2EE",
                    "The E2EE identity will change",
                    "Die E2EE-Identität ändert sich"
                )
                .into();
                card.detail = tr!(
                    "Twoje inne urządzenia z kluczami E2EE zostaną odłączone, a rozmówcy zobaczą nowy kod bezpieczeństwa.",
                    "Your other devices with E2EE keys are disconnected, and the people you talk to see a new safety code.",
                    "Ihre anderen Geräte mit E2EE-Schlüsseln werden getrennt, und Ihre Gesprächspartner sehen einen neuen Sicherheitscode."
                )
                .into();
                card.foot.push((
                    Button::Confirm,
                    tr!("Przenieś klucze", "Migrate keys", "Schlüssel übertragen"),
                    BRAND,
                    true,
                ));
            }
            Security::Disable(Op::Disable(_, _, expected)) => {
                let state = expected.as_ref().map_or("", |e| e.state.as_str());
                let peer = self.current().map(|c| c.peer.id.as_str());
                let mine = expected
                    .as_ref()
                    .and_then(|e| e.requested_by_id.as_deref())
                    .is_some_and(|by| Some(by) != peer);
                let (title, detail, label, look) = match state {
                    "on" => (
                        web!("e2ee.disable.title"),
                        web!("e2ee.disable.detail"),
                        web!("e2ee.disable.confirm"),
                        friends::DANGER,
                    ),
                    "requested" if mine => (
                        tr!(
                            "Wycofać prośbę o szyfrowanie?",
                            "Withdraw the encryption request?",
                            "Verschlüsselungsanfrage zurückziehen?"
                        ),
                        tr!(
                            "Rozmowa zostanie bez szyfrowania.",
                            "The conversation stays unencrypted.",
                            "Der Chat bleibt unverschlüsselt."
                        ),
                        web!("e2ee.line.cancelRequest"),
                        BRAND,
                    ),
                    "requested" => (
                        tr!(
                            "Odmówić szyfrowania?",
                            "Decline encryption?",
                            "Verschlüsselung ablehnen?"
                        ),
                        tr!(
                            "Rozmowa zostanie bez szyfrowania.",
                            "The conversation stays unencrypted.",
                            "Der Chat bleibt unverschlüsselt."
                        ),
                        tr!(
                            "Odmów szyfrowania",
                            "Decline encryption",
                            "Verschlüsselung ablehnen"
                        ),
                        BRAND,
                    ),
                    _ => (
                        tr!(
                            "Kontynuować bez E2EE?",
                            "Continue without E2EE?",
                            "Ohne E2EE fortfahren?"
                        ),
                        tr!(
                            "Szyfrowanie było tu włączone. Serwer odczyta nowe wiadomości.",
                            "Encryption was on here. The server will read new messages.",
                            "Hier war Verschlüsselung an. Der Server liest neue Nachrichten."
                        ),
                        tr!(
                            "Zezwól bez E2EE",
                            "Allow without E2EE",
                            "Ohne E2EE erlauben"
                        ),
                        friends::DANGER,
                    ),
                };
                card.title = title.into();
                card.detail = detail.into();
                card.foot.push((Button::Confirm, label, look, true));
            }
            Security::Disable(_) => return None,
            Security::Enable => {
                let plain = self.current().is_some_and(Conversation::plain);
                if plain {
                    card.title = web!("e2ee.switch.title").into();
                    card.detail = web!("e2ee.switch.off").into();
                } else {
                    card.title = tr_fmt!(
                        "{name} chce szyfrować tę rozmowę end-to-end",
                        "{name} wants to encrypt this conversation end to end",
                        "{name} möchte dieses Gespräch Ende-zu-Ende verschlüsseln"
                    );
                    card.detail = web!("e2ee.card.body").into();
                }
                card.foot.push((
                    Button::Confirm,
                    if plain {
                        tr!("Poproś o E2EE", "Request E2EE", "E2EE anfragen")
                    } else {
                        web!("e2ee.card.confirm")
                    },
                    BRAND,
                    true,
                ));
            }
            Security::Compare(code) | Security::Review(code) => {
                card.sticker = true;
                card.title = web!("e2ee.safety.title").into();
                card.detail = web!("e2ee.safety.detail").into();
                card.body = Body::Code(code.clone());
                card.foot = if self.differs() {
                    vec![(Button::Back, web!("e2ee.safety.close"), OVER, true)]
                } else {
                    vec![
                        (Button::Differ, web!("e2ee.safety.differ"), OVER, true),
                        (Button::Confirm, web!("e2ee.safety.same"), BRAND, true),
                    ]
                };
            }
        }
        Some(card)
    }
    /// The open step's title and words, with the code it shows and that
    /// code's name, for the accessibility tree. As on web, a code shown for
    /// comparing or saving is read; a typed one never is.
    pub(super) fn words(&self) -> Option<Words> {
        let card = self.card()?;
        Some(match card.body {
            Body::Code(code) => (
                card.title,
                card.detail,
                Some((web!("e2ee.safety.title"), code)),
            ),
            Body::Recovery(code) => (
                card.title,
                card.detail,
                Some((web!("e2ee.recovery.label"), code)),
            ),
            Body::Note(note) if !note.is_empty() => {
                (card.title, format!("{} {note}", card.detail), None)
            }
            _ => (card.title, card.detail, None),
        })
    }
    /// The person said the numbers on the open card differ.
    pub(super) fn differs(&self) -> bool {
        matches!(
            self.security,
            Some(Security::Compare(_) | Security::Review(_))
        ) && self.differed
    }
}

impl ChatScene {
    fn card_width(&self) -> u32 {
        CARD.min(self.geometry.w.saturating_sub(24))
    }
    /// The open step's controls, cancel and close before the rest, with
    /// the scrim last so nothing under the card is reached.
    pub(super) fn dialog_controls(&self) -> Vec<(Button, Rect, &'static str)> {
        let mut out = self.dialog_block(None);
        out.push((
            Button::Scrim,
            Rect::new(0, 0, self.geometry.w, self.geometry.h),
            "",
        ));
        out
    }
    pub(super) fn draw_dialog(&self, s: &mut Surface) {
        if self.social.security.is_none() {
            return;
        }
        let h = self.geometry.h.saturating_sub(self.voice_inset());
        s.fill(Rect::new(0, 0, self.geometry.w, h), SCRIM);
        self.dialog_block(Some(s));
    }
    /// Lays out the card, centred, and paints it when given a surface.
    fn dialog_block(&self, mut paint: Option<&mut Surface>) -> Vec<(Button, Rect, &'static str)> {
        let Some(card) = self.social.card() else {
            return vec![];
        };
        let measured = self.card_layout(&card, 0, None).0;
        let h = self.geometry.h.saturating_sub(self.voice_inset()) as i32;
        let top = ((h - measured) / 2).max(12);
        if let Some(s) = paint.as_mut() {
            let w = self.card_width();
            let r = Rect::new(
                (self.geometry.w as i32 - w as i32) / 2,
                top,
                w,
                measured as u32,
            );
            s.rounded(r, 16, PANEL);
            s.border(r, 16, 1, LINE);
        }
        self.card_layout(&card, top, paint).1
    }
    fn card_layout(
        &self,
        card: &Card,
        top: i32,
        mut paint: Option<&mut Surface>,
    ) -> (i32, Vec<(Button, Rect, &'static str)>) {
        let p = &self.social;
        let w = self.card_width() as i32;
        let x0 = (self.geometry.w as i32 - w) / 2;
        let (x, end) = (x0 + 20, x0 + w - 20);
        let inner = (end - x).max(40);
        let mut out = vec![];
        let hot = |b: &Button| p.hover.as_ref() == Some(b) || p.home.focus.as_ref() == Some(b);
        let mut y = top + 20;
        // The close button sits in the header's corner, as `DialogHeader`.
        let close = Rect::new(end - 28, y - 6, 32, 32);
        out.push((Button::Back, close, "x"));
        if let Some(s) = paint.as_mut() {
            if hot(&Button::Back) {
                s.rounded(close, 8, OVER)
            }
            icon(s, "x", close.x + 8, close.y + 8, 16, BODY);
        }
        let centred = card.sticker;
        let line = |s: &mut Surface, y: i32, t: &str, size: u32, color: Color| {
            let left = if centred {
                x + (inner - width(t, size) as i32) / 2
            } else {
                x
            };
            draw(s, left.max(x), y, t, size, color);
        };
        if card.sticker {
            if let Some(s) = paint.as_mut() {
                let (iw, ih, pixels) = Moment::Safety.rgba();
                s.bitmap(
                    Rect::new(x + inner / 2 - 40, y, 80, 80),
                    iw,
                    ih,
                    pixels,
                    false,
                );
            }
            y += 92;
        }
        let title_w = if centred { inner } else { inner - 36 };
        for t in wrap(&card.title, 18, title_w.max(40) as u32) {
            if let Some(s) = paint.as_mut() {
                line(s, y, t, 18, INK);
            }
            y += 24;
        }
        y += 4;
        for t in wrap(&card.detail, 13, inner as u32) {
            if let Some(s) = paint.as_mut() {
                line(s, y, t, 13, BODY);
            }
            y += 20;
        }
        y += 16;
        match &card.body {
            Body::Field { label: name, pin } => {
                if !*pin {
                    if let Some(s) = paint.as_mut() {
                        draw(s, x, y, name, 12, DIM);
                    }
                    y += 20;
                }
                let r = if *pin {
                    let size = if inner < 300 { 36 } else { 44 };
                    let gap = if inner < 300 { 6 } else { 8 };
                    let row = PIN as i32 * size + (PIN as i32 - 1) * gap + gap;
                    let r = Rect::new(x + (inner - row) / 2, y, row as u32, size as u32 + 8);
                    if let Some(s) = paint.as_mut() {
                        let typed = p.field.body.chars().count();
                        let mut bx = r.x;
                        for i in 0..PIN {
                            let b = Rect::new(bx, y, size as u32, size as u32 + 8);
                            let current = i == typed.min(PIN - 1) && i >= typed;
                            s.rounded(b, 8, FIELD);
                            s.border(b, 8, 1, if current { BRAND } else { LINE });
                            if i < typed {
                                s.rounded(
                                    Rect::new(b.x + size / 2 - 5, b.y + (size + 8) / 2 - 5, 10, 10),
                                    5,
                                    INK,
                                );
                            }
                            bx += size + gap + if i == 2 { gap } else { 0 };
                        }
                    }
                    r
                } else {
                    let r = Rect::new(x, y, inner as u32, 42);
                    if let Some(s) = paint.as_mut() {
                        s.rounded(r, 9, FIELD);
                        s.border(r, 9, 1, BRAND);
                        // The value is drawn as dots whatever it holds.
                        let dots = "•".repeat(p.field.body.chars().count());
                        let caret = p.field.body[..p.field.caret].chars().count() * '•'.len_utf8();
                        let offset = width(&dots[..caret], 15) as i32;
                        let start = r.x + 12 - (offset + 24 - r.width as i32).max(0);
                        s.with_clip(r, |s| {
                            draw(s, start, r.y + 10, &dots, 15, INK);
                            s.fill(Rect::new(start + offset, r.y + 10, 1, 21), INK);
                        });
                    }
                    r
                };
                out.push((Button::Input, r, name));
                y += r.height as i32;
                if let Some(t) = card.switch {
                    y += 10;
                    let lw = width(t, 13) as i32 + 12;
                    let link = Rect::new(x + (inner - lw) / 2, y, lw as u32, 24);
                    if let Some(s) = paint.as_mut() {
                        if hot(&Button::PinSwitch) {
                            s.rounded(link, 6, OVER)
                        }
                        draw(s, link.x + 6, link.y + 3, t, 13, LILAC);
                    }
                    out.push((Button::PinSwitch, link, t));
                    y += 24;
                }
            }
            Body::Code(code) => {
                let pair = self.current_pair();
                if let Some((me, peer, text)) = &pair {
                    let tw = width(text, 13) as i32;
                    let row = 20 + 8 + tw + 8 + 20;
                    let left = x + (inner - row) / 2;
                    if let Some(s) = paint.as_mut() {
                        view::avatar(self, s, left, y, 20, me, None);
                        draw(s, left + 28, y + 1, text, 13, BODY);
                        view::avatar(self, s, left + 28 + tw + 8, y, 20, peer, None);
                    }
                    y += 32;
                }
                let groups: Vec<&str> = code.split(' ').collect();
                let columns = if inner < 360 { 3 } else { 4 };
                let rows = groups.len().div_ceil(columns) as i32;
                let block = Rect::new(x, y, inner as u32, (16 + rows * 32 + 8) as u32);
                if let Some(s) = paint.as_mut() {
                    s.rounded(block, 10, FIELD);
                    let cell = inner / columns as i32;
                    for (i, g) in groups.iter().enumerate() {
                        let cx = x + (i % columns) as i32 * cell;
                        let cy = y + 16 + (i / columns) as i32 * 32;
                        let gw = width(g, 18) as i32;
                        draw(s, cx + (cell - gw) / 2, cy, g, 18, INK);
                    }
                }
                y += block.height as i32;
                if p.differs() {
                    y += 12;
                    for t in wrap(web!("e2ee.safety.mismatch"), 13, inner as u32) {
                        if let Some(s) = paint.as_mut() {
                            line(s, y, t, 13, RED);
                        }
                        y += 20;
                    }
                }
            }
            Body::Recovery(code) => {
                if let Some(s) = paint.as_mut() {
                    draw(s, x, y, web!("e2ee.recovery.label"), 12, DIM);
                }
                y += 20;
                let groups: Vec<&str> = code.split('-').collect();
                let per = if inner < 360 { 2 } else { 4 };
                let rows = groups.len().div_ceil(per) as i32;
                let block = Rect::new(x, y, inner as u32, (14 + rows * 24 + 6) as u32);
                if let Some(s) = paint.as_mut() {
                    s.rounded(block, 9, FIELD);
                    s.border(block, 9, 1, LINE);
                    for (i, chunk) in groups.chunks(per).enumerate() {
                        draw(
                            s,
                            x + 12,
                            y + 12 + 24 * i as i32,
                            &chunk.join("-"),
                            15,
                            MINT,
                        );
                    }
                }
                y += block.height as i32 + 14;
                let text = web!("e2ee.recovery.saved");
                let lines: Vec<&str> = wrap(text, 13, (inner - 30) as u32).collect();
                let tick = Rect::new(x, y, inner as u32, (20 * lines.len() as i32).max(22) as u32);
                if let Some(s) = paint.as_mut() {
                    let b = Rect::new(x, y + 1, 18, 18);
                    s.rounded(b, 5, if p.saved { BRAND } else { FIELD });
                    s.border(b, 5, 1, if hot(&Button::Saved) { LILAC } else { LINE });
                    if p.saved {
                        icon(s, "check", b.x + 2, b.y + 2, 14, ON_BRAND);
                    }
                    for (i, t) in lines.iter().enumerate() {
                        draw(s, x + 30, y + 20 * i as i32, t, 13, INK);
                    }
                }
                out.push((Button::Saved, tick, text));
                y += tick.height as i32;
            }
            Body::Note(text) => {
                for t in wrap(text, 13, inner as u32) {
                    if let Some(s) = paint.as_mut() {
                        line(s, y, t, 13, DIM);
                    }
                    y += 20;
                }
            }
        }
        if !p.notice.is_empty() && !p.differs() {
            y += 12;
            for t in wrap(p.notice, 13, inner as u32) {
                if let Some(s) = paint.as_mut() {
                    line(s, y, t, 13, RED);
                }
                y += 20;
            }
        }
        // The foot, right-aligned; a narrow card stacks it, step first.
        y += 20;
        let widths: Vec<i32> = card
            .foot
            .iter()
            .map(|(_, t, ..)| width(t, 13) as i32 + 32)
            .collect();
        let total = widths.iter().sum::<i32>() + 8 * (widths.len() as i32 - 1);
        let stacked = total > inner;
        let bx = end - total;
        for (i, ((b, t, look, ready), bw)) in card.foot.iter().zip(&widths).enumerate().rev() {
            let r = if stacked {
                let row = card.foot.len() - 1 - i;
                Rect::new(x, y + 44 * row as i32, inner as u32, 36)
            } else {
                let left = bx + widths[..i].iter().sum::<i32>() + 8 * i as i32;
                Rect::new(left, y, *bw as u32, 36)
            };
            if let Some(s) = paint.as_mut() {
                if *ready {
                    friends::button(s, r, t, *look, hot(b));
                } else {
                    s.rounded(r, 8, OVER);
                    let tw = width(t, 13) as i32;
                    draw(s, r.x + (r.width as i32 - tw) / 2, r.y + 9, t, 13, DIM);
                }
            }
            if *ready {
                out.push((b.clone(), r, *t));
            }
        }
        y += if stacked {
            44 * card.foot.len() as i32 - 8
        } else {
            36
        };
        (y + 20 - top, out)
    }
    /// The two faces and "You and {name}" above a safety code.
    fn current_pair(&self) -> Option<(String, String, String)> {
        let c = self.social.current()?;
        let name = c.peer.display_name.as_str();
        Some((
            self.shell.me_id.clone(),
            c.peer.id.clone(),
            tr_fmt!("Ty i {name}", "You and {name}", "Sie und {name}"),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::social::tests::{chat, click, page, state};
    use stellarr_client::social::Secret;

    const CODE: &str = "12345 67890 12345 67890 12345 67890 12345 67890 12345 67890 12345 67890";

    fn locked(w: u32, h: u32) -> ChatScene {
        let mut scene = chat();
        scene.resize(w, h);
        scene.open_social();
        scene.take_action();
        scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
        scene
    }
    fn at(scene: &ChatScene, b: &Button) -> Option<Rect> {
        scene
            .social_buttons()
            .into_iter()
            .find(|(c, ..)| c == b)
            .map(|(_, r, _)| r)
    }
    fn press(scene: &mut ChatScene, b: Button) {
        let r = at(scene, &b).expect("on screen");
        click(scene, r);
    }
    fn paint(scene: &ChatScene) {
        let mut s = Surface::new(scene.geometry.w, scene.geometry.h);
        scene.draw(&mut s);
    }

    #[test]
    fn a_locked_chat_unlocks_from_its_card_and_sends_nothing_by_itself() {
        let mut scene = locked(960, 640);
        assert!(!scene.social.editable() && scene.social.private_fields());
        assert!(
            at(&scene, &Button::Input).is_none(),
            "no composer while locked"
        );
        let (_, action) = scene.composer_off().unwrap();
        assert!(matches!(action, Some((Button::Unlock, _))));
        press(&mut scene, Button::Unlock);
        assert!(matches!(scene.social.security, Some(Security::Unlock)));
        assert!(at(&scene, &Button::Submit).is_none(), "nothing typed yet");
        scene.event(Event::Text("ABCD-1234".into()), 0);
        paint(&scene);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::Unlock(id, peer, code))) if id == "dm" && peer == "maja" && code.reveal() == "ABCD-1234"
        ));
        assert!(scene.social.field.body.is_empty());
        // A refusal stays on the card.
        scene.social_result(View::Error("x"));
        assert!(matches!(scene.social.security, Some(Security::Unlock)));
        assert!(!scene.social.notice.is_empty());
        paint(&scene);
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        assert!(scene.social.security.is_none() && scene.social.field.body.is_empty());
        assert!(scene.take_action().is_none(), "unlocking sends nothing");
        // Escape drops what was typed; a new key goes through the same card.
        let mut rotate = locked(960, 640);
        rotate.social.rotate = true;
        press(&mut rotate, Button::Unlock);
        rotate.event(Event::Text("typed".into()), 0);
        rotate.event(Event::Key(Key::Escape), 0);
        assert!(rotate.social.security.is_none() && rotate.social.field.body.is_empty());
        press(&mut rotate, Button::Unlock);
        rotate.event(Event::Text("code".into()), 0);
        press(&mut rotate, Button::Submit);
        assert!(matches!(
            rotate.take_action(),
            Some(Action::Social(Op::Rotate(..)))
        ));
    }

    #[test]
    fn the_safety_code_reads_in_groups_and_numbers_that_differ_stop_writing() {
        let mut scene = locked(1280, 720);
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        scene.social_result(View::Safety(CODE.into()));
        let card = scene.social.card().unwrap();
        assert!(card.sticker && matches!(&card.body, Body::Code(c) if c.split(' ').count() == 12));
        paint(&scene);
        press(&mut scene, Button::Differ);
        assert!(scene.social.differs());
        assert!(at(&scene, &Button::Confirm).is_none(), "only close is left");
        paint(&scene);
        press(&mut scene, Button::Back);
        assert!(!scene.social.editable());
        let blocked = |scene: &ChatScene| {
            let (text, action) = scene.composer_off().unwrap();
            assert!(text.is_empty(), "the note is one button");
            assert!(matches!(
                action,
                Some((Button::Run(Op::Safety(_)), t)) if t == web!("e2ee.code.changed")
            ));
        };
        blocked(&scene);
        let code_row = |scene: &ChatScene| {
            let rows = scene.encryption_rows();
            let row = rows
                .into_iter()
                .find(|r| r.label == web!("e2ee.code.title"))
                .unwrap();
            (row.detail, row.tone)
        };
        assert!(code_row(&scene) == (web!("e2ee.code.changed").into(), notices::WARN));
        // Nothing typed, dropped or submitted leaves while it holds.
        scene.event(Event::Text("x".into()), 0);
        scene.event(Event::Drop("file".into()), 0);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(scene.take_action().is_none());
        assert!(scene.social.field.body.is_empty() && scene.social.files.is_empty());
        // New keys do not lift it, nor does a change to the account's own
        // security; only numbers compared again and said to match do.
        let encryption = state().conversations[0].encryption.clone();
        scene.social_result(View::Changed("dm".into(), encryption));
        scene.social_result(View::AccountChanged);
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        assert!(!scene.social.editable());
        blocked(&scene);
        press(&mut scene, Button::Run(Op::Safety("dm".into())));
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Safety("dm".into())))
        );
        scene.social_result(View::Safety(CODE.into()));
        press(&mut scene, Button::Confirm);
        assert!(scene.social.editable() && scene.social.mismatch.is_empty());
        assert!(code_row(&scene).1 == MINT);
        assert_eq!(scene.social.verified.as_deref(), Some(CODE));
    }

    #[test]
    fn differing_numbers_count_only_while_encryption_is_on() {
        let mut scene = locked(1280, 720);
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        scene.social_result(View::Safety(CODE.into()));
        press(&mut scene, Button::Differ);
        press(&mut scene, Button::Back);
        let mut encryption = state().conversations[0].encryption.clone().unwrap();
        encryption.state = "off".into();
        scene.social_result(View::Changed("dm".into(), Some(encryption.clone())));
        // Switched off, the conversation asks about sending in the clear.
        let (_, action) = scene.composer_off().unwrap();
        assert!(matches!(action, Some((Button::Disable, _))));
        encryption.state = "on".into();
        scene.social_result(View::Changed("dm".into(), Some(encryption)));
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        let (_, action) = scene.composer_off().unwrap();
        assert!(matches!(action, Some((_, t)) if t == web!("e2ee.code.changed")));
    }

    #[test]
    fn a_new_peer_key_is_compared_before_the_unlock_card() {
        let mut scene = locked(960, 640);
        scene.social_result(View::Reviewed(CODE.into(), false));
        assert!(scene.social.card().is_some_and(|c| c.sticker));
        press(&mut scene, Button::Confirm);
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::Review(_, _, Some(code)))) if code == CODE
        ));
        scene.social_result(View::Reviewed(CODE.into(), true));
        assert!(matches!(scene.social.security, Some(Security::Unlock)));
    }

    #[test]
    fn an_old_pin_takes_six_digits_in_boxes() {
        let mut scene = chat();
        scene.open_social();
        scene.social_result(View::List(state()));
        press(&mut scene, Button::Renew);
        press(&mut scene, Button::PinSwitch);
        assert!(scene.social.pin());
        scene.event(Event::Text("12a34".into()), 0);
        assert!(
            at(&scene, &Button::Submit).is_none(),
            "four digits are not a PIN"
        );
        scene.event(Event::Text("56789".into()), 0);
        assert_eq!(scene.social.field.body, "123456");
        paint(&scene);
        press(&mut scene, Button::Submit);
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::RenewBackup(pin))) if pin.reveal() == "123456"
        ));
        // A refusal keeps the card; switching back to the code clears the field.
        scene.social_result(View::Error("x"));
        assert!(scene.social.pin());
        scene.event(Event::Text("12".into()), 0);
        press(&mut scene, Button::PinSwitch);
        assert!(!scene.social.pin() && scene.social.field.body.is_empty());
    }

    #[test]
    fn every_card_fits_the_window_at_every_width() {
        for (w, h) in [(320, 640), (680, 800), (1280, 720), (1440, 900)] {
            let steps: Vec<Box<dyn Fn() -> Security>> = vec![
                Box::new(|| Security::Unlock),
                Box::new(|| Security::History),
                Box::new(|| Security::Renew(false)),
                Box::new(|| Security::Renew(true)),
                Box::new(|| Security::Password("t".into())),
                Box::new(|| Security::Backup(Secret::new("ABCDEF12-".repeat(7) + "ABCDEF12"))),
                Box::new(|| {
                    Security::Replacement(
                        Secret::new("ABCDEF12-".repeat(7) + "ABCDEF12"),
                        "t".into(),
                        true,
                    )
                }),
                Box::new(|| Security::Migration("t".into())),
                Box::new(|| Security::Enable),
                Box::new(|| Security::Compare(CODE.into())),
                Box::new(|| Security::Review(CODE.into())),
                Box::new(|| {
                    Security::Disable(Op::Disable(
                        "dm".into(),
                        "maja".into(),
                        state().conversations[0].encryption.clone(),
                    ))
                }),
            ];
            for step in steps {
                let mut scene = locked(w, h);
                scene.social.security = Some(step());
                let controls = scene.social_buttons();
                assert!(controls.iter().any(|(b, ..)| *b == Button::Back));
                for (b, r, _) in &controls {
                    if *b != Button::Scrim {
                        assert!(r.x >= 0 && r.x + r.width as i32 <= w as i32, "{w}");
                        assert!(r.y >= 0 && r.y + r.height as i32 <= h as i32, "{w}");
                    }
                }
                paint(&scene);
            }
        }
    }
}
