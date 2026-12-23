//! The picture behind the whole app, as `WallpaperSection.tsx` and
//! `wallpaperUpload.ts` handle it: a picked file goes up at once and is only
//! then recorded in the theme, a picture from a theme file is asked about,
//! and so is taking the picture away. Midnight and "Restore defaults" hide
//! it and leave it on the account.
use super::*;
use stellarr_client::chat_ops::admin::{Panel, Request, assets::Picture};
use stellarr_client::chat_ops::appearance::Backdrop;
use stellarr_client::chat_ops::{Op, ResultView};

pub(super) use stellarr_client::chat_ops::admin::wallpaper::Source;

pub(super) const WALLPAPER: Picture = Picture::Wallpaper;

/// A change of the account's picture, from the choice to its answer.
#[derive(Clone, Debug)]
pub(super) enum Task {
    /// The new picture, and how it is shown when a file says so.
    Upload(Source, Option<Backdrop>),
    /// The picture of the theme in the BetterDiscord dialog.
    Bring(Source),
    Remove,
    /// The theme as a file at this place, with the picture in it.
    Export(std::path::PathBuf),
}
impl Task {
    /// Its row is the theme file's and not the picture's.
    fn of_file(&self) -> bool {
        matches!(self, Self::Export(_) | Self::Upload(Source::Bytes(_), _))
    }
}

impl ChatScene {
    /// Whether the account has a picture, shown or not.
    pub(super) fn has_wallpaper(&self) -> bool {
        self.account_wallpaper().is_some()
    }
    fn account_wallpaper(&self) -> Option<&str> {
        let account = self.appearance.profile.account.as_ref()?;
        WALLPAPER.url(account)
    }
    pub(super) fn choose_wallpaper(&mut self) {
        self.appearance.profile.browsing = Some(WALLPAPER);
        self.action = Some(Action::BrowseImage);
    }
    /// The endings of the pictures that may be chosen now, for the window
    /// that lists files. Only a wallpaper may be an AVIF, as on the web.
    pub fn picture_endings(&self) -> &'static [&'static str] {
        const ALL: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "avif"];
        let wallpaper = self.appearance.profile.browsing == Some(WALLPAPER);
        &ALL[..if wallpaper { 6 } else { 5 }]
    }
    pub(crate) fn wallpaper_picked(&mut self, path: std::path::PathBuf) {
        self.change_wallpaper(Task::Upload(Source::File(path), None));
    }
    pub(super) fn change_wallpaper(&mut self, task: Task) {
        self.appearance.looks.tell(task.of_file(), None);
        self.appearance.picture = Some(task);
        self.send_wallpaper();
    }
    /// Sends the change once no other request of the sheet is on its way.
    pub(super) fn send_wallpaper(&mut self) {
        let waiting = self.appearance.profile.waiting.is_some();
        if self.live.is_none() || waiting || self.action.is_some() {
            return;
        }
        let request = match &self.appearance.picture {
            None => return,
            Some(Task::Remove) => Request::Wallpaper(None),
            Some(Task::Upload(source, _) | Task::Bring(source)) => {
                Request::Wallpaper(Some(source.clone()))
            }
            Some(Task::Export(path)) => {
                let theme = Box::new(self.appearance.current.clone());
                let address = self.account_wallpaper().unwrap_or_default().to_owned();
                Request::ThemeFile(theme, address, path.clone())
            }
        };
        self.appearance.picture_sent = true;
        self.appearance.profile.waiting = Some(self.active);
        self.action = Some(Action::Chat(self.active, Op::Admin(request)));
    }
    /// Whether the sheet's answer now due is the picture's.
    pub(super) fn wallpaper_answers(&self) -> bool {
        self.appearance.picture_sent
    }
    pub(super) fn wallpaper_answer(&mut self, result: ResultView) {
        self.appearance.picture_sent = false;
        let Some(task) = self.appearance.picture.take() else {
            return;
        };
        let looks = &mut self.appearance.looks;
        let of_file = task.of_file();
        let (account, placeholder, first_frame) = match result {
            ResultView::Admin(Panel::Wallpaper(account, stand_in, first_frame)) => {
                (account, stand_in, first_frame)
            }
            ResultView::Admin(Panel::ThemeFile(whole)) => {
                let unread = web!("theme.file.wallpaperUnreadable");
                return looks.tell(of_file, (!whole).then_some((unread, true)));
            }
            ResultView::Error(error) => {
                let why = language::worker_message(error);
                if let (Task::Bring(..), Some(dialog)) = (&task, &mut looks.bring) {
                    return dialog.refuse(why);
                }
                return looks.tell(of_file, Some((why, true)));
            }
            _ => return,
        };
        // The dialog says nothing of it, and it is closed by then.
        if matches!(task, Task::Bring(_)) {
            self.take_account(account);
            return self.finish_brought(placeholder);
        }
        if first_frame {
            looks.tell(of_file, Some((web!("theme.wallpaper.firstFrame"), false)));
        }
        self.take_account(account);
        let mut theme = self.appearance.current.clone();
        theme.wallpaper = match task {
            Task::Upload(_, shown) => Some(Backdrop {
                placeholder,
                ..shown.or(theme.wallpaper).unwrap_or_default()
            }),
            _ => None,
        };
        self.choose_theme(theme);
    }
}

