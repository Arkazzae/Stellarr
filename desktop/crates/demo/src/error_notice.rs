//! The web's ErrorNotice (components/primitives/ErrorNotice.tsx, the
//! `.error-notice` of styles/components/status.css): what failed and what
//! can be done about it, in a card beside the thing that failed. It stays
//! until its cause goes; there is no timer on it.
use super::*;
use crate::{
    appearance::Tones,
    controls::Screen,
    lines::{pretty, px, tall, text_y},
};
use stellarr_ui::{
    icons,
    motion::{Calm, FAST, STANDARD, Timing},
    text::{Face, LineBox},
};

const TITLE: Face = Face::new(13, 600);
const WORDS: Face = Face::new(13, 400);
const ACTION: Face = Face::new(12, 550);
/// The line heights of the title and the words under it, 1.4 and 1.5, and
/// the room between the two, in hundredths of a pixel.
const TITLE_LINE: i32 = 1820;
const WORDS_LINE: i32 = 1950;
const BELOW: i32 = 200;
/// The border and the padding within it.
const PAD: i32 = 13;
const GAP: i32 = 12;
const GLYPH: i32 = 32;
const TALL: i32 = 32;

/// What the card says. The first action is the one to take.
pub(crate) struct ErrorNotice<'a> {
    pub title: &'a str,
    pub message: &'a str,
    pub icon: &'static str,
    pub actions: &'a [&'a str],
}

/// The card laid out at a width, at the origin it was given.
pub(crate) struct Laid<'a> {
    pub card: Rect,
    /// The card's height, in hundredths of a pixel.
    pub tall: i32,
    pub actions: Vec<Rect>,
    glyph: Rect,
    /// Where the words are, and from which hundredth of a pixel down.
    pub copy: Rect,
    top: i32,
    title: Vec<&'a str>,
    words: Vec<&'a str>,
}

/// What the card is painted in.
struct Hues {
    ground: Color,
    line: Color,
    tile: Color,
    glyph: Color,
    title: Color,
    words: Color,
}

/// The pointer and the keyboard on an action, by its place.
#[derive(Clone, Copy, Default)]
pub(crate) struct Hands {
    pub hover: Option<usize>,
    pub press: Option<usize>,
    pub focus: Option<usize>,
}

