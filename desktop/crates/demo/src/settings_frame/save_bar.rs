//! The save bar of settings that are typed into, after the web's
//! `SettingsSaveBar`: it floats over the foot of the pane while something is
//! unsaved, holds the window open, and says for a moment that all is saved.
use super::*;
use crate::controls::{Button, Look};

/// `.sv-save-txt`: what is the matter, and what to do about it 2 px lower.
const TITLE: Words = Words::new(14, 600, 160, INK);
const DETAIL: Words = Words::new(13, 400, 160, DIM);
/// The tick before "Saved" and the gap after it.
const TICK: u32 = 15;
/// How long the bar keeps saying "Saved".
const FLASH_MS: u64 = 1500;

/// What the bar has to say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SaveBar {
    pub saved: bool,
    /// Somebody tried to leave.
    pub blocked: bool,
    pub saving: bool,
    /// What is typed cannot be saved, an empty name for one.
    pub unready: bool,
}

/// Where it stands.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SavePlace {
    pub bar: Rect,
    /// The way back and the deed; none once all is saved.
    pub buttons: Option<[Rect; 2]>,
    /// The words: where they begin, down in 64ths of a pixel, and their width.
    x: i32,
    y: i32,
    room: u32,
}

impl SaveBar {
    fn words(self) -> (&'static str, &'static str) {
        if self.saved {
            (web!("common.saved"), "")
        } else if self.blocked {
            (
                web!("settings.unsaved.blocked"),
                web!("settings.unsaved.blockedDetail"),
            )
        } else {
            (
                web!("settings.unsaved.title"),
                web!("settings.unsaved.detail"),
            )
        }
    }
    fn buttons(self) -> [Button<'static>; 2] {
        let save = if self.saving {
            web!("common.saving")
        } else {
            web!("common.saveChanges")
        };
        [
            Button::new(Look::Quiet, web!("common.reset")),
            Button::new(Look::Primary, save),
        ]
    }
    /// Which of the two cannot be used now.
    pub fn off(self) -> [bool; 2] {
        [self.saving, self.saving || self.unready]
    }
}

/// Lets "Saved" go once its moment is over. True as it does.
pub(crate) fn flashed(saved: &mut bool, until: &mut Option<u64>, now: u64) -> bool {
    match *until {
        _ if !*saved => *until = None,
        None => *until = Some(now + FLASH_MS),
        Some(end) if now >= end => {
            (*saved, *until) = (false, None);
            return true;
        }
        _ => {}
    }
    false
}

impl SettingsShell {
    /// Where the bar floats: over the pane's foot, as tall as its words.
    pub fn save_bar(&self, bar: SaveBar) -> SavePlace {
        let v = self.view;
        let (aside, under) = if self.phone() { (12, 12) } else { (40, 16) };
        let width = v.width.saturating_sub(2 * aside as u32);
        let (left, end) = (v.x + aside, v.y + v.height as i32 - under);
        let right = left + width as i32;
        let place = Place::Sheet;
        let buttons = bar.buttons();
        let [back, save] = buttons.map(|b| place.width(&b) as i32);
        // Inside the line and the padding.
        let (x, pad, room) = match (self.phone(), bar.saved) {
            (true, _) => (left + 13, px(13), width.saturating_sub(26)),
            (_, true) => (left + 19, px(11), width.saturating_sub(30)),
            _ => {
                let taken = 30 + (8 + back) + (8 + save);
                (left + 19, px(11), width.saturating_sub(taken as u32))
            }
        };
        let (title, detail) = bar.words();
        let mut words = TITLE.tall(title, room);
        if !detail.is_empty() {
            words += px(2) + DETAIL.tall(detail, room)
        }
        let least = if self.touch { FINGER } else { 0 };
        let high = place.height(&buttons[1]).max(least);
        let row = match (self.phone(), bar.saved) {
            (_, true) => words,
            (true, _) => words + px(8 + high as i32),
            _ => words.max(px(high as i32)),
        };
        let top = px(end) - row - 2 * pad;
        let at = snap(top);
        let buttons = (!bar.saved).then(|| {
            if self.phone() {
                let y = snap(top + pad + words + px(8));
                let half = room.saturating_sub(8) / 2;
                let second = right - 13 - half as i32;
                [x, second].map(|x| Rect::new(x, y, half, high))
            } else {
                let y = snap(top + pad + (row - px(high as i32)) / 2);
                let last = right - 11 - save;
                [
                    Rect::new(last - 8 - back, y, back as u32, high),
                    Rect::new(last, y, save as u32, high),
                ]
            }
        });
        SavePlace {
            bar: Rect::new(left, at, width, (end - at).max(0) as u32),
            buttons,
            x,
            y: if self.phone() {
                top + pad
            } else {
                top + pad + (row - words) / 2
            },
            room,
        }
    }
}

