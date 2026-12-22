//! What is typed in a field, for a reader to walk with the caret: a run of
//! text for every line as the field breaks it, the selection and the caret.
//! A password, a code or a key someone types never comes here, whatever it
//! looks like: its node has a name and no words. A code that is shown to be
//! written down does, in a field that takes no typing.
use super::*;
use accesskit::TextDirection;
use stellarr_ui::text::bidi;
use unicode_segmentation::UnicodeSegmentation;

/// The most characters a run holds: it counts them to its words in a byte.
const RUN: usize = u8::MAX as usize;

/// How a field breaks what is typed in it.
#[derive(Clone, Copy)]
pub(crate) enum Wrap {
    /// It holds one line.
    One,
    /// Into lines this module does not measure: a reader goes by paragraph.
    Paragraphs,
    /// As a message field in this box does, written in this hand.
    Message(Rect, Hand),
}

#[derive(PartialEq)]
pub struct Typed {
    pub runs: Vec<Run>,
    /// Where the selection began and where the caret is, as a run and a
    /// character in it.
    pub anchor: (usize, usize),
    pub caret: (usize, usize),
}
#[derive(PartialEq)]
pub struct Run {
    pub node: Node,
    /// It goes on in the line of the run before it.
    pub joined: bool,
}

/// A field as its menu needs to know it, without its words.
pub(crate) struct Field {
    pub focused: bool,
    /// None where nobody may have what is typed.
    pub picked: Option<Picked>,
    /// It takes no typing.
    pub fixed: bool,
    /// Under its beginning.
    pub foot: (i32, i32),
}
/// How many letters are typed in a field, and before which of them the
/// selection began and the caret is.
pub(crate) struct Picked {
    pub long: usize,
    pub anchor: usize,
    pub caret: usize,
}
impl Typed {
    fn picked(&self) -> Picked {
        let long = |runs: &[Run]| -> usize {
            let letters = runs.iter().map(|r| r.node.character_lengths().len());
            letters.sum()
        };
        let place = |(run, letter): (usize, usize)| long(&self.runs[..run]) + letter;
        Picked {
            long: long(&self.runs),
            anchor: place(self.anchor),
            caret: place(self.caret),
        }
    }
}
impl Item {
    fn field(&self) -> Option<Field> {
        let secret = match self.node.role() {
            Role::TextInput | Role::MultilineTextInput | Role::SearchInput => false,
            Role::PasswordInput => true,
            _ => return None,
        };
        let r = self.node.bounds()?;
        let typed = self.typed.as_ref().filter(|_| !secret);
        Some(Field {
            focused: self.focused,
            picked: typed.map(Typed::picked),
            fixed: self.node.is_read_only(),
            foot: (r.x0 as i32, r.y1 as i32),
        })
    }
}
impl Snapshot {
    /// The field at a place, and the one that has the keyboard. The tree is
    /// to be in the window's own pixels.
    pub(crate) fn field_at(&self, x: i32, y: i32) -> Option<Field> {
        let (x, y) = (f64::from(x), f64::from(y));
        let here = |i: &&Item| {
            let r = i.node.bounds();
            r.is_some_and(|r| r.x0 <= x && x < r.x1 && r.y0 <= y && y < r.y1)
        };
        let mut fields = self.items.iter().rev().filter(here);
        fields.find_map(Item::field)
    }
    pub(crate) fn field_in_use(&self) -> Option<Field> {
        let mut focused = self.items.iter().rev().filter(|i| i.focused);
        focused.find_map(Item::field)
    }
}

impl Snapshot {
    /// Gives the field pushed last what is typed in it.
    pub(crate) fn typed(&mut self, draft: &Draft, wrap: Wrap) {
        self.typed_in(self.items.len() - 1, draft, wrap)
    }
    /// The same for the field at `place`.
    pub(crate) fn typed_in(&mut self, place: usize, draft: &Draft, wrap: Wrap) {
        let body = draft.body.as_str();
        let lines = match wrap {
            Wrap::One => vec![(0..body.len(), 0, 0)],
            Wrap::Paragraphs => {
                let mut start = 0;
                body.split('\n')
                    .map(|p| {
                        let line = start..start + p.len();
                        start = line.end + 1;
                        (line, 0, 0)
                    })
                    .collect()
            }
            Wrap::Message(r, hand) => draft.drawn(r, hand),
        };
        let mut runs = Vec::with_capacity(lines.len());
        let mut starts = Vec::with_capacity(lines.len());
        // A word starts after a space, and goes on over a broken line.
        let mut space = true;
        for (line, x, y) in lines {
            // The line break is the last character of its line.
            let broken = !matches!(wrap, Wrap::One) && body[line.end..].starts_with('\n');
            let text = &body[line.start..line.end + usize::from(broken)];
            let mut letters: Vec<&str> = Vec::new();
            for letter in text.graphemes(true) {
                if letter.len() <= RUN {
                    letters.push(letter)
                } else {
                    letters.extend(letter.split("").filter(|c| !c.is_empty()))
                }
            }
            let mut from = line.start;
            let mut pen = 0;
            for n in 0..letters.len().div_ceil(RUN).max(1) {
                let part = &letters[n * RUN..letters.len().min((n + 1) * RUN)];
                let mut words = Vec::new();
                for (i, letter) in part.iter().enumerate() {
                    let blank = letter.chars().all(char::is_whitespace);
                    if space && !blank {
                        words.push(i as u8)
                    }
                    space = blank;
                }
                let end = from + part.iter().map(|l| l.len()).sum::<usize>();
                let mut node = Node::new(Role::TextRun);
                node.set_value(&body[from..end]);
                node.set_character_lengths(part.iter().map(|l| l.len() as u8).collect::<Vec<_>>());
                node.set_word_starts(words);
                if let Wrap::Message(_, hand) = wrap {
                    pen += self.place(&mut node, part, (x + pen, y), hand) as i32;
                }
                runs.push(Run {
                    node,
                    joined: n > 0,
                });
                starts.push(from);
                from = end;
            }
        }
        let letter = |at: usize| {
            let run = starts.partition_point(|&s| s <= at).max(1) - 1;
            let mut end = starts[run];
            let lengths = runs[run].node.character_lengths();
            let before = lengths.iter().take_while(|&&n| {
                end += usize::from(n);
                end <= at
            });
            (run, before.count())
        };
        let caret = letter(draft.caret);
        let anchor = draft.anchor.map_or(caret, letter);
        let item = &mut self.items[place];
        item.node.set_value(body);
        item.typed = Some(Typed {
            runs,
            anchor,
            caret,
        });
    }

