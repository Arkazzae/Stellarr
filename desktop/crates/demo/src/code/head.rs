//! The head a message's box has over code (`ComposerCodeHead`): the
//! language, how to send it or, near the limit, how much room is left, and
//! the way out; and the list the language is picked from
//! (`CodeLanguagePicker`).
use super::draft::MOST;
use super::keys::Typed;
use super::languages::Language;
use super::*;
use crate::composer::{Fit, Look, Site, Strip};
use crate::controls::{Choice, Pick, Place, Spot};
use crate::language::{filled, plural};
use accesskit::{HasPopup, Node, Toggled};
use stellarr_client::chat_ops::MAX_ATTACHMENTS;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{BASE, FAST, Pose};
use stellarr_ui::text::{Face, LineBox};

const NAME: Face = Face::new(13, 550);
const GUESS: Face = Face::new(13, 400);
const HINT: Face = Face::new(12, 400);
const KEY: Face = Face::new(11, 400);
/// Left of the language's name, up to its caret, the caret and right of it.
const ROUND: (u32, u32, u32, u32) = (9, 6, 14, 5);
/// Between the language and what the code looks like.
const BESIDE: u32 = 8;
/// The narrowest box that says how to send.
const ROOM_FOR_KEYS: u32 = 553;

/// Where the parts of the head stand.
pub(crate) struct Head {
    /// All of it, inside the box's edge, with the rule at its foot.
    pub bar: Rect,
    pub picker: Rect,
    /// None over code that is too long for a message of words.
    pub close: Option<Rect>,
}
/// What the head takes of the box.
pub(crate) fn height(fit: Fit) -> u32 {
    if fit.compact { 48 } else { 40 }
}
pub(crate) fn head(frame: Rect, draft: &Draft, fit: Fit) -> Head {
    let bar = Rect::new(
        frame.x + 1,
        frame.y + 1,
        frame.width.saturating_sub(2),
        height(fit),
    );
    let (left, right, tall, cross) = if fit.compact {
        (6, 4, 44, 44)
    } else {
        (10, 8, 28, 30)
    };
    // A half pixel left over goes above.
    let at = |x, wide, high: u32| {
        let over = (bar.height - high) as i32 / 2;
        Rect::new(x, bar.y + over, wide, high)
    };
    let (name, guess) = named(draft);
    let guess = if guess.is_empty() {
        0
    } else {
        BESIDE + GUESS.width(guess)
    };
    let (before, gap, caret, after) = ROUND;
    let wide = before + NAME.width(name) + guess + gap + caret + after;
    let end = bar.x + bar.width as i32 - right;
    Head {
        bar,
        picker: at(bar.x + left, wide, tall),
        close: (!draft.outgrown()).then(|| at(end - cross as i32, cross, cross)),
    }
}
/// Where a box of code may stand: on `bottom`, up to `most` high, in a
/// window `window` high.
pub(crate) struct Space {
    pub x: i32,
    pub bottom: i32,
    pub width: u32,
    pub window: u32,
    pub most: u32,
}
/// The box over `draft`, with its field, `actions` buttons and send, which is
/// `send` wide or, with None, folded away. The buttons stand beside the last
/// line, and in a narrow window in a row of their own under the field.
pub(crate) fn lay(
    space: Space,
    (draft, hand): (&Draft, Hand),
    fit: Fit,
    actions: usize,
    send: Option<u32>,
) -> (Rect, Strip) {
    let Space {
        x, bottom, width, ..
    } = space;
    let (size, go) = fit.buttons();
    let (size_px, go_px) = (size as i32, go as i32);
    let side = if fit.compact { 9 } else { 11 };
    let (right, foot) = (x + width as i32 - side, bottom - side);
    let send_x = right - send.unwrap_or(go) as i32;
    let step = size_px + if fit.compact { 6 } else { 2 };
    let first = if fit.compact {
        x + side
    } else {
        let end = if send.is_some() { send_x - 2 } else { right };
        end - actions as i32 * step + 2
    };
    let left = x + 13 + hand.gutter(draft);
    // The head with the box's edge over it, what stands over the field, and
    // all that stands under it.
    let over = 1 + height(fit) + 10;
    let under = side as u32 + if fit.compact { 6 + size } else { 0 };
    let end = if fit.compact {
        x + width as i32 - 13
    } else {
        first - 8
    };
    let wide = (end - left).max(1) as u32;
    let most = space.most.saturating_sub(over + under);
    let field = hand.grown_code(draft, wide, space.window, most);
    let least = if fit.compact {
        0
    } else {
        1 + height(fit) + size
    };
    let tall = (over + field).max(least) + under;
    let actions = (0..actions as i32).map(|i| {
        let x = first + i * step;
        Rect::new(x, foot - size_px, size, size)
    });
    let strip = Strip {
        lead: Rect::default(),
        text: Rect::new(left, bottom - (under + field) as i32, wide, field),
        actions: actions.collect(),
        send: Rect::new(send_x, foot - go_px, send.unwrap_or(go), go),
    };
    (Rect::new(x, bottom - tall as i32, width, tall), strip)
}
/// The language a draft is in, and what "Automatic" stands for in it.
fn named(draft: &Draft) -> (&'static str, &'static str) {
    match draft.code.language {
        Some(language) => (language.label(), ""),
        None => (
            web!("code.automatic"),
            draft.looks_like().map_or("", Language::label),
        ),
    }
}
/// "Automatic" with what that is now, plain text, and the languages under a
/// caption of their own.
fn languages(draft: &Draft) -> Vec<Choice<'static>> {
    let looks = draft.looks_like().map_or("", Language::label);
    let auto = Choice {
        detail: looks,
        ..Choice::new(web!("code.automatic"))
    };
    let named = Language::all().enumerate().map(|(i, language)| Choice {
        group: (i == 1).then(|| web!("code.languages")),
        ..Choice::new(language.label())
    });
    std::iter::once(auto).chain(named).collect()
}
/// `toLocaleString()` of a count.
fn grouped(count: u64) -> String {
    let digits = count.to_string();
    let (mark, least) = match language::current() {
        language::Locale::Pl => ('\u{a0}', 5),
        language::Locale::En => (',', 4),
        language::Locale::De => ('.', 4),
    };
    if digits.len() < least {
        return digits;
    }
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(mark)
        }
        out.push(digit)
    }
    out
}
/// How much the code may still grow, once less than a tenth is left, or how
/// much too long it is; and whether it is too long.
fn counter(draft: &Draft) -> Option<(String, bool)> {
    let room = draft.code_room();
    if room >= MOST as i64 / 10 {
        return None;
    }
    let count = room.unsigned_abs();
    let form = if room < 0 {
        let many = web_form!("composer.codeOver.many");
        plural(
            count,
            [
                web_form!("composer.codeOver.one"),
                web_form!("composer.codeOver.few"),
                many,
            ],
            [web_form!("composer.codeOver.one"), many],
            [web_form!("composer.codeOver.one"), many],
        )
    } else {
        let many = web_form!("composer.codeLeft.many");
        plural(
            count,
            [
                web_form!("composer.codeLeft.one"),
                web_form!("composer.codeLeft.few"),
                many,
            ],
            [web_form!("composer.codeLeft.one"), many],
            [web_form!("composer.codeLeft.one"), many],
        )
    };
    Some((filled(form, &[("count", &grouped(count))]), room < 0))
}
/// The key held with Enter to send.
const SEND_KEY: &str = if cfg!(target_os = "macos") {
    "⌘"
} else {
    "Ctrl"
};
/// What a reader hears of the field: its keys and the room left in it.
pub(crate) fn told(draft: &Draft) -> String {
    let keys = tr_fmt!(
        "Enter dodaje nową linię, {}+Enter wysyła. Tab wcina wiersze, Shift+Tab je cofa.",
        "Enter adds a new line and {}+Enter sends. Tab indents lines and Shift+Tab outdents them.",
        "Enter fügt eine neue Zeile hinzu, {}+Enter sendet. Tab rückt Zeilen ein, Shift+Tab rückt sie aus.",
        SEND_KEY
    );
    match counter(draft) {
        Some((counter, _)) => format!("{keys} {counter}"),
        None => keys,
    }
}

