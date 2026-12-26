//! What in a message's words answers a resting pointer: a covered spoiler
//! lights up, and a name, an emoji and the edited mark say what they stand
//! for, as `title` does on the web's page.
use super::listing::Button;
use super::stops::Stop;
use super::*;
use crate::select::{List, Words as Listed};
use stellarr_client::chat_ops::agenda::clock;

/// `toLocaleString()` of a moment.
fn moment(at: clock::Timestamp, zone: &clock::TimeZone, locale: language::Locale) -> String {
    let form = match locale {
        language::Locale::Pl => "%-d.%m.%Y, %H:%M:%S",
        language::Locale::En => "%d/%m/%Y, %H:%M:%S",
        language::Locale::De => "%-d.%-m.%Y, %H:%M:%S",
    };
    at.to_zoned(zone.clone()).strftime(form).to_string()
}

impl Row {
    fn note(&self, touch: Touch) -> Option<String> {
        let (block, run) = match touch {
            Touch::Spoiler(_) => return Some(web!("message.spoiler").into()),
            Touch::Button(n, button @ Button::Copy) => {
                return self.word_name(Stop::Code(n, button));
            }
            Touch::Button(..) | Touch::Fold(_) | Touch::Thumb(..) | Touch::Translation => {
                return None;
            }
            Touch::Noted(block, run) | Touch::Bot(block, run) => (block, run),
        };
        let Block::Text(p) = self.rich.as_ref()?.blocks.get(block)? else {
            return None;
        };
        let run = p.runs.get(run)?;
        if let Some((_, code)) = &run.icon {
            return Some(format!(":{code}:"));
        }
        if let Some(name) = &run.shown {
            return Some(name.to_string());
        }
        let at = clock::parse(self.wire()?.edited_at.as_ref()?)?;
        let date = moment(at, &clock::zone(), language::current());
        Some(tr_fmt!(
            "Edytowano {date}",
            "Edited {date}",
            "Bearbeitet am {date}"
        ))
    }
}

impl ChatScene {
    /// The part of the words under the pointer that answers it: its row,
    /// what it is and where.
    pub(crate) fn words_touch(&self, list: List) -> Option<(usize, Touch, Rect)> {
        if self.shell.finger {
            return None;
        }
        if self.bar_held() {
            return self.held_thumb(list);
        }
        let (words, at) = self.words_under(list)?;
        words.touch(at)
    }
    /// A list's words and the pointer, where nothing lies between them.
    pub(super) fn words_under(&self, list: List) -> Option<(Listed<'_>, (i32, i32))> {
        let (x, y) = self.pick_pointer(list)?;
        if self.under_layer(x, y) || list == List::Front && self.under_panel(x, y) {
            return None;
        }
        Some((self.pick_words(list)?, (x, y)))
    }
    /// What lights up under the pointer, by its row.
    pub(crate) fn lit_words(&self, list: List) -> Option<(usize, Touch)> {
        let (row, touch, _) = self.words_touch(list)?;
        (!matches!(touch, Touch::Noted(..))).then_some((row, touch))
    }
    /// The note on what the pointer rests on, over everything in the list.
    pub(crate) fn paint_words_note(&self, s: &mut Surface, list: List) {
        if self.overlay() || self.tools.is_open() || self.pick_dragging() {
            return;
        }
        let Some((i, touch, r)) = self.words_touch(list) else {
            return;
        };
        let words = self.pick_words(list);
        let Some((id, note)) = words
            .and_then(|words| words.rows.get(i))
            .and_then(|row| Some((row.word_key(i), row.note(touch)?)))
        else {
            return;
        };
        let place = match touch {
            Touch::Spoiler(n) => (0, n, 0),
            Touch::Noted(block, run) => (1, block, run),
            Touch::Fold(block) => (2, block, 0),
            Touch::Button(block, button) => (3, block, button as usize),
            Touch::Thumb(block, across) => (4, block, usize::from(across)),
            Touch::Translation => (5, 0, 0),
            Touch::Bot(block, run) => (6, block, run),
        };
        self.title_note(s, ("words", id, place), r, &note);
    }
}

impl Listed<'_> {
    /// The row whose words are at a point, and where they start.
    pub(super) fn row_under(&self, (x, y): (i32, i32)) -> Option<(usize, i32)> {
        if !self.view.contains(x, y) {
            return None;
        }
        let mut rows = self
            .timeline
            .visible()
            .filter(|&i| self.rows[i].has_words());
        rows.find_map(|i| {
            let (row, top) = (&self.rows[i], self.row_top(i));
            let style = (self.size)(row, self.style);
            let bottom = top + row.body_height(self.column, style) as i32;
            (top..bottom).contains(&y).then_some((i, top))
        })
    }
    fn touch(&self, at: (i32, i32)) -> Option<(usize, Touch, Rect)> {
        let (i, top) = self.row_under(at)?;
        let row = &self.rows[i];
        let style = (self.size)(row, self.style);
        let (touch, r) = row.text_touch(self.left, top, self.column, style, at)?;
        Some((i, touch, r))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Written by Chrome's `toLocaleString()` for the web's three languages.
    #[test]
    fn the_edited_marks_date_is_written_as_the_browser_writes_it() {
        let at = |text: &str| clock::parse(text).unwrap();
        let read = |text, locale| moment(at(text), &clock::TimeZone::UTC, locale);
        use language::Locale::{De, En, Pl};
        let (late, early) = ("2026-11-03T04:05:06Z", "2026-01-13T14:05:06Z");
        assert_eq!(read(late, Pl), "3.11.2026, 04:05:06");
        assert_eq!(read(early, Pl), "13.01.2026, 14:05:06");
        assert_eq!(read(late, En), "03/11/2026, 04:05:06");
        assert_eq!(read(early, De), "13.1.2026, 14:05:06");
    }
}