#[cfg(test)]
mod tests {
    use super::super::looks::Knob;
    use super::super::tests::scene;
    use super::*;
    use stellarr_client::chat_ops::admin::Account;

    fn account(c: &ChatScene, url: Option<&str>) -> Account {
        let account = c.appearance.profile.account.clone().unwrap();
        account.with_picture(Picture::Wallpaper, url)
    }
    fn answer(c: &mut ChatScene, url: Option<&str>) {
        let panel = Panel::Wallpaper(account(c, url), url.map(Into::into), false);
        c.chat_result(0, ResultView::Admin(panel));
    }
    fn picture(c: &mut ChatScene) -> Option<Request> {
        match c.take_action() {
            Some(Action::Chat(_, Op::Admin(request))) => Some(request),
            None => None,
            other => panic!("{other:?}"),
        }
    }
    #[test]
    fn a_picked_picture_goes_up_at_once_and_is_shown_when_the_account_has_it() {
        let mut c = scene(1280, 800);
        c.looks_action(Knob::Choose);
        assert_eq!(c.take_action(), Some(Action::BrowseImage));
        assert!(c.picture_endings().contains(&"avif"));
        c.image_selected("/tmp/view.png".into(), || {});
        assert!(!c.picture_endings().contains(&"avif"));
        let source = Source::File("/tmp/view.png".into());
        assert_eq!(picture(&mut c), Some(Request::Wallpaper(Some(source))));
        // One change at a time, and nothing is recorded before the answer.
        c.looks_action(Knob::Choose);
        assert!(c.take_action().is_none());
        assert_eq!(c.appearance.current.wallpaper, None);
        answer(&mut c, Some("/assets/1"));
        // The answer above names the picture where its stand-in goes.
        let shown = |shade, blur, stand_in: &str| {
            Some(Backdrop {
                shade,
                blur,
                placeholder: Some(stand_in.into()),
            })
        };
        let first = Backdrop::default();
        assert_eq!(
            c.appearance.current.wallpaper,
            shown(first.shade, first.blur, "/assets/1")
        );
        assert!(c.theme_deadline().is_some());

        // Another picture keeps the shading and the blur in use.
        let mut theme = c.appearance.current.clone();
        theme.wallpaper = shown(35, 4, "/assets/1");
        c.choose_theme(theme);
        c.wallpaper_picked("/tmp/other.png".into());
        c.take_action();
        answer(&mut c, Some("/assets/2"));
        assert_eq!(c.appearance.current.wallpaper, shown(35, 4, "/assets/2"));
    }
    #[test]
    fn a_refused_picture_says_why_and_leaves_the_theme() {
        let mut c = scene(1280, 800);
        let before = c.appearance.current.clone();
        c.wallpaper_picked("/tmp/view.svg".into());
        c.take_action();
        c.chat_result(
            0,
            ResultView::Error("Tego pliku nie da się odczytać jako obrazu."),
        );
        assert!(
            c.appearance
                .looks
                .picture_note
                .is_some_and(|(_, failed)| failed)
        );
        assert!(c.appearance.picture.is_none());
        assert_eq!(c.appearance.current, before);
    }
    #[test]
    fn a_picture_waits_for_the_sheets_other_request() {
        let mut c = scene(1280, 800);
        c.load_profile();
        assert_eq!(picture(&mut c), Some(Request::Account));
        c.wallpaper_picked("/tmp/view.png".into());
        assert!(c.take_action().is_none());
        let me = account(&c, None);
        c.chat_result(0, ResultView::Admin(Panel::Account(me)));
        assert!(matches!(picture(&mut c), Some(Request::Wallpaper(Some(_)))));
    }
    #[test]
    fn removing_the_picture_asks_first_and_midnight_only_hides_it() {
        let mut c = scene(1280, 800);
        c.wallpaper_picked("/tmp/view.png".into());
        c.take_action();
        answer(&mut c, Some("/assets/1"));
        c.looks_action(Knob::Tile(0));
        assert_eq!(c.appearance.current.wallpaper, None);
        assert!(c.has_wallpaper());

        for (key, asked) in [(Key::Escape, false), (Key::Enter, true)] {
            c.looks_action(Knob::Remove);
            c.event(Event::Tab { reverse: false }, 0);
            c.event(Event::Key(key), 0);
            let request = picture(&mut c);
            assert_eq!(request == Some(Request::Wallpaper(None)), asked);
        }
        answer(&mut c, None);
        assert!(!c.has_wallpaper());
    }
}
