//! The card of whoever a face or a name stands for, beside what was pressed,
//! as `MiniProfile` and `IntegrationCard` in an `AnchoredCard` on web. It
//! hangs off what opened it: it follows that around and goes when that does.
//! Nothing behind it is inert. A press beside it closes it and still lands
//! where it was made, except on what the card hangs off.
use super::*;
use crate::accessibility::{Snapshot, Target, typed::Wrap};
use crate::controls::{Look, Place, State, turning};
use crate::dialog::VIEW_IN;
use crate::images::soon::Soon;
use crate::inline::profile::{Leads, Profile};
use crate::select::{CardWords, List, Page};
use crate::shell::{VEIL, VEIL_HOT};
use accesskit::{Live, Node, Role};
use stellarr_client::chat_ops::agenda::clock::profile_date;
use stellarr_client::chat_ops::appearance::color::css;
use stellarr_client::chat_ops::integration::{Card as Details, Integration};
use stellarr_client::chat_ops::safe_link;
use stellarr_client::social::{Membership, Op, Secret};
use stellarr_ui::motion::FAST;
use stellarr_ui::paint::Picture;
use stellarr_ui::text::LineBox;

const WIDTH: u32 = 320;
const BANNER: i32 = 88;
const RADIUS: u32 = 14;
/// Between the card and what it hangs off.
const GAP: i32 = 8;
/// The least room the card leaves to the edge of the window.
const EDGE: i32 = 12;
/// The card's side padding, and that of its block of facts.
const PAD: i32 = 16;
const INSET: i32 = 12;
const FACE: u32 = 64;

/// What a card hangs off, looked up again whenever the card is laid out.
pub(crate) enum Anchor {
    /// Where it was when it was pressed.
    Fixed(Rect),
    /// The person's row in the list of people.
    Row,
    /// The author's face or name on a message of the open room.
    Post { message: String, face: bool },
    /// The bot's name beside its command, see [`ChatScene::bot_name_shown`].
    Command,
    /// A control of the messages side, see [`ChatScene::social_anchor`].
    Social,
}
impl From<Rect> for Anchor {
    fn from(r: Rect) -> Self {
        Anchor::Fixed(r)
    }
}

/// A webhook or a bot the card is about: what the message said of it, which
/// stands until the server's answer comes and when it does not.
pub(crate) struct Posted {
    pub kind: Integration,
    pub name: String,
    pub answer: Answer,
}
pub(crate) enum Answer {
    Waiting,
    Here(Box<Details>),
    Refused,
}

/// What lies under a person's banner: their hue, which shows until it is
/// there, and their default scene where they have none of their own.
struct Ground {
    hue: Vec<u8>,
    scene: Option<Soon<Vec<u8>>>,
}

pub(crate) struct Card {
    banner: Option<Ground>,
    facts: Option<Membership>,
    pub(super) id: String,
    anchor: Anchor,
    draft: Draft,
    /// The control with the keyboard, if any has it.
    active: Option<Button>,
    pressed: Option<Button>,
    scroll: i32,
    /// Someone from the friends lists who is not a member of this server.
    person: Option<Member>,
    pub(crate) posted: Option<Posted>,
}
impl Drop for Card {
    fn drop(&mut self) {
        drop(Secret::new(std::mem::take(&mut self.draft.body)));
        stellarr_ui::text::clear_cache();
    }
}

#[derive(Clone, PartialEq, Eq)]
enum Button {
    Edit,
    Relation(Op),
    Link(Leads),
    Input,
    Send,
    /// On a bot's card: to the private conversation with it.
    Write,
}