    /// Where a run of the message field and its letters are drawn, for a
    /// magnifier to follow the caret. Gives back how wide the run is.
    fn place(&self, run: &mut Node, letters: &[&str], (x, y): (i32, i32), hand: Hand) -> u32 {
        let mut pen = 0;
        let (mut at, mut wide) = (Vec::new(), Vec::new());
        for letter in letters {
            let w = if *letter == "\n" {
                0
            } else {
                hand.measure(letter)
            };
            at.push((f64::from(pen) * self.scale) as f32);
            wide.push((f64::from(w) * self.scale) as f32);
            pen += w;
        }
        run.set_bounds(accesskit::Rect::new(
            f64::from(x) * self.scale,
            f64::from(y) * self.scale,
            f64::from(x + pen as i32) * self.scale,
            f64::from(y + hand.top(1)) * self.scale,
        ));
        // Letters of a line that also runs from the right are not in a row.
        if hand.code.is_some() || !bidi::directional(run.value().unwrap_or_default()) {
            run.set_text_direction(TextDirection::LeftToRight);
            run.set_character_positions(at);
            run.set_character_widths(wide);
        }
        pen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(draft: &Draft, wrap: Wrap) -> Typed {
        let mut tree = Snapshot::new(1., None, None);
        let r = Rect::new(0, 0, 200, 44);
        tree.control(Target::Read, r, Role::MultilineTextInput, "Pole", true);
        tree.typed(draft, wrap);
        tree.items.pop().unwrap().typed.unwrap()
    }
    /// The words before the caret, as a reader counts them.
    fn before(typed: &Typed, (run, letter): (usize, usize)) -> String {
        let mut words: String = typed.runs[..run]
            .iter()
            .map(|r| r.node.value().unwrap())
            .collect();
        let node = &typed.runs[run].node;
        let lengths = &node.character_lengths()[..letter];
        let end: usize = lengths.iter().map(|&n| usize::from(n)).sum();
        words.push_str(&node.value().unwrap()[..end]);
        words
    }

    /// Whatever is typed and however it breaks, the runs hold all of it and
    /// the caret stands after the same words as in the field.
    #[test]
    fn a_reader_finds_the_caret_where_the_field_has_it() {
        let zalgo = format!("a{}", "\u{301}".repeat(200));
        let long = "słowo ".repeat(120);
        let mut code = Draft::default();
        code.code.on = true;
        let code = Hand::PLAIN.source(&code, false);
        for body in [
            "",
            "Zażółć 👋🏽 gęślą jaźń, a potem jeszcze dalej i dalej",
            "pierwszy\n\ntrzeci\n",
            "שלום światem",
            &zalgo,
            &long,
        ] {
            for wrap in [
                Wrap::One,
                Wrap::Paragraphs,
                Wrap::Message(Rect::new(10, 10, 120, 44), Hand::PLAIN),
                Wrap::Message(Rect::new(10, 10, 120, 44), code),
            ] {
                if matches!(wrap, Wrap::One) && body.contains('\n') {
                    continue;
                }
                let stops = body.grapheme_indices(true).map(|(i, _)| i);
                for caret in stops.chain([body.len()]) {
                    let draft = Draft {
                        body: body.into(),
                        caret,
                        anchor: Some(0),
                        ..Draft::default()
                    };
                    let t = typed(&draft, wrap);
                    let whole: String = t.runs.iter().map(|r| r.node.value().unwrap()).collect();
                    assert_eq!(whole, body);
                    assert_eq!(before(&t, t.caret), body[..caret]);
                    assert_eq!(t.anchor, (0, 0));
                    for run in &t.runs {
                        let sum: usize = run
                            .node
                            .character_lengths()
                            .iter()
                            .map(|&n| usize::from(n))
                            .sum();
                        assert_eq!(sum, run.node.value().unwrap().len());
                    }
                }
            }
        }
    }

    /// A word is read whole when a line breaks in the middle of it.
    #[test]
    fn words_start_after_spaces_and_not_where_a_line_breaks() {
        let draft = Draft::kept("raz dwa\n  Konstantynopolitańczykowianeczka tu");
        let t = typed(&draft, Wrap::Message(Rect::new(0, 0, 100, 44), Hand::PLAIN));
        let words: Vec<String> = t
            .runs
            .iter()
            .flat_map(|r| {
                let text: Vec<&str> = r.node.value().unwrap().graphemes(true).collect();
                r.node
                    .word_starts()
                    .iter()
                    .map(|&i| text[usize::from(i)..].iter().take(2).copied().collect())
                    .collect::<Vec<String>>()
            })
            .collect();
        assert_eq!(words, ["ra", "dw", "Ko", "tu"]);
        assert!(t.runs.len() > 3);
    }
}
