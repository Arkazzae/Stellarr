//! A question kept until its answer is in (`confirmations.ts`): its words,
//! the one thing it is about, the line it takes and how its deed goes.
//! Whoever asks keeps a [`Confirm`] with the deed and gives it every input.
//! No title names what the question is about: that is the row under it.
use super::*;
use crate::accessibility::{Snapshot, Target, typed::Wrap};
use crate::controls::{
    Answer, Asked, Asking, Choice as Offer, Line, Needs, Place, Question, Reply, Stop, Subject,
    typed_face,
};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, LineBox, in_input};

#[derive(Clone, Copy)]
pub(in crate::chat_ops) struct Words {
    pub title: &'static str,
    pub detail: &'static str,
    /// The deed, or empty for a notice, which only closes.
    pub yes: &'static str,
    /// "Yes" while the deed runs. Empty: the card goes with the answer.
    pub busy: &'static str,
    /// What a refusal reads.
    pub failure: &'static str,
    /// "Yes" destroys something.
    pub danger: bool,
}

/// What is asked from more than one place reads the same in each.
impl Words {
    pub fn remove_friend() -> Self {
        Self {
            title: web!("confirm.removeFriendTitle"),
            detail: web!("confirm.removeFriendDescription"),
            yes: web!("common.remove"),
            busy: "",
            failure: "",
            danger: true,
        }
    }
    pub fn block() -> Self {
        Self {
            title: web!("confirm.blockTitle"),
            detail: web!("confirm.blockDescription"),
            yes: web!("common.block"),
            busy: "",
            failure: "",
            danger: true,
        }
    }
    pub fn kick_from_channel() -> Self {
        Self {
            title: web!("confirm.kickChannelTitle"),
            detail: web!("confirm.kickChannelDescription"),
            yes: web!("voiceBar.disconnect"),
            busy: web!("confirm.disconnecting"),
            failure: web!("confirm.kickChannelFailed"),
            danger: true,
        }
    }
    pub fn kick() -> Self {
        Self {
            title: web!("confirm.kickTitle"),
            detail: web!("confirm.kickDescription"),
            yes: web!("common.kick"),
            busy: web!("confirm.kicking"),
            failure: web!("confirm.kickFailed"),
            danger: true,
        }
    }
    pub fn ban() -> Self {
        Self {
            title: web!("confirm.banTitle"),
            detail: web!("confirm.banDescription"),
            yes: web!("common.ban"),
            busy: web!("confirm.banning"),
            failure: web!("confirm.banFailed"),
            danger: true,
        }
    }
    pub fn delete_channel() -> Self {
        Self {
            title: web!("confirm.deleteChannelTitle"),
            detail: web!("confirm.deleteChannelDescription"),
            yes: web!("channel.delete"),
            busy: web!("confirm.deleting"),
            failure: web!("channel.deleteFailed"),
            danger: true,
        }
    }
}

/// The one thing a question is about, drawn as the app draws it elsewhere.
pub(in crate::chat_ops) enum About {
    /// Someone, with their handle when it is known.
    Person {
        id: String,
        name: String,
        handle: String,
    },
    Channel {
        name: String,
        detail: String,
        voice: bool,
    },
    /// The server the settings are open on.
    Server { name: String, detail: String },
    Role {
        name: String,
        mark: &'static str,
        color: Color,
    },
    /// A section and its channels, a voice one marked; without a list they
    /// are not known here, and the section is not called empty either.
    Section {
        name: String,
        channels: Option<Vec<(String, bool)>>,
    },
    Thing {
        name: String,
        detail: String,
        sign: Sign,
    },
    /// A message: whose it is and what it says.
    Quote {
        id: String,
        name: String,
        text: String,
    },
}
/// What stands on a thing's tile.
pub(in crate::chat_ops) enum Sign {
    Icon(&'static str),
    /// A sound's own character.
    Glyph(String),
    /// A custom emoji, by its code.
    Emoji(String),
}
impl About {
    pub fn person(id: &str, name: &str, handle: &str) -> Self {
        Self::Person {
            id: id.into(),
            name: name.into(),
            handle: if handle.is_empty() {
                String::new()
            } else {
                format!("@{handle}")
            },
        }
    }
    /// A channel, with what it is and where it stands.
    pub fn channel(name: &str, voice: bool, section: Option<&str>) -> Self {
        let detail = match (section, voice) {
            (None, true) => web!("channel.voice").to_owned(),
            (None, false) => web!("channel.text").to_owned(),
            (Some(section), voice) => {
                let form = if voice {
                    web_form!("confirm.voiceChannelIn")
                } else {
                    web_form!("confirm.textChannelIn")
                };
                language::filled(form, &[("section", section)])
            }
        };
        Self::Channel {
            name: name.into(),
            detail,
            voice,
        }
    }
    fn subject(&self) -> Subject<'_> {
        match self {
            Self::Person { name, handle, .. } => Subject::Row {
                name,
                detail: handle,
            },
            Self::Channel { name, detail, .. }
            | Self::Server { name, detail }
            | Self::Thing { name, detail, .. } => Subject::Row { name, detail },
            Self::Role { name, .. } => Subject::Row { name, detail: "" },
            Self::Quote { name, text, .. } => Subject::Quote { name, text },
            Self::Section { name, channels } => Subject::Section {
                name,
                channels: channels.as_deref().unwrap_or_default(),
                empty: if channels.is_some() {
                    web!("confirm.sectionEmpty")
                } else {
                    ""
                },
            },
        }
    }
}

