//! A question kept until its answer is in (`confirmations.ts`): its words,
//! the one thing it is about, the line it takes and how its deed goes.
//! Whoever asks keeps a [`Confirm`] with the deed and gives it every input.
//! No title names what the question is about: that is the row under it.
use super::card::{Entry, type_in};
use super::*;
use crate::accessibility::{Snapshot, Target, typed::Wrap};
use crate::controls::{
    Answer, Asked, Asking, Choice as Offer, Line, Needs, Place, Question, Reply, Screen, Stop,
    Subject, typed_face,
};
use crate::editor::Clicks;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, LineBox};

#[derive(Clone, Copy)]
pub(crate) struct Words {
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
    /// A bot is blocked for its private conversation, which is all there is
    /// with it.
    pub fn block_bot() -> Self {
        Self {
            title: tr!(
                "Zablokować tego bota?",
                "Block this bot?",
                "Diesen Bot blockieren?"
            ),
            detail: tr!(
                "Prywatna rozmowa z nim kończy się i znika z listy. Wróci, gdy odblokujesz bota.",
                "Your private conversation with it ends and leaves the list. It comes back when you unblock the bot.",
                "Ihr privates Gespräch mit ihm endet und verschwindet aus der Liste. Es kommt zurück, wenn Sie den Bot entsperren."
            ),
            ..Self::block()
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
pub(crate) enum About {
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
pub(crate) enum Sign {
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
pub(crate) enum Heard {
    Used,
    Answered(Answer),
    /// The closed list on it was pressed.
    List,
}

pub(crate) struct Confirm<D> {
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
    pub fn laid(&self, screen: Screen) -> Asked {
        self.asking.laid(&self.question(), screen)
    }
    /// Text over the line, a hand over what can be pressed.
    pub fn cursor(&self, screen: Screen, pointer: Option<(i32, i32)>) -> Cursor {
        let l = self.laid(screen);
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
    pub fn read(&self, tree: &mut Snapshot, screen: Screen, open: Option<&str>) {
        let q = self.question();
        let l = self.asking.laid(&q, screen);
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
        let mut text = text.replace(['\n', '\r', '\t'], " ");
        text.retain(|c| !c.is_control());
        type_in(&mut self.text, &text, most);
    }
    /// An input for the line in `field`. Returns words to copy.
    fn write(
        &mut self,
        e: &Event,
        field: Rect,
        at: Option<(i32, i32)>,
        screen: Screen,
        clicks: &mut Clicks,
    ) -> Option<String> {
        self.text.remember();
        if let Event::Text(text) = e {
            self.fill(text);
        }
        if matches!(e, Event::Down | Event::Move(..))
            && let Some(at) = at
        {
            let (words, entry) = self.entry(field, screen);
            let under = entry.under(words, true, at);
            self.text.pick(match e {
                Event::Down => clicks.press(&under),
                _ => clicks.drag(&under),
            });
        }
        let d = &mut self.text;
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
                    Key::Left
                        | Key::Right
                        | Key::Home
                        | Key::End
                        | Key::Backspace
                        | Key::Delete
                        | Key::Undo
                        | Key::Redo
                        | Key::Far(_)
                ) =>
            {
                d.key_at(field, Hand::ONE, *k, matches!(e, Event::Extend(_)));
            }
            _ => {}
        }
        None
    }
    /// What is typed in the line in `field`, or what an empty one says, and
    /// the box of the words.
    fn entry(&self, field: Rect, screen: Screen) -> (Rect, Entry<()>) {
        let hint = match self.blank {
            Some(Blank::Reason) => web!("confirm.reasonPlaceholder"),
            _ => "",
        };
        // The tick of a name that matches stands at the end.
        let tick = matches!(&self.blank, Some(Blank::Name(name)) if self.typed() == name);
        let room = field.width.saturating_sub(if tick { 15 + 41 } else { 30 });
        let words = Rect::new(field.x + 15, field.y, room, field.height);
        let entry = Entry::new((), Some(&self.text), hint, typed_face(screen));
        (words, entry)
    }
    /// Where an input method puts its window, while the line has the keyboard.
    pub fn ime(&self, screen: Screen, words: &str) -> Option<(i32, i32)> {
        let line = matches!(self.blank, Some(Blank::Reason | Blank::Name(_)));
        if !line || self.asking.at != Stop::Field || self.runs() {
            return None;
        }
        let (r, entry) = self.entry(self.laid(screen).field?, screen);
        Some(entry.composing(words).caret_foot(r))
    }
}

impl ChatScene {
    /// Gives an open question an input, all of which it takes.
    pub(crate) fn hear_confirm<D>(&mut self, c: &mut Confirm<D>, e: &Event) -> Heard {
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => self.pointer = None,
            _ => {}
        }
        if self.hear_composing(e) {
            return Heard::Used;
        }
        let screen = self.screen();
        let mut asking = c.asking;
        let q = c.question();
        let l = asking.laid(&q, screen);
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
                    && let Some(words) = c.write(e, field, self.pointer, screen, &mut self.clicks)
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
    pub(crate) fn paint_confirm<D>(
        &self,
        s: &mut Surface,
        name: &str,
        confirm: Option<&Confirm<D>>,
        open: bool,
    ) {
        let screen = self.screen();
        let asked = confirm.map(|c| {
            let q = c.question();
            let l = c.asking.laid(&q, screen);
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
                        let (words, entry) = c.entry(field, screen);
                        let on = c.asking.at == Stop::Field && !c.runs();
                        return self.paint_entry(s, words, &entry, on);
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
            // `.tile` has a line-height of 1.
            face.draw(
                s,
                x,
                LineBox::centred_in(16, 1600, r.y, r.height),
                text,
                BODY,
            )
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

    /// The tile has a line-height of 1, unlike the page around it.
    #[test]
    fn a_channels_sign_stands_in_its_tile_as_in_the_browser() {
        let about = About::Channel {
            name: String::new(),
            detail: String::new(),
            voice: false,
        };
        let mut s = Surface::new(60, 60);
        scene().paint_about(&mut s, Rect::new(10, 10, 36, 36), &Some(about));
        let red = |x: usize, y: usize| s.pixels()[4 * (60 * y + x)];
        let ground = red(14, 28);
        let inked = |y: &usize| (16..40).any(|x| red(x, *y) > ground + 40);
        assert_eq!((10..46).rev().find(inked), Some(33));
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
        // It is taken back, and put there again.
        hear(&mut asked, Event::Key(Key::Undo));
        assert_eq!(asked.typed(), "ą b");
        hear(&mut asked, Event::Key(Key::Redo));
        assert_eq!(asked.typed().chars().count(), 200);
        // Dragged over from past its end to before its first letter.
        let screen = Screen::of(1280, 800);
        let field = asked.laid(screen).field.unwrap();
        hear(&mut asked, Event::Key(Key::SelectAll));
        hear(&mut asked, Event::Text("spam".into()));
        hear(&mut asked, Event::Move(field.x + 200, field.y + 20));
        hear(&mut asked, Event::Down);
        hear(&mut asked, Event::Move(field.x + 2, field.y + 90));
        hear(&mut asked, Event::Up);
        hear(&mut asked, Event::Key(Key::Copy));
        assert_eq!(c.take_action(), Some(Action::Copy("spam".into())));
        // An input method writes over the line, until the deed runs.
        let (x, y) = asked.ime(screen, "").unwrap();
        assert!(field.contains(x, y));
        assert!(asked.ime(screen, "にほ").unwrap().0 > x);
        // Enter in the line answers.
        let enter = Event::Key(Key::Submit);
        assert_eq!(
            c.hear_confirm(&mut asked, &enter),
            Heard::Answered(Answer::Yes)
        );
    }

    #[test]
    fn a_second_press_takes_a_word_of_the_line() {
        let mut c = scene();
        let mut asked = Confirm::new(WORDS, ()).reason("za spam");
        let field = asked.laid(Screen::of(1280, 800)).field.unwrap();
        let (x, y) = (field.x + 17, field.y + 20);
        c.clicks.hear(&Event::Move(x, y), 0);
        c.hear_confirm(&mut asked, &Event::Move(x, y));
        for _ in 0..2 {
            c.clicks.hear(&Event::Down, 0);
            c.hear_confirm(&mut asked, &Event::Down);
            c.hear_confirm(&mut asked, &Event::Up);
        }
        c.hear_confirm(&mut asked, &Event::Key(Key::Copy));
        assert_eq!(c.take_action(), Some(Action::Copy("za".into())));
    }

    #[test]
    fn a_running_deed_keeps_its_card_and_a_failure_frees_it() {
        let mut c = scene();
        let mut asked = Confirm::new(WORDS, ()).reason("");
        asked.start();
        assert!(asked.ime(Screen::of(1280, 800), "").is_none());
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
