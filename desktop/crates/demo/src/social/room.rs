//! An open conversation's header and its encryption rows, laid out like
//! `DmRoom` and `DmEncryptionRows` on web: the person's face, name and
//! reachability on the left, a pill bar for the call and the profile on the
//! right, and the encryption switch with the safety code at the top of the
//! profile's actions.
use super::*;
use crate::controls::{Look, Place, State};
use friends::{custom, presence};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, baseline, centred_in};

type Controls = Vec<(Button, Rect, &'static str)>;
/// The header's height, as `--header-h` on web.
pub(super) const HEAD: i32 = 52;

/// `.dm-lock`: its 14 px and the 12 px before it.
const LOCK: i32 = 26;
/// The inbox's bell, which is also on the header of the Friends page.
pub(super) const BELL: Button = Button::Footer(Control::Notifications);
/// A line of the refusal's words, 13 px at 1.5.
const NOTICE_LINE: i32 = 19;

/// `.room-header h2`.
fn name_face() -> Face {
    Face::new(16, 550)
}
/// `.error-notice-action`.
fn action_face() -> Face {
    Face::new(12, 550)
}
/// A conversation that is neither plain nor encrypted takes no call here.
pub(super) fn unsettled() -> &'static str {
    tr!(
        "Nie zadzwonisz ani nie odbierzesz tutaj, dopóki oboje nie ustalicie szyfrowania tej rozmowy.",
        "You cannot call or answer here until you have both settled this conversation's encryption.",
        "Sie können hier weder anrufen noch antworten, bis die Verschlüsselung dieses Gesprächs geklärt ist."
    )
}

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
    /// `.room-header`'s gap, the same between everything in it.
    fn head_gap(&self) -> i32 {
        if self.phone() { 8 } else { 12 }
    }
    /// The header's controls in reading order: the rail button, the person
    /// and the pill bar.
    pub(super) fn room_head_controls(&self, out: &mut Controls) {
        let p = &self.social;
        let Some(c) = p.current().filter(|_| !self.header_gone()) else {
            return;
        };
        let (mut left, right) = self.head_span();
        let gap = self.head_gap();
        let mid = |h: u32| (HEAD - h as i32) / 2;
        if self.side_width() == 0 {
            let side = if self.shell.coarse { 44 } else { 32 };
            out.push((
                Button::Drawer,
                Rect::new(left, mid(side), side, side),
                "list",
            ));
            left += side as i32 + gap;
        }
        let mut pills = self.head_pills();
        if self.phone() {
            // The panel's button gives way here; the face and the name open
            // the profile instead.
            pills.retain(|(b, _)| !matches!(b, Button::Profile(_)));
        }
        // `.room-header .pill-btn`: 34 px, 44 px for touch, 4 px apart, in
        // a bar whose own edge is a clear pixel round them.
        let side: u32 = if self.shell.coarse { 44 } else { 34 };
        let pitch = side as i32 + 4;
        let bar = right - 2 - pitch * pills.len() as i32 + 4;
        // A topic keeps its rule and the space round it from the name.
        let room = bar - gap - left - if self.phone() { 0 } else { gap + 13 };
        let who = self.who_width(c).min(room).max(0);
        out.push((Button::Who, Rect::new(left, 13, who as u32, 26), ""));
        let mut x = bar + 1;
        for (b, glyph) in pills {
            out.push((b, Rect::new(x, mid(side), side, side), glyph));
            x += pitch;
        }
        if let Some((_, close, _)) = self.refusal_layout() {
            out.push((Button::CloseNotice, close, web!("common.close")));
        }
    }
    /// `.dm-who`: the face, the name and the lock, 12 px apart.
    fn who_width(&self, c: &Conversation) -> i32 {
        let lock = if encrypted(c) { LOCK } else { 0 };
        24 + 12 + name_face().width(&c.peer.display_name) as i32 + lock
    }
    /// The call, the camera, the inbox's bell and the profile, as the pill
    /// bar offers them. The first two stay during another call, which a new
    /// one takes over from, and in a locked conversation, whose keys a call
    /// asks for first. A conversation whose call cannot be made keeps them
    /// too, faint, and pressing one says why, as `DmRoom` does for a blocked
    /// call.
    fn head_pills(&self) -> Vec<(Button, &'static str)> {
        let p = &self.social;
        let mut pills = Vec::new();
        let Some(c) = p.current() else { return pills };
        if self.call_blocked().is_some() {
            pills.push((Button::Refused("phone"), "phone"));
            pills.push((Button::Refused("camera"), "camera"));
        } else if self.voice.is_some() {
            pills.push((Button::Call, "phone"));
            pills.push((Button::Camera, "camera"));
        }
        if self.live.is_some() {
            pills.push((BELL, "bell"));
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
    /// The bell in the header, while nothing lies over it.
    pub(super) fn head_bell(&self) -> Option<Rect> {
        let mut list = self.social_buttons().into_iter();
        list.find(|(b, ..)| *b == BELL).map(|(_, r, _)| r)
    }
    /// Why no call can be made in the open conversation, whatever the person
    /// does here first: neither plain nor encrypted, it is waiting for the
    /// two sides to settle that.
    fn call_blocked(&self) -> Option<&'static str> {
        let p = &self.social;
        let c = p.current()?;
        (self.voice.is_some() && !self.in_this_call() && !encrypted(c) && !p.callable(c))
            .then(unsettled)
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
    /// Calls the open conversation, out of any other call, as the web does.
    /// A locked one is unlocked first and the call waits for that; under a
    /// safety code that differs it does not start, and the notice says so.
    pub(super) fn call_here(&mut self, wanted: Option<Wanted>) {
        if self.in_this_call() {
            return;
        }
        let p = &mut self.social;
        let Some(c) = p.current() else { return };
        if p.callable(c) {
            if let Some(v) = &mut self.voice {
                v.call(&c.id, &c.peer.display_name, &c.peer.id, !c.plain());
                p.friends.camera = (wanted == Some(Wanted::Camera)).then(|| c.id.clone());
                p.friends.refused = None;
            }
            return;
        }
        let peer = c.peer.id.clone();
        if p.code() && !p.history && !p.differs_from(c) {
            p.friends.call = Some(peer);
            p.wanted = wanted;
            if p.kept.is_none() {
                self.unlock_kept(Kept::Ask);
            } else {
                // Already being opened with the kept key; asked now, a
                // missing one brings up the card.
                p.kept = Some(Kept::Ask);
            }
        } else {
            p.friends.refused = Some(peer);
        }
    }
    /// The call that waited for the open conversation's keys, if one did.
    /// Theirs is joined only while it still rings.
    pub(super) fn call_waited(&mut self) {
        let p = &mut self.social;
        let (call, wanted) = (p.friends.call.take(), p.wanted.take());
        let theirs = wanted != Some(Wanted::Answer) || self.rings_here();
        let p = &self.social;
        if theirs
            && p.current()
                .is_some_and(|c| call.as_ref() == Some(&c.peer.id) && p.callable(c))
        {
            self.call_here(wanted);
        }
    }
    /// Why the call asked for was refused, while the conversation it was
    /// asked for still cannot be called.
    pub(super) fn call_refused(&self) -> Option<&'static str> {
        let p = &self.social;
        if p.friends.refused.as_ref() != Some(&p.current()?.peer.id) {
            return None;
        }
        self.call_blocked()
            .or_else(|| self.call_locked().then(|| web!("voiceError.encryption")))
    }
    /// The refusal under the header and its close button.
    pub(super) fn refusal_layout(&self) -> Option<(Rect, Rect, Vec<String>)> {
        let why = self.call_refused()?;
        // `.voice-problem-slot` and `.error-notice`: a tile, the words and
        // the button, 12 px apart on 12 px of padding inside the edge.
        let (x, end) = self.head_span();
        let top = HEAD + if self.phone() { 10 } else { 12 };
        let close_w = action_face().width(web!("common.close")) as i32 + 22;
        let close_h = if self.shell.coarse { 44 } else { 32 };
        // Under 620 px the button goes under the words.
        let narrow = self.geometry.w <= 620;
        let side = if narrow { 0 } else { close_w + 12 };
        let text_w = (end - x - 13 - 44 - side - 13).max(80) as u32;
        let face = Face::new(13, 600);
        let mut lines: Vec<String> = face
            .wrap(web!("voiceError.titleEncryption"), text_w)
            .map(str::to_owned)
            .collect();
        // An empty line parts the title from the reason.
        lines.push(String::new());
        lines.extend(wrap(why, 13, text_w).map(str::to_owned));
        let copy = NOTICE_LINE * (lines.len() as i32 - 1) + 2;
        let row = if narrow {
            copy.max(32)
        } else {
            copy.max(close_h)
        };
        let height = 26 + row + if narrow { 12 + close_h } else { 0 };
        let card = Rect::new(x, top, (end - x).max(0) as u32, height as u32);
        let close = if narrow {
            Rect::new(x + 57, top + 13 + row + 12, close_w as u32, close_h as u32)
        } else {
            Rect::new(
                end - 13 - close_w,
                top + (height - close_h) / 2,
                close_w as u32,
                close_h as u32,
            )
        };
        Some((card, close, lines))
    }
    pub(super) fn draw_refusal(&self, s: &mut Surface) {
        let Some((card, close, lines)) = self.refusal_layout() else {
            return;
        };
        let (p, tones) = (&self.social, &self.appearance.tones);
        // A call's view goes on under it, so its own ground comes first.
        s.rounded(card, 10, ROOM);
        s.rounded(card, 10, tones.danger_soft);
        s.border(card, 10, 1, self.appearance.tones.danger_line);
        let copy = NOTICE_LINE * (lines.len() as i32 - 1) + 2;
        let narrow = close.y > card.y + 13 + copy.max(32);
        let row = if narrow {
            copy.max(32)
        } else {
            card.height as i32 - 26
        };
        let tile = Rect::new(card.x + 13, card.y + 13 + (row - 32) / 2, 32, 32);
        s.rounded(tile, 6, PANEL);
        icon(s, "lock", tile.x + 6, tile.y + 6, 19, RED);
        let split = lines.iter().position(String::is_empty).unwrap_or(0);
        let mut y = card.y + 13 + (row - copy) / 2;
        let down = centred_in(13, 1950, 20);
        for (i, line) in lines.iter().enumerate() {
            if i < split {
                Face::new(13, 600).draw(s, card.x + 57, y + down, line, RED);
                y += NOTICE_LINE;
            } else if i > split {
                draw(s, card.x + 57, y + down, line, 13, INK);
                y += NOTICE_LINE;
            } else {
                y += 2;
            }
        }
        let hot = p.hover.as_ref() == Some(&Button::CloseNotice);
        s.rounded(close, 6, if hot { OVER } else { PANEL });
        let edge = if hot {
            tones.line_strong
        } else {
            self.appearance.tones.danger_line
        };
        s.border(close, 6, 1, edge);
        if p.home.focus.as_ref() == Some(&Button::CloseNotice) {
            self.focus_ring(s, close, 6);
        }
        let (face, text) = (action_face(), web!("common.close"));
        face.draw(
            s,
            close.x + (close.width - face.width(text)) as i32 / 2,
            close.y + centred(13, close.height),
            text,
            INK,
        );
    }
    /// What the pointer and the keyboard are doing to `b`.
    pub(super) fn held(&self, b: &Button) -> State {
        let p = &self.social;
        State {
            hot: p.hover.as_ref() == Some(b),
            down: p.pressed.as_ref() == Some(b),
            focus: self.keyed(p.home.focus.as_ref() == Some(b)),
            off: false,
        }
    }
    /// `:focus-visible`: a quiet accent line two pixels out.
    pub(super) fn focus_ring(&self, s: &mut Surface, r: Rect, radius: u32) {
        let out = Rect::new(r.x - 4, r.y - 4, r.width + 8, r.height + 8);
        s.border(out, radius + 4, 2, self.appearance.tones.accent_quiet);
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
        self.call_here(Some(Wanted::Camera));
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
        let hover = |b: &Button| p.hover.as_ref() == Some(b);
        let focus = |b: &Button| p.home.focus.as_ref() == Some(b);
        let mut topic_left = x;
        let mut topic_right = self.head_span().1;
        for (b, r, glyph) in controls.iter().filter(|(_, r, _)| r.y < HEAD) {
            if r.x < x || r.x >= end {
                continue;
            }
            match b {
                Button::Who => {
                    let u = p.user(&c.peer.id).unwrap_or(&c.peer);
                    let at = Rect::new(r.x, r.y + 1, 24, 24);
                    self.person_face(s, at, &u.id, Some(&u.presence), ROOM);
                    let lock = encrypted(c);
                    let right = r.x + r.width as i32;
                    let left = r.x + 36;
                    let room = (right - left - if lock { LOCK } else { 0 }).max(0) as u32;
                    let face = name_face();
                    let name = crate::shell::ellipsize_face(&u.display_name, face, room);
                    let y = r.y + centred(16, r.height);
                    face.draw(s, left, y, &name, INK);
                    let long = face.width(&name);
                    if hover(b) {
                        // `text-underline-offset: 3px`.
                        s.fill(Rect::new(left, y + baseline(16) + 3, long, 1), INK);
                    }
                    if lock {
                        icon(s, "lock", left + long as i32 + 12, r.y + 6, 14, DIM);
                    }
                    if focus(b) {
                        self.focus_ring(s, *r, 6);
                    }
                    topic_left = right + 12;
                }
                Button::Drawer => {
                    if hover(b) {
                        s.rounded(*r, 6, OVER)
                    }
                    if focus(b) {
                        self.focus_ring(s, *r, 6);
                    }
                    let at = (r.width as i32 - 18) / 2;
                    let ink = if hover(b) { INK } else { BODY };
                    icon(s, "list", r.x + at, r.y + at, 18, ink);
                }
                b if *b == BELL => {
                    topic_right = topic_right.min(r.x - 13);
                    self.paint_bell(s, *r)
                }
                _ => {
                    topic_right = topic_right.min(r.x - 13);
                    let pressed = match b {
                        Button::Profile(_) => self.profile_open(),
                        Button::Chat => self.chat_open(),
                        Button::Call => self.in_this_call(),
                        Button::Camera => {
                            self.in_this_call() && self.voice.as_ref().is_some_and(|v| v.camera())
                        }
                        _ => false,
                    };
                    let refused = matches!(b, Button::Refused(_));
                    if (hover(b) || pressed) && !refused {
                        s.rounded(*r, r.width / 2, OVER)
                    }
                    if focus(b) {
                        self.focus_ring(s, *r, r.width / 2);
                    }
                    let ink = match b {
                        _ if refused => DIM,
                        _ if pressed => LILAC,
                        _ if hover(b) => INK,
                        _ => BODY,
                    };
                    let at = (r.width as i32 - 16) / 2;
                    icon(s, glyph, r.x + at, r.y + at, 16, ink);
                    if *b == Button::Chat {
                        self.draw_chat_count(s, *r)
                    }
                }
            }
        }
        // Behind a hairline of its own.
        let Some(topic) = self.talk_topic().filter(|_| topic_right - topic_left >= 24) else {
            return;
        };
        let rule = self.appearance.tones.line_subtle;
        s.fill(Rect::new(topic_left, 15, 1, 21), rule);
        let left = topic_left + 13;
        let topic = crate::shell::ellipsize(&topic, 13, (topic_right - left).max(0) as u32);
        label(s, left, 17, topic_right, &topic, 13, DIM);
    }
    /// What the web's `title` says of a button of the header or the profile
    /// that is only a picture.
    pub(super) fn dm_title(&self, b: &Button) -> Option<&'static str> {
        let c = self.social.current();
        Some(match b {
            Button::Refused(_) => self.call_blocked()?,
            Button::Call if self.in_this_call() => web!("dm.inCall"),
            Button::Call => {
                let there = c.and_then(|c| self.social.calls.get(&c.id));
                if there.is_some_and(|people| !people.is_empty()) {
                    web!("dm.joinCall")
                } else {
                    web!("dm.startCall")
                }
            }
            Button::Camera if self.voice.as_ref().is_some_and(|v| v.camera()) => {
                web!("voiceBar.cameraStop")
            }
            Button::Camera => web!("voiceBar.cameraStart"),
            Button::Chat => web!("dm.chat"),
            Button::Profile(_) if c.is_some() => web!("common.profile"),
            Button::HideProfile => web!("dm.closeProfile"),
            _ => return None,
        })
    }
    /// `.topic`, what the person says of themselves; gone on a phone.
    pub(super) fn talk_topic(&self) -> Option<String> {
        let c = self.social.current().filter(|_| !self.phone())?;
        let u = self.social.user(&c.peer.id).unwrap_or(&c.peer);
        Some(match custom(u) {
            Some(status) => format!("{} · {status}", presence(u)),
            None => presence(u).to_owned(),
        })
    }
    pub(super) fn rings_here(&self) -> bool {
        self.social
            .current()
            .is_some_and(|c| self.ringing_channel() == Some(&c.id))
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
        // Why the last press of the switch did nothing, in its own row.
        let failed = p.switching == Some(Switching::Failed);
        let mut switch = |button, detail: String, tone, on| {
            let (detail, tone) = if failed {
                (web!("e2ee.switch.failed").into(), RED)
            } else {
                (detail, tone)
            };
            row(button, title, detail, tone, Some(on))
        };
        match state {
            "requested" if asked => {
                switch(
                    Button::Run(Op::Prepare),
                    tr_fmt!(
                        "{name} prosi o szyfrowanie. Włącz, żeby potwierdzić.",
                        "{name} asks to encrypt. Switch it on to confirm.",
                        "{name} möchte die Verschlüsselung aktivieren. Schalten Sie sie ein, um zuzustimmen."
                    ),
                    notices::WARN,
                    false,
                );
                // Web has no such row, but writes on while a request waits.
                // Here writing waits with it, so there has to be a way out.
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
            "requested" => switch(
                Button::Disable,
                tr_fmt!(
                    "Czeka, aż {name} potwierdzi.",
                    "Waiting for {name} to confirm.",
                    "Warten auf die Bestätigung von {name}."
                ),
                notices::WARN,
                true,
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
                switch(Button::Disable, detail, MINT, true);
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
            // Off, whether or not it ever was on.
            _ => switch(
                Button::Run(Op::Prepare),
                web!("e2ee.switch.off").into(),
                DIM,
                false,
            ),
        }
        rows
    }
    /// The message row is on screen: ready to write in, or behind a step's
    /// card that has no use of the field itself.
    pub(super) fn row_shown(&self) -> bool {
        let p = &self.social;
        self.dm_composing()
            || p.security.is_some()
                && !p.backup_input()
                && p.conversation.is_some()
                && !p.extra.open()
                && p.writable()
    }
    /// Why the composer is not there, and the one action that helps, when
    /// the profile with its rows is not on screen.
    pub(super) fn composer_off(&self) -> Option<(String, Option<(Button, &'static str)>)> {
        let p = &self.social;
        let c = p.current()?;
        if p.writable() || p.history && !encrypted(c) || !self.talk_shown() {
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
            // As web, one button again: encryption was on here before.
            _ => (
                String::new(),
                Some((Button::Disable, web!("e2ee.composer.allowPlaintext"))),
            ),
        })
    }
    /// The lines of a note that is only a button, `width` wide: its label
    /// wraps when the window is narrow, as the web's button does, instead of
    /// losing its last words.
    pub(super) fn composer_off_lines(&self, width: u32) -> Vec<&'static str> {
        match self.composer_off() {
            Some((text, Some((_, t)))) if text.is_empty() => {
                let room = width as i32 - NOTE_TEXT - NOTE_PAD;
                if width_of(t) <= room {
                    vec![t]
                } else {
                    let inside = (room - NOTE_SIDES).max(0) as u32;
                    note_face().wrap(t, inside).collect()
                }
            }
            _ => Vec::new(),
        }
    }
    /// How much further in than the composer the note stands, on both sides:
    /// it keeps 20 px, 16 over a phone.
    fn note_inset(&self) -> i32 {
        let note = if self.phone() { 16 } else { 20 };
        note - self.field_side()
    }
    /// How much more room the note takes than the row of the composer, which
    /// is `width` wide.
    pub(super) fn composer_off_lift(&self, width: u32) -> i32 {
        let Some((text, action)) = self.composer_off() else {
            return 0;
        };
        let width = width.saturating_sub(2 * self.note_inset() as u32);
        let inside = if text.is_empty() {
            32 + (self.composer_off_lines(width).len() as i32 - 1).max(0) * NOTE_LINE
        } else {
            let lines = note_lines(&text, action.as_ref().map(|a| a.1), width).len() as i32;
            (21 * lines).max(if action.is_some() { 32 } else { 0 })
        };
        let under = if self.phone() { 12 } else { 20 };
        inside + 26 + under - 42 - field::FOOT
    }
    /// The note in place of the composer and its button's rectangle.
    pub(super) fn composer_off_layout(&self) -> Option<(Rect, Option<Rect>)> {
        let (text, action) = self.composer_off()?;
        let BoxArea {
            x, width, bottom, ..
        } = self.social_area();
        let under = if self.phone() { 12 } else { 20 };
        let height = self.composer_off_lift(width) + 42 + field::FOOT - under;
        let inset = self.note_inset();
        let (x, width) = (x + inset, width.saturating_sub(2 * inset as u32));
        let note = Rect::new(x, bottom + 15, width, height as u32);
        let button = action.map(|(_, t)| {
            let w = width_of(t);
            if text.is_empty() {
                // A note that is only a button puts it beside the lock.
                let room = width as i32 - NOTE_TEXT - NOTE_PAD;
                let w = w.min(room).max(0) as u32;
                Rect::new(x + NOTE_TEXT, note.y + 13, w, note.height - 26)
            } else {
                let left = x + width as i32 - NOTE_PAD - w;
                Rect::new(left, note.y + (height - 32) / 2, w as u32, 32)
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
        s.rounded(note, 14, FIELD);
        s.border(note, 14, 1, self.appearance.tones.line_subtle);
        // Centred beside a wrapped button, as the web's note centres it.
        let lock = note.y + (note.height as i32 - 16) / 2;
        icon(s, "lock", note.x + NOTE_PAD, lock, 16, DIM);
        let lines = note_lines(&text, action.as_ref().map(|a| a.1), note.width);
        let top = note.y + (note.height as i32 - 21 * lines.len() as i32) / 2;
        for (i, line) in lines.iter().enumerate() {
            let y = top + 21 * i as i32 + centred(13, 21);
            draw(s, note.x + NOTE_TEXT, y, line, 13, BODY);
        }
        if let (Some(r), Some((b, t))) = (button, action) {
            let (kit, at) = (self.kit(Place::Room, FIELD), self.held(&b));
            let lines = self.composer_off_lines(note.width);
            if lines.len() > 1 {
                kit.button(s, r, &controls::Button::new(Look::Plain, " ").small(), at);
                let top = r.y + (r.height as i32 - NOTE_LINE * lines.len() as i32) / 2;
                for (i, line) in lines.iter().enumerate() {
                    let x = r.x + (r.width as i32 - note_face().width(line) as i32) / 2;
                    let y = top + 1 + NOTE_LINE * i as i32;
                    let end = r.x + r.width as i32 - 12;
                    view::label_face(s, x.max(r.x + 12), y, end, line, note_face(), INK);
                }
            } else {
                kit.button(s, r, &note_button(t), at);
            }
        }
    }
}
/// The note's border and padding, and where its words start past the lock.
const NOTE_PAD: i32 = 17;
const NOTE_TEXT: i32 = 41;
/// The note's words beside its button, if it has both.
fn note_lines(text: &str, action: Option<&str>, width: u32) -> Vec<String> {
    if text.is_empty() {
        return vec![];
    }
    let taken = action.map_or(0, |t| width_of(t) + 8);
    let room = (width as i32 - NOTE_TEXT - NOTE_PAD - taken).max(40);
    wrap(text, 13, room as u32).map(str::to_owned).collect()
}
/// The height of a line in a wrapped button label.
const NOTE_LINE: i32 = 18;
/// A button's padding and border on both sides.
const NOTE_SIDES: i32 = 30;
/// The type of `size="sm"`.
fn note_face() -> Face {
    Face::new(13, 600)
}
fn note_button(t: &str) -> controls::Button<'_> {
    controls::Button::new(Look::Plain, t).small()
}
/// How wide the note's button is with `t` on it.
fn width_of(t: &str) -> i32 {
    Place::Room.width(&note_button(t)) as i32
}