/// What has to be given before the deed.
enum Blank {
    /// Why someone is banned, if anybody wants to say.
    Reason,
    /// The name of what goes, letter for letter.
    Name(String),
    /// The server's next owner, once picked: their name and role.
    Heir(Option<(String, String)>),
}
/// As long as a ban's reason may be, and a server's name.
const REASON_MOST: usize = 200;
const NAME_MOST: usize = 80;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Run {
    Asked,
    Runs,
    Failed,
}

/// What an input did to an open question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::chat_ops) enum Heard {
    Used,
    Answered(Answer),
    /// The closed list on it was pressed.
    List,
}

pub(in crate::chat_ops) struct Confirm<D> {
    pub deed: D,
    words: Words,
    /// The consequence, where it depends on what the question is about.
    detail: Option<String>,
    about: Option<About>,
    blank: Option<Blank>,
    /// What is typed into it.
    text: Draft,
    asking: Asking,
    run: Run,
}
impl<D> Confirm<D> {
    pub fn new(words: Words, deed: D) -> Self {
        Self {
            deed,
            words,
            detail: None,
            about: None,
            blank: None,
            text: Draft::default(),
            asking: Asking::new(false),
            run: Run::Asked,
        }
    }
    pub fn about(self, about: About) -> Self {
        Self {
            about: Some(about),
            ..self
        }
    }
    pub fn telling(self, detail: String) -> Self {
        Self {
            detail: Some(detail),
            ..self
        }
    }
    fn asks(self, blank: Blank) -> Self {
        Self {
            blank: Some(blank),
            asking: Asking::new(true),
            ..self
        }
    }
    /// It also takes a reason; one given where it was asked is already there.
    pub fn reason(self, given: &str) -> Self {
        let mut kept = self.asks(Blank::Reason);
        kept.fill(given.trim());
        kept
    }
    /// `name` has to be typed first.
    pub fn name(self, name: &str) -> Self {
        self.asks(Blank::Name(name.trim().into()))
    }
    /// Somebody has to be picked first.
    pub fn heir(self) -> Self {
        self.asks(Blank::Heir(None))
    }
    /// Somebody was, by their name and role.
    pub fn picked(&mut self, name: String, role: String) {
        self.blank = Some(Blank::Heir(Some((name, role))));
    }
    /// Whether the keyboard is on the list the next owner is picked from.
    pub fn on_list(&self) -> bool {
        self.asking.at == Stop::Field
            && self.run != Run::Runs
            && matches!(self.blank, Some(Blank::Heir(_)))
    }

    /// What was typed, trimmed.
    pub fn typed(&self) -> &str {
        self.text.body.trim()
    }
    /// The card stays while its deed runs.
    pub fn stays(&self) -> bool {
        !self.words.busy.is_empty()
    }
    pub fn runs(&self) -> bool {
        self.run == Run::Runs
    }
    pub fn start(&mut self) {
        self.run = Run::Runs;
    }
    /// The deed failed: the card says so, and the answers work again.
    pub fn refuse(&mut self) {
        self.run = Run::Failed;
    }

