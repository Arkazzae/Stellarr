//! The two words a true-or-false argument is typed as, over its field, for
//! the web's `datalist`. As in Chrome a press in the field, typing and an
//! arrow open the list, not the keys' coming to the field, and it holds the
//! words that have in them what is typed. Enter takes a word once one is lit,
//! and runs the command before that.
use super::people::{RISE, floating, inside};
use super::*;
use stellarr_ui::text::LineBox;

/// `BOT_BOOLEAN_WORDS`, the same in every language.
const WORDS: [&str; 2] = ["true", "false"];
const FACE: Face = Face::new(13, 400);
const PAD: i32 = 6;
const LEAST: u32 = 96;

#[derive(Default)]
pub(super) struct Offer {
    open: bool,
    lit: Option<usize>,
    pressed: Option<usize>,
}
impl Offer {
    /// Open or put away, with no word lit.
    pub fn of(open: bool) -> Self {
        Self {
            open,
            ..Self::default()
        }
    }
}
/// The list on screen.
struct Laid {
    card: Rect,
    words: Vec<&'static str>,
    row: i32,
}
impl Laid {
    fn row(&self, i: usize) -> Rect {
        let v = inside(self.card);
        Rect::new(
            v.x + PAD,
            v.y + PAD + i as i32 * self.row,
            v.width.saturating_sub(2 * PAD as u32),
            self.row as u32,
        )
    }
    fn at(&self, (x, y): (i32, i32)) -> Option<usize> {
        (0..self.words.len()).find(|&i| self.row(i).contains(x, y))
    }
}

/// A list's name, its place, the picked row, and every row's place and words.
type Spoken<'a> = (&'a str, Rect, Option<usize>, Vec<(Option<Rect>, String)>);

