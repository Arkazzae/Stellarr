//! What a conversation's history shows besides messages, as `DmNotice` and
//! the intro of `DmChat` do on web: the beginning of the conversation, a line
//! for each change of the encryption switch or of someone's keys, the other
//! person's request as a card with its answers, and messages this device
//! cannot read, counted in one block.
//!
//! Each stands in the transcript as a row of its own (`talk.rs`), as tall as
//! [`Panel::stands`] says, and is laid out and painted here.
use super::person::half_lines;
use super::*;
use crate::controls::{Look, Place};
use stellarr_client::chat_ops::agenda::clock::{Timestamp, profile_date, stamp};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, LineBox, baseline, centred_in};

/// Where a line's words start, as a message's do beside its 40 px face.
const TEXT: i32 = 52;
pub(super) const WARN: Color = rgb(255, 195, 86);
/// The widest a request card grows, as `.dm-req` on web.
const CARD: i32 = 600;
/// The intro's `@handle`, 14 px on 1.6, over the 22 px it is given here, in
/// 1/64 px.
const HANDLE_REST: i32 = 25;
/// Messages of one person within this many seconds stand under one name.
const BLOCK: i64 = 5 * 60;

/// What an entry of the history stands as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stands {
    Message,
    /// A notice this tall, the room over and under it included.
    Notice(Tall),
    /// It is counted by the notice before it.
    Nothing,
}
/// The strip of the transcript a notice stands in.
#[derive(Clone, Copy)]
pub(super) struct Strip {
    pub x: i32,
    pub width: i32,
    /// How far a notice keeps from both sides.
    pub inset: i32,
    /// Beside the conversation's call, where the intro stands closer.
    pub beside: bool,
    /// How tall a notice's button is.
    pub button: u32,
}
impl Strip {
    fn span(self, note: &Note) -> (i32, u32) {
        let by = match note {
            Note::Intro if self.beside => 16,
            _ => self.inset,
        };
        (self.x + by, (self.width - 2 * by).max(0) as u32)
    }
}

/// Whether `message` is the first of its local day. `day` keeps the day of
/// the entry before.
pub(super) fn new_day(day: &mut String, message: &Message) -> bool {
    let local = stamp(&message.created_at);
    let Some(date) = local.get(..10).filter(|date| *date != day) else {
        return false;
    };
    day.replace_range(.., date);
    true
}
/// `message` goes on the block `before` stands in, as `buildTranscript` on
/// web joins them.
pub(super) fn same_block(before: &Message, message: &Message) -> bool {
    let at = |m: &Message| m.created_at.parse::<Timestamp>().ok();
    before.author.id == message.author.id
        && at(before)
            .zip(at(message))
            .is_some_and(|(a, b)| (b.as_second() - a.as_second()).abs() <= BLOCK)
}

/// One entry of the history that is not a message.
enum Note {
    Intro,
    Line {
        glyph: &'static str,
        tone: Color,
        text: String,
        action: Option<(Button, &'static str)>,
    },
    Card {
        title: String,
    },
    Sealed {
        count: usize,
        why: Why,
    },
}
/// Why a message stays sealed, as `reason` of the web's notice.
#[derive(Clone, PartialEq)]
enum Why {
    /// The recovery code opens it: the button that asks for one.
    Locked(Button),
    /// It would, but the backup is gone.
    NoBackup,
    /// This device has not got the key and will not get it.
    Lost,
}

/// What `n` lines of 19.5 px lack to the pixels of [half_lines], in 1/64 px.
fn half_rest(n: usize) -> i32 {
    -32 * (n % 2) as i32
}
/// A border of 3 px strokes 2 px apart, as Chrome dashes a thin one.
fn dashed(s: &mut Surface, r: Rect, radius: i32, color: Color) {
    let (right, bottom) = (r.x + r.width as i32, r.y + r.height as i32);
    let side = radius as u32;
    for (x, y) in [
        (r.x, r.y),
        (right - radius, r.y),
        (r.x, bottom - radius),
        (right - radius, bottom - radius),
    ] {
        s.with_clip(Rect::new(x, y, side, side), |s| s.border(r, side, 1, color));
    }
    let strokes = |from: i32, to: i32| {
        (from + 2..to)
            .step_by(5)
            .map(move |at| (at, (to - at).min(3) as u32))
    };
    for (x, len) in strokes(r.x + radius, right - radius) {
        s.border_start(Rect::new(x, r.y, len, 1), color);
        s.border_end(Rect::new(x, bottom - 1, len, 1), color);
    }
    for (y, len) in strokes(r.y + radius, bottom - radius) {
        s.border_start(Rect::new(r.x, y, 1, len), color);
        s.border_end(Rect::new(right - 1, y, 1, len), color);
    }
}
/// The kind of a system line, as the server names it.
pub(super) fn kind(message: &Message) -> Option<&str> {
    message.system.as_ref()?.get("kind")?.as_str()
}
/// A message this device holds but cannot read.
fn sealed(message: &Message) -> bool {
    message.encrypted.is_some() && !message.decrypted
}
/// The count of a sealed block, as `e2ee.sealed.*`.
fn sealed_heading(count: usize) -> String {
    match form(count) {
        0 => tr_fmt!(
            "{count} zaszyfrowana wiadomość",
            "{count} encrypted message",
            "{count} verschlüsselte Nachricht"
        ),
        1 => tr_fmt!(
            "{count} zaszyfrowane wiadomości",
            "{count} encrypted messages",
            "{count} verschlüsselte Nachrichten"
        ),
        _ => tr_fmt!(
            "{count} zaszyfrowanych wiadomości",
            "{count} encrypted messages",
            "{count} verschlüsselte Nachrichten"
        ),
    }
}
/// Why the block is closed: the PIN opens it, or nothing here does.
fn sealed_detail(why: &Why) -> &'static str {
    match why {
        Why::Locked(_) => web!("e2ee.sealed.pin"),
        Why::NoBackup => web!("e2ee.sealed.noBackup"),
        Why::Lost => web!("e2ee.sealed.lost"),
    }
}
/// Polish counts in three forms, English and German in two.
fn form(count: usize) -> usize {
    let polish = matches!(language::current(), language::Locale::Pl);
    match count {
        1 => 0,
        n if polish && (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) => 1,
        _ => 2,
    }
}

