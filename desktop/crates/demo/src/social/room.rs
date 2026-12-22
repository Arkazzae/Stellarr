//! An open conversation's header and its encryption rows, laid out like
//! `DmRoom` and `DmEncryptionRows` on web: the person's face, name and
//! reachability on the left, a pill bar for the call and the profile on the
//! right, and the encryption switch with the safety code at the top of the
//! profile's actions.
use super::*;
use friends::{custom, presence};
use stellarr_ui::icons::draw as icon;

type Controls = Vec<(Button, Rect, &'static str)>;
/// The header's height, as `--header-h` on web.
pub(super) const HEAD: i32 = 52;
/// Where the transcript starts under the header.
pub(super) const TOP: i32 = HEAD + 8;

/// One encryption row: what it does, its label, the line under it and the
/// colour that says where it stands. `Some(on)` draws a switch at its end.
pub(super) struct Row {
    pub button: Button,
    pub label: &'static str,
    pub detail: String,
    pub tone: Color,
    pub switch: Option<bool>,
}

impl ChatScene {
    fn head_span(&self) -> (i32, i32) {
        let (x, end) = self.room_span();
        let pad = if self.phone() { 12 } else { 20 };
        (x + pad, end - pad)
    }
    /// The header's controls in reading order: the rail button, the person
    /// and the pill bar.
    pub(super) fn room_head_controls(&self, out: &mut Controls) {
        let p = &self.social;
        let Some(c) = p.current().filter(|_| !self.header_gone()) else {
            return;
        };
        let (mut left, right) = self.head_span();
        if self.side_width() == 0 {
            out.push((Button::Drawer, Rect::new(left, 10, 32, 32), "list"));
            left += 44;
        }
        let pills = self.head_pills();
        let bar = 12 + 34 * pills.len() as i32;
        let lock = if encrypted(c) { 20 } else { 0 };
        let name = width(&c.peer.display_name, 16) as i32;
        let who = (36 + name + lock + 8).min(right - bar - 12 - left).max(0);
        out.push((Button::Who, Rect::new(left - 4, 8, who as u32, 36), ""));
        let mut x = right - bar + 6;
        for (b, glyph) in pills {
            out.push((b, Rect::new(x, 10, 32, 32), glyph));
            x += 34;
        }
        if let Some((_, close, _)) = self.refusal_layout() {
            out.push((Button::CloseNotice, close, web!("common.close")));
        }
    }
    /// The call, the camera and the profile, as the pill bar offers them. A
    /// locked conversation keeps its call pills in reach: pressing one starts
    /// nothing and says why, as `DmRoom` does for a blocked call.
    fn head_pills(&self) -> Vec<(Button, &'static str)> {
        let p = &self.social;
        let mut pills = Vec::new();
        let Some(c) = p.current() else { return pills };
        let idle = self.voice.as_ref().is_some_and(|v| v.current.is_none());
        let callable = p.callable(c);
        if idle && (callable || self.call_locked()) && self.rings_here() {
            pills.push((Button::Run(Op::Decline(c.id.clone())), "x"));
        }
        if idle && callable || self.in_this_call() {
            pills.push((Button::Call, "phone"));
            pills.push((Button::Camera, "camera"));
        } else if idle && self.call_locked() {
            pills.push((Button::Refused("phone"), "phone"));
            pills.push((Button::Refused("camera"), "camera"));
        }
        // In its call the chat's button takes the profile's place, as in
        // `DmRoom`; the name still opens the profile.
        pills.push(if self.call_has_room() {
            (Button::Chat, "thread")
        } else {
            (Button::Profile(c.peer.id.clone()), "channelPanel")
        });
        pills
    }
    /// Encryption is on here and this device has not unlocked the
    /// conversation, or its safety code differs, so a call could not be
    /// encrypted.
    pub(super) fn call_locked(&self) -> bool {
        let p = &self.social;
        p.current().is_some_and(|c| encrypted(c) && !p.callable(c))
    }
    /// The call of the open conversation is the one this device is in.
    pub(crate) fn in_this_call(&self) -> bool {
        let p = &self.social;
        p.current().is_some_and(|c| {
            self.voice
                .as_ref()
                .is_some_and(|v| v.current.is_some() && v.direct() == Some(c.id.as_str()))
        })
    }
    /// The refusal under the header and its close button, while the
    /// conversation it was given for is still locked.
    pub(super) fn refusal_layout(&self) -> Option<(Rect, Rect, Vec<String>)> {
        let p = &self.social;
        let c = p.current()?;
        if p.friends.refused.as_ref() != Some(&c.peer.id) || !self.call_locked() {
            return None;
        }
        let (x, end) = self.head_span();
        let close_w = width_of(web!("common.close")) + 24;
        // A narrow card puts its button under the words, as `ErrorNotice`.
        let narrow = end - x < 420;
        let text_w = (end - x - 44 - 16 - if narrow { 0 } else { close_w + 12 }).max(80) as u32;
        let mut lines: Vec<String> = wrap(web!("voiceError.titleEncryption"), 15, text_w)
            .map(str::to_owned)
            .collect();
        // An empty line parts the title from the reason.
        lines.push(String::new());
        lines.extend(wrap(web!("voiceError.encryption"), 13, text_w).map(str::to_owned));
        let text_h = 20 * (lines.len() as i32 - 1) + 2;
        let height = 24 + text_h + if narrow { 44 } else { 0 };
        let card = Rect::new(x, TOP, (end - x).max(0) as u32, height.max(56) as u32);
        let close = if narrow {
            Rect::new(x + 44, TOP + 12 + text_h + 8, close_w as u32, 32)
        } else {
            Rect::new(
                end - close_w - 12,
                TOP + (height - 32) / 2,
                close_w as u32,
                32,
            )
        };
        Some((card, close, lines))
    }
    pub(super) fn draw_refusal(&self, s: &mut Surface) {
        let Some((card, close, lines)) = self.refusal_layout() else {
            return;
        };
        let p = &self.social;
        s.rounded(card, 12, PANEL);
        s.border(card, 12, 1, RED);
        icon(s, "lock", card.x + 14, card.y + 14, 18, RED);
        let split = lines.iter().position(String::is_empty).unwrap_or(0);
        let mut y = card.y + 12;
        for (i, line) in lines.iter().enumerate() {
            if i < split {
                draw(s, card.x + 44, y, line, 15, INK);
                y += 20;
            } else if i > split {
                draw(s, card.x + 44, y + 2, line, 13, BODY);
                y += 20;
            } else {
                y += 2;
            }
        }
        let hot = p.hover.as_ref() == Some(&Button::CloseNotice)
            || p.home.focus.as_ref() == Some(&Button::CloseNotice);
        friends::button(s, close, web!("common.close"), OVER, hot);
    }
    /// The camera pill: in this conversation's call it stops the camera or
    /// previews it before it is sent; otherwise it starts the call and
    /// previews the camera once connected.
    pub(super) fn camera_pill(&mut self) {
        if self.in_this_call() {
            let on = self.voice.as_ref().is_some_and(|v| v.camera());
            self.media_action(if on {
                Control::StopCamera
            } else {
                Control::Camera
            });
            return;
        }
        let p = &self.social;
        let mut started = None;
        if let Some(c) = p.current().filter(|c| p.callable(c))
            && let Some(v) = &mut self.voice
            && v.current.is_none()
        {
            v.call(&c.id, &c.peer.display_name, &c.peer.id, !c.plain());
            started = Some(c.id.clone());
        }
        if started.is_some() {
            self.social.friends.camera = started;
        }
    }
    /// A call started from the camera pill previews the camera once it is
    /// connected, or forgets the wish when the call ends first.
    pub(crate) fn camera_after_join(&mut self) {
        let Some(wanted) = self.social.friends.camera.clone() else {
            return;
        };
        let Some(v) = self.voice.as_ref() else { return };
        if v.direct() != Some(wanted.as_str()) || v.current.is_none() {
            self.social.friends.camera = None;
        } else if v.connected {
            self.social.friends.camera = None;
            self.open_call_view();
            self.media_action(Control::Camera);
        }
    }
    pub(super) fn draw_room_head(&self, s: &mut Surface) {
        let p = &self.social;
        let Some(c) = p.current().filter(|_| !self.header_gone()) else {
            return;
        };
        let (x, end) = self.room_span();
        s.fill(Rect::new(x, HEAD - 1, (end - x).max(0) as u32, 1), LINE);
        let controls = self.social_layer();
        let hot = |b: &Button| p.hover.as_ref() == Some(b) || p.home.focus.as_ref() == Some(b);
        let mut topic_left = x;
        let mut topic_right = end;
        let mut bar: Option<Rect> = None;
        for (b, r, _) in controls.iter().filter(|(_, r, _)| r.y < HEAD) {
            if r.x < x || r.x >= end {
                continue;
            }
            match b {
                Button::Who => {
                    if hot(b) {
                        s.rounded(*r, 8, OVER)
                    }
                    let u = p.user(&c.peer.id).unwrap_or(&c.peer);
                    view::avatar(self, s, r.x + 4, r.y + 6, 24, &u.id, None);
                    let dot = match u.presence.as_str() {
                        "online" => MINT,
                        "idle" => rgb(255, 195, 86),
                        "dnd" => RED,
                        _ => DIM,
                    };
                    s.rounded(Rect::new(r.x + 20, r.y + 22, 10, 10), 5, ROOM);
                    s.rounded(Rect::new(r.x + 22, r.y + 24, 6, 6), 3, dot);
                    let lock = encrypted(c);
                    let right = r.x + r.width as i32 - if lock { 24 } else { 4 };
                    let y = r.y + centred_in(16, 16 * 140, r.height);
                    label(s, r.x + 36, y, right, &u.display_name, 16, INK);
                    if lock {
                        let w = width(&u.display_name, 16) as i32;
                        icon(s, "lock", (r.x + 42 + w).min(right + 6), r.y + 11, 14, DIM);
                    }
                    topic_left = r.x + r.width as i32 + 8;
                }
                Button::Drawer => {
                    if hot(b) {
                        s.rounded(*r, 8, OVER)
                    }
                    icon(s, "list", r.x + 7, r.y + 7, 18, BODY);
                }
                _ => {
                    let first = bar.is_none();
                    let area = bar.get_or_insert(Rect::new(r.x - 6, 5, 12, 42));
                    area.width = (r.x + r.width as i32 + 6 - area.x) as u32;
                    if first {
                        topic_right = area.x - 12;
                    }
                }
            }
        }
        if let Some(area) = bar {
            s.rounded(area, 21, OVER);
            s.border(area, 21, 1, LINE);
        }
        for (b, r, glyph) in controls.iter().filter(|(_, r, _)| r.y < HEAD) {
            if r.x < x || r.x >= end || matches!(b, Button::Who | Button::Drawer) {
                continue;
            }
            let pressed = match b {
                Button::Profile(_) => self.profile_open(),
                Button::Chat => self.chat_open(),
                Button::Call => self.in_this_call(),
                Button::Camera => {
                    self.in_this_call() && self.voice.as_ref().is_some_and(|v| v.camera())
                }
                _ => false,
            };
            let ringing = matches!(b, Button::Call) && glyph == &"phone" && self.rings_here();
            if hot(b) || pressed {
                s.rounded(*r, 16, LINE)
            }
            let ink = match b {
                Button::Run(Op::Decline(_)) => RED,
                Button::Refused(_) => DIM,
                _ if ringing => MINT,
                _ if pressed => LILAC,
                _ if hot(b) => INK,
                _ => BODY,
            };
            icon(s, glyph, r.x + 8, r.y + 8, 16, ink);
            if *b == Button::Chat {
                self.draw_chat_count(s, *r)
            }
        }
        let u = p.user(&c.peer.id).unwrap_or(&c.peer);
        let topic = match custom(u) {
            Some(status) => format!("{} · {status}", presence(u)),
            None => presence(u).to_owned(),
        };
        if topic_right - topic_left > 40 {
            label(s, topic_left, 17, topic_right, &topic, 13, DIM);
        }
    }
    fn rings_here(&self) -> bool {
        let p = &self.social;
        p.current().is_some_and(|c| {
            p.ringing
                .get(&c.id)
                .is_some_and(|(_, u)| u.as_ref() == Some(&c.peer.id))
        })
    }
    /// The profile beside or over the conversation is showing.
    pub(super) fn profile_open(&self) -> bool {
        self.profile_width() > 0 || self.floating()
    }
    /// The encryption switch, the safety code and the native extras, with the
    /// same buttons and conditions the conversation has always used.
    pub(super) fn encryption_rows(&self) -> Vec<Row> {
        let p = &self.social;
        let mut rows = Vec::new();
        // Earlier encrypted history read in a plain conversation has no
        // switch to offer; an encrypted one read only keeps its rows.
        let Some(c) = p.current().filter(|c| !p.history || encrypted(c)) else {
            return rows;
        };
        let name = c.peer.display_name.as_str();
        let state = c.encryption.as_ref().map_or("", |e| e.state.as_str());
        let asked = state == "requested"
            && c.encryption
                .as_ref()
                .is_some_and(|e| e.requested_by_id.as_ref() == Some(&c.peer.id));
        let title = web!("e2ee.switch.title");
        let mut row = |button, label, detail: String, tone, switch| {
            rows.push(Row {
                button,
                label,
                detail,
                tone,
                switch,
            })
        };
        if c.plain() {
            if p.can_call(c) {
                row(
                    Button::Run(Op::Prepare),
                    title,
                    web!("e2ee.switch.off").into(),
                    DIM,
                    Some(false),
                );
            }
            row(
                Button::History,
                tr!("Historia E2EE", "E2EE history", "E2EE-Verlauf"),
                tr!(
                    "Odczytaj dawne szyfrowane wiadomości kodem odzyskiwania.",
                    "Read earlier encrypted messages with the recovery code.",
                    "Frühere verschlüsselte Nachrichten mit dem Wiederherstellungscode lesen."
                )
                .into(),
                DIM,
                None,
            );
            return rows;
        }
        match state {
            "requested" if asked => {
                row(
                    Button::Run(Op::Prepare),
                    title,
                    tr_fmt!(
                        "{name} prosi o szyfrowanie. Włącz, żeby potwierdzić.",
                        "{name} asks to encrypt. Switch it on to confirm.",
                        "{name} möchte die Verschlüsselung aktivieren. Schalten Sie sie ein, um zuzustimmen."
                    ),
                    LILAC,
                    Some(false),
                );
                row(
                    Button::Disable,
                    tr!(
                        "Odmów szyfrowania",
                        "Decline encryption",
                        "Verschlüsselung ablehnen"
                    ),
                    tr!(
                        "Rozmowa zostanie bez szyfrowania.",
                        "The conversation stays unencrypted.",
                        "Der Chat bleibt unverschlüsselt."
                    )
                    .into(),
                    DIM,
                    None,
                );
            }
            "requested" => row(
                Button::Disable,
                title,
                tr_fmt!(
                    "Czeka, aż {name} potwierdzi.",
                    "Waiting for {name} to confirm.",
                    "Warten auf die Bestätigung von {name}."
                ),
                LILAC,
                Some(true),
            ),
            "on" => {
                let date = c
                    .encryption
                    .as_ref()
                    .and_then(|e| e.enabled_at.as_deref())
                    .and_then(stellarr_client::chat_ops::agenda::clock::profile_date);
                let detail = match date {
                    Some(date) => tr_fmt!(
                        "Włączone {date} przez Was oboje.",
                        "Switched on {date} by both of you.",
                        "Von beiden Seiten am {date} aktiviert."
                    ),
                    None => tr!(
                        "Włączone przez Was oboje.",
                        "Switched on by both of you.",
                        "Von euch beiden eingeschaltet."
                    )
                    .into(),
                };
                row(Button::Disable, title, detail, MINT, Some(true));
                if let Some(button) = p.compare_button(c) {
                    let (detail, tone) = if p.differs_from(c) {
                        (web!("e2ee.code.changed").into(), notices::WARN)
                    } else if let Some(Verification::Confirmed { at, .. }) =
                        p.standing.get(&c.peer.id)
                    {
                        let date = stellarr_client::chat_ops::agenda::clock::profile_date(at)
                            .unwrap_or_else(|| at.clone());
                        (
                            tr_fmt!(
                                "Zweryfikowany {date}",
                                "Verified {date}",
                                "Bestätigt am {date}"
                            ),
                            MINT,
                        )
                    } else {
                        (web!("e2ee.code.unverified").into(), DIM)
                    };
                    row(button, web!("e2ee.code.title"), detail, tone, None);
                }
            }
            _ => row(
                Button::Disable,
                web!("e2ee.composer.allowPlaintext"),
                tr!(
                    "Szyfrowanie było tu włączone. Nowe wiadomości przeczyta serwer.",
                    "Encryption was on here. The server will read new messages.",
                    "Hier war Verschlüsselung an. Der Server liest neue Nachrichten."
                )
                .into(),
                LILAC,
                None,
            ),
        }
        rows
    }
    /// Why the composer is not there, and the one action that helps, when
    /// the profile with its rows is not on screen.
    pub(super) fn composer_off(&self) -> Option<(String, Option<(Button, &'static str)>)> {
        let p = &self.social;
        let c = p.current()?;
        if p.editable() || p.history && !encrypted(c) || p.security.is_some() || !self.talk_shown()
        {
            return None;
        }
        let name = c.peer.display_name.as_str();
        let state = c.encryption.as_ref().map_or("", |e| e.state.as_str());
        let asked = c
            .encryption
            .as_ref()
            .is_some_and(|e| e.requested_by_id.as_ref() == Some(&c.peer.id));
        let action = |b, t| (!self.profile_open()).then_some((b, t));
        if p.kept.is_some() && p.code() {
            // The key kept on this device is being tried.
            return Some((web!("e2ee.unlock.working").into(), None));
        }
        // As web's composer after "the numbers differ" or a changed code:
        // the lock and one button that compares again. The core opens no
        // key for sending before that, so it comes before unlocking.
        if p.differs_from(c) {
            return Some((
                String::new(),
                p.compare_button(c).map(|b| (b, web!("e2ee.code.changed"))),
            ));
        }
        if p.code() && !p.history {
            // As web: the lock and one button, profile or not.
            return Some((
                String::new(),
                Some((Button::Unlock, web!("e2ee.composer.unlock"))),
            ));
        }
        Some(match state {
            "requested" if asked => (
                tr_fmt!(
                    "{name} prosi o szyfrowanie.",
                    "{name} asks to encrypt.",
                    "{name} möchte verschlüsseln."
                ),
                action(Button::Run(Op::Prepare), web!("e2ee.card.confirm")),
            ),
            "requested" => (
                tr_fmt!(
                    "Czeka, aż {name} potwierdzi.",
                    "Waiting for {name} to confirm.",
                    "Warten auf die Bestätigung von {name}."
                ),
                None,
            ),
            _ => (
                tr!(
                    "Szyfrowanie było tu włączone.",
                    "Encryption was on here.",
                    "Hier war Verschlüsselung an."
                )
                .into(),
                action(Button::Disable, tr!("Zdecyduj", "Decide", "Entscheiden")),
            ),
        })
    }
    /// The lines of a note that is only a button, `width` wide: its label
    /// wraps when the window is narrow, as the web's button does, instead of
    /// losing its last words.
    pub(super) fn composer_off_lines(&self, width: u32) -> Vec<&'static str> {
        match self.composer_off() {
            Some((text, Some((_, t)))) if text.is_empty() => {
                let room = width.saturating_sub(42 + 24);
                if width_of(t) as u32 <= room {
                    vec![t]
                } else {
                    wrap(t, 13, room).collect()
                }
            }
            _ => Vec::new(),
        }
    }
    /// How much a wrapped note lifts the transcript above it.
    pub(super) fn composer_off_lift(&self, width: u32) -> i32 {
        self.composer_off_lines(width).len().saturating_sub(1) as i32 * NOTE_LINE
    }
    /// The note in place of the composer and its button's rectangle.
    pub(super) fn composer_off_layout(&self) -> Option<(Rect, Option<Rect>)> {
        let (text, action) = self.composer_off()?;
        let BoxArea {
            x, width, bottom, ..
        } = self.social_area();
        let lift = self.composer_off_lift(width);
        let note = Rect::new(x, bottom + 15, width, 42 + lift as u32);
        let button = action.map(|(_, t)| {
            let w = width_of(t) + 24;
            if text.is_empty() {
                // A note that is only a button puts it beside the lock.
                let w = (w as u32).min(width.saturating_sub(42));
                Rect::new(x + 36, bottom + 20, w, 32 + lift as u32)
            } else {
                Rect::new(x + width as i32 - w - 6, bottom + 20, w as u32, 32)
            }
        });
        Some((note, button))
    }
    pub(super) fn draw_composer_off(&self, s: &mut Surface) {
        let Some((text, action)) = self.composer_off() else {
            return;
        };
        let Some((note, button)) = self.composer_off_layout() else {
            return;
        };
        s.rounded(note, 12, FIELD);
        // Centred beside a wrapped button, as the web's note centres it.
        let lock = note.y + (note.height as i32 - 16) / 2;
        icon(s, "lock", note.x + 16, lock, 16, DIM);
        let right = button.map_or(note.x + note.width as i32 - 12, |b| b.x - 8);
        let y = note.y + centred_in(14, 14 * 145, note.height);
        label(s, note.x + 42, y, right, &text, 14, BODY);
        if let (Some(r), Some((b, t))) = (button, action) {
            let p = &self.social;
            let hot = p.hover.as_ref() == Some(&b) || p.home.focus.as_ref() == Some(&b);
            let lines = self.composer_off_lines(note.width);
            if lines.len() > 1 {
                friends::button(s, r, "", OVER, hot);
                let top = r.y + (r.height as i32 - NOTE_LINE * lines.len() as i32) / 2;
                for (i, line) in lines.iter().enumerate() {
                    let x = r.x + (r.width as i32 - width_of(line)) / 2;
                    let y = top + 1 + NOTE_LINE * i as i32;
                    label(
                        s,
                        x.max(r.x + 12),
                        y,
                        r.x + r.width as i32 - 12,
                        line,
                        13,
                        INK,
                    );
                }
            } else {
                friends::button(s, r, t, OVER, hot);
            }
        }
    }
}
/// The height of a line in a wrapped button label.
const NOTE_LINE: i32 = 18;
fn width_of(t: &str) -> i32 {
    width(t, 13) as i32
}