impl ChatScene {
    /// The words that fit what is typed, where the argument with the keys is
    /// true or false.
    fn fitting_words(&self) -> Vec<&'static str> {
        let typed = self.command().filter(|active| {
            let free = active.held.is_none() && self.suggestions.out.is_none();
            free && active.entry.boolean(active.current)
        });
        let Some(typed) = typed.filter(|_| self.preedit.is_empty() && self.field_keys()) else {
            return vec![];
        };
        let typed = typed.words().to_lowercase();
        let fits = |word: &&str| typed.split_whitespace().all(|part| word.contains(part));
        WORDS.into_iter().filter(fits).collect()
    }
    fn laid_offer(&self) -> Option<Laid> {
        let active = self.command().filter(|active| active.offer.open)?;
        let words = self.fitting_words();
        if words.is_empty() {
            return None;
        }
        let field = self.argument_field(active)?;
        let row = if self.shell.coarse { 44 } else { 30 };
        let wide = field.width.max(LEAST);
        let high = (words.len() as i32 * row + 2 * PAD + 2) as u32;
        let most = (self.geometry.w as i32 - 4 - wide as i32).max(4);
        let x = field.x.min(most);
        let y = self.field_box().y - 7 - high as i32;
        Some(Laid {
            card: Rect::new(x, y.max(4), wide, high),
            words,
            row,
        })
    }
    /// The list of the two words is open.
    pub(super) fn offering(&self) -> bool {
        self.laid_offer().is_some()
    }
    pub(super) fn offer_card(&self) -> Option<Rect> {
        self.laid_offer().map(|laid| laid.card)
    }
    pub(super) fn offered_at(&self, at: (i32, i32)) -> Option<usize> {
        self.laid_offer()?.at(at)
    }
    fn offer_mut(&mut self) -> Option<&mut Offer> {
        self.suggestions
            .active
            .as_mut()
            .map(|active| &mut active.offer)
    }
    fn show_offer(&mut self, open: bool) {
        if let Some(offer) = self.offer_mut() {
            *offer = Offer::of(open)
        }
    }
    /// Lights a word; the Enter that follows takes it.
    pub(super) fn light_offer(&mut self, i: usize) -> bool {
        let there = self.laid_offer().is_some_and(|laid| i < laid.words.len());
        if let Some(offer) = self.offer_mut().filter(|_| there) {
            offer.lit = Some(i)
        }
        there
    }
    /// The word goes in the argument in place of what is typed.
    fn take_offer(&mut self, i: usize) {
        let Some(word) = self
            .laid_offer()
            .and_then(|laid| laid.words.get(i).copied())
        else {
            return;
        };
        self.edit_argument(|words, _| {
            (words.anchor, words.caret) = (Some(0), words.body.len());
            words.insert(word);
            None
        });
        self.show_offer(false);
    }
    pub(super) fn offer_event(&mut self, event: &Event, now: u64) -> bool {
        let Some(laid) = self.laid_offer() else {
            let opens = matches!(event, Event::Key(Key::Up | Key::Down));
            let opens = opens && !self.fitting_words().is_empty();
            if opens {
                self.show_offer(true)
            }
            return opens;
        };
        let (card, n) = (laid.card, laid.words.len());
        let over = self.list_pointer().filter(|&(x, y)| card.contains(x, y));
        let was = self.pointer.is_some_and(|(x, y)| card.contains(x, y));
        let Some(active) = &mut self.suggestions.active else {
            return false;
        };
        let offer = &mut active.offer;
        let lit = offer.lit.filter(|&i| i < n);
        match event {
            Event::Key(Key::Escape) => self.show_offer(false),
            Event::Key(Key::Down) => offer.lit = Some(lit.map_or(0, |i| (i + 1) % n)),
            Event::Key(Key::Up) => offer.lit = Some(lit.map_or(n - 1, |i| (i + n - 1) % n)),
            Event::Key(Key::Enter | Key::Submit) if lit.is_some() => {
                lit.into_iter().for_each(|i| self.take_offer(i))
            }
            // Tab takes the word and goes on.
            Event::Tab { reverse: false } if lit.is_some() => {
                lit.into_iter().for_each(|i| self.take_offer(i));
                return false;
            }
            Event::Move(x, y) if card.contains(*x, *y) && self.focus.pressed.is_none() => {
                if !was {
                    self.leave_below(now)
                }
                self.pointer = Some((*x, *y));
                if let Some(i) = laid.at((*x, *y)) {
                    self.light_offer(i);
                }
            }
            Event::Move(..) | Event::Leave => {
                if was {
                    offer.lit = None
                }
                return false;
            }
            Event::Down if over.is_some() => offer.pressed = over.and_then(|at| laid.at(at)),
            // A press beside it puts it away.
            Event::Down => {
                self.show_offer(false);
                return false;
            }
            Event::Up if offer.pressed.is_some() => {
                let row = offer.pressed.take();
                if let Some(i) = over.and_then(|at| laid.at(at)).filter(|&i| row == Some(i)) {
                    self.take_offer(i)
                }
            }
            Event::Secondary | Event::Scroll(_) if over.is_some() => {}
            _ => return false,
        }
        true
    }
    /// The list for a reader: its name, its place, the lit word and all.
    pub(super) fn spoken_offer(&self) -> Option<Spoken<'_>> {
        let (laid, active) = (self.laid_offer()?, self.command()?);
        let words = laid.words.iter().enumerate();
        let rows = words.map(|(i, word)| (Some(laid.row(i)), (*word).to_owned()));
        let name: &str = &active.entry.args.get(active.current)?.label;
        Some((name, laid.card, active.offer.lit, rows.collect()))
    }
    pub(super) fn paint_offer(&self, s: &mut Surface) {
        let (Some(laid), Some(active)) = (self.laid_offer(), self.command()) else {
            return;
        };
        let pose = s.play("offer.in", (), &RISE);
        s.group(pose, laid.card, |s| {
            floating(s, &self.appearance.tones, laid.card);
            for (i, word) in laid.words.iter().enumerate() {
                let (r, on) = (laid.row(i), active.offer.lit == Some(i));
                if on {
                    s.rounded(r, 10, OVER)
                }
                let ink = if on { INK } else { BODY };
                FACE.draw(s, r.x + 9, LineBox::centred(13, r.y, r.height), word, ink);
            }
        });
    }
}