impl Panel {
    /// The request line still waiting for an answer and the switch-off
    /// lines that answered a request, read in order as `encryptionLineFacts`
    /// does on web.
    fn request_facts(&self) -> (Option<&str>, Vec<&str>) {
        let Some((_, page)) = &self.conversation else {
            return (None, vec![]);
        };
        let mut declined = vec![];
        let mut last: Option<&Message> = None;
        let mut open = false;
        for message in &page.messages {
            match kind(message) {
                Some("encryption_requested") => {
                    last = Some(message);
                    open = true;
                }
                Some("encryption_disabled") => {
                    if open {
                        declined.push(message.id.as_str());
                    }
                    open = false;
                }
                Some("encryption_enabled" | "encryption_request_cancelled") => open = false,
                _ => {}
            }
        }
        let live = self
            .current()
            .and_then(|c| c.encryption.as_ref())
            .and_then(|e| {
                let last = last.filter(|_| open && e.state == "requested")?;
                (e.requested_by_id.as_deref() == Some(last.author.id.as_str()))
                    .then_some(last.id.as_str())
            });
        (live, declined)
    }
    /// The notice for message `i`, `Some(None)` for a sealed message counted
    /// by the one before it, `None` for an ordinary message.
    fn note(&self, page: &Page, i: usize) -> Option<Option<Note>> {
        let c = self.current()?;
        let message = page.messages.get(i)?;
        if sealed(message) {
            if i > 0 && sealed(&page.messages[i - 1]) {
                return Some(None);
            }
            let count = page.messages[i..].iter().take_while(|m| sealed(m)).count();
            // What the unlocked key cannot open stays closed. Without
            // encryption now, what was sent under it opens to read only.
            let why = if self.unlocked || self.history {
                Why::Lost
            } else if self.gone {
                Why::NoBackup
            } else if self.code() {
                Why::Locked(Button::Unlock)
            } else {
                Why::Locked(Button::History)
            };
            return Some(Some(Note::Sealed { count, why }));
        }
        let kind = kind(message)?;
        let own = message.author.id != c.peer.id;
        let actor = message.author.display_name.as_str();
        let peer = c.peer.display_name.as_str();
        let (live, declined) = self.request_facts();
        let live = live == Some(message.id.as_str());
        let on = c.encryption.as_ref().is_some_and(|e| e.state == "on");
        if kind == "encryption_requested"
            && live
            && !own
            && !self.friends.dismissed.contains(&message.id)
        {
            return Some(Some(Note::Card {
                title: tr_fmt!(
                    "{actor} chce szyfrować tę rozmowę end-to-end",
                    "{actor} wants to encrypt this conversation end to end",
                    "{actor} möchte dieses Gespräch Ende-zu-Ende verschlüsseln"
                ),
            }));
        }
        let (glyph, tone) = match kind {
            "encryption_enabled" => ("lock", MINT),
            "encryption_disabled" => ("unlock", DIM),
            "device_added" => ("mobile", DIM),
            "keys_reset" => ("key", WARN),
            _ => ("lock", DIM),
        };
        let about = lines::About {
            actor,
            peer,
            own,
            live,
        };
        // A request that was declined ends with the encryption's switch off.
        let refused = kind == "encryption_disabled" && declined.contains(&message.id.as_str());
        let text = match (refused, own) {
            (true, true) => web!("e2ee.line.declinedSelf").into(),
            (true, false) => tr_fmt!(
                "{actor}: prośba o szyfrowanie odrzucona",
                "{actor}: encryption request declined",
                "{actor}: Verschlüsselungsanfrage abgelehnt"
            ),
            _ => lines::line_text(kind, &about).unwrap_or_else(|| {
                tr!(
                    "Zmiana zabezpieczeń rozmowy",
                    "Chat security changed",
                    "Chat-Sicherheit geändert"
                )
                .into()
            }),
        };
        let action = match kind {
            "encryption_requested" if live && own => {
                Some((Button::Disable, web!("e2ee.line.cancelRequest")))
            }
            "encryption_requested" if live => {
                Some((Button::Run(Op::Prepare), web!("e2ee.line.confirm")))
            }
            "keys_reset" if on => self
                .compare_button(c)
                .map(|b| (b, web!("e2ee.line.compare"))),
            _ => None,
        };
        Some(Some(Note::Line {
            glyph,
            tone,
            text,
            action,
        }))
    }
    /// The safety code's button: computed when the conversation is open on
    /// this device, checked against the peer first while it is locked.
    pub(super) fn compare_button(&self, c: &Conversation) -> Option<Button> {
        if self.can_call(c) {
            Some(Button::Run(Op::Safety(c.id.clone())))
        } else if self.code() {
            Some(Button::Run(Op::Review(
                c.id.clone(),
                c.peer.id.clone(),
                None,
            )))
        } else {
            None
        }
    }
    /// The intro's sentence and its one action.
    fn intro(&self) -> Option<(String, Option<(Button, &'static str)>)> {
        let c = self.current()?;
        if let Some(bot) = c.bot() {
            return Some((bot::intro(bot), None));
        }
        let on = c.encryption.as_ref().filter(|e| e.state == "on");
        // A date the clock cannot read is shown as sent rather than calling
        // an encrypted conversation plain.
        let since = on
            .and_then(|e| e.enabled_at.as_deref())
            .map(|at| profile_date(at).unwrap_or_else(|| at.to_owned()));
        let text = match since {
            Some(date) => tr_fmt!(
                "To początek Waszej rozmowy. Od {date} jest szyfrowana end-to-end; wcześniejsze wiadomości są zapisane na serwerze bez szyfrowania.",
                "This is the beginning of your conversation. Since {date} it is end-to-end encrypted; earlier messages are stored on the server without encryption.",
                "Hier beginnt Ihr Gespräch. Seit {date} ist es Ende-zu-Ende-verschlüsselt. Frühere Nachrichten liegen unverschlüsselt auf dem Server."
            ),
            None => web!("dm.intro").into(),
        };
        let off = c.encryption.as_ref().is_none_or(|e| e.state == "off");
        let action =
            (off && !self.history).then_some((Button::Run(Op::Prepare), web!("e2ee.intro.enable")));
        Some((text, action))
    }
    /// What entry `i` of the page stands as in `strip`; none is the intro.
    pub(super) fn stands(&self, page: &Page, i: Option<usize>, strip: Strip) -> Stands {
        let note = match i {
            None => Note::Intro,
            Some(i) => match self.note(page, i) {
                None => return Stands::Message,
                Some(None) => return Stands::Nothing,
                Some(Some(note)) => note,
            },
        };
        Stands::Notice(self.note_block(&note, strip, 0, None).0)
    }
    /// The notice standing for the message `id`; the empty one is the intro.
    fn note_at(&self, id: &str) -> Option<Note> {
        let (_, page) = self.conversation.as_ref()?;
        if id.is_empty() {
            return Some(Note::Intro);
        }
        let i = page.messages.iter().position(|m| m.id == id)?;
        self.note(page, i)?
    }
    /// Lays out one notice from `y` down in `strip`: its height with the
    /// room over and under it, and its buttons. With a surface it paints
    /// too, so the layout is written once.
    fn note_block(
        &self,
        note: &Note,
        strip: Strip,
        y: i32,
        mut paint: Option<(&ChatScene, &mut Surface)>,
    ) -> (Tall, Vec<(Button, Rect, &'static str)>) {
        let tall = |whole: i32, rest: i32| Tall::px(whole.max(0) as u32).grown_parts(rest);
        let mut buttons = vec![];
        let (x, w) = strip.span(note);
        let w = w as i32;
        let high = strip.button as i32;
        match note {
            Note::Intro => {
                let Some(c) = self.current() else {
                    return (Tall::default(), buttons);
                };
                let Some((text, action)) = self.intro() else {
                    return (Tall::default(), buttons);
                };
                let name = Face::new(20, 600);
                let (over, under) = if strip.beside { (20, 16) } else { (24, 20) };
                let mut at = y + over;
                if let Some((scene, s)) = paint.as_mut() {
                    view::avatar(scene, s, x, at, 64, &c.peer.id, None);
                }
                at += 64 + 12 + 2;
                for line in name.wrap(&c.peer.display_name, w.max(40) as u32) {
                    if let Some((_, s)) = paint.as_mut() {
                        name.draw(s, x, LineBox::centred_in(20, 2800, at, 28), line, INK);
                    }
                    at += 28;
                }
                at += 2;
                if let Some((_, s)) = paint.as_mut() {
                    let handle = format!("@{}", c.handle());
                    label(s, x, LineBox::centred(14, at, 22), x + w, &handle, 14, DIM);
                }
                at += 22 + 2 + 8;
                // `--measure`: 72 of the digit nought.
                let measure = width(&"0".repeat(72), 14).min(w.max(40) as u32);
                for line in wrap(&text, 14, measure) {
                    if let Some((_, s)) = paint.as_mut() {
                        draw(s, x, LineBox::centred_in(14, 2100, at, 21), line, 14, BODY);
                    }
                    at += 21;
                }
                if let Some((b, t)) = action {
                    at += 2 + 16;
                    let face = small(Look::Plain, t).icon("lock", 15);
                    let r = Rect::new(x, at, Place::Room.width(&face), strip.button);
                    if let Some((scene, s)) = paint.as_mut() {
                        let kit = scene.kit(Place::Room, ROOM);
                        kit.button(s, r, &face, scene.held(&b));
                    }
                    buttons.push((b, r, t));
                    at += high;
                }
                (tall(at + under - y, HANDLE_REST), buttons)
            }
            Note::Line {
                glyph,
                tone,
                text,
                action,
            } => {
                // `.dm-sys`: the words, and the action where they end.
                let room = (w - TEXT).max(40);
                let lines: Vec<&str> = wrap(text, 13, room as u32).collect();
                let act = Face::new(13, 500);
                let last = lines.last().map_or(0, |line| width(line, 13)) as i32;
                let (mut n, mut after) = (lines.len(), last + width(" ", 13) as i32);
                if let Some((_, t)) = action
                    && after + act.width(t) as i32 > room
                {
                    n += 1;
                    after = 0;
                }
                let height = half_lines(n);
                let top = y + 16;
                if let Some((scene, s)) = paint.as_mut() {
                    let tone = scene.said(*tone);
                    icon(s, glyph, x + 12, top + (height - 16) / 2, 16, tone);
                    for (i, line) in lines.iter().enumerate() {
                        let y = LineBox::centred_in(13, 1950, top + half_lines(i), 20);
                        draw(s, x + TEXT, y, line, 13, BODY);
                    }
                }
                if let Some((b, t)) = action {
                    let wide = act.width(t);
                    let r = Rect::new(x + TEXT + after, top + half_lines(n - 1), wide, 20);
                    if let Some((scene, s)) = paint.as_mut() {
                        // Pressed already: the answer is on the way.
                        let alpha = if self.pending { 153 } else { 255 };
                        let ink = Color::rgba(LILAC.r, LILAC.g, LILAC.b, alpha);
                        let end = x + w;
                        let line = r.y + centred_in(13, 1950, 20);
                        view::label_face(s, r.x, line, end, t, act, ink);
                        if scene.held(b).hot && !self.pending {
                            let under = line + baseline(13) + 3;
                            s.fill(Rect::new(r.x, under, wide, 1), ink);
                        }
                        if scene.held(b).focus {
                            scene.focus_ring(s, r, 4);
                        }
                    }
                    buttons.push((b.clone(), r, *t));
                }
                (tall(16 + height + 16, half_rest(n)), buttons)
            }
            Note::Card { title } => {
                // `.dm-req`: the border, 16 px, the lock and 12 px more.
                let card_w = w.min(CARD);
                let inner = (card_w - 17 - 30 - 17).max(40);
                let name = Face::new(14, 600);
                let titles: Vec<&str> = name.wrap(title, inner as u32).collect();
                let body: Vec<&str> = wrap(web!("e2ee.card.body"), 13, inner as u32).collect();
                let confirm = web!("e2ee.card.confirm");
                let later = web!("e2ee.card.later");
                let wide = |t| Place::Room.width(&small(Look::Plain, t)) as i32;
                // Side by side while they fit.
                let beside = wide(confirm) + 8 + wide(later) <= inner;
                let acts = if beside { high } else { 2 * high + 8 };
                let words = 20 * titles.len() as i32 + 4 + half_lines(body.len());
                let height = 17 + words + 12 + acts + 17;
                let top = y + 16;
                let card = Rect::new(x, top, card_w as u32, height as u32);
                let tx = x + 17 + 30;
                let mut at = top + 17;
                if let Some((_, s)) = paint.as_mut() {
                    s.rounded(card, 14, PANEL);
                    s.border(card, 14, 1, LINE);
                    icon(s, "lock", x + 17, at + 2, 18, BODY);
                    for (i, line) in titles.iter().enumerate() {
                        let y = LineBox::centred_in(14, 2000, at + 20 * i as i32, 20);
                        name.draw(s, tx, y, line, INK);
                    }
                    let from = at + 20 * titles.len() as i32 + 4;
                    for (i, line) in body.iter().enumerate() {
                        let y = LineBox::centred_in(13, 1950, from + half_lines(i), 20);
                        draw(s, tx, y, line, 13, BODY);
                    }
                }
                at += words + 12;
                let place = |x, y, w: i32| Rect::new(x, y, w as u32, strip.button);
                let yes = place(tx, at, wide(confirm));
                let no = if beside {
                    place(yes.x + wide(confirm) + 8, at, wide(later))
                } else {
                    place(tx, at + high + 8, wide(later).min(inner))
                };
                let id = self.live_request().unwrap_or_default();
                let answers = [
                    (Button::Run(Op::Prepare), yes, confirm, Look::Primary),
                    (Button::Later(id), no, later, Look::Plain),
                ];
                for (b, r, t, look) in answers {
                    if let Some((scene, s)) = paint.as_mut() {
                        let mut at = scene.held(&b);
                        // The web's answer waits; "not now" does not.
                        at.off = self.pending && look == Look::Primary;
                        let kit = scene.kit(Place::Room, PANEL);
                        kit.button(s, r, &small(look, t), at);
                    }
                    buttons.push((b, r, t));
                }
                (tall(16 + height + 8, half_rest(body.len())), buttons)
            }
            Note::Sealed { count, why } => {
                let heading = sealed_heading(*count);
                let detail = sealed_detail(why);
                let open = match why {
                    Why::Locked(b) => Some(b),
                    _ => None,
                };
                let unlock = web!("e2ee.sealed.enterPin");
                let face = small(Look::Plain, unlock);
                let button_w = open.map_or(0, |_| Place::Room.width(&face) as i32);
                let taken = open.map_or(0, |_| button_w + 12);
                let inner = (w - 17 - 30 - 17 - taken).max(40) as u32;
                let name = Face::new(14, 500);
                let heads: Vec<&str> = name.wrap(&heading, inner).collect();
                let lines: Vec<&str> = wrap(detail, 13, inner).collect();
                // 1.45 of 14 px and of 13.
                let part = |n: usize, hundredths: i32| (hundredths * n as i32 + 50) / 100;
                let words = part(heads.len(), 2030) + part(lines.len(), 1885);
                let height = 13 + words.max(open.map_or(0, |_| high)) + 13;
                let top = y + 8;
                let block = Rect::new(x, top, w as u32, height as u32);
                let tx = x + 17 + 30;
                if let Some((scene, s)) = paint.as_mut() {
                    dashed(s, block, 10, scene.appearance.tones.line_strong);
                    icon(s, "lock", x + 17, top + (height - 18) / 2, 18, DIM);
                    let mut at = top + (height - words) / 2;
                    for (i, line) in heads.iter().enumerate() {
                        let y = LineBox::centred_in(14, 2030, at + part(i, 2030), 20);
                        name.draw(s, tx, y, line, INK);
                    }
                    at += part(heads.len(), 2030);
                    for (i, line) in lines.iter().enumerate() {
                        let y = LineBox::centred_in(13, 1885, at + part(i, 1885), 19);
                        draw(s, tx, y, line, 13, BODY);
                    }
                }
                if let Some(b) = open {
                    let left = x + w - 17 - button_w;
                    let y = top + (height - high) / 2;
                    let r = Rect::new(left, y, button_w as u32, strip.button);
                    if let Some((scene, s)) = paint.as_mut() {
                        let kit = scene.kit(Place::Room, ROOM);
                        kit.button(s, r, &face, scene.held(b));
                    }
                    buttons.push((b.clone(), r, unlock));
                }
                // The same in 1/64 px, each line cut to them.
                let words = 1299 * heads.len() as u32 + 1206 * lines.len() as u32;
                let inside = Tall::parts(words).max(Tall::px(open.map_or(0, |_| strip.button)));
                (inside + Tall::px(2 * (8 + 13)), buttons)
            }
        }
    }
    /// The live request's line id, for "not now".
    fn live_request(&self) -> Option<String> {
        self.request_facts().0.map(str::to_owned)
    }
}

impl Panel {
    /// What the notice for `id` says, in the order it is drawn; its
    /// buttons are read among the conversation's controls.
    pub(super) fn note_words(&self, id: &str) -> Option<String> {
        Some(match self.note_at(id)? {
            Note::Intro => {
                let c = self.current()?;
                let (text, _) = self.intro()?;
                format!("{}\n@{}\n{text}", c.peer.display_name, c.handle())
            }
            Note::Line { text, .. } => text,
            Note::Card { title } => format!("{title}\n{}", web!("e2ee.card.body")),
            Note::Sealed { count, why } => {
                format!("{}\n{}", sealed_heading(count), sealed_detail(&why))
            }
        })
    }
}

/// `size="sm"`.
fn small(look: Look, label: &str) -> controls::Button<'_> {
    controls::Button::new(look, label).small()
}

impl ChatScene {
    /// Paints the notice that row `i` of the conversation is.
    pub(crate) fn paint_talk_notice(&self, s: &mut Surface, i: usize) {
        if let Some((id, strip, y)) = self.notice_place(i)
            && let Some(note) = self.social.note_at(id)
        {
            (self.social).note_block(&note, strip, y, Some((self, s)));
        }
    }
    /// What the notice that row `i` is says.
    pub(crate) fn notice_words(&self, i: usize) -> Option<String> {
        self.social.note_words(self.notice_place(i)?.0)
    }
    /// The buttons of the notice that row `i` is.
    pub(super) fn notice_controls(&self, i: usize) -> Vec<(Button, Rect, &'static str)> {
        self.notice_place(i)
            .and_then(|(id, strip, y)| {
                let note = self.social.note_at(id)?;
                Some(self.social.note_block(&note, strip, y, None).1)
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::social::tests::{chat, click, page, person, row_of};
    use stellarr_client::social::{Encryption, State};

    fn line(id: &str, kind: &str, actor: &str) -> Message {
        Message {
            id: id.into(),
            channel_id: "dm".into(),
            author: person(actor),
            content: String::new(),
            created_at: "2026-12-19T18:00:00Z".into(),
            encrypted: None,
            system: Some([("kind", kind), ("actorId", actor)].into_iter().collect()),
            attachments: vec![],
            decrypted: false,
        }
    }
    fn text(id: &str, actor: &str) -> Message {
        Message {
            content: "Cześć".into(),
            system: None,
            ..line(id, "", actor)
        }
    }
    fn room(state: &str, by: Option<&str>, messages: Vec<Message>, more: bool) -> ChatScene {
        let mut list = State {
            conversations: crate::social::tests::state().conversations,
            ..Default::default()
        };
        list.conversations[0].encryption = Some(Encryption {
            state: state.into(),
            requested_by_id: by.map(Into::into),
            enabled_at: (state == "on").then(|| "2026-12-01T10:00:00Z".into()),
            current_epoch_id: (state == "on").then(|| "epoch".into()),
        });
        let mut scene = chat();
        scene.resize(1280, 720);
        scene.voice = Some(stellarr_client::voice::fixture());
        scene.open_social();
        scene.take_action();
        let page = Page {
            messages,
            next_cursor: more.then(|| "older".into()),
        };
        scene.social_result(View::Conversation(list, "dm".into(), page));
        scene
    }
    fn scene_encryption(state: &str, by: Option<&str>) -> Encryption {
        Encryption {
            state: state.into(),
            requested_by_id: by.map(Into::into),
            enabled_at: None,
            current_epoch_id: None,
        }
    }
    fn note(scene: &ChatScene, i: usize) -> Option<Note> {
        let p = &scene.social;
        p.note(&p.conversation.as_ref().unwrap().1, i)?
    }
    fn said(scene: &ChatScene, i: usize) -> (String, Option<Button>) {
        match note(scene, i) {
            Some(Note::Line { text, action, .. }) => (text, action.map(|a| a.0)),
            _ => panic!("a line"),
        }
    }
    /// The rows on screen.
    fn rows(scene: &ChatScene) -> &[Row] {
        scene.private_front().unwrap().messages
    }
    fn press(scene: &mut ChatScene, b: Button) {
        let r = scene
            .social_buttons()
            .into_iter()
            .find(|(c, ..)| *c == b)
            .expect("on screen")
            .1;
        click(scene, r);
    }
    fn paint(scene: &ChatScene) {
        let mut s = Surface::new(scene.geometry.w, scene.geometry.h);
        scene.draw(&mut s);
    }

    #[test]
    fn the_other_persons_request_is_a_card_until_answered_or_put_off() {
        let history = vec![text("1", "maja"), line("2", "encryption_requested", "maja")];
        let mut scene = room("requested", Some("maja"), history, false);
        assert!(
            matches!(note(&scene, 1), Some(Note::Card { title }) if title.contains("Maja Nowak"))
        );
        // The card paints its own confirm button in the brand colour; the
        // room's generic buttons leave it alone.
        let yes = scene
            .social_buttons()
            .into_iter()
            .find(|(b, ..)| *b == Button::Run(Op::Prepare))
            .unwrap()
            .1;
        let mut s = Surface::new(1280, 720);
        scene.draw(&mut s);
        let at = ((yes.y + yes.height as i32 / 2) as usize * 1280 + yes.x as usize + 3) * 4;
        assert_eq!(s.pixels()[at..at + 3], [111, 101, 209]);
        press(&mut scene, Button::Run(Op::Prepare));
        assert_eq!(scene.take_action(), Some(Action::Social(Op::Prepare)));
        scene.social_result(View::Error("x"));
        press(&mut scene, Button::Later("2".into()));
        assert!(scene.take_action().is_none());
        let (words, action) = said(&scene, 1);
        assert!(words.starts_with("Maja Nowak chce"));
        assert!(action == Some(Button::Run(Op::Prepare)));
        // Once the request is answered the line speaks of the past.
        let history = vec![
            line("2", "encryption_requested", "maja"),
            line("3", "encryption_disabled", "leon"),
        ];
        let answered = room("off", None, history, false);
        assert!(said(&answered, 0) == ("Maja Nowak: prośba o szyfrowanie end-to-end".into(), None));
        assert_eq!(said(&answered, 1).0, web!("e2ee.line.declinedSelf"));
    }

    #[test]
    fn an_own_request_is_withdrawn_at_once() {
        let history = vec![line("1", "encryption_requested", "leon")];
        let mut scene = room("requested", Some("leon"), history, false);
        let (words, action) = said(&scene, 0);
        assert!(words.contains("gdy Maja Nowak ją potwierdzi"));
        assert!(action == Some(Button::Disable));
        paint(&scene);
        press(&mut scene, Button::Disable);
        assert!(scene.social.friends.ask.is_none());
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::Disable(id, peer, Some(e))))
                if id == "dm" && peer == "maja" && e.state == "requested"
        ));
    }