    fn question(&self) -> Question<'_> {
        let w = &self.words;
        let line = |label, hint, needs| Line { label, hint, needs };
        Question {
            title: w.title,
            detail: self.detail.as_deref().unwrap_or(w.detail),
            about: self.about.as_ref().map(About::subject),
            field: self.blank.as_ref().map(|blank| match blank {
                Blank::Reason => line(
                    web!("confirm.reasonLabel"),
                    web!("confirm.banHint"),
                    Needs::Nothing,
                ),
                Blank::Name(name) => line(
                    web!("srv.delete.field"),
                    "",
                    Needs::Match(self.typed() == name),
                ),
                Blank::Heir(heir) => {
                    line(web!("srv.transfer.pick"), "", Needs::Pick(heir.is_some()))
                }
            }),
            failed: (self.run == Run::Failed).then_some(w.failure),
            yes: if self.runs() { w.busy } else { w.yes },
            no: if w.yes.is_empty() {
                web!("common.close")
            } else {
                web!("common.cancel")
            },
            danger: w.danger,
            busy: self.runs(),
        }
    }
    pub fn laid(&self, window: (u32, u32)) -> Asked {
        self.asking.laid(&self.question(), window)
    }
    /// Text over the line, a hand over what can be pressed.
    pub fn cursor(&self, window: (u32, u32), pointer: Option<(i32, i32)>) -> Cursor {
        let l = self.laid(window);
        let on = |r: Option<Rect>| pointer.zip(r).is_some_and(|((x, y), r)| r.contains(x, y));
        let list = matches!(self.blank, Some(Blank::Heir(_)));
        if self.runs() {
            Cursor::Default
        } else if on(l.field) && !list {
            Cursor::Text
        } else if on(l.field) || on(Some(l.no)) || on(l.yes) {
            Cursor::Pointer
        } else {
            Cursor::Default
        }
    }
    /// The open question for a reader. `open`: what the open list on it has
    /// the keyboard on.
    pub fn read(&self, tree: &mut Snapshot, window: (u32, u32), open: Option<&str>) {
        let q = self.question();
        let l = self.asking.laid(&q, window);
        q.read(tree, &l, self.asking.at, Target::Question, |tree| {
            let Some(Blank::Heir(heir)) = &self.blank else {
                return tree.typed(&self.text, Wrap::One);
            };
            if let Some(list) = tree.items.last_mut() {
                let name = open.or(heir.as_ref().map(|(name, _)| name.as_str()));
                list.node
                    .set_value(name.unwrap_or(web!("srv.transfer.placeholder")));
                list.node.set_expanded(open.is_some());
            }
        });
    }
    /// A reader moved to `stop`.
    pub fn stand(&mut self, stop: Stop) -> bool {
        if !self.runs() {
            self.asking.at = stop;
        }
        !self.runs()
    }

    /// Types over what is selected, as far as the web's `maxlength` lets it.
    fn fill(&mut self, text: &str) {
        let most = match self.blank {
            Some(Blank::Reason) => REASON_MOST,
            _ => NAME_MOST,
        };
        let long = |t: &str| t.encode_utf16().count();
        let d = &mut self.text;
        let mut room = most.saturating_sub(long(&d.body) - long(&d.body[d.selection()]));
        let fits = |c: &char| {
            let fits = c.len_utf16() <= room;
            room = room.saturating_sub(c.len_utf16());
            fits
        };
        let text = text.replace(['\n', '\r', '\t'], " ");
        let text: String = (text.chars().filter(|c| !c.is_control()))
            .take_while(fits)
            .collect();
        if !text.is_empty() {
            d.insert(&text);
        }
    }
    /// An input for the line in `field`. Returns words to copy.
    fn write(&mut self, e: &Event, field: Rect, at: Option<(i32, i32)>, w: u32) -> Option<String> {
        if let Event::Text(text) = e {
            self.fill(text);
        }
        let d = &mut self.text;
        let pointed = at.map(|(x, _)| {
            let face = typed_face(w);
            let past = x - field.x - 14 + pushed(d, face, field);
            face.caret_at(&d.body, past.max(0) as u32)
        });
        match e {
            Event::Key(Key::SelectAll) => (d.anchor, d.caret) = (Some(0), d.body.len()),
            Event::Key(key @ (Key::Copy | Key::Cut)) => {
                let marked = d.body[d.selection()].to_owned();
                if *key == Key::Cut {
                    d.insert("");
                }
                return (!marked.is_empty()).then_some(marked);
            }
            Event::Key(k) | Event::Extend(k)
                if matches!(
                    k,
                    Key::Left | Key::Right | Key::Home | Key::End | Key::Backspace | Key::Delete
                ) =>
            {
                d.move_key(*k, matches!(e, Event::Extend(_)))
            }
            Event::Down => (d.anchor, d.caret) = (None, pointed.unwrap_or(d.caret)),
            Event::Move(..) => {
                d.anchor = Some(d.anchor.unwrap_or(d.caret));
                d.caret = pointed.unwrap_or(d.caret);
            }
            _ => {}
        }
        None
    }
    /// What is typed, or what an empty line says, and the caret.
    fn paint_typed(&self, s: &mut Surface, r: Rect, w: u32) {
        let (face, d) = (typed_face(w), &self.text);
        let inner = Rect::new(
            r.x + 14,
            r.y + 1,
            r.width.saturating_sub(28),
            r.height.saturating_sub(2),
        );
        let y = r.y + in_input(face.size(), r.height);
        let on = self.asking.at == Stop::Field;
        let left = inner.x - pushed(d, face, r);
        let x = |at: usize| left + face.caret_x(&d.body, at) as i32;
        let tall = face.size() + 6;
        s.with_clip(inner, |s| {
            let marked = d.selection();
            if on && !marked.is_empty() {
                let (from, to) = (x(marked.start), x(marked.end));
                let wide = (to - from).max(0) as u32;
                s.fill(Rect::new(from, y - 1, wide, tall), SOFT);
            }
            if d.body.is_empty() {
                let hint = match self.blank {
                    Some(Blank::Reason) => web!("confirm.reasonPlaceholder"),
                    _ => "",
                };
                face.draw(s, inner.x, y, hint, DIM);
            } else {
                face.draw(s, left, y, &d.body, INK);
            }
            if on && marked.is_empty() && !self.runs() {
                s.fill(Rect::new(x(d.caret), y - 1, 1, tall), INK);
            }
        });
    }
}
/// How far a line is pushed left to keep its caret in the box `r`.
fn pushed(d: &Draft, face: Face, r: Rect) -> i32 {
    let at = face.caret_x(&d.body, d.caret);
    at.saturating_sub(r.width.saturating_sub(30)) as i32
}