impl<'a> ErrorNotice<'a> {
    /// The card with its top left at `x` px and `y` hundredths of one. In a
    /// window of 620 px or less the actions go under the words.
    pub fn laid(&self, x: i32, y: i32, w: u32, screen: Screen) -> Laid<'a> {
        let high = screen.button(TALL as u32) as i32;
        let inner = w as i32 - 2 * PAD;
        let widths: Vec<i32> = self
            .actions
            .iter()
            .map(|label| ACTION.width(label) as i32 + 22)
            .collect();
        let row: i32 = widths.iter().sum::<i32>() + 6 * (widths.len() as i32 - 1).max(0);
        let beside = screen.w > 620 && row > 0;
        let room = inner - GLYPH - GAP - if beside { row + GAP } else { 0 };
        let room = room.max(1) as u32;
        let title: Vec<&str> = TITLE.wrap_words(self.title, room).collect();
        let words = pretty(WORDS, self.message, room);
        let copy = TITLE_LINE * title.len() as i32 + BELOW + WORDS_LINE * words.len() as i32;
        let least = if beside { high.max(GLYPH) } else { GLYPH };
        let first = copy.max(100 * least);
        let inside = y + 100 * PAD;
        let middle = |tall: i32| inside + (first - tall) / 2;
        let left = x + PAD + GLYPH + GAP;
        let mut actions = Vec::new();
        let end = x + w as i32 - PAD;
        let (mut at, mut top) = if beside {
            (end - row, middle(100 * high))
        } else {
            (left, inside + first + 100 * GAP)
        };
        for w in widths {
            if !beside && at > left && at + w > end {
                (at, top) = (left, top + 100 * (high + 6));
            }
            let w = w.min(end - left);
            actions.push(Rect::new(at, px(top), w as u32, high as u32));
            at += w + 6;
        }
        let bottom = if beside || actions.is_empty() {
            inside + first
        } else {
            top + 100 * high
        };
        let whole = bottom + 100 * PAD - y;
        let top = middle(copy);
        Laid {
            card: Rect::new(x, px(y), w, tall(y, whole)),
            tall: whole,
            actions,
            glyph: Rect::new(x + PAD, px(middle(100 * GLYPH)), GLYPH as u32, GLYPH as u32),
            copy: Rect::new(left, px(top), room, tall(top, copy)),
            top,
            title,
            words,
        }
    }

    pub fn paint(&self, s: &mut Surface, laid: &Laid, tones: &Tones, hands: Hands) {
        let hues = Hues {
            ground: tones.danger_soft,
            line: tones.danger_line,
            tile: PANEL,
            glyph: RED,
            title: RED,
            words: INK,
        };
        self.painted(s, laid, tones, hands, hues)
    }
    /// The same card for what is worth knowing and has not failed, in the
    /// colours of the web's `.dm-req`.
    pub fn paint_calm(&self, s: &mut Surface, laid: &Laid, tones: &Tones, hands: Hands) {
        let hues = Hues {
            ground: PANEL,
            line: LINE,
            tile: OVER,
            glyph: BODY,
            title: INK,
            words: BODY,
        };
        self.painted(s, laid, tones, hands, hues)
    }
    fn painted(&self, s: &mut Surface, laid: &Laid, tones: &Tones, hands: Hands, hues: Hues) {
        s.rounded(laid.card, 10, hues.ground);
        s.border(laid.card, 10, 1, hues.line);
        s.rounded(laid.glyph, 6, hues.tile);
        let (x, y) = (laid.glyph.x + 7, laid.glyph.y + 7);
        icons::draw(s, self.icon, x, y, 19, hues.glyph);
        let x = laid.copy.x;
        let mut top = laid.top;
        for line in &laid.title {
            TITLE.draw(s, x, text_y(13, top, TITLE_LINE), line, hues.title);
            top += TITLE_LINE;
        }
        top += BELOW;
        for line in &laid.words {
            WORDS.draw(s, x, text_y(13, top, WORDS_LINE), line, hues.words);
            top += WORDS_LINE;
        }
        let tint = FAST.calm(Calm::None);
        let press = Timing::new(100, STANDARD).calm(Calm::None);
        for (n, (label, &r)) in self.actions.iter().zip(&laid.actions).enumerate() {
            let hot = hands.hover == Some(n);
            let down = hot && hands.press == Some(n);
            let face = if hot && !down { OVER } else { PANEL };
            let line = match (hot, n) {
                (true, _) => tones.line_strong,
                (_, 0) => hues.line,
                _ => LINE,
            };
            let ink = if hot || n == 0 { INK } else { BODY };
            let face = s.ease("error notice face", n, face, tint);
            let line = s.ease("error notice line", n, line, tint);
            let ink = s.ease("error notice ink", n, ink, tint);
            let sunk = s.ease("error notice press", n, if down { 2. } else { 0. }, press);
            let b = Rect {
                y: r.y + sunk.round() as i32,
                ..r
            };
            s.rounded(Rect { y: r.y + 2, ..r }, 6, tones.neutral_edge);
            s.rounded(b, 6, face);
            s.border(b, 6, 1, line);
            let tw = ACTION.width(label) as i32;
            s.with_clip(b, |s| {
                let x = b.x + ((b.width as i32 - tw) / 2).max(11);
                ACTION.draw(s, x, LineBox::centred(12, b.y, b.height), label, ink);
            });
            if hands.focus == Some(n) {
                let ring = Rect::new(b.x - 4, b.y - 4, b.width + 8, b.height + 8);
                s.border(ring, 10, 2, tones.accent_quiet);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_action_stands_beside_the_words_until_the_window_is_narrow() {
        let notice = ErrorNotice {
            title: web!("app.loadFailed"),
            message: web!("session.network"),
            icon: "wifi",
            actions: &[web!("common.tryAgain")],
        };
        let window = |w| Screen::of(w, 800);
        let wide = notice.laid(100, 20_000, 420, window(1280));
        let act = wide.actions[0];
        assert_eq!(act.x + act.width as i32, 100 + 420 - PAD);
        assert!(act.x >= wide.copy.x + wide.copy.width as i32 + GAP);
        // Centred on the words, which are the taller.
        let middle = wide.card.y + wide.card.height as i32 / 2;
        assert!((act.y + TALL / 2 - middle).abs() <= 1);

        let narrow = notice.laid(100, 20_000, 420, window(620));
        let act = narrow.actions[0];
        assert_eq!(act.x, narrow.copy.x);
        assert_eq!(act.y, narrow.copy.y + narrow.copy.height as i32 + GAP);
        let foot = narrow.card.y + narrow.card.height as i32;
        assert!((foot - act.y - TALL - PAD).abs() <= 1);
        // Room taken from no action is given to the words.
        assert!(narrow.words.len() < wide.words.len());

        // A finger's button stands clear of the edge even beside one line.
        let short = ErrorNotice {
            message: "",
            ..notice
        };
        for w in [1280, 620] {
            let screen = Screen {
                touch: true,
                ..window(w)
            };
            let laid = short.laid(0, 0, 420, screen);
            let act = laid.actions[0];
            assert_eq!(act.height, 44);
            let foot = laid.card.height as i32 - act.y - 44;
            assert!(act.y >= PAD && foot >= PAD, "{w}: {act:?}");
        }
    }

    #[test]
    fn it_fits_the_smallest_window_in_every_language() {
        for locale in language::Locale::ALL {
            language::sign_in(locale);
            let notice = ErrorNotice {
                title: web!("app.accessRevoked"),
                message: web!("session.malformed"),
                icon: "wifi",
                actions: &[web!("common.logout"), web!("common.tryAgain")],
            };
            let laid = notice.laid(24, 2400, 320 - 48, Screen::of(320, 640));
            let end = 24 + (320 - 48) - PAD;
            for r in &laid.actions {
                assert!(r.x + r.width as i32 <= end, "{locale:?}");
            }
            let widest = (laid.title.iter().map(|l| TITLE.width(l)))
                .chain(laid.words.iter().map(|l| WORDS.width(l)))
                .max();
            assert!(widest <= Some(laid.copy.width), "{locale:?}");
        }
        language::sign_in(language::Locale::Pl);
    }
}