/// A line of text in a box of its own, its line-height in hundredths of a
/// pixel as [`LineBox::centred_in`] takes it.
struct Text {
    x: i32,
    y: i32,
    line: u32,
    height: u32,
    text: String,
    face: Face,
    ink: Color,
}
/// What a card holds, placed from its top left corner.
#[derive(Default)]
struct Sheet {
    texts: Vec<Text>,
    /// What a reader hears of it from the top down, and where it starts.
    said: Vec<(i32, Role, String)>,
    face: i32,
    words: Option<(Profile, i32)>,
    /// The ground of the facts: where it starts and ends.
    facts: Option<(i32, i32)>,
    speaker: Option<i32>,
    role: Option<(Rect, String, Color)>,
    tools: Vec<(Button, Rect, &'static str)>,
    links: Vec<(Rect, Leads)>,
    field: Option<Rect>,
    send: Option<Rect>,
    write: Option<Rect>,
    height: i32,
}
struct Layout {
    rect: Rect,
    anchor: Rect,
    sheet: Sheet,
    /// How the field is written.
    hand: Hand,
    /// How far it is scrolled, and how far it can be.
    at: i32,
    limit: i32,
    /// The controls on screen, in the order they are read.
    buttons: Vec<(Rect, Button)>,
}
impl Layout {
    /// `r` of the sheet where it is on screen.
    fn put(&self, r: Rect) -> Rect {
        Rect::new(
            self.rect.x + r.x,
            self.rect.y - self.at + r.y,
            r.width,
            r.height,
        )
    }
    fn hit(&self, at: Option<(i32, i32)>) -> Option<&Button> {
        let (x, y) = at.filter(|(x, y)| self.rect.contains(*x, *y))?;
        let found = self.buttons.iter().find(|(r, _)| r.contains(x, y));
        found.map(|(_, b)| b)
    }
    /// The words on it that can be selected.
    fn words(self) -> Option<CardWords> {
        let top = self.sheet.words.as_ref()?.1;
        let at = self.put(Rect::new(PAD, top, 0, 0));
        let (words, _) = self.sheet.words?;
        Some(CardWords {
            words,
            view: self.rect,
            left: at.x,
            top: at.y,
            at: self.at,
            limit: self.limit,
        })
    }
    /// Where the text of the field stands.
    fn input(&self) -> Option<Rect> {
        let (r, send) = (self.put(self.sheet.field?), self.put(self.sheet.send?));
        let left = r.x + 13;
        let wide = (send.x - 4 - left).max(0) as u32;
        Some(Rect::new(left, r.y + (r.height as i32 - 22) / 2, wide, 22))
    }
}

/// One line of the facts block, in tenths of a pixel.
struct Fact {
    caption: &'static str,
    what: What,
}
enum What {
    Call(String),
    Role(String, Color),
    Words(String),
    Operator(String, String),
}

/// Rounds tenths of a pixel.
fn px(tenths: i32) -> i32 {
    (tenths + 5).div_euclid(10)
}
/// `placeAnchoredCard`: beside what it hangs off, right then left, unless
/// that is wider than the card; then under it, or over it when that is where
/// the room is.
fn place(a: Rect, w: i32, h: i32, window: (i32, i32)) -> (i32, i32) {
    let (right_edge, bottom_edge) = (window.0 - EDGE, window.1 - EDGE);
    let end = a.x + a.width as i32;
    let (right, left) = (end + GAP, a.x - GAP - w);
    let narrow = a.width as i32 <= w;
    let (x, y) = if narrow && right + w <= right_edge {
        (right, a.y)
    } else if narrow && left >= EDGE {
        (left, a.y)
    } else {
        let below = a.y + a.height as i32 + GAP;
        let under = bottom_edge - below;
        let y = if under >= h || under >= a.y - GAP - EDGE {
            below
        } else {
            a.y - GAP - h
        };
        (a.x, y)
    };
    (
        x.min(right_edge - w).max(EDGE),
        y.min(bottom_edge - h).max(EDGE),
    )
}

impl Sheet {
    fn say(&mut self, y: i32, role: Role, words: impl Into<String>) {
        self.said.push((y, role, words.into()))
    }
    /// The words of their own or of the app's, from `top` down.
    fn set_words(&mut self, words: Profile, top: i32) {
        for (y, said) in words.said(top) {
            self.say(y, Role::Label, said);
        }
        self.words = Some((words, top));
    }
    /// `.mp-name`, the card's heading.
    fn name(&mut self, t: &mut i32, name: &str, room: u32) {
        self.say(px(*t), Role::Heading, name);
        self.paragraph(t, name, name_face(), 240, INK, room);
    }
    /// `text` over as many lines of `line` tenths as it takes, from `t`
    /// down, which moves past them.
    fn paragraph(&mut self, t: &mut i32, text: &str, face: Face, line: i32, ink: Color, room: u32) {
        for part in face.wrap(text, room) {
            self.texts.push(Text {
                x: PAD,
                y: px(*t),
                line: 10 * line as u32,
                height: px(line) as u32,
                text: part.to_owned(),
                face,
                ink,
            });
            *t += line;
        }
    }
    /// `.mp-facts`: rows of one fact or two halves.
    fn facts(&mut self, t: &mut i32, rows: Vec<Vec<Fact>>, w: i32) {
        // A line of a caption, what is under its last one, and a value's line.
        const CAPTION: i32 = 176;
        const UNDER: i32 = 40;
        const VALUE: i32 = 182;
        if rows.is_empty() {
            return;
        }
        let caption = Face::new(11, 600).tracking(80);
        let value = Face::regular(13);
        let inner = w - 2 * PAD - 2 * INSET;
        *t += 120;
        let top = *t;
        for row in rows {
            *t += 120;
            let half = (inner - 12) / 2;
            let mut tallest = 0;
            for (i, fact) in row.iter().enumerate() {
                let x = PAD + INSET + i as i32 * (half + 12);
                self.say(px(*t), Role::Heading, fact.caption);
                let room = if row.len() > 1 { half } else { inner } as u32;
                let mut y = *t;
                for part in caption.wrap_words(&fact.caption.to_uppercase(), room) {
                    self.texts.push(Text {
                        x,
                        y: px(y),
                        line: 10 * CAPTION as u32,
                        height: 18,
                        text: part.to_owned(),
                        face: caption,
                        ink: DIM,
                    });
                    y += CAPTION;
                }
                y += UNDER;
                let (What::Call(words)
                | What::Role(words, _)
                | What::Words(words)
                | What::Operator(words, _)) = &fact.what;
                self.say(px(y), Role::Label, words);
                let line = |sheet: &mut Self, x: i32, y: i32, text: &str, room: u32, ink| {
                    sheet.texts.push(Text {
                        x,
                        y: px(y),
                        line: 1820,
                        height: 18,
                        text: crate::shell::ellipsize(text, 13, room),
                        face: value,
                        ink,
                    })
                };
                let tall = match &fact.what {
                    What::Call(name) => {
                        self.speaker = Some(px(y + (VALUE - 140) / 2));
                        line(self, x + 20, y, name, room.saturating_sub(20), BODY);
                        VALUE
                    }
                    What::Words(words) => {
                        line(self, x, y, words, room, BODY);
                        VALUE
                    }
                    What::Role(name, ink) => {
                        let name = name.to_uppercase();
                        let wide = (role_face().width(&name) + 12).min(room);
                        self.role = Some((Rect::new(x, px(y), wide, 18), name, *ink));
                        180
                    }
                    What::Operator(name, url) => {
                        line(self, x, y, name, room, BODY);
                        // The address as given, in the line's own colour.
                        line(self, x, y + VALUE, url, room, BODY);
                        if let Some(link) = safe_link(url) {
                            let wide = value.width(url).min(room);
                            let r = Rect::new(x, px(y + VALUE), wide, 18);
                            let leads = Leads {
                                n: self.links.len(),
                                shown: url.clone(),
                                url: link,
                            };
                            self.links.push((r, leads));
                        } else {
                            self.say(px(y + VALUE), Role::Label, url);
                        }
                        2 * VALUE
                    }
                };
                tallest = tallest.max(y - *t + tall);
            }
            *t += tallest;
        }
        *t += 120;
        self.facts = Some((px(top), px(*t)));
    }
}
/// `.mp-role`.
fn role_face() -> Face {
    Face::new(10, 650).tracking(40)
}
/// On the button of a bot that answers in private.
fn write_words() -> &'static str {
    tr!("Napisz wiadomość", "Write a message", "Nachricht schreiben")
}
/// `.mp-name`.
fn name_face() -> Face {
    Face::new(20, 700)
}

