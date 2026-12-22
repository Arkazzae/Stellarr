//! The questions of the Appearance pane, as the web asks them in
//! `PaletteBoard.tsx`, `ThemeFileRow.tsx` and `WallpaperSection.tsx`: before
//! something takes the place of the person's own palette, since there is one
//! such palette, before a file's picture becomes the account's wallpaper and
//! before the wallpaper goes. Cancel comes first and has the focus; Escape
//! and a press beside the card answer the same. Nothing changes until "yes".
use super::wallpaper::{Source, Task};
use super::*;
use crate::accessibility::{Snapshot, Target as Access};
use crate::controls::{self, Answer, Asking, Place, Reply, Stop, Subject};
use crate::dialog::{QUESTION, show};
use stellarr_client::chat_ops::appearance::{Backdrop, Imported};
use stellarr_ui::icons::draw as icon;

/// What is asked, with what "yes" needs.
pub(super) enum Asked {
    /// A copy of the ready palette in use with this role changed to this
    /// colour.
    Fork(usize, String),
    /// The person's own palette goes.
    Discard,
    /// The theme of a file that was read and holds.
    File(Box<Imported>),
    /// The theme the BetterDiscord dialog shows.
    Bring,
    /// The picture that came in a theme file, and how it is shown.
    FileWallpaper(Arc<[u8]>, Backdrop),
    RemoveWallpaper,
}
pub(super) struct Question {
    asked: Asked,
    /// The palette that would be lost.
    name: Option<String>,
    asking: Asking,
    /// The pointer, kept from the pane under the card while it is open.
    pointer: Option<(i32, i32)>,
}
impl Question {
    fn shown(&self) -> controls::Question<'_> {
        let ask = |title, detail, yes| controls::Question {
            title,
            detail,
            about: (self.name.as_deref()).map(|name| Subject::Row { name, detail: "" }),
            field: None,
            failed: None,
            yes,
            no: web!("common.cancel"),
            danger: false,
            busy: false,
        };
        let replace = |detail| {
            let title = web!("theme.custom.replaceTitle");
            ask(title, detail, web!("theme.custom.replaceConfirm"))
        };
        match self.asked {
            Asked::Fork(..) => replace(web!("theme.custom.replaceDetail")),
            Asked::Discard => controls::Question {
                danger: true,
                ..ask(
                    web!("theme.custom.discardTitle"),
                    web!("theme.custom.discardDetail"),
                    web!("theme.custom.discardConfirm"),
                )
            },
            Asked::File(_) => replace(web!("theme.file.replaceDetail")),
            Asked::Bring => replace(web!("theme.bd.replaceDetail")),
            Asked::FileWallpaper(..) => controls::Question {
                no: web!("theme.file.wallpaperSkip"),
                ..ask(
                    web!("theme.file.wallpaperTitle"),
                    web!("theme.file.wallpaperDetail"),
                    web!("theme.file.wallpaperConfirm"),
                )
            },
            Asked::RemoveWallpaper => controls::Question {
                danger: true,
                ..ask(
                    web!("theme.wallpaper.removeTitle"),
                    web!("theme.wallpaper.removeDetail"),
                    web!("theme.wallpaper.remove"),
                )
            },
        }
    }
}

