//! A message in the reader's language: the translation in the place of its
//! words, and the line under them, `.msg-translation-foot`, that asks for it
//! and turns between the two.
use super::canvas::Canvas;
use super::*;
use crate::translation::Line;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::FAST;
use stellarr_ui::text::LineBox;

const FACE: Face = Face::regular(11);
/// How far the line stands from the words.
const GAP: u32 = 3;
/// How high a line of its letters is, and the room to the button under them.
const TEXT: u32 = 16;
const WRAP: u32 = 4;
/// What the button has at its sides; its letters start where the words do.
const PAD: i32 = 6;
/// The mark, and the room to the letters.
const MARK: u32 = 12;
const BESIDE: i32 = 5;
/// The room between what is told and the button.
const APART: i32 = 10;

impl Line {
    /// What the button says.
    pub(super) fn button(self) -> Option<&'static str> {
        match self {
            Self::Nothing | Self::Waiting => None,
            Self::Offered => Some(web!("message.translation.translate")),
            Self::Shown => Some(web!("message.translation.showOriginal")),
            Self::Failed | Self::Original => Some(web!("message.translation.showTranslation")),
        }
    }
    /// What the line tells.
    pub(crate) fn told(self) -> Option<&'static str> {
        match self {
            Self::Waiting => Some(web!("message.translation.translating")),
            Self::Failed => Some(web!("message.translation.failed")),
            _ => None,
        }
    }
    fn button_width(label: &str) -> u32 {
        FACE.width(label) + MARK + (BESIDE + 2 * PAD) as u32
    }
    /// Whether what is told and the button need a line each.
    fn wraps(self, column: u32) -> bool {
        self.told()
            .zip(self.button())
            .is_some_and(|(told, button)| {
                let room = FACE.width(told) + Self::button_width(button) + (APART - PAD) as u32;
                room > column
            })
    }
    /// How much taller it makes the words. It is as tall while it waits as
    /// with its button, so that nothing under it moves.
    pub(super) fn tall(self, column: u32, style: Type) -> u32 {
        if self == Self::Nothing {
            return 0;
        }
        let button = if style.touch { 44 } else { 28 };
        let over = if self.wraps(column) { TEXT + WRAP } else { 0 };
        GAP + over + button
    }
}

impl Canvas<'_> {
    /// Where the keyboard is on the line: its button, or what it tells.
    fn translation_stop(&mut self, r: Rect) {
        if let Some(stops) = &mut self.stops {
            stops.block = stops::TRANSLATION;
            stops
                .boxes
                .retain(|(block, ..)| *block != stops::TRANSLATION);
            stops.add(0, r);
        }
    }
    /// The line under the words, and past it.
    pub(super) fn translation(&mut self, line: Line) {
        let (x, column, style) = (self.x, self.set.column, self.style);
        let tall = line.tall(column, style);
        if tall == 0 {
            return;
        }
        let row = Rect::new(x, self.y + GAP as i32, column, tall - GAP);
        self.y += tall as i32;
        let wraps = line.wraps(column);
        let mut left = x;
        if let Some(told) = line.told() {
            let mut at = row;
            if wraps {
                at.height = TEXT;
            }
            let waits = line == Line::Waiting;
            let mark = if waits { MARK as i32 + BESIDE } else { 0 };
            let end = x + mark + FACE.width(told) as i32;
            self.translation_stop(Rect::new(x, at.y, (end - x) as u32, at.height));
            if let Some(s) = self.surface.as_deref_mut() {
                if waits {
                    let y = at.y + (at.height - MARK) as i32 / 2;
                    icon(s, "sparkle", x, y, MARK, LILAC);
                }
                let ink = if waits { DIM } else { RED };
                let y = LineBox::centred(11, at.y, at.height);
                FACE.draw(s, x + mark, y, told, ink);
            }
            left = end + APART;
        }
        let Some(label) = line.button() else {
            return;
        };
        let mut r = Rect::new(left - PAD, row.y, Line::button_width(label), row.height);
        if wraps {
            let down = TEXT + WRAP;
            r = Rect::new(x - PAD, row.y + down as i32, r.width, row.height - down);
        }
        if style.touch {
            r.width = r.width.max(44);
        }
        self.translation_stop(r);
        if self.pointer.is_some_and(|(x, y)| r.contains(x, y)) {
            self.hit = Some(Hit::Translation);
            self.touch = Some((Touch::Translation, r));
        }
        let look = self.look;
        if let Some(s) = self.surface.as_deref_mut() {
            let lit = look.is_some_and(|look| look.lit == Some(Touch::Translation));
            let (ground, ink) = if lit {
                (OVER, BODY)
            } else {
                (Color::default(), DIM)
            };
            let (ground, ink) = match look {
                Some(look) => (
                    s.ease("translation", look.key, ground, FAST),
                    s.ease("translation ink", look.key, ink, FAST),
                ),
                None => (ground, ink),
            };
            s.rounded(r, 6, ground);
            let y = r.y + (r.height - MARK) as i32 / 2;
            icon(s, "sparkle", r.x + PAD, y, MARK, ink);
            let at = r.x + PAD + MARK as i32 + BESIDE;
            FACE.draw(s, at, LineBox::centred(11, r.y, r.height), label, ink);
        }
    }
}