impl ChatScene {
    /// Paints the bar of the window `name`; `nudges` counts the tries to
    /// leave it has refused. Paint it in every frame it is shown in, or it
    /// comes in anew.
    pub(crate) fn paint_save_bar(
        &self,
        s: &mut Surface,
        (name, nudges): (&str, u32),
        at: &SavePlace,
        bar: SaveBar,
        buttons: [State; 2],
    ) {
        let tones = &self.appearance.tones;
        let pose = crate::dialog::save_bar(s, name, nudges);
        s.group(pose, at.bar, |s| {
            let kit = self.kit(Place::Sheet, tones.surface_pop);
            kit.bar(s, at.bar, bar.blocked && !bar.saved);
            let (title, detail) = bar.words();
            let (mut x, ink) = match (bar.saved, bar.blocked) {
                (true, _) => (at.x + TICK as i32 + 7, MINT),
                (_, true) => (at.x, tones.warn_text),
                _ => (at.x, INK),
            };
            if bar.saved {
                let y = snap(at.y + (TITLE.line() - px(TICK as i32)) / 2);
                icon(s, "tick", at.x, y, TICK, ink);
            }
            for (y, line) in TITLE.lines(title, at.y, at.room) {
                TITLE.face().draw(s, x, y, line, ink);
            }
            x = at.x;
            let y = at.y + TITLE.tall(title, at.room) + px(2);
            for (y, line) in DETAIL.lines(detail, y, at.room) {
                DETAIL.face().draw(s, x, y, line, DIM);
            }
            let off = bar.off();
            for (i, r) in at.buttons.iter().flatten().enumerate() {
                let state = State {
                    off: off[i],
                    ..buttons[i]
                };
                kit.button(s, *r, &bar.buttons()[i], state);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 14 and 13 px at 1.6, 2 px apart, in 10 px of padding and the line.
    #[test]
    fn the_bar_is_as_tall_as_what_it_says() {
        let desk = SettingsShell::of(1440, 900, true);
        let foot = |shell: &SettingsShell| shell.view.y + shell.view.height as i32;
        let open = desk.save_bar(SaveBar::default());
        assert_eq!((open.bar.x, open.bar.width), (453, 786));
        assert_eq!(open.bar.height, 67);
        assert_eq!(open.bar.y + 67 + 16, foot(&desk));
        let [back, save] = open.buttons.unwrap();
        assert_eq!(save.x + save.width as i32, 453 + 786 - 11);
        assert_eq!(back.x + back.width as i32 + 8, save.x);
        assert_eq!((back.height, back.y - open.bar.y), (36, 15));
        let saved = SaveBar {
            saved: true,
            ..SaveBar::default()
        };
        let done = desk.save_bar(saved);
        assert_eq!((done.bar.height, done.buttons), (44, None));

        // A phone has the buttons under the words, half of the bar each.
        let phone = SettingsShell::of(390, 844, true);
        let open = phone.save_bar(SaveBar::default());
        assert_eq!((open.bar.x, open.bar.width), (12, 366));
        assert_eq!(open.bar.height, 115);
        assert_eq!(open.bar.y + 115 + 12, foot(&phone));
        let [back, save] = open.buttons.unwrap();
        assert_eq!((back.x, back.width, save.width), (25, 166, 166));
        assert_eq!(save.x + 166, 378 - 13);
        // Words that take another line push the bar up, not into the buttons.
        let narrow = SettingsShell::of(200, 844, true);
        let open = narrow.save_bar(SaveBar::default());
        assert!(open.bar.height > 115);
        assert_eq!(
            open.buttons.unwrap()[1].y + 36 + 13,
            open.bar.y + open.bar.height as i32
        );
    }

    #[test]
    fn a_refused_exit_warns_in_the_themes_warning_colour() {
        let c = ChatScene::connected(1280, 800, "K".into(), "Ja".into(), vec![]);
        let shell = SettingsShell::of(1280, 800, false);
        let words = |blocked| {
            let bar = SaveBar {
                blocked,
                ..SaveBar::default()
            };
            let mut s = Surface::recorder(1280, 800);
            // It stands at once where nothing may move.
            s.frame(0, stellarr_ui::motion::Reduce::System);
            let at = shell.save_bar(bar);
            c.paint_save_bar(&mut s, ("test", 0), &at, bar, [State::default(); 2]);
            let has = |ink| s.commands().iter().any(|c| c.color == ink);
            let tones = &c.appearance.tones;
            (has(tones.warn_line), has(tones.warn_text))
        };
        assert_eq!(words(false), (false, false));
        assert_eq!(words(true), (true, true));
    }

    #[test]
    fn saved_is_said_for_a_moment_each_time() {
        let (mut saved, mut until) = (true, None);
        assert!(!flashed(&mut saved, &mut until, 10));
        assert_eq!(until, Some(1510));
        // Typed into and saved again before that, it starts over.
        saved = false;
        assert!(!flashed(&mut saved, &mut until, 500));
        saved = true;
        assert!(!flashed(&mut saved, &mut until, 600));
        assert!(!flashed(&mut saved, &mut until, 1510));
        assert!(flashed(&mut saved, &mut until, 2100));
        assert!(!saved && until.is_none());
    }
}