    #[test]
    fn new_keys_offer_the_code_while_encryption_is_on() {
        let history = vec![
            line("1", "encryption_enabled", "maja"),
            line("2", "keys_reset", "maja"),
            line("3", "device_added", "leon"),
        ];
        let mut scene = room("on", None, history, false);
        assert_eq!(said(&scene, 0).0, web!("e2ee.line.enabled"));
        let (words, action) = said(&scene, 1);
        assert!(words.contains("Maja Nowak ma nowe klucze"));
        assert!(action == Some(Button::Run(Op::Review("dm".into(), "maja".into(), None))));
        assert!(said(&scene, 2) == (web!("e2ee.line.deviceSelf").into(), None));
        scene.social_result(View::Unlocked("dm".into(), scene_page(&scene)));
        assert!(said(&scene, 1).1 == Some(Button::Run(Op::Safety("dm".into()))));
        paint(&scene);
        press(&mut scene, Button::Run(Op::Safety("dm".into())));
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Safety("dm".into())))
        );
    }
    fn scene_page(scene: &ChatScene) -> Page {
        let page = &scene.social.conversation.as_ref().unwrap().1;
        Page {
            messages: page
                .messages
                .iter()
                .map(|m| line(&m.id, kind(m).unwrap_or_default(), &m.author.id))
                .collect(),
            next_cursor: None,
        }
    }

    #[test]
    fn a_notice_makes_room_for_a_fingers_button() {
        let asked = vec![line("1", "encryption_requested", "maja")];
        for (mut scene, i, b) in [
            (
                room("off", None, vec![], false),
                0,
                Button::Run(Op::Prepare),
            ),
            (
                room("requested", Some("maja"), asked, false),
                1,
                Button::Run(Op::Prepare),
            ),
            (
                room("on", None, page(false).messages, false),
                1,
                Button::Unlock,
            ),
        ] {
            let tall = |scene: &ChatScene| rows(scene)[i].notice().unwrap().in_parts();
            let button = |scene: &ChatScene| {
                let mut list = scene.notice_controls(i).into_iter();
                list.find(|(c, ..)| *c == b).unwrap().1
            };
            let before = (tall(&scene), button(&scene).height);
            scene.pointer_coarse(true);
            assert_eq!((before.1, button(&scene).height), (32, 44));
            assert!(tall(&scene) > before.0);
            let (_, strip, y) = scene.notice_place(i).unwrap();
            let end = y + tall(&scene) as i32 / 64;
            let r = button(&scene);
            assert!(r.y > y && r.y + 44 < end && r.x + r.width as i32 <= strip.x + strip.width);
            paint(&scene);
        }
    }

    #[test]
    fn unreadable_messages_are_counted_in_one_block() {
        let mut scene = room("on", None, page(false).messages, false);
        assert!(matches!(
            note(&scene, 0),
            Some(Note::Sealed {
                count: 6,
                why: Why::Locked(Button::Unlock)
            })
        ));
        for i in 1..6 {
            assert!(note(&scene, i).is_none(), "counted by the first");
        }
        // The intro and the block, which nobody signs.
        assert_eq!(rows(&scene).len(), 2);
        assert!(rows(&scene).iter().all(|r| r.notice().is_some()));
        assert!((0..2).all(|i| scene.private_front().unwrap().author(i).is_none()));
        paint(&scene);
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        assert!(note(&scene, 0).is_none());
        // Without encryption now, what was sent under it still opens.
        let mut plain = room("off", None, page(false).messages, false);
        press(&mut plain, Button::History);
        assert!(matches!(plain.social.security, Some(Security::History)));
        // Without a backup no code opens anything, so none is asked for.
        plain.social_result(View::BackupState(stellarr_client::encryption::Backup {
            legacy: false,
            remaining: None,
        }));
        let Some(Note::Sealed { why, .. }) = note(&plain, 0) else {
            panic!()
        };
        assert!(why == Why::NoBackup);
        for (n, words) in [
            (1, "1 zaszyfrowana"),
            (3, "3 zaszyfrowane"),
            (5, "5 zaszyfrowanych"),
            (22, "22 zaszyfrowane"),
        ] {
            let mut messages = page(false).messages;
            messages.truncate(n.min(6));
            while messages.len() < n {
                let mut m = page(false).messages.remove(0);
                m.id = format!("x{}", messages.len());
                messages.push(m);
            }
            let scene = room("on", None, messages, false);
            assert_eq!(rows(&scene).len(), 2);
            let Some(Note::Sealed { count, .. }) = note(&scene, 0) else {
                panic!()
            };
            assert_eq!(count, n);
            assert!(sealed_heading(count).starts_with(words));
            paint(&scene);
        }
    }

    #[test]
    fn the_intro_opens_a_full_history_and_offers_encryption_in_a_plain_chat() {
        let mut scene = room("off", None, vec![text("1", "maja")], false);
        assert_eq!(row_of(&scene, ""), 0, "the intro's row");
        // Its line of 22.4 px leaves every message under it between two.
        let intro = rows(&scene)[0].notice().unwrap();
        assert_eq!(intro.in_parts() % 64, 25);
        paint(&scene);
        press(&mut scene, Button::Run(Op::Prepare));
        assert_eq!(scene.take_action(), Some(Action::Social(Op::Prepare)));
        // With the keys there the request goes at once; theirs is confirmed.
        scene.social_result(View::Prepared(None));
        assert!(scene.social.security.is_none());
        let sent = |confirm| Some(Action::Social(Op::Enable("dm".into(), confirm)));
        assert_eq!(scene.take_action(), sent(false));
        scene.social_result(View::Error("x"));
        assert!(scene.social.switching == Some(Switching::Failed));
        let asked = vec![line("1", "encryption_requested", "maja")];
        let mut asked = room("requested", Some("maja"), asked, false);
        press(&mut asked, Button::Run(Op::Prepare));
        asked.take_action();
        asked.social_result(View::Prepared(None));
        assert_eq!(asked.take_action(), sent(true));
        // What the press was for has changed meanwhile: nothing is sent.
        let mut late = room("off", None, vec![], false);
        press(&mut late, Button::Run(Op::Prepare));
        late.take_action();
        let on = scene_encryption("requested", Some("maja"));
        late.social_result(View::Switched("dm".into(), on));
        late.take_action();
        late.social_result(View::Prepared(None));
        assert!(late.take_action().is_none());
        let older = room("off", None, vec![text("1", "maja")], true);
        assert_eq!(row_of(&older, "1"), 0, "older pages first");
        let on = room("on", None, vec![], false);
        let (words, action) = on.social.intro().unwrap();
        assert!(words.contains("jest szyfrowana end-to-end") && action.is_none());
    }

    #[test]
    fn days_and_blocks_part_the_messages_as_on_web() {
        let at = |id: &str, actor: &str, time: &str| Message {
            created_at: time.into(),
            ..text(id, actor)
        };
        let history = vec![
            at("1", "maja", "2026-03-02T11:00:00Z"),
            at("2", "maja", "2026-03-02T11:05:00Z"),
            at("3", "maja", "2026-03-02T11:10:01Z"),
            at("4", "leon", "2026-03-02T11:10:02Z"),
            at("5", "leon", "2026-03-04T11:10:03Z"),
            line("6", "encryption_enabled", "leon"),
            at("7", "leon", "2026-12-19T18:00:10Z"),
        ];
        let scene = room("off", None, history, true);
        let which = |test: &dyn Fn(usize) -> bool| -> Vec<_> {
            let ids = rows(&scene).iter().map(|r| r.private().unwrap().id());
            (ids.enumerate().filter(|(i, _)| test(*i)))
                .map(|(_, id)| id.text())
                .collect()
        };
        // Each day opens with its own heading, over a notice too.
        assert_eq!(
            which(&|i| rows(&scene)[i].divider_inset() > 0),
            ["1", "5", "6"]
        );
        // Five minutes join a block; a line about the conversation ends it.
        let front = scene.private_front().unwrap();
        assert_eq!(
            which(&|i| front.author(i).is_some()),
            ["1", "3", "4", "5", "7"]
        );
        // The second message follows the first with nothing between them.
        assert!(front.messages[1].grouped);
        assert_eq!(front.row_end(0), front.row_y(1));
        paint(&scene);
    }
}
