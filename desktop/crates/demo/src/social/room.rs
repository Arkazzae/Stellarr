//! An open conversation's header and its encryption rows, laid out like
//! `DmRoom` and `DmEncryptionRows` on web: the person's face, name and
//! reachability on the left, a pill bar for the call and the profile on the
//! right, and the encryption switch with the safety code at the top of the
//! profile's actions.
use super::*;
use crate::controls::{Look, Place, State, turning};
use crate::error_notice::{ErrorNotice, Hands, Laid};
use friends::{custom, presence};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, LineBox, baseline};

type Controls = Vec<(Button, Rect, &'static str)>;
/// The header's height, as `--header-h` on web.
pub(super) const HEAD: i32 = 52;

/// `.dm-lock`: its 14 px and the 12 px before it.
const LOCK: i32 = 26;
/// The inbox's bell, which is also on the header of the Friends page.
pub(super) const BELL: Button = Button::Footer(Control::Notifications);

/// `.room-header h2`.
fn name_face() -> Face {
    Face::new(16, 550)
}
/// A conversation that is not encrypted takes no call before the person here
/// agrees to go on that way, where that is still to be asked.
pub(super) fn unsettled() -> &'static str {
    tr!(
        "Nie zadzwonisz ani nie odbierzesz tutaj, dopóki nie zdecydujesz, czy kontynuować tę rozmowę bez szyfrowania.",
        "You cannot call or answer here until you decide whether to go on without encryption.",
        "Sie können hier weder anrufen noch antworten, bis Sie entscheiden, ob es ohne Verschlüsselung weitergeht."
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
        if let Some((_, close)) = self.refusal_layout() {
            out.push((Button::CloseNotice, close, web!("common.close")));
        }
    }
    /// `.dm-who`: the face, the name and what follows it, 12 px apart.
    fn who_width(&self, c: &Conversation) -> i32 {
        24 + 12 + name_face().width(&c.peer.display_name) as i32 + self.who_mark(c)
    }
    /// The room for what follows the name: the lock, or that it is a bot's.
    fn who_mark(&self, c: &Conversation) -> i32 {
        if c.bot().is_some() {
            12 + view::tag_width(bot::tag()) as i32
        } else if self.wears_lock(c) {
            LOCK
        } else {
            0
        }
    }
    /// Whether the lock stands beside the person's name, here and in the
    /// rail: the conversation is encrypted. During a call this device is in,
    /// the lock speaks for the call too, so it waits for the call's keys;
    /// web's follows the conversation's switch alone.
    pub(super) fn wears_lock(&self, c: &Conversation) -> bool {
        let plain = |v: &stellarr_client::voice::Controller| {
            v.direct() == Some(c.id.as_str()) && !v.encrypted()
        };
        encrypted(c) && !self.voice.as_ref().is_some_and(plain)
    }
    /// The call, the camera, the inbox's bell and the profile, as the pill
    /// bar offers them. The first two stay during another call, which a new
    /// one takes over from, and in a locked conversation, whose keys a call
    /// asks for first. A conversation whose call cannot be made keeps them
    /// too, faint, and pressing one says why, as `DmRoom` does for a blocked
    /// call. A bot is nobody to call.
    fn head_pills(&self) -> Vec<(Button, &'static str)> {
        let p = &self.social;
        let mut pills = Vec::new();
        let Some(c) = p.current() else { return pills };
        if self.call_blocked().is_some() {
            pills.push((Button::Refused("phone"), "phone"));
            pills.push((Button::Refused("camera"), "camera"));
        } else if self.voice.is_some() && c.bot().is_none() {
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
    /// does here first: it is not encrypted, and going on that way waits for
    /// their word.
    fn call_blocked(&self) -> Option<&'static str> {
        let p = &self.social;
        let c = p.current().filter(|c| c.bot().is_none())?;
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
        if !self.in_this_call() {
            self.call_open(wanted)
        }
    }
    fn call_open(&mut self, wanted: Option<Wanted>) {
        let p = &mut self.social;
        let Some(c) = p.current() else { return };
        if p.callable(c) {
            if let Some(v) = &mut self.voice {
                v.call(&c.id, &c.peer.display_name, &c.peer.id, encrypted(c));
                if wanted == Some(Wanted::Camera) {
                    v.toggle_camera()
                }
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
            // Nor does what stands here in the clear go on from a notice.
            if self.in_this_call()
                && let Some(v) = &mut self.voice
            {
                v.select(None)
            }
        }
    }
    /// Calls `id` again from the notice of a call that failed, as the web's
    /// join decides anew (webrtc.ts `decideEncryption`): with the protection
    /// the conversation has now and by the rules of its header's button, in
    /// the conversation itself where that has to ask or refuse.
    pub(crate) fn call_again(&mut self, id: &str) {
        let p = &self.social;
        let Some(c) = p.list.conversations.iter().find(|c| c.id == id) else {
            // Not listed any more: the core and the server decide.
            if let Some(v) = &mut self.voice {
                v.rejoin()
            }
            return self.open_call_view();
        };
        if self.answerable(c) {
            if let Some(v) = &mut self.voice {
                v.call(&c.id, &c.peer.display_name, &c.peer.id, encrypted(c));
            }
            return self.open_call_view();
        }
        // A card over the conversation is finished first.
        if p.open && p.security.is_some() {
            return;
        }
        let peer = c.peer.id.clone();
        if self.is_open(c) {
            self.call_open(Some(Wanted::Again));
        } else if self.go_to_conversation(id.into()) {
            self.social.friends.call = Some(peer);
            self.social.wanted = Some(Wanted::Again);
        }
    }
    /// The call that waited for the open conversation's keys, if one did.
    /// Theirs is joined only while it still rings.
    pub(super) fn call_waited(&mut self) {
        let p = &mut self.social;
        let (call, wanted) = (p.friends.call.take(), p.wanted.take());
        let theirs = wanted != Some(Wanted::Answer) || self.rings_here();
        let open = self.social.current().map(|c| &c.peer.id);
        if call.is_none() || call.as_ref() != open {
            return;
        }
        if wanted == Some(Wanted::Again) {
            self.call_open(wanted);
        } else if theirs {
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
    /// The refusal under the header, laid out, for `then`.
    fn refusal<T>(&self, then: impl FnOnce(&ErrorNotice, &Laid) -> T) -> Option<T> {
        let notice = ErrorNotice {
            title: web!("voiceError.titleEncryption"),
            message: self.call_refused()?,
            icon: "lock",
            actions: &[web!("common.close")],
        };
        // `.voice-problem-slot`.
        let (x, end) = self.head_span();
        let top = HEAD + if self.phone() { 10 } else { 12 };
        let laid = notice.laid(x, 100 * top, (end - x).max(0) as u32, self.screen());
        Some(then(&notice, &laid))
    }
    /// The refusal's card and its close button.
    pub(super) fn refusal_layout(&self) -> Option<(Rect, Rect)> {
        self.refusal(|_, laid| (laid.card, laid.actions[0]))
    }
    pub(super) fn draw_refusal(&self, s: &mut Surface) {
        let at = self.held(&Button::CloseNotice);
        let hands = Hands {
            hover: at.hot.then_some(0),
            press: at.down.then_some(0),
            focus: at.focus.then_some(0),
        };
        self.refusal(|notice, laid| {
            // A call's view goes on under it, so its own ground comes first.
            s.rounded(laid.card, 10, ROOM);
            notice.paint(s, laid, &self.appearance.tones, hands);
        });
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
    /// The camera pill: in this conversation's call it turns the camera on or
    /// off; otherwise it starts the call with the camera on.
    pub(super) fn camera_pill(&mut self) {
        if self.in_this_call() {
            self.media_action(Control::Camera);
            return;
        }
        self.call_here(Some(Wanted::Camera));
    }
    pub(super) fn draw_room_head(&self, s: &mut Surface) {
        let p = &self.social;
        let Some(c) = p.current().filter(|_| !self.header_gone()) else {
            return;
        };
        let (x, end) = self.room_span();
        s.border_end(Rect::new(x, HEAD - 1, (end - x).max(0) as u32, 1), LINE);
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
                    let bot = c.bot().is_some();
                    let presence = (!bot).then_some(u.presence.as_str());
                    self.person_face(s, at, &u.id, presence, ROOM);
                    let right = r.x + r.width as i32;
                    let left = r.x + 36;
                    let room = (right - left - self.who_mark(c)).max(0) as u32;
                    let face = name_face();
                    let name = crate::shell::ellipsize_face(&u.display_name, face, room);
                    let y = r.y + centred(16, r.height);
                    face.draw(s, left, y, &name, INK);
                    let long = face.width(&name);
                    if hover(b) {
                        // `text-underline-offset: 3px`.
                        s.fill(Rect::new(left, y + baseline(16) + 3, long, 1), INK);
                    }
                    let after = left + long as i32 + 12;
                    if bot {
                        view::draw_tag(s, after, r.y + 4, bot::tag());
                    } else if self.wears_lock(c) {
                        icon(s, "lock", after, r.y + 6, 14, DIM);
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
                    let ink = match b {
                        _ if refused => DIM,
                        _ if pressed => LILAC,
                        _ if hover(b) => INK,
                        _ => BODY,
                    };
                    let lit = (hover(b) || pressed) && !refused;
                    let (ground, ink) = turning(s, "dm.pill", *glyph, lit.then_some(OVER), ink);
                    s.rounded(*r, r.width / 2, ground);
                    if focus(b) {
                        self.focus_ring(s, *r, r.width / 2);
                    }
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
        s.border_start(Rect::new(topic_left, 15, 1, 21), rule);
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
            Button::Profile(_) if self.social.bot().is_some() => bot::about(),
            Button::Profile(_) if c.is_some() => web!("common.profile"),
            Button::HideProfile if self.social.bot().is_some() => web!("common.close"),
            Button::HideProfile => web!("dm.closeProfile"),
            _ => return None,
        })
    }
    /// `.topic`, what the person says of themselves; gone on a phone.
    pub(super) fn talk_topic(&self) -> Option<String> {
        let c = self.social.current().filter(|_| !self.phone())?;
        if c.bot().is_some() {
            return None;
        }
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
        // switch to offer; an encrypted one read only keeps its rows. One
        // with a bot is never encrypted.
        let offers = |c: &&Conversation| c.bot().is_none() && (!p.history || encrypted(c));
        let Some(c) = p.current().filter(offers) else {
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
            "requested" if asked => switch(
                Button::Run(Op::Prepare),
                tr_fmt!(
                    "{name} prosi o szyfrowanie. Włącz, żeby potwierdzić.",
                    "{name} asks to encrypt. Switch it on to confirm.",
                    "{name} möchte die Verschlüsselung aktivieren. Schalten Sie sie ein, um zuzustimmen."
                ),
                notices::WARN,
                false,
            ),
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
            || p.security.is_some() && !p.backup_input() && p.conversation.is_some() && p.writable()
    }
    /// Why the composer is not there: a word about what is under way, or the
    /// one button that helps.
    pub(super) fn composer_off(&self) -> Option<(String, Option<(Button, &'static str)>)> {
        let p = &self.social;
        let c = p.current()?;
        if p.writable() || p.history && !encrypted(c) || !self.talk_shown() {
            return None;
        }
        if c.bot().is_some() {
            let away = crate::chat_ops::given::unavailable(&c.peer.display_name);
            return Some((away, None));
        }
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
        // As web, one button again: encryption was on here before, and a
        // request that waits changes nothing about that.
        Some((
            String::new(),
            Some((Button::Disable, web!("e2ee.composer.allowPlaintext"))),
        ))
    }
    /// The lines of a note that is only a button, `width` wide: its label
    /// wraps when the window is narrow, as the web's button does, instead of
    /// losing its last words.
    pub(super) fn composer_off_lines(&self, width: u32) -> Vec<&'static str> {
        match self.composer_off() {
            Some((_, Some((_, t)))) => {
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
        let Some((text, _)) = self.composer_off() else {
            return 0;
        };
        let width = width.saturating_sub(2 * self.note_inset() as u32);
        let inside = if text.is_empty() {
            let more = (self.composer_off_lines(width).len() as i32 - 1).max(0);
            self.screen().button((32 + more * NOTE_LINE) as u32) as i32
        } else {
            21 * note_lines(&text, width).len() as i32
        };
        let under = if self.phone() { 12 } else { 20 };
        inside + 26 + under - 42 - field::FOOT
    }
    /// The note in place of the composer and its button's rectangle.
    pub(super) fn composer_off_layout(&self) -> Option<(Rect, Option<Rect>)> {
        let (_, action) = self.composer_off()?;
        let BoxArea {
            x, width, bottom, ..
        } = self.social_area();
        let under = if self.phone() { 12 } else { 20 };
        let height = self.composer_off_lift(width) + 42 + field::FOOT - under;
        let inset = self.note_inset();
        let (x, width) = (x + inset, width.saturating_sub(2 * inset as u32));
        let note = Rect::new(x, bottom + 15, width, height as u32);
        let button = action.map(|(_, t)| {
            // Beside the lock.
            let room = width as i32 - NOTE_TEXT - NOTE_PAD;
            let w = width_of(t).min(room).max(0) as u32;
            Rect::new(x + NOTE_TEXT, note.y + 13, w, note.height - 26)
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
        let mark = note.y + (note.height as i32 - 16) / 2;
        let glyph = self.social.bot().map_or("lock", |_| "bot");
        icon(s, glyph, note.x + NOTE_PAD, mark, 16, DIM);
        let lines = note_lines(&text, note.width);
        let top = note.y + (note.height as i32 - 21 * lines.len() as i32) / 2;
        for (i, line) in lines.iter().enumerate() {
            let y = LineBox::centred(13, top + 21 * i as i32, 21);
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
/// The note's words, if it is not a button.
fn note_lines(text: &str, width: u32) -> Vec<String> {
    if text.is_empty() {
        return vec![];
    }
    let room = (width as i32 - NOTE_TEXT - NOTE_PAD).max(40);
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
