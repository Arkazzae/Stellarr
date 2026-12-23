//! "Język", after the web's `LanguagePane.tsx`: a row for each language the
//! app speaks. The chosen one shows what it changes, a date written its way.
//! The translation of messages follows, in `languages/translation.rs`.
use super::pane::{Decor, Item, Layout, Pane, Target};
use super::rows::{NAME, Rows, SENTENCE, Seat, Words, px, snap};
use super::*;
use crate::controls::State;
use crate::language::Locale;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::FAST;
mod translation;
pub(super) use translation::{Knob, Part, group, role};
#[cfg(test)]
mod tests;

/// `.lang-name span`.
const UNDER: Words = Words::new(13, 400, 160, DIM);
const MARK: u32 = 22;
/// The corners inside a box's line.
const CORNER: u32 = 13;
/// The rows from the top, as the web lists its languages.
pub(super) const ROWS: [Locale; 3] = [Locale::En, Locale::Pl, Locale::De];

/// `sampleDate`: one fixed moment as each language writes it.
fn sample(locale: Locale) -> &'static str {
    match locale {
        Locale::Pl => "sobota, 14 listopada 19:04",
        Locale::En => "Saturday, November 14 at 7:04 PM",
        Locale::De => "Samstag, 14. November um 19:04",
    }
}
/// What a language is called in the one in use.
fn called(locale: Locale) -> &'static str {
    match locale {
        Locale::Pl => tr!("Polski", "Polish", "Polnisch"),
        Locale::En => tr!("Angielski", "English", "Englisch"),
        Locale::De => tr!("Niemiecki", "German", "Deutsch"),
    }
}

impl ChatScene {
    pub(super) fn language_pane(&self, p: &mut Pane) {
        let mut r = Rows::new(p, self.geometry.w);
        r.group(web!("language.interface.title"), |r| {
            let (x, w) = r.inside();
            for (i, locale) in ROWS.into_iter().enumerate() {
                if i > 0 {
                    r.line_across();
                }
                let top = r.fine();
                let words = NAME.line() + px(1) + UNDER.line();
                r.resume(top + words + px(16));
                let high = (r.y() - snap(top)) as u32;
                let at = Seat::new(x, top, (w, high));
                r.control(at, Target::Language(i), locale.name());
            }
        });
        // `.lang-foot`, 10 px under the box.
        r.skip(if r.phone() { -14 } else { -20 });
        let (x, w) = r.inside();
        let foot = web!("language.interface.description");
        r.words(x + 3, w.saturating_sub(6), foot, SENTENCE.cut());
        // The choice is the account's.
        if self.live.is_some() {
            r.skip(if r.phone() { 24 } else { 30 });
            let title = web!("language.translation.title");
            r.group(title, |r| self.translation_rows(r));
        }
        r.done();
    }
    /// The arrows choose, as among the web's radio buttons.
    pub(super) fn language_event(&mut self, e: &Event) -> bool {
        let (Some(focus), Event::Key(key)) = (self.appearance.focus, e) else {
            return false;
        };
        let from = match focus {
            Target::Language(from) => from,
            Target::Translation(Knob::Into(from)) => return self.translation_key(from, *key),
            _ => return false,
        };
        let Some(to) = rove(*key, from, ROWS.len()) else {
            return false;
        };
        self.appearance.focus = Some(Target::Language(to));
        self.activate_setting(Target::Language(to));
        true
    }
    pub(super) fn paint_language_item(
        &self,
        s: &mut Surface,
        l: &Layout,
        item: &Item,
        state: State,
    ) -> bool {
        let Target::Language(i) = item.target else {
            return false;
        };
        let (r, locale) = (item.rect, ROWS[i]);
        let chosen = self.setting_active(item.target);
        let tint = if state.hot {
            self.tint(13)
        } else {
            Color::default()
        };
        let tint = s.ease("language", i, tint, FAST);
        // The box clips its rows, and its corners are inside its line.
        let group = l.decor.iter().enumerate().find_map(|(n, d)| match d {
            Decor::Group(g) => Some(Rect::new(
                g.x + 1,
                g.y - l.lift(n) + 1,
                g.width.saturating_sub(2),
                g.height.saturating_sub(2),
            )),
            _ => None,
        });
        if let Some(group) = group {
            s.with_clip(r, |s| s.rounded(group, CORNER, tint));
        }
        let mark = Rect::new(
            r.x + r.width as i32 - 20 - MARK as i32,
            r.y + (r.height as i32 - MARK as i32) / 2,
            MARK,
            MARK,
        );
        let under = if chosen {
            sample(locale)
        } else {
            called(locale)
        };
        let (x, end) = (r.x + 20, mark.x - 32);
        let mut y = px(r.y + 8) + item.rest;
        for (text, how) in [(locale.name(), NAME), (under, UNDER)] {
            let room = (end - x).max(0) as u32;
            if let Some((at, line)) = how.lines(text, y, room).next() {
                view::label_face(s, x, at, end, line, how.face(), how.color());
            }
            y += how.line() + px(1);
        }
        let (fill, line) = if chosen {
            (BRAND, BRAND)
        } else {
            (Color::default(), self.appearance.tones.line_strong)
        };
        let fill = s.ease("language mark", i, fill, FAST);
        let line = s.ease("language line", i, line, FAST);
        s.rounded(mark, MARK / 2, fill);
        s.border(mark, MARK / 2, 1, line);
        if chosen {
            icon(s, "tick", mark.x + 5, mark.y + 5, 12, ON_BRAND);
        }
        if state.focus {
            // `outline-offset:-2px`: inside the row, and inside the box's
            // corners at either end of it.
            let ends = i == 0 || i + 1 == ROWS.len();
            let radius = if ends { CORNER } else { 0 };
            s.border(r, radius, 2, self.appearance.tones.accent_quiet);
        }
        true
    }
}