impl ChatScene {
    /// Gives an open question an input, all of which it takes.
    pub(in crate::chat_ops) fn hear_confirm<D>(&mut self, c: &mut Confirm<D>, e: &Event) -> Heard {
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => self.pointer = None,
            _ => {}
        }
        let window = (self.geometry.w, self.geometry.h);
        let mut asking = c.asking;
        let q = c.question();
        let l = asking.laid(&q, window);
        let reply = asking.hear(&q, &l, self.pointer, e);
        c.asking = asking;
        match reply {
            Reply::Answered(answer) => return Heard::Answered(answer),
            Reply::Field if matches!(c.blank, Some(Blank::Heir(_))) => {
                if matches!(e, Event::Up) && !c.runs() {
                    return Heard::List;
                }
            }
            Reply::Field => {
                if let Some(field) = l.field
                    && let Some(words) = c.write(e, field, self.pointer, window.0)
                {
                    self.action = Some(Action::Copy(words));
                }
            }
            Reply::Used => {}
        }
        Heard::Used
    }
    /// The open question on its card. Asked for every frame, so that a closed
    /// one leaves as it came. `open`: the list on it is open.
    pub(in crate::chat_ops) fn paint_confirm<D>(
        &self,
        s: &mut Surface,
        name: &str,
        confirm: Option<&Confirm<D>>,
        open: bool,
    ) {
        let window = (self.geometry.w, self.geometry.h);
        let asked = confirm.map(|c| {
            let q = c.question();
            let l = c.asking.laid(&q, window);
            (l.card, (c, q, l))
        });
        crate::dialog::show(
            s,
            name,
            &crate::dialog::QUESTION,
            self.appearance.tones.scrim_strong,
            asked,
            |s, (c, q, l)| {
                let (pointer, keyed) = (self.pointer.filter(|_| !open), self.keyboard_led());
                let state = |stop| c.asking.state(&l, stop, pointer, keyed);
                let kit = self.kit(Place::Dialog, ROOM);
                kit.question(s, &q, &l, state, |s, r| self.paint_about(s, r, &c.about));
                let Some(field) = l.field else { return };
                s.with_clip(l.body, |s| {
                    let Some(Blank::Heir(heir)) = &c.blank else {
                        return c.paint_typed(s, field, window.0);
                    };
                    let heir = heir.as_ref().map(|(name, role)| Offer {
                        detail: role,
                        ..Offer::new(name)
                    });
                    let hint = web!("srv.transfer.placeholder");
                    let mut at = state(Stop::Field);
                    at.off = c.runs();
                    at.focus &= keyed;
                    kit.select(s, field, heir.as_ref(), hint, open, at);
                });
            },
        );
    }
    /// The picture beside what a question is about, 36 px.
    fn paint_about(&self, s: &mut Surface, r: Rect, about: &Option<About>) {
        let kit = self.kit(Place::Dialog, ROOM);
        let sign = |s: &mut Surface, r: Rect, name, size: u32, ink| {
            let off = (r.width - size) as i32 / 2;
            icon(s, name, r.x + off, r.y + off, size, ink)
        };
        let letter = |s: &mut Surface, r: Rect, text: &str| {
            let face = Face::new(16, 500);
            let x = r.x + (r.width as i32 - face.width(text) as i32) / 2;
            face.draw(s, x, LineBox::centred(16, r.y, r.height), text, BODY)
        };
        match about {
            None | Some(About::Section { .. }) => {}
            Some(About::Person { id, .. } | About::Quote { id, .. }) => {
                self.person_face(s, r, id, None, FIELD)
            }
            Some(About::Server { .. }) => self.server_mark(s, r, 11, Face::new(13, 700)),
            Some(About::Channel { voice: true, .. }) => {
                kit.tile(s, r, |s, r| sign(s, r, "speaker", 16, BODY))
            }
            Some(About::Channel { .. }) => kit.tile(s, r, |s, r| letter(s, r, "#")),
            Some(About::Role { mark, color, .. }) => {
                kit.tile(s, r, |s, r| sign(s, r, mark, 18, *color))
            }
            Some(About::Thing { sign: of, .. }) => kit.tile(s, r, |s, r| match of {
                Sign::Icon(name) => sign(s, r, name, 18, BODY),
                Sign::Glyph(glyph) => letter(s, r, glyph),
                Sign::Emoji(code) => {
                    crate::images::draw_emoji(s, &self.images.emoji, code, r);
                }
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORDS: Words = Words {
        title: "Zbanować tę osobę?",
        detail: "Nie wróci na serwer.",
        yes: "Zbanuj",
        busy: "Banowanie…",
        failure: "Nie udało się.",
        danger: true,
    };
    fn scene() -> ChatScene {
        ChatScene::new(1280, 800, 1)
    }

    #[test]
    fn a_reason_takes_two_hundred_letters_and_the_pointer_marks_them() {
        let mut c = scene();
        let mut asked = Confirm::new(WORDS, ()).reason("  za spam ");
        assert_eq!(asked.typed(), "za spam");
        let mut hear = |asked: &mut _, e| c.hear_confirm(asked, &e);
        hear(&mut asked, Event::Key(Key::SelectAll));
        hear(&mut asked, Event::Text("ą\nb".into()));
        assert_eq!(asked.typed(), "ą b");
        hear(&mut asked, Event::Text("x".repeat(300)));
        assert_eq!(asked.typed().chars().count(), 200);
        // Dragged over from past its end to before its first letter.
        let field = asked.laid((1280, 800)).field.unwrap();
        hear(&mut asked, Event::Key(Key::SelectAll));
        hear(&mut asked, Event::Text("spam".into()));
        hear(&mut asked, Event::Move(field.x + 200, field.y + 20));
        hear(&mut asked, Event::Down);
        hear(&mut asked, Event::Move(field.x + 2, field.y + 90));
        hear(&mut asked, Event::Up);
        hear(&mut asked, Event::Key(Key::Copy));
        assert_eq!(c.take_action(), Some(Action::Copy("spam".into())));
        // Enter in the line answers.
        let enter = Event::Key(Key::Submit);
        assert_eq!(
            c.hear_confirm(&mut asked, &enter),
            Heard::Answered(Answer::Yes)
        );
    }

    #[test]
    fn a_running_deed_keeps_its_card_and_a_failure_frees_it() {
        let mut c = scene();
        let mut asked = Confirm::new(WORDS, ()).reason("");
        asked.start();
        let escape = Event::Key(Key::Escape);
        assert_eq!(c.hear_confirm(&mut asked, &escape), Heard::Used);
        c.hear_confirm(&mut asked, &Event::Text("x".into()));
        assert_eq!((asked.typed(), asked.question().yes), ("", WORDS.busy));
        asked.refuse();
        assert_eq!(asked.question().failed, Some(WORDS.failure));
        assert_eq!(
            c.hear_confirm(&mut asked, &escape),
            Heard::Answered(Answer::No)
        );
    }

    #[test]
    fn a_name_answers_only_letter_for_letter() {
        let mut c = scene();
        let mut asked = Confirm::new(WORDS, ()).name("Ognisko");
        let enter = Event::Key(Key::Submit);
        let yes = Heard::Answered(Answer::Yes);
        for (typed, answer) in [("ognisko", Heard::Used), ("  Ognisko ", yes)] {
            c.hear_confirm(&mut asked, &Event::Key(Key::SelectAll));
            c.hear_confirm(&mut asked, &Event::Text(typed.into()));
            assert_eq!(c.hear_confirm(&mut asked, &enter), answer, "{typed}");
        }
    }
}