impl ChatScene {
    /// The code in the box on screen.
    pub(super) fn boxed_code(&self) -> Option<&Draft> {
        let (shown, draft) = if self.social.open {
            (self.dm_composing(), Some(&self.social.field))
        } else if self.panel.reading() {
            (!self.taping_thread(), self.thread_draft())
        } else {
            let shown = !self.no_text() && !self.taping();
            (shown, Some(&self.room().draft))
        };
        draft.filter(|draft| shown && !self.commanding() && draft.is_code())
    }
    /// The box on screen with code in it, and that code.
    pub(crate) fn code_box(&self) -> Option<(Rect, &Draft)> {
        let draft = self.boxed_code()?;
        let frame = if self.social.open {
            self.talk_box().0
        } else if self.panel.reading() {
            self.thread_box(self.thread_rect()).frame
        } else {
            self.geometry.field
        };
        Some((frame, draft))
    }
    /// The language and the × over the code in the box on screen.
    pub(crate) fn code_buttons(&self) -> Option<(Rect, Option<Rect>)> {
        let (frame, draft) = self.code_box()?;
        let Head { picker, close, .. } = head(frame, draft, self.fit());
        Some((picker, close))
    }
    /// What a reader hears of a button round code beside its name.
    pub(crate) fn code_state(&self, c: Control, node: &mut Node) {
        let code = self.code_box();
        match (c, code) {
            (Control::CodeMode, code) => node.set_toggled(Toggled::from(code.is_some())),
            (Control::Language, Some((_, draft))) => {
                node.set_has_popup(HasPopup::Listbox);
                node.set_expanded(self.shell.code_list.is_open());
                node.set_value(self.code_list_lit().unwrap_or(named(draft).0));
            }
            (Control::Attach, Some(_)) => {
                if let Some(told) = self.file_told() {
                    node.set_disabled();
                    node.set_description(told);
                }
            }
            _ => {}
        }
    }
    /// What the channel's field makes of `event` while it holds code and has
    /// the keyboard. None once that is done.
    pub(crate) fn code_typed(&mut self, event: Event) -> Option<Event> {
        let room = &mut self.rooms[self.active];
        let long = room.draft.body.len();
        let typed = room.draft.type_code(&event);
        if room.draft.body.len() != long {
            room.refusal.clear();
            self.relayout();
        }
        Some(match typed {
            Typed::Spent => return None,
            Typed::On => event,
            Typed::Line => Event::Text("\n".into()),
            Typed::Send => Event::Key(Key::Submit),
        })
    }
    /// The keyboard is on the language of the code on screen, with nothing
    /// over it.
    fn language_keyed(&self) -> bool {
        let on = if self.social.open {
            self.language_focused()
        } else if self.panel.reading() {
            self.thread_tool_keyed(Control::Language)
        } else {
            self.focus.focused == Some(Control::Language)
        };
        on && !self.keys_over_field() && self.code_box().is_some()
    }
    /// The draft in the box on screen.
    fn code_draft(&mut self) -> Option<&mut Draft> {
        if self.social.open {
            return Some(&mut self.social.field);
        }
        if self.panel.reading() {
            let (room, root) = self.panel.thread_place()?;
            return Some(self.threads.draft_mut(room, root));
        }
        Some(&mut self.rooms.get_mut(self.active)?.draft)
    }
    /// Writes the draft on screen as code, or as words again. Neither the
    /// formatting bar nor the emoji have anything to offer code.
    pub(crate) fn write_code(&mut self, on: bool) {
        let Some(draft) = self.code_draft() else {
            return;
        };
        draft.code.on = on;
        self.shell.code_list.close();
        self.shut_format();
        if self.social.open {
            self.talk_rewritten()
        }
        self.enter_keys();
        self.refit();
    }
    fn shut_format(&mut self) {
        self.social.format = false;
        self.shell.format = false;
        self.show_thread_format(false);
    }
    /// The code button.
    pub(crate) fn toggle_code(&mut self) {
        let on = self.code_box().is_some();
        self.write_code(!on)
    }
    /// **/code**: the editor in the language that was named, or in the one
    /// the code looks like.
    pub(crate) fn enter_code(&mut self, language: &str) {
        if let Some(draft) = self.code_draft() {
            draft.code.language = Language::named(language)
        }
        self.write_code(true)
    }
    /// Why the plus over code adds no file here, or nothing while it does.
    pub(crate) fn file_told(&self) -> Option<&'static str> {
        if self.social.open {
            return match self.talk_files() {
                Some(told) => told.err(),
                None => Some(web!("composer.noPrivateAttachments")),
            };
        }
        let Some(place) = self.chip_place() else {
            return Some(web!("composer.addAttachment"));
        };
        let full = self.chips.list(place).len() >= MAX_ATTACHMENTS;
        full.then(|| web!("composer.attachmentLimit"))
    }
    /// The plus over code: a slash there is code, so it is for files alone.
    pub(crate) fn code_file(&mut self) {
        if self.file_told().is_none() {
            self.action = Some(Action::Browse)
        }
    }
    /// Lists the languages, or closes the list.
    pub(crate) fn ask_language(&mut self) {
        if self.shell.code_list.is_open() {
            return self.shell.code_list.close();
        }
        let Some((_, draft)) = self.code_box() else {
            return;
        };
        let chosen = chosen(draft);
        self.pointer = self.list_pointer();
        self.shell.code_list.show_quiet(Some(chosen))
    }
    fn draft_language_spot<T>(&self, then: impl FnOnce(&Spot) -> T) -> Option<T> {
        let (frame, draft) = self.code_box()?;
        let choices = languages(draft);
        Some(then(&Spot {
            field: head(frame, draft, self.fit()).picker,
            choices: &choices,
            chosen: Some(chosen(draft)),
            screen: self.screen(),
            pointer: self.pointer,
        }))
    }
    /// Where the open list lies.
    pub(crate) fn code_list_card(&self) -> Option<Rect> {
        let list = &self.shell.code_list;
        self.draft_language_spot(|at| list.card(at)).flatten()
    }
    /// The language the arrows are on in the open list.
    pub(crate) fn code_list_lit(&self) -> Option<&'static str> {
        let list = &self.shell.code_list;
        let (_, draft) = self.code_box().filter(|_| list.is_open())?;
        languages(draft).get(list.lit()).map(|choice| choice.label)
    }
    pub(crate) fn paint_code_list(&self, s: &mut Surface) {
        if self.shell.code_list.is_open() {
            self.draft_language_spot(|at| {
                let kit = self.kit(Place::Room, ROOM);
                kit.list(s, &self.shell.code_list, at)
            });
        }
    }
    /// The open list has every event first, and the closed one the keys
    /// while its field has the keyboard.
    pub(crate) fn code_list_event(&mut self, e: &Event, now_ms: u64) -> bool {
        let open = self.shell.code_list.is_open();
        let keys = matches!(e, Event::Key(_) | Event::Text(_));
        if !open && !(keys && self.language_keyed()) {
            return false;
        }
        // The keys that open a closed list open this one's.
        let opens = match e {
            Event::Key(key) => matches!(key, Key::Down | Key::Up | Key::Enter | Key::Submit),
            Event::Text(text) => text == " ",
            _ => false,
        };
        if !open && opens {
            self.ask_language();
            return true;
        }
        if let Event::Move(x, y) = e {
            self.pointer = Some((*x, *y));
        }
        let picker = self.draft_language_spot(|at| at.field);
        let mut list = std::mem::take(&mut self.shell.code_list);
        let pick = self.draft_language_spot(|at| list.event(e, at, now_ms));
        self.shell.code_list = list;
        let Some(pick) = pick else {
            // The box is gone or holds words.
            self.shell.code_list.close();
            return false;
        };
        if let Pick::Chosen(n) = pick
            && let Some(draft) = self.code_draft()
        {
            draft.code.language = n.checked_sub(1).and_then(|n| Language::all().nth(n));
            self.refit();
        }
        // A choice made in the open list hands the keys to the code: left
        // here, the next letters would jump to another language.
        let made = match (pick, e) {
            (Pick::Chosen(_), _) => true,
            (Pick::Closed, Event::Key(Key::Escape)) => false,
            (Pick::Closed, Event::Up) => {
                let at = self.pointer.zip(picker);
                !at.is_some_and(|((x, y), r)| r.contains(x, y))
            }
            (pick, _) => pick == Pick::Closed,
        };
        if open && made {
            self.enter_keys();
        }
        pick != Pick::Ignored
    }
    pub(crate) fn paint_code_head(
        &self,
        s: &mut Surface,
        site: Site,
        look: impl Fn(Control) -> Look,
    ) {
        let Some((frame, draft)) = self.code_box() else {
            return;
        };
        let tones = &self.appearance.tones;
        let fit = self.fit();
        let Head { bar, picker, close } = head(frame, draft, fit);
        s.border_end(
            Rect::new(bar.x, bar.y + bar.height as i32 - 1, bar.width, 1),
            tones.line_subtle,
        );
        // Text stands in the middle of what the rule leaves.
        let line = |size| LineBox::in_head(size, 160 * size, bar.y, bar.height);

        let at = look(Control::Language);
        let open = self.shell.code_list.is_open();
        let ground = if at.hover || open {
            tones.surface_hover
        } else {
            Color::default()
        };
        let ground = s.ease("composer.code.language", site, ground, FAST);
        let radius = 10;
        s.rounded(picker, radius, ground);
        if at.focus {
            self.rail_ring(s, picker, radius, 2, false)
        }
        let (name, guess) = named(draft);
        let x = picker.x + ROUND.0 as i32;
        NAME.draw(s, x, line(13), name, INK);
        if !guess.is_empty() {
            let x = x + (NAME.width(name) + BESIDE) as i32;
            GUESS.draw(s, x, line(13), guess, DIM);
        }
        let caret = Rect::new(
            picker.x + picker.width as i32 - (ROUND.2 + ROUND.3) as i32,
            picker.y + (picker.height as i32 - 14) / 2,
            14,
            14,
        );
        let turn = if open { 180. } else { 0. };
        let turn = s.ease("composer.code.caret", site, turn, BASE);
        s.group(Pose::REST.turned(turn), caret, |s| {
            icon(s, "caret", caret.x, caret.y, 14, DIM)
        });

        if let Some(r) = close {
            let look = look(Control::CodeOff);
            let (ground, ink) = if look.hover {
                (OVER, INK)
            } else {
                (Color::default(), DIM)
            };
            let ground = s.ease("composer.code.close.back", site, ground, FAST);
            let ink = s.ease("composer.code.close.ink", site, ink, FAST);
            s.rounded(r, 6, ground);
            if look.focus {
                self.rail_ring(s, r, 6, 2, false)
            }
            let inset = (r.width as i32 - 16) / 2;
            icon(s, "x", r.x + inset, r.y + inset, 16, ink);
        }
        let right = close.map_or(bar.x + bar.width as i32 - 8, |r| r.x - 8);
        // Near the limit the count is what matters, and it takes the
        // hint's place.
        if let Some((words, over)) = counter(draft) {
            let ink = if over { RED } else { tones.warn_text };
            let x = right - HINT.width(&words) as i32;
            HINT.draw(s, x, line(12), &words, ink);
        } else if !fit.compact && frame.width >= ROOM_FOR_KEYS {
            let (new, sends) = (
                web!("composer.codeKeysNewLine"),
                web!("composer.codeKeysSend"),
            );
            let words = [
                (true, "Enter".into()),
                (false, format!(" {new}, ")),
                (true, SEND_KEY.into()),
                (false, "+".into()),
                (true, "Enter".into()),
                (false, format!(" {sends}")),
            ];
            self.paint_code_keys(s, right, line(12), &words)
        }
    }
    /// Words with keys among them, `<kbd>`, that end at `right`.
    fn paint_code_keys(
        &self,
        s: &mut Surface,
        right: i32,
        line: LineBox,
        words: &[(bool, String)],
    ) {
        let wide = |(key, words): &(bool, String)| match key {
            true => KEY.width(words) + 12,
            false => HINT.width(words),
        };
        let mut x = right - words.iter().map(wide).sum::<u32>() as i32;
        // An ascent of 11 px over the letters' baseline and a descent of 3
        // under it, with a pixel of padding and one of edge.
        let top = line.top(12, s.scale()) + stellarr_ui::text::baseline(12) - 13;
        for part in words {
            let wide = wide(part);
            if part.0 {
                let r = Rect::new(x, top, wide, 18);
                s.rounded(r, 4, PANEL);
                s.border(r, 4, 1, LINE);
                KEY.draw(s, x + 6, line, &part.1, BODY);
            } else {
                HINT.draw(s, x, line, &part.1, DIM);
            }
            x += wide as i32;
        }
    }
}
/// The place of a draft's language in [languages].
fn chosen(draft: &Draft) -> usize {
    let place = |language| Language::all().position(|other| other == language);
    let place = draft.code.language.and_then(place);
    place.map_or(0, |n| n + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The count takes the place of the keys once a tenth is left, and says
    /// how much is too much, fence and all.
    #[test]
    fn the_head_counts_what_is_left_near_the_limit() {
        language::sign_in(language::Locale::Pl);
        // "```rust", the last "```" and two ends of lines.
        let of = |code| Draft::put_back(&"a".repeat(code), Some("rust"));
        assert_eq!(counter(&of(MOST - 12 - MOST / 10)), None);
        let near = of(MOST - 12 - MOST / 10 + 1);
        let left = filled(web_form!("composer.codeLeft.many"), &[("count", "9999")]);
        assert_eq!(counter(&near), Some((left, false)));
        let full = of(MOST - 12);
        assert_eq!(full.code_room(), 0);
        assert_eq!(Draft::refused(&full.content()), None);
        let over = of(MOST - 11);
        assert!(counter(&over).unwrap().1);
        assert!(Draft::refused(&over.content()).is_some());
        assert!(told(&over).ends_with(&counter(&over).unwrap().0));
    }

    #[test]
    fn a_count_is_grouped_as_its_language_groups_it() {
        language::sign_in(language::Locale::Pl);
        assert_eq!(grouped(1234), "1234");
        assert_eq!(grouped(12_345), "12\u{a0}345");
        language::sign_in(language::Locale::En);
        assert_eq!(grouped(1234), "1,234");
        assert_eq!(grouped(200_000), "200,000");
    }
}
