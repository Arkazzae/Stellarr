//! The picture behind the whole app, as `WallpaperSection.tsx` and
//! `wallpaperUpload.ts` handle it: a picked file goes up at once and is only
//! then recorded in the theme, a picture from a theme file is asked about,
//! and so is taking the picture away. Midnight and "Restore defaults" hide
//! it and leave it on the account.
use super::question::Asked;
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
    Remove,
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
    pub(super) fn wallpaper_busy(&self) -> bool {
        let a = &self.appearance;
        matches!(a.picture, Some(Task::Upload(..)))
    }
    pub(super) fn wallpaper_action(&mut self, target: Target) {
        if self.appearance.picture.is_some() {
            return;
        }
        match target {
            Target::Unpicture(_) => self.ask_theme_question(Asked::RemoveWallpaper, None),
            _ => {
                self.appearance.profile.browsing = Some(WALLPAPER);
                self.action = Some(Action::BrowseImage);
            }
        }
    }
    pub(crate) fn wallpaper_picked(&mut self, path: std::path::PathBuf) {
        self.change_wallpaper(Task::Upload(Source::File(path), None));
    }
    pub(super) fn change_wallpaper(&mut self, task: Task) {
        self.appearance.error = None;
        self.appearance.picture = Some(task);
        self.send_wallpaper();
    }
    /// Sends the change once no other request of the sheet is on its way.
    pub(super) fn send_wallpaper(&mut self) {
        let p = &mut self.appearance.profile;
        if self.live.is_none() || p.waiting.is_some() || self.action.is_some() {
            return;
        }
        let source = match &self.appearance.picture {
            None => return,
            Some(Task::Remove) => None,
            Some(Task::Upload(source, _)) => Some(source.clone()),
        };
        self.appearance.picture_sent = true;
        p.waiting = Some(self.active);
        self.action = Some(Action::Chat(
            self.active,
            Op::Admin(Request::Wallpaper(source)),
        ));
    }
    /// Whether the sheet's answer now due is the picture's.
    pub(super) fn wallpaper_answers(&self) -> bool {
        self.appearance.picture_sent
    }
    pub(super) fn wallpaper_answer(&mut self, result: ResultView) {
        self.appearance.picture_sent = false;
        let task = self.appearance.picture.take();
        let (account, first_frame) = match result {
            ResultView::Admin(Panel::Wallpaper(account, first_frame)) => (account, first_frame),
            ResultView::Error(error) => {
                self.appearance.error = Some(language::worker_message(error));
                return;
            }
            _ => return,
        };
        self.take_account(account);
        if first_frame {
            self.appearance.error = Some(web!("theme.wallpaper.firstFrame"));
        }
        let mut theme = self.appearance.current.clone();
        theme.wallpaper = match task {
            Some(Task::Upload(_, shown)) => Some(Backdrop {
                // The stand-in is of the picture before this one.
                placeholder: None,
                ..shown.or(theme.wallpaper).unwrap_or_default()
            }),
            _ => None,
        };
        self.choose_theme(theme);
    }
    /// How the picture is shown, while there is one and the theme shows it.
    pub(crate) fn shown_wallpaper(
        &self,
    ) -> Option<(&stellarr_client::images::Wallpaper, &Backdrop)> {
        let theme = &self.appearance.current;
        self.images
            .wallpaper
            .as_ref()
            .zip(theme.wallpaper.as_ref())
            .filter(|(_, shown)| !theme.high && shown.shade < 100)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::scene;
    use super::*;
    use stellarr_client::chat_ops::admin::Account;

    fn account(c: &ChatScene, url: Option<&str>) -> Account {
        let account = c.appearance.profile.account.clone().unwrap();
        account.with_picture(Picture::Wallpaper, url)
    }
    fn answer(c: &mut ChatScene, url: Option<&str>) {
        let panel = Panel::Wallpaper(account(c, url), false);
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
        c.activate_setting(Target::Picture(Picture::Wallpaper));
        assert_eq!(c.take_action(), Some(Action::BrowseImage));
        c.image_selected("/tmp/view.png".into(), || {});
        let source = Source::File("/tmp/view.png".into());
        assert_eq!(picture(&mut c), Some(Request::Wallpaper(Some(source))));
        // One change at a time, and nothing is recorded before the answer.
        c.activate_setting(Target::Picture(Picture::Wallpaper));
        assert!(c.take_action().is_none());
        assert_eq!(c.appearance.current.wallpaper, None);
        answer(&mut c, Some("/assets/1"));
        assert_eq!(c.appearance.current.wallpaper, Some(Backdrop::default()));
        assert!(c.theme_deadline().is_some());

        // Another picture keeps the shading and the blur in use.
        let mut theme = c.appearance.current.clone();
        let shown = Backdrop {
            shade: 35,
            blur: 4,
            placeholder: None,
        };
        theme.wallpaper = Some(Backdrop {
            placeholder: Some("dot".into()),
            ..shown.clone()
        });
        c.choose_theme(theme);
        c.wallpaper_picked("/tmp/other.png".into());
        c.take_action();
        answer(&mut c, Some("/assets/2"));
        assert_eq!(c.appearance.current.wallpaper, Some(shown));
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
        assert!(c.appearance.error.is_some() && !c.wallpaper_busy());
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
        c.activate_setting(Target::Preset(0));
        assert_eq!(c.appearance.current.wallpaper, None);
        assert!(c.has_wallpaper());

        for (key, asked) in [(Key::Escape, false), (Key::Enter, true)] {
            c.activate_setting(Target::Unpicture(Picture::Wallpaper));
            c.event(Event::Tab { reverse: false }, 0);
            c.event(Event::Key(key), 0);
            let request = picture(&mut c);
            assert_eq!(request == Some(Request::Wallpaper(None)), asked);
        }
        answer(&mut c, None);
        assert!(!c.has_wallpaper());
    }
}