impl Rich {
    fn runs(&self) -> impl Iterator<Item = (&Prose, &Run)> {
        let prose = self.blocks.iter().filter_map(|block| match block {
            Block::Text(p) => Some(p),
            Block::Code { .. } => None,
        });
        prose.flat_map(|p| p.runs.iter().map(move |run| (p, run)))
    }
    /// Makes these words, a translation, do no more than the `original`: they
    /// call on nobody else and lead nowhere else, whatever the translator made
    /// of a name or an address. The cards under them are the original's.
    /// False when a spoiler came apart, since what it covers would show.
    fn follow(&mut self, original: Option<&mut Self>) -> bool {
        let mut plain = Self::default();
        let original = original.unwrap_or(&mut plain);
        if self.revealed.len() != original.revealed.len() {
            return false;
        }
        let links: HashSet<&str> = original
            .runs()
            .filter_map(|(_, run)| run.href.as_deref())
            .collect();
        let calls: HashSet<String> = original
            .runs()
            .filter(|(_, run)| run.style.call.is_some())
            .map(|(p, run)| p.text[run.range.clone()].to_lowercase())
            .collect();
        for block in &mut self.blocks {
            let Block::Text(p) = block else { continue };
            for run in &mut p.runs {
                if (run.href.as_deref()).is_some_and(|href| !links.contains(href)) {
                    run.href = None;
                }
                if run.style.call.is_some()
                    && !calls.contains(&p.text[run.range.clone()].to_lowercase())
                {
                    run.style.call = None;
                    run.shown = None;
                    run.bot = None;
                }
            }
        }
        self.cards = std::mem::take(&mut original.cards);
        true
    }
}

impl Row {
    /// Puts the translation in the place of the author's words, which the row
    /// has now, where it is to be shown.
    pub(crate) fn translate(&mut self, by: Reading) {
        self.line = by.translations.line(self);
        if self.line != Line::Shown {
            return;
        }
        let mut words = by.translations.words(self);
        let rich = self.reading_of(&words, by);
        let mut rich = rich.unwrap_or_else(|| Rich::plain(&words));
        erase(&mut words);
        if rich.follow(self.rich.as_deref_mut()) {
            std::mem::swap(&mut rich, self.rich.get_or_insert_default());
        } else {
            self.line = by.translations.unfit(self);
        }
        if self.private().is_some() {
            rich.wipe();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Row {
        /// Whether the last words carry the edited mark.
        pub(crate) fn marked(&self) -> bool {
            let last = self.rich.as_ref().and_then(|rich| rich.blocks.last());
            last.is_some_and(|last| match last {
                Block::Text(p) => p.words().len() < p.text.len(),
                Block::Code { .. } => false,
            })
        }
    }

    /// 28 px for the button, 44 for a finger, and 3 to the words.
    #[test]
    fn the_line_is_as_tall_while_it_waits_as_with_its_button() {
        let style = Type::default();
        let touch = Type {
            touch: true,
            ..style
        };
        for line in [Line::Offered, Line::Waiting, Line::Shown, Line::Original] {
            assert_eq!((line.tall(600, style), line.tall(600, touch)), (31, 47));
            assert_eq!(line.tall(150, style), 31, "{line:?}");
        }
        assert_eq!(Line::Nothing.tall(600, touch), 0);
        // What went wrong stands over the button where there is no room.
        let failed = [600, 150].map(|column| Line::Failed.tall(column, style));
        assert_eq!(failed, [31, 51]);
    }
}