impl ChatScene {
    pub(crate) fn profile_facts(&mut self, id: &str, facts: Option<Membership>) {
        if let Some(c) = self.shell.card.as_mut().filter(|c| c.id == id) {
            c.facts = facts;
        }
    }
    pub(crate) fn show_profile(&mut self, i: usize, anchor: impl Into<Anchor>) {
        let Some(m) = self.shell.members.get(i) else {
            return;
        };
        if self.roster_bot(&m.id) {
            return self.open_bot(m.id.clone(), m.display_name.clone(), anchor.into());
        }
        self.open_card(m.id.clone(), m.banner_url.clone(), None, anchor.into());
    }
    /// The card for someone the friends lists know; a member gets the
    /// member card.
    pub(crate) fn show_person(&mut self, person: Member, anchor: impl Into<Anchor>) {
        match self.shell.members.iter().position(|m| m.id == person.id) {
            Some(i) => self.show_profile(i, anchor),
            None => self.open_card(
                person.id.clone(),
                person.banner_url.clone(),
                Some(person),
                anchor.into(),
            ),
        }
    }
    /// The card of the webhook or bot `author`, which posted under a name.
    pub(crate) fn show_posted(&mut self, author: String, posted: Posted, anchor: Anchor) {
        self.raise(Card::new(author, None, anchor, Some(posted)));
    }
    fn open_card(
        &mut self,
        id: String,
        banner_url: Option<String>,
        person: Option<Member>,
        anchor: Anchor,
    ) {
        let hue = Self::banner_ground(&id, WIDTH, BANNER as u32);
        let scene = banner_url.is_none().then(|| {
            let id = id.clone();
            Soon::new(move || stellarr_client::images::default_banner(&id))
        });
        if self.live.is_some() && self.action.is_none() {
            self.action = Some(Action::Social(Op::Profile(id.clone(), banner_url)));
        }
        let mut card = Card::new(id, Some(Ground { hue, scene }), anchor, None);
        card.person = person;
        self.raise(card);
    }
    /// The first control takes the keyboard, unless a finger opened the
    /// card: its field would bring the keyboard on screen before the card
    /// can be read.
    fn raise(&mut self, card: Card) {
        self.preedit.clear();
        self.picked.clear_card();
        self.shell.card = Some(card);
        if !self.shell.coarse {
            let first = self
                .card_layout()
                .and_then(|l| Some(l.buttons.first()?.1.clone()));
            if first == Some(Button::Input) {
                self.picked.clear();
            }
            if let Some(c) = &mut self.shell.card {
                c.active = first;
            }
        }
    }
    fn drop_card(&mut self) {
        drop(Secret::new(std::mem::take(&mut self.preedit)));
        self.focus.pressed = None;
        self.shell.card = None;
    }
    /// The person on the card: a member, else the friends lists' copy.
    fn card_person<'a>(&'a self, c: &'a Card) -> Option<&'a Member> {
        let member = self.shell.members.iter().find(|m| m.id == c.id);
        member.or(c.person.as_ref())
    }
    /// Where what the card hangs off is now; None once it is gone or out of
    /// sight.
    fn card_anchor(&self, c: &Card) -> Option<Rect> {
        match &c.anchor {
            Anchor::Fixed(r) => Some(*r),
            Anchor::Row => {
                let i = self.shell.members.iter().position(|m| m.id == c.id)?;
                let list = self.geometry.roster;
                let top = self.roster_top();
                let shown = Rect::new(
                    list.x,
                    top,
                    list.width,
                    self.geometry.h.saturating_sub(top as u32),
                );
                let mut row = None;
                self.roster_rows(|j, r| {
                    if i == j {
                        row = Some(r)
                    }
                });
                row.filter(|r| r.intersection(shown).is_some())
            }
            Anchor::Post { message, face } => {
                let rows = &self.room().messages;
                let i = rows
                    .iter()
                    .position(|r| r.remote.as_ref().is_some_and(|m| m.id == *message))?;
                let [at, name] = self.author_places(i)?;
                let r = if *face { at } else { name };
                (r.intersection(self.geometry.viewport)).map(|_| r)
            }
            Anchor::Command => self.bot_name_shown(&c.id),
            Anchor::Social => self.social_anchor(),
        }
    }
    /// What the card is placed by when it hangs off `r`, and what its place
    /// on the web has over the whole pixel, in tenths. In a row of people it
    /// is the button, 8 px inside the row.
    fn card_beside(&self, c: &Card, r: Rect) -> (Rect, i32) {
        let row = matches!(c.anchor, Anchor::Row) && r.width > 32;
        let person = self.shell.members.iter().position(|m| m.id == c.id);
        match person.filter(|_| row) {
            Some(i) => (
                Rect::new(r.x + 8, r.y, r.width.saturating_sub(16), r.height),
                self.row_rest(i),
            ),
            None => (r, 0),
        }
    }
    /// The card of `m`, whose top on the web is `rest` tenths of a pixel
    /// under the one it is drawn from.
    fn member_sheet(&self, c: &Card, m: &Member, w: i32, touch: bool, rest: i32) -> Sheet {
        let room = (w - 2 * PAD).max(16) as u32;
        let lists = &self.social.list;
        let me = c.id == self.shell.me_id;
        let blocked = lists.blocked.iter().any(|u| u.id == c.id);
        // `.mp-avatar` stands on a line of the page's text, 24 px tall, and is
        // drawn 32 px up. A mascot has its foot on the baseline, 7 px over the
        // line's end; under a picture the initials are on it, half way up.
        let own = m.avatar_url.as_ref().is_some_and(|url| !url.is_empty());
        let (hangs, under) = if own { (9, 0) } else { (0, 7) };
        let mut sheet = Sheet {
            face: BANNER - FACE as i32 / 2 + hangs,
            ..Sheet::default()
        };
        let mut t = 10 * (sheet.face + FACE as i32 + under + 12) + rest;
        sheet.name(&mut t, &m.display_name, room);
        self.card_handle(&mut sheet, &mut t, m, room);
        let words = Profile::new(
            room,
            &self.images.emoji,
            m.custom_status.as_deref(),
            m.bio.as_deref(),
        );
        let top = px(t);
        t += 10 * words.height() as i32;
        sheet.links = words.links(PAD, top);
        sheet.set_words(words, top);

        let mut rows = vec![];
        if let Some(call) = self.call_name(&c.id) {
            rows.push(vec![Fact {
                caption: web!("profile.inCall"),
                what: What::Call(call.to_owned()),
            }]);
        }
        if let Some(facts) = &c.facts {
            let mut row = vec![];
            if !facts.role.is_empty() {
                let ink = css(&facts.color)
                    .map_or(INK, |v| rgb((v >> 16) as u8, (v >> 8) as u8, v as u8));
                row.push(Fact {
                    caption: web!("profile.roles"),
                    what: What::Role(facts.role.clone(), ink),
                });
            }
            let date = &facts.joined_at;
            row.push(Fact {
                caption: web!("profile.onServerSince"),
                what: What::Words(profile_date(date).unwrap_or_else(|| date.clone())),
            });
            rows.push(row);
        }
        let friend = lists.friends.iter().find(|f| f.user.id == c.id);
        if let Some(since) = friend.and_then(|f| profile_date(f.since.as_deref()?)) {
            rows.push(vec![Fact {
                caption: web!("profile.friendsSince"),
                what: What::Words(since),
            }]);
        }
        sheet.facts(&mut t, rows, w);

        // `.mp-acts`: the note, the field and the space round them.
        t += 120;
        let outgoing =
            |r: &stellarr_client::social::Request| r.user.id == c.id && r.direction == "outgoing";
        let note = if blocked {
            web!("profile.blockedNote")
        } else if lists.requests.iter().any(outgoing) {
            web!("profile.pendingNote")
        } else {
            ""
        };
        if !note.is_empty() {
            sheet.say(px(t), Role::Label, note);
            // 18.85, to the tenth.
            sheet.paragraph(&mut t, note, Face::regular(13), 189, DIM, room);
        }
        if self.live.is_some() && !me && !blocked {
            if !note.is_empty() {
                t += 80;
            }
            let (tall, send) = if touch { (52, 44) } else { (44, 32) };
            let r = Rect::new(PAD, px(t), room, tall);
            sheet.field = Some(r);
            sheet.send = Some(Rect::new(
                r.x + r.width as i32 - 7 - send as i32,
                r.y + (tall - send) as i32 / 2,
                send,
                send,
            ));
            t += 10 * tall as i32;
        }
        sheet.height = px(t + 160);
        if self.live.is_some() {
            let tools: Vec<_> = if me {
                vec![(Button::Edit, "edit")]
            } else {
                let relations = self.relations_with(m).into_iter();
                relations
                    .filter_map(|(_, op)| {
                        let glyph = match op {
                            Op::Invite(_) => "userAdd",
                            Op::Unblock(_) => "ban",
                            Op::Accept(_) => "tick",
                            Op::Dismiss(_) => "x",
                            _ => return None,
                        };
                        Some((Button::Relation(op), glyph))
                    })
                    .collect()
            };
            let side = if touch { 44 } else { 36 };
            let mut x = w - 12 - tools.len() as i32 * (side + 8) + 8;
            for (b, glyph) in tools {
                let r = Rect::new(x, 12, side as u32, side as u32);
                sheet.tools.push((b, r, glyph));
                x += side + 8;
            }
        }
        sheet
    }
    /// `.mp-tag`: the username, and the pronouns after a dot on the same
    /// line or, where they do not fit, on their own.
    fn card_handle(&self, sheet: &mut Sheet, t: &mut i32, m: &Member, room: u32) {
        let face = Face::regular(14);
        let handle = if m.username.is_empty() {
            if m.id == self.shell.me_id {
                own_state(m)
            } else {
                state(m)
            }
            .to_owned()
        } else {
            format!("@{}", m.username)
        };
        let pronouns = m.pronouns.as_deref().filter(|p| !p.trim().is_empty());
        let said = [&*handle].into_iter().chain(pronouns);
        sheet.say(px(*t), Role::Label, said.collect::<Vec<_>>().join(" "));
        sheet.paragraph(t, &handle, face, 196, BODY, room);
        let Some(pronouns) = pronouns else {
            return;
        };
        // The dot, and as much on both its sides.
        let dot = face.width("·") as i32 + 8;
        let after = sheet.texts.last().map_or(0, |l| face.width(&l.text) as i32) + 8;
        let own = dot + face.width(pronouns) as i32;
        let single = face.wrap(&handle, room).count() == 1;
        let (x, y) = if single && after + own <= room as i32 {
            (after, *t - 196)
        } else {
            *t += 80 + 196;
            (0, *t - 196)
        };
        let rest = (room as i32 - x - dot).max(0) as u32;
        for (x, text) in [
            (x, "·".to_owned()),
            (x + dot, crate::shell::ellipsize(pronouns, 14, rest)),
        ] {
            sheet.texts.push(Text {
                x: PAD + x,
                y: px(y),
                line: 1960,
                height: 20,
                text,
                face,
                ink: DIM,
            });
        }
    }
    /// The card of an integration: not a profile, as it is nobody's account.
    fn posted_sheet(&self, p: &Posted, w: i32) -> Sheet {
        let room = (w - 2 * PAD).max(16) as u32;
        let mut sheet = Sheet {
            face: 16,
            ..Sheet::default()
        };
        let details = match &p.answer {
            Answer::Here(d) => Some(d),
            _ => None,
        };
        let mut t = 10 * (16 + FACE as i32 + 4);
        let name = details.map_or(&p.name, |d| &d.name);
        sheet.name(&mut t, name, room);
        t += 40;
        let tag = match p.kind {
            Integration::Bot => web!("integration.tag.bot"),
            Integration::Webhook => web!("integration.tag.webhook"),
        };
        sheet.say(px(t), Role::Label, tag);
        sheet.paragraph(&mut t, tag, Face::regular(14), 196, BODY, room);
        let called = details.is_some_and(|d| d.mentions || d.direct);
        let by_name;
        let mut notes = vec![match p.kind {
            Integration::Bot if called => tr!(
                "Program, który odpowiada, gdy ktoś go zawoła. Nie jest członkiem serwera.",
                "A program that answers when a member calls it. It is not a member of the server.",
                "Ein Programm, das antwortet, wenn ein Mitglied es ruft. Kein Mitglied des Servers."
            ),
            Integration::Bot => web!("integration.card.noteBot"),
            Integration::Webhook => web!("integration.card.noteWebhook"),
        }];
        match &p.answer {
            Answer::Waiting => notes.push(web!("common.loading")),
            Answer::Refused => notes.push(web!("integration.card.failed")),
            Answer::Here(d) if !d.active => notes.push(web!("integration.card.inactive")),
            Answer::Here(d) => {
                if let Some(slug) = d.slug.as_ref().filter(|_| d.mentions) {
                    by_name = tr_fmt!(
                        "Napisz @{slug} albo odpowiedz na jego wiadomość, żeby go zawołać.",
                        "Write @{slug} or reply to its message to call it.",
                        "Schreiben Sie @{slug} oder antworten Sie auf seine Nachricht, um ihn zu rufen."
                    );
                    notes.push(&by_name);
                }
                if d.reads_history {
                    notes.push(crate::chat_ops::reads_history());
                }
            }
        }
        let words = Profile::notes(room, &notes);
        let top = px(t);
        t += 10 * words.height() as i32;
        sheet.set_words(words, top);
        if matches!(p.answer, Answer::Refused) {
            // Said at once instead.
            sheet.said.pop();
        }
        let mut rows = vec![];
        if let Some(d) = details.filter(|_| p.kind == Integration::Bot) {
            if let Some(slug) = &d.slug {
                rows.push(vec![Fact {
                    caption: web!("integration.card.slug"),
                    what: What::Words(slug.clone()),
                }]);
            }
            if let Some(o) = &d.operator {
                rows.push(vec![Fact {
                    caption: web!("integration.card.operator"),
                    what: What::Operator(o.name.clone(), o.url.clone()),
                }]);
            }
        }
        sheet.facts(&mut t, rows, w);
        if self.live.is_some() && details.is_some_and(|d| d.direct) {
            // `.integration-card-write`
            let tall = self.screen().button(32);
            sheet.write = Some(Rect::new(PAD, px(t + 120), room, tall));
            t += 120 + 10 * tall as i32;
        }
        sheet.height = px(t + 160);
        sheet
    }
    /// The open card where it stands; None while it has nobody to show or
    /// nothing to hang off.
    fn card_layout(&self) -> Option<Layout> {
        let c = self.shell.card.as_ref()?;
        let anchor = self.card_anchor(c)?;
        let (gw, gh) = (self.geometry.w as i32, self.geometry.h as i32);
        let w = (gw - 2 * EDGE).max(1).min(WIDTH as i32);
        let touch = self.geometry.w < 768 || self.shell.coarse;
        let (by, rest) = self.card_beside(c, anchor);
        let laid = |rest| {
            let sheet = match &c.posted {
                Some(p) => self.posted_sheet(p, w),
                None => self.member_sheet(c, self.card_person(c)?, w, touch, rest),
            };
            let h = sheet.height.min((gh - 2 * EDGE).max(1));
            Some((place(by, w, h, (gw, gh)), h, sheet))
        };
        let mut card = laid(rest)?;
        let ((_, y), h, _) = card;
        // Held by an edge of the window it stands on a whole pixel.
        if rest != 0 && (y == EDGE || y + h == gh - EDGE) {
            card = laid(0)?;
        }
        let ((x, y), h, sheet) = card;
        let limit = sheet.height - h;
        let mut l = Layout {
            rect: Rect::new(x, y, w as u32, h as u32),
            anchor,
            sheet,
            hand: Hand::card(touch),
            at: c.scroll.clamp(0, limit),
            limit,
            buttons: vec![],
        };
        let s = &l.sheet;
        let tools = s.tools.iter().map(|(b, r, _)| (*r, b.clone()));
        let links = (s.links.iter()).map(|(r, leads)| (*r, Button::Link(leads.clone())));
        let field = s.field.map(|r| (r, Button::Input));
        // A button that sends nothing cannot be reached.
        let ready = !c.draft.body.trim().is_empty();
        let send = s.send.filter(|_| ready).map(|r| (r, Button::Send));
        let write = s.write.map(|r| (r, Button::Write));
        // The button lies in the field, so it is asked first.
        let all = tools.chain(links).chain(send).chain(field).chain(write);
        l.buttons = all.map(|(r, b)| (l.put(r), b)).collect();
        Some(l)
    }
    /// Where the open card is drawn; none while it has nobody to show.
    pub(crate) fn card_rect(&self) -> Option<Rect> {
        Some(self.card_layout()?.rect)
    }
    pub(crate) fn card_cursor(&self) -> Option<Cursor> {
        let (x, y) = self.pointer?;
        let l = self.card_layout()?;
        // A drag in the field stays its own wherever the pointer goes.
        let c = self.shell.card.as_ref()?;
        if c.pressed == Some(Button::Input) {
            return Some(Cursor::Text);
        }
        if !l.rect.contains(x, y) {
            return None;
        }
        let over = l.hit(self.pointer).map(|b| match b {
            Button::Input => Cursor::Text,
            _ => Cursor::Pointer,
        });
        let words = || Some(Page::Card(l.words()?).cursor((x, y)));
        Some(over.or_else(words).unwrap_or(Cursor::Default))
    }
    pub(crate) fn pick_card_words(&self) -> Option<CardWords> {
        self.card_layout()?.words()
    }
    /// Scrolls the card by `delta` px under a drag past its edge.
    pub(crate) fn pick_scroll_card(&mut self, delta: i64) {
        if let Some(l) = self.card_layout()
            && let Some(c) = &mut self.shell.card
        {
            c.scroll = (i64::from(l.at) + delta).clamp(0, l.limit.into()) as i32;
        }
    }
    /// A press that selected opens no link.
    pub(crate) fn pick_let_go_of_card(&mut self) {
        if let Some(c) = &mut self.shell.card {
            c.pressed = None;
        }
    }
    pub(crate) fn profile_ime(&self) -> Option<(i32, i32)> {
        let c = self.shell.card.as_ref()?;
        let l = self.card_layout()?;
        let r = l.input()?;
        (c.active == Some(Button::Input)).then_some((
            r.x + l
                .hand
                .reach(&c.draft.body, c.draft.caret)
                .min(r.width as i32),
            r.y + 22,
        ))
    }
    /// The controls a reader stops at: a link over two lines is one.
    fn card_stops(l: &Layout) -> Vec<&Button> {
        let mut stops: Vec<&Button> = vec![];
        for (_, b) in &l.buttons {
            if stops.last() != Some(&b) {
                stops.push(b);
            }
        }
        // The field is read before the button in it.
        if let Some(i) = stops.iter().position(|b| **b == Button::Send)
            && i + 1 < stops.len()
        {
            stops.swap(i, i + 1);
        }
        stops
    }
    /// False leaves the event to what the card lies over.
    pub(crate) fn card_event(&mut self, event: &Event) -> bool {
        if self.shell.card.is_none() {
            return false;
        }
        let Some(l) = self.card_layout() else {
            // Whoever it was about, or what it hung off, is gone.
            self.drop_card();
            return false;
        };
        let inside = |p: Option<(i32, i32)>| p.is_some_and(|(x, y)| l.rect.contains(x, y));
        let over = inside(self.pointer);
        let hit = l.hit(self.pointer).cloned();
        let c = self.shell.card.as_mut().unwrap();
        let editing = c.active == Some(Button::Input) && l.sheet.field.is_some();
        let press = match event {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                if !inside(self.pointer) && c.pressed.is_none() {
                    return false;
                }
                let drags = c.pressed == Some(Button::Input);
                self.focus.hovered = None;
                self.social_unhover();
                if drags {
                    self.card_point(&l, true);
                }
                return true;
            }
            Event::Leave => return false,
            Event::Blur => {
                c.pressed = None;
                return false;
            }
            Event::Down if over => {
                let words = matches!(hit, None | Some(Button::Link(..)));
                // The field loses the keyboard, as in a browser.
                if words && c.active.take() == Some(Button::Input) {
                    self.preedit.clear();
                }
                let field = hit == Some(Button::Input);
                c.pressed = hit;
                if field {
                    c.active = Some(Button::Input);
                    self.preedit.clear();
                    self.picked.clear();
                    self.card_point(&l, false);
                } else if words {
                    self.pick_press(List::Card);
                }
                return true;
            }
            Event::Secondary if over => return true,
            Event::Down | Event::Secondary => {
                let own = self.pointer.is_some_and(|(x, y)| l.anchor.contains(x, y));
                self.drop_card();
                // What it hangs off only closes it; its menu still opens.
                return own && matches!(event, Event::Down);
            }
            Event::Up => match c.pressed.take() {
                // The press put the caret there.
                Some(Button::Input) => return true,
                Some(b) if Some(&b) == hit.as_ref() => b,
                Some(_) => return true,
                None => return over,
            },
            Event::Scroll(d) => {
                if over {
                    c.scroll = (l.at + (*d).clamp(-640, 640) as i32).clamp(0, l.limit);
                }
                return over;
            }
            // No row under it comes along with a finger.
            Event::Lift | Event::Aside(_) => return over,
            Event::Drop(_)
            | Event::Raw(_)
            | Event::Paste(_)
            | Event::Wheel(_)
            | Event::WheelAside(_)
            | Event::WheelPage(_)
            | Event::Fling { .. } => return false,
            Event::Key(Key::Escape) => {
                self.drop_card();
                return true;
            }
            Event::Key(Key::Enter | Key::Submit) if editing => Button::Send,
            Event::Key(Key::Enter | Key::Submit) => match &c.active {
                Some(b) if l.buttons.iter().any(|(_, found)| found == b) => b.clone(),
                _ => return true,
            },
            Event::Text(t) if editing => {
                self.preedit.clear();
                c.draft.insert(&t.replace(['\n', '\r'], " "));
                return true;
            }
            Event::Text(t) if t == " " => match &c.active {
                Some(b @ (Button::Edit | Button::Relation(_) | Button::Send | Button::Write)) => {
                    b.clone()
                }
                _ => return true,
            },
            Event::Preedit(t) if editing => {
                self.preedit.clone_from(t);
                return true;
            }
            Event::Key(Key::SelectAll) if !editing => {
                self.pick_all_round_card();
                return true;
            }
            // Of the lists too: a card leaves what is selected there.
            Event::Key(Key::Copy | Key::PageUp | Key::PageDown) | Event::Extend(_) if !editing => {
                if !self.pick_copy(event) {
                    self.pick_extend(event);
                }
                return true;
            }
            Event::Extend(key) | Event::Key(key) if editing => {
                let extend = matches!(event, Event::Extend(_));
                if let Some(r) = l.input()
                    && let Some(text) = c.draft.key_at(r, l.hand, *key, extend)
                {
                    self.action = Some(Action::Copy(text));
                }
                return true;
            }
            Event::Text(_)
            | Event::Preedit(_)
            | Event::Extend(_)
            | Event::Key(_)
            | Event::Tab { .. } => return true,
        };
        self.answer_card(press);
        true
    }
    /// Puts the caret of the field under the pointer, or selects as far.
    fn card_point(&mut self, l: &Layout, extend: bool) {
        if let Some(at) = self.pointer
            && let Some(r) = l.input()
            && let Some(c) = &mut self.shell.card
        {
            let to = self.clicks.point(&c.draft.under(r, l.hand, at), extend);
            c.draft.pick(to);
        }
    }
    /// Gives `b` the keyboard and brings it into view.
    fn card_reach(&mut self, l: &Layout, b: Button) {
        let Some(c) = &mut self.shell.card else {
            return;
        };
        if let Some((r, _)) = l.buttons.iter().find(|(_, found)| *found == b) {
            let top = r.y - l.rect.y + l.at;
            let end = top + r.height as i32;
            let h = l.rect.height as i32;
            let at = l.at.min(top - 12).max(end + 12 - h);
            c.scroll = at.clamp(0, l.limit);
        }
        if b == Button::Input {
            self.picked.clear();
        }
        c.active = Some(b);
        self.preedit.clear();
    }
    fn answer_card(&mut self, b: Button) {
        let Some(c) = &mut self.shell.card else {
            return;
        };
        let id = c.id.clone();
        match b {
            Button::Input => {}
            Button::Send => {
                let text = c.draft.body.trim().to_owned();
                // Words that cannot leave now stay on the card.
                if text.is_empty() || !self.can_message(&id) {
                    return;
                }
                self.leave_card();
                self.message_from_card(id, text);
            }
            // Every action on the card answers it, and so ends it.
            Button::Relation(op) => {
                self.leave_card();
                if self.shell.members.iter().any(|m| m.id == id) {
                    self.relationship(id, op);
                } else {
                    self.quiet_relation(op);
                }
            }
            Button::Link(Leads { url, shown, .. }) => {
                self.leave_card();
                self.follow_link(url, &shown);
            }
            Button::Edit => {
                self.leave_card();
                self.activate(Control::Admin);
            }
            Button::Write => {
                self.leave_card();
                self.write_to_bot(id);
            }
        }
    }
    /// Closes the card for what was pressed on it, with the drawer it was
    /// opened from.
    fn leave_card(&mut self) {
        self.drop_card();
        if self.overlay() {
            self.shell.roster_drawer = false;
            self.relayout()
        }
    }

    /// The open card. It comes in as `.anchored` does and is gone at once,
    /// so only a card that is open is asked for; another person's comes in
    /// anew.
    pub(crate) fn paint_card(&self, s: &mut Surface) {
        let Some(c) = &self.shell.card else { return };
        let Some(l) = self.card_layout() else {
            return;
        };
        let pose = s.play("person.card", &c.id, &VIEW_IN);
        let corner = (l.rect.x, l.rect.y);
        s.group(pose, l.rect, |s| {
            s.place(("person.card", &c.id), corner, |s| {
                self.paint_card_box(s, c, &l)
            })
        });
        let title = l.hit(self.pointer).and_then(|b| self.card_title(b));
        if let Some(words) = title.filter(|_| !self.shell.coarse && c.pressed.is_none()) {
            let on =
                |(at, _): &&(Rect, Button)| self.pointer.is_some_and(|(x, y)| at.contains(x, y));
            if let Some((at, _)) = l.buttons.iter().find(on) {
                self.title_note(s, words, *at, words);
            }
        }
    }
    fn paint_card_box(&self, s: &mut Surface, c: &Card, l: &Layout) {
        let r = l.rect;
        let (tones, sheet) = (&self.appearance.tones, &l.sheet);
        s.shadow(r, RADIUS, 8, 24, tones.elev_drawer);
        s.rounded(r, RADIUS, PANEL);
        s.with_clip(r, |s| {
            let member = self.card_person(c).filter(|_| c.posted.is_none());
            if let Some(m) = member {
                self.paint_banner(s, l, c, m);
            }
            let face = l.put(Rect::new(PAD, sheet.face, FACE, FACE));
            let presence = member.map(|m| m.presence.as_str());
            self.person_face(s, face, &c.id, presence, PANEL);
            if let Some((from, to)) = sheet.facts {
                let wide = r.width.saturating_sub(2 * PAD as u32);
                let block = l.put(Rect::new(PAD, from, wide, (to - from) as u32));
                s.rounded(block, 10, tones.surface_pop);
            }
            if let Some(y) = sheet.speaker {
                let at = l.put(Rect::new(PAD + INSET, y, 14, 14));
                icon(s, "speaker", at.x, at.y, 14, DIM);
            }
            if let Some((r, name, ink)) = &sheet.role {
                let r = l.put(*r);
                s.rounded(r, 9, tones.surface_dark);
                let end = r.x + r.width as i32 - 5;
                let y = LineBox::centred(10, r.y, r.height);
                label_face(s, r.x + 6, y, end, name, role_face(), *ink);
            }
            for t in &sheet.texts {
                let at = l.put(Rect::new(t.x, t.y, 0, 0));
                let y = t.face.line_in(t.line, at.y, t.height);
                t.face.draw(s, at.x, y, &t.text, t.ink);
            }
            if let Some((words, y)) = &sheet.words {
                let at = l.put(Rect::new(PAD, *y, 0, 0));
                words.paint_picked(s, at.x, at.y, self.pick_on_card());
            }
            self.paint_card_field(s, l, c);
            for (b, r, glyph) in &sheet.tools {
                let r = l.put(*r);
                let hot = l.hit(self.pointer) == Some(b);
                let (size, lit) = match b {
                    Button::Relation(Op::Accept(_)) => (17, MINT),
                    Button::Relation(Op::Dismiss(_)) => (17, RED),
                    _ => (16, INK),
                };
                let (veil, ink) = if hot { (VEIL_HOT, lit) } else { (VEIL, INK) };
                let (veil, ink) = turning(s, "card.tool", *glyph, Some(veil), ink);
                s.rounded(r, r.width / 2, veil);
                let inset = (r.width as i32 - size as i32) / 2;
                // An odd mark is half a pixel off, which goes to the right.
                let x = r.x + (r.width as i32 + 1 - size as i32) / 2;
                icon(s, glyph, x, r.y + inset, size, ink);
            }
            let keyed = |b: &Button| self.keyed(c.active.as_ref() == Some(b));
            if let Some(r) = sheet.write {
                let hot = l.hit(self.pointer) == Some(&Button::Write);
                let state = State {
                    hot,
                    down: hot && c.pressed == Some(Button::Write),
                    focus: keyed(&Button::Write),
                    off: false,
                };
                let look = crate::controls::Button {
                    gap: Some(8),
                    ..crate::controls::Button::new(Look::Plain, write_words())
                };
                let look = look.small().icon("thread", 15);
                self.kit(Place::Room, PANEL)
                    .button(s, l.put(r), &look, state);
            }
            for (r, b) in l.buttons.iter().filter(|(_, b)| keyed(b)) {
                // The field shows it on its own line.
                let radius = match b {
                    // Its own drawing has the ring.
                    Button::Input | Button::Write => continue,
                    Button::Link(..) => 2,
                    _ => r.width / 2,
                };
                self.kit(Place::Room, PANEL).ring(s, *r, radius);
            }
            if l.limit > 0 {
                crate::social::draw_thumb(s, r, l.at, l.limit);
            }
        });
    }
    fn paint_banner(&self, s: &mut Surface, l: &Layout, c: &Card, m: &Member) {
        let r = l.put(Rect::new(0, 0, l.rect.width, BANNER as u32));
        let own = m.banner_url.as_deref();
        let scene = c.banner.as_ref().and_then(|b| b.scene.as_ref()?.get(s));
        let ground = c.banner.as_ref().map(|ground| {
            let (name, rgba) = match &scene {
                Some(scene) => ("scene", &**scene),
                None => ("hue", &ground.hue),
            };
            Picture {
                id: images::picture_id(name, &c.id),
                version: 0,
                width: WIDTH,
                height: BANNER as u32,
                rgba,
            }
        });
        let picture = own.and_then(|url| self.kept_picture(url));
        // Only the card's own corners are round, and the banner's top ones
        // are the card's while it is not scrolled.
        let split = RADIUS as i32;
        let head = Rect::new(r.x, r.y, r.width, (BANNER - split) as u32);
        let foot = Rect::new(r.x, r.y + BANNER - split, r.width, RADIUS);
        for picture in [ground, picture].into_iter().flatten() {
            for (part, radius) in [(head, if l.at == 0 { RADIUS } else { 0 }), (foot, 0)] {
                s.with_clip(part, |s| s.kept_cover(r, picture, radius));
            }
        }
    }
    fn paint_card_field(&self, s: &mut Surface, l: &Layout, c: &Card) {
        let (Some(field), Some(send), Some(input)) = (l.sheet.field, l.sheet.send, l.input())
        else {
            return;
        };
        let focus = matches!(c.active, Some(Button::Input | Button::Send));
        let line = if focus {
            self.appearance.tones.line_strong
        } else {
            LINE
        };
        let line = s.ease("card.field", (), line, FAST);
        let field = l.put(field);
        s.rounded(field, 10, FIELD);
        s.border(field, 10, 1, line);
        let name = self.card_person(c).map_or("", |m| m.username.as_str());
        let hint = tr_fmt!("Napisz do @{}", "Write to @{}", "@{} schreiben", name);
        let typing = c.active == Some(Button::Input);
        self.paint_draft(s, input, &c.draft, l.hand, &hint, typing);
        let send = l.put(send);
        let ready = !c.draft.body.trim().is_empty();
        let hot = ready && l.hit(self.pointer) == Some(&Button::Send);
        let ink = match (ready, hot) {
            (false, _) => Color::rgba(DIM.r, DIM.g, DIM.b, 140),
            (_, true) => LILAC,
            _ => DIM,
        };
        let (ground, ink) = turning(s, "card.send", ready, hot.then_some(OVER), ink);
        s.rounded(send, send.width / 2, ground);
        let inset = (send.width as i32 - 15) / 2;
        icon(s, "send", send.x + inset, send.y + inset, 15, ink);
    }

    /// What the web's `title` says of a button that is only a picture.
    fn card_title(&self, b: &Button) -> Option<&'static str> {
        Some(match b {
            Button::Edit => web!("profile.editTitle"),
            Button::Relation(Op::Invite(_)) => web!("profile.inviteTitle"),
            Button::Relation(Op::Accept(_)) => web!("profile.acceptTitle"),
            Button::Relation(Op::Dismiss(id)) if self.asked_by(id) => {
                web!("profile.declineTitle")
            }
            Button::Relation(Op::Dismiss(_)) => web!("profile.cancelTitle"),
            Button::Relation(_) => web!("profile.unblockTitle"),
            Button::Send => web!("profile.sendTitle"),
            Button::Link(..) | Button::Input | Button::Write => return None,
        })
    }
    /// The invite `id` came from the other person.
    fn asked_by(&self, id: &str) -> bool {
        let mut requests = self.social.list.requests.iter();
        requests.any(|r| r.id == *id && r.direction == "incoming")
    }

    /// The card as a dialog named after whom it is about, and its controls.
    pub(crate) fn accessible_card(&self, tree: &mut Snapshot) {
        let (Some(c), Some(l)) = (&self.shell.card, self.card_layout()) else {
            return;
        };
        let mut dialog = Node::new(Role::Dialog);
        let name = match &c.posted {
            Some(p) => {
                let name = match &p.answer {
                    Answer::Here(d) => &d.name,
                    _ => &p.name,
                };
                dialog.set_label(tr_fmt!(
                    "Integracja: {name}",
                    "Integration: {name}",
                    "Integration: {name}"
                ));
                name
            }
            None => {
                let Some(m) = self.card_person(c) else { return };
                let name = &m.display_name;
                dialog.set_label(tr_fmt!(
                    "Profil: {name}",
                    "Profile: {name}",
                    "Profil: {name}"
                ));
                dialog.set_description(state(m));
                name
            }
        };
        tree.push(Target::Read, l.rect, dialog, false);
        let outer = tree.enter();
        let mut said = l.sheet.said.iter().peekable();
        // The words stand before the first control under them, as on the page.
        let mut over = |tree: &mut Snapshot, end: i32| {
            while let Some((y, role, words)) = said.next_if(|(y, ..)| *y < end) {
                let mut node = Node::new(*role);
                if *role == Role::Heading {
                    node.set_label(words.as_str())
                } else {
                    node.set_value(words.as_str())
                }
                let r = l.put(Rect::new(PAD, *y, l.rect.width - 2 * PAD as u32, 20));
                tree.plain(Target::Read, r, node);
            }
        };
        for b in Self::card_stops(&l) {
            let i = l.buttons.iter().position(|(_, found)| found == b);
            let Some((i, r)) = i.and_then(|i| Some((i, l.buttons[i].0.intersection(l.rect)?)))
            else {
                continue;
            };
            let words = match b {
                Button::Edit => web!("profile.edit").to_owned(),
                Button::Relation(Op::Invite(_)) => tr_fmt!(
                    "Wyślij zaproszenie do {name}",
                    "Send an invite to {name}",
                    "Senden Sie eine Einladung an {name}"
                ),
                Button::Relation(Op::Accept(_)) => tr_fmt!(
                    "Przyjmij zaproszenie od {name}",
                    "Accept invite from {name}",
                    "Akzeptieren Sie die Einladung von {name}"
                ),
                Button::Relation(Op::Dismiss(id)) => {
                    if self.asked_by(id) {
                        tr_fmt!(
                            "Odrzuć zaproszenie od {name}",
                            "Decline invite from {name}",
                            "Einladung von {name} ablehnen"
                        )
                    } else {
                        tr_fmt!(
                            "Anuluj zaproszenie do {name}",
                            "Cancel invite to {name}",
                            "Abbrechen Einladung zu {name}"
                        )
                    }
                }
                Button::Relation(_) => tr_fmt!(
                    "Odblokuj {name}",
                    "Unblock {name}",
                    "Blockierung von {name} aufheben"
                ),
                Button::Link(leads) => leads.shown.clone(),
                Button::Write => write_words().to_owned(),
                Button::Input => {
                    tr_fmt!("Napisz do {name}", "Write to {name}", "{name} schreiben")
                }
                Button::Send => tr_fmt!(
                    "Wyślij wiadomość do {name}",
                    "Send a message to {name}",
                    "Nachricht an {name} senden"
                ),
            };
            let role = match b {
                Button::Input => Role::TextInput,
                Button::Link(..) => Role::Link,
                _ => Role::Button,
            };
            over(tree, l.at + r.y + r.height as i32 - l.rect.y);
            let focused = c.active.as_ref() == Some(b);
            let node = tree.control(Target::Card(i), r, role, &words, focused);
            if role == Role::Link {
                node.add_action(accesskit::Action::Click);
            }
            if *b == Button::Input {
                tree.typed(&c.draft, Wrap::One);
            }
        }
        over(tree, i32::MAX);
        let refused = |p: &Posted| matches!(p.answer, Answer::Refused);
        if c.posted.as_ref().is_some_and(refused) {
            tree.notice(l.rect, web!("integration.card.failed"), Live::Assertive);
        }
        tree.leave(outer);
    }
    /// A reader's focus on the card's control `i`.
    pub(crate) fn card_focus(&mut self, i: usize) -> bool {
        let Some(l) = self.card_layout() else {
            return false;
        };
        let Some((_, b)) = l.buttons.get(i) else {
            return false;
        };
        let b = b.clone();
        self.card_reach(&l, b);
        true
    }
}
impl Card {
    fn new(id: String, banner: Option<Ground>, anchor: Anchor, posted: Option<Posted>) -> Self {
        let mut draft = Draft::default();
        draft.remember();
        Self {
            banner,
            facts: None,
            id,
            anchor,
            draft,
            active: None,
            pressed: None,
            scroll: 0,
            person: None,
            posted,
        }
    }
    pub(crate) fn about(&self) -> &str {
        &self.id
    }
}

#[cfg(test)]
mod tests;