impl ChatScene {
    /// Asks before something takes the place of the person's own palette,
    /// or does it at once where there is none to lose.
    pub(super) fn ask_to_replace_theme(&mut self, asked: Asked) {
        let Some(mine) = self.appearance.current.custom.clone() else {
            return self.theme_question_confirmed(asked);
        };
        let name = looks::own_name(&mine).to_owned();
        self.ask_theme_question(asked, Some(name));
    }
    pub(super) fn ask_theme_question(&mut self, asked: Asked, name: Option<String>) {
        let pointer = self.pointer.take();
        self.appearance.pressed = None;
        self.appearance.looks.question = Some(Question {
            asked,
            name,
            asking: Asking::new(false),
            pointer,
        });
    }
    fn theme_question_confirmed(&mut self, asked: Asked) {
        match asked {
            Asked::Fork(role, code) => self.fork_palette(role, &code),
            Asked::Discard => self.discard_palette(),
            Asked::File(theme) => self.take_theme(*theme),
            Asked::Bring => self.take_brought(),
            Asked::FileWallpaper(data, shown) => {
                self.change_wallpaper(Task::Upload(Source::Bytes(data), Some(shown)))
            }
            Asked::RemoveWallpaper => self.change_wallpaper(Task::Remove),
        }
    }
    /// The open question, what its card says and where that is.
    fn theme_question(&self) -> Option<(&Question, controls::Question<'_>, controls::Asked)> {
        let open = self.appearance.looks.question.as_ref()?;
        let shown = open.shown();
        let laid = open.asking.laid(&shown, (self.geometry.w, self.geometry.h));
        Some((open, shown, laid))
    }
    /// While the card is open it takes every input of the sheet.
    pub(super) fn theme_question_event(&mut self, e: &Event) -> bool {
        let Some((open, shown, laid)) = self.theme_question() else {
            return false;
        };
        let pointer = match e {
            Event::Move(x, y) => Some((*x, *y)),
            Event::Leave | Event::Blur => None,
            _ => open.pointer,
        };
        let mut asking = open.asking;
        let reply = asking.hear(&shown, &laid, pointer, e);
        let looks = &mut self.appearance.looks;
        if let Reply::Answered(answer) = reply {
            let asked = looks.question.take().map(|q| q.asked);
            self.pointer = pointer;
            if let Some(asked) = asked.filter(|_| answer == Answer::Yes) {
                self.theme_question_confirmed(asked)
            }
        } else if let Some(open) = &mut looks.question {
            open.asking = asking;
            open.pointer = pointer;
        }
        true
    }
    /// Ask every frame: an answered card leaves as it came.
    pub(super) fn paint_theme_question(&self, s: &mut Surface) {
        show(
            s,
            "theme question",
            &QUESTION,
            self.appearance.tones.scrim_strong,
            self.theme_question().map(|asked| (asked.2.card, asked)),
            |s, (open, shown, laid)| {
                let keyed = self.keyboard_led();
                let state = |stop| open.asking.state(&laid, stop, open.pointer, keyed);
                let kit = self.kit(Place::Dialog, ROOM);
                kit.question(s, &shown, &laid, state, |s, r| {
                    kit.tile(s, r, |s, r| icon(s, "palette", r.x + 4, r.y + 4, 18, BODY))
                })
            },
        );
    }
    /// The card alone, for a reader: nothing under it can be reached.
    pub(super) fn accessible_theme_question(&self, tree: &mut Snapshot) -> bool {
        let Some((open, shown, laid)) = self.theme_question() else {
            return false;
        };
        let target = |stop| match stop {
            None => Access::Settings,
            Some(stop) => Access::Setting(usize::from(stop == Stop::Yes)),
        };
        shown.read(tree, &laid, open.asking.at, target, |_| {});
        true
    }
    /// Moves the card's focus to its `k`-th answer; None without a card.
    pub(super) fn theme_question_focus(&mut self, k: usize) -> Option<bool> {
        let open = self.appearance.looks.question.as_mut()?;
        let stop = [Stop::No, Stop::Yes].get(k);
        if let Some(stop) = stop {
            open.asking.at = *stop;
        }
        Some(stop.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::super::looks::Knob;
    use super::super::tests::{open, scene};
    use super::*;
    use accesskit::Role;
    use stellarr_client::chat_ops::{
        ResultView,
        admin::{Panel, assets::Picture},
    };

    /// The pane over a ready palette, beside one of the person's own.
    fn with_own(w: u32, h: u32) -> (ChatScene, Theme) {
        let mut mine = Custom::fork(3);
        mine.rename("Laguna");
        let theme = Theme {
            preset: 4,
            custom: Some(mine.into()),
            ..Default::default()
        };
        let mut c = scene(w, h);
        c.receive_theme(Some(theme.clone()));
        (c, theme)
    }
    fn asked(c: &ChatScene) -> Option<controls::Asked> {
        c.theme_question().map(|asked| asked.2)
    }
    /// Types a colour for the room in the open palette.
    fn recolour(c: &mut ChatScene) {
        let code = Target::Looks(Knob::Code(2));
        c.appearance.looks.open_board();
        let at = |i: &super::super::pane::Item| i.target == code;
        let k = c.settings_layout().items.iter().position(at).unwrap();
        assert!(c.settings_focus(k));
        c.event(Event::Text("#102030".into()), 0);
        c.event(Event::Key(Key::Enter), 0);
    }
    fn click(c: &mut ChatScene, (x, y): (i32, i32)) {
        for e in [Event::Move(x, y), Event::Down, Event::Up] {
            c.event(e, 0);
        }
    }
    fn middle(r: Rect) -> (i32, i32) {
        (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2)
    }
    /// The theme in use, with or without a wallpaper, as a file.
    struct File(std::path::PathBuf);
    impl File {
        fn new(theme: &Theme, wallpaper: bool) -> Self {
            let path = std::env::temp_dir().join(format!(
                "{}.stellarr-theme.json",
                stellarr_client::new_message_id()
            ));
            theme.export(&path, None).unwrap();
            if wallpaper {
                const DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
                let text = std::fs::read_to_string(&path).unwrap();
                let open = text.trim_end().strip_suffix('}').unwrap();
                let image = format!(
                    r#"{open},"wallpaper":{{"image":"data:image/png;base64,{DOT}","shade":35,"blur":4}}}}"#
                );
                std::fs::write(&path, image).unwrap();
            }
            Self(path)
        }
        fn load(&self, c: &mut ChatScene) {
            let (tx, rx) = std::sync::mpsc::channel();
            c.load_theme(self.0.clone(), move || tx.send(()).unwrap());
            rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
            assert!(c.receive_theme_file());
        }
    }
    impl Drop for File {
        fn drop(&mut self) {
            std::fs::remove_file(&self.0).unwrap();
        }
    }

    #[test]
    fn every_way_of_saying_no_keeps_the_own_palette_and_the_sheet() {
        for (w, h) in [(1280, 800), (680, 680), (320, 320)] {
            for way in 0..4 {
                let (mut c, theme) = with_own(w, h);
                recolour(&mut c);
                let card = asked(&c).unwrap();
                let window = Rect::new(0, 0, w, h);
                for r in [card.card, card.no, card.yes.unwrap()] {
                    assert_eq!(r.intersection(window), Some(r), "{w}");
                }
                match way {
                    0 => _ = c.event(Event::Key(Key::Escape), 0),
                    // The keyboard starts on Cancel.
                    1 => _ = c.event(Event::Key(Key::Enter), 0),
                    2 => click(&mut c, middle(card.no)),
                    _ => click(&mut c, (1, 1)),
                }
                assert!(asked(&c).is_none(), "{w} {way}");
                assert!(c.appearance.open);
                assert_eq!(c.appearance.current, theme);
                assert!(c.take_action().is_none());
            }
        }
    }
    #[test]
    fn replacing_copies_the_ready_palette_with_the_change() {
        for keys in [true, false] {
            let (mut c, _) = with_own(1280, 800);
            recolour(&mut c);
            if keys {
                c.event(Event::Tab { reverse: false }, 0);
                c.event(Event::Key(Key::Enter), 0);
            } else {
                let yes = asked(&c).unwrap().yes.unwrap();
                click(&mut c, middle(yes));
            }
            let a = &c.appearance;
            assert!(a.looks.question.is_none());
            let mut copy = Custom::fork(4);
            copy.rename("Mój Amethyst");
            assert!(copy.set_hex(2, "102030"));
            assert_eq!(a.current.selected(), Some(&copy));
        }
        // Without a palette to lose there is nothing to ask.
        let mut c = scene(1280, 800);
        recolour(&mut c);
        assert!(asked(&c).is_none() && c.appearance.current.own);
    }
    #[test]
    fn a_file_replaces_the_own_palette_and_the_wallpaper_only_when_told_to() {
        let file = File::new(
            &Theme {
                preset: 2,
                ..Default::default()
            },
            true,
        );
        let (mut c, theme) = with_own(1280, 800);
        file.load(&mut c);
        c.event(Event::Key(Key::Escape), 0);
        assert_eq!(c.appearance.current, theme);
        assert!(c.appearance.open);
        assert!(asked(&c).is_none());

        for wanted in [false, true] {
            file.load(&mut c);
            let yes = asked(&c).unwrap().yes.unwrap();
            click(&mut c, middle(yes));
            assert_eq!(c.appearance.current.selected().unwrap().name, "Evergreen");
            // The picture goes onto the account, so it is a question apart.
            assert!(asked(&c).unwrap().lead.is_none());
            assert!(c.take_action().is_none());
            c.event(Event::Tab { reverse: false }, 0);
            let answer = if wanted { Key::Enter } else { Key::Escape };
            c.event(Event::Key(answer), 0);
            assert_eq!(c.take_action().is_some(), wanted);
        }
        let account = c.appearance.profile.account.clone().unwrap();
        let account = account.with_picture(Picture::Wallpaper, Some("/assets/1"));
        c.chat_result(0, ResultView::Admin(Panel::Wallpaper(account, None, false)));
        let shown = c.appearance.current.wallpaper.clone().unwrap();
        assert_eq!((shown.shade, shown.blur), (35, 4));
    }
    #[test]
    fn a_file_that_does_not_hold_is_refused_without_a_question() {
        let file = File::new(&Theme::default(), false);
        std::fs::write(&file.0, "{}").unwrap();
        let (mut c, theme) = with_own(1280, 800);
        file.load(&mut c);
        let note = c.appearance.looks.file_note;
        assert!(asked(&c).is_none() && note.is_some_and(|(_, failed)| failed));
        assert_eq!(c.appearance.current, theme);
    }
    #[test]
    fn a_question_left_open_is_gone_when_the_sheet_opens_again() {
        let (mut c, theme) = with_own(1280, 800);
        recolour(&mut c);
        c.close_settings();
        open(&mut c, Some(Page::Appearance));
        assert!(asked(&c).is_none());
        assert_eq!(c.appearance.current, theme);
    }
    #[test]
    fn a_reader_gets_the_card_alone_and_can_answer_it() {
        let (mut c, _) = with_own(1280, 800);
        recolour(&mut c);
        let tree = Snapshot::new(1., None, Some(&c));
        assert_eq!(tree.items.len(), 3);
        let card = &tree.items[0].node;
        assert_eq!(card.role(), Role::Dialog);
        assert!(card.description().unwrap().contains("Laguna"));
        assert!(tree.items[1].focused);
        assert!(tree.items[2].focus(None, Some(&mut c)));
        c.event(Event::Key(Key::Enter), 0);
        assert!(c.appearance.current.own);
    }
}
