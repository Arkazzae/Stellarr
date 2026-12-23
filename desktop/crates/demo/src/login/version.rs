//! The line about a new version of the app over a page's language: whoever
//! cannot sign in is the one who may need that version most.
use super::*;
use crate::updates::{Does, UpdatePress, words};
use stellarr_updater::{Status, Version};

/// How tall the line is.
pub(super) const NEWS: i32 = 32;

/// What a page knows of the updates.
#[derive(Default)]
pub(super) struct News {
    status: Option<Status>,
    /// The version the person pressed for, and is told more of.
    asked: Option<Version>,
}

impl Login {
    /// Says how far the updates are, in a build that looks for any.
    pub fn update_status(&mut self, status: Option<&Status>) {
        if self.news.status.as_ref() != status {
            self.news.status = status.cloned()
        }
    }
    /// What the line says and its link, empty while there is nothing to
    /// press.
    pub(crate) fn news(&self) -> Option<(String, String)> {
        let status = self.news.status.as_ref()?;
        words::line(status, self.news.asked)
    }
    /// The line's height, nothing without one.
    pub(super) fn news_tall(&self) -> i32 {
        if self.has_bar() && self.news().is_some() {
            NEWS
        } else {
            0
        }
    }
    pub(super) fn news_line(&self, p: &mut Pen) {
        if let Some((about, link)) = self.news() {
            p.news(&about, (Id::Update, &link))
        }
    }
    pub(super) fn news_pressed(&mut self) -> Option<LoginAction> {
        let status = self.news.status.as_ref()?;
        Some(match words::does(status)? {
            Does::Look => LoginAction::Update(UpdatePress::Look),
            Does::Restart => LoginAction::Update(UpdatePress::Restart),
            Does::Page(version) => LoginAction::Open(stellarr_updater::page(version)),
            Does::Go => {
                self.news.asked = words::offer(&status.step).map(|offer| offer.version);
                LoginAction::Update(UpdatePress::Go)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::tests::status;
    use stellarr_updater::Step;

    fn page(w: u32, step: Step) -> Login {
        language::sign_in(language::Locale::En);
        let mut login = Login::new(w, 720, "chat.example.test".into());
        login.update_status(Some(&status(step)));
        login
    }
    fn told(login: &Login) -> Option<(String, String)> {
        login.news()
    }

    #[test]
    fn a_page_offers_a_version_that_is_ready() {
        use crate::updates::tests::offer;
        for w in [420, 1280] {
            let mut login = page(w, Step::Ready(offer()));
            let (about, link) = told(&login).unwrap();
            assert_eq!(
                (about.as_str(), link.as_str()),
                ("Version 0.3.0 is ready", "Restart")
            );
            let hits = login.hits();
            let hit = hits.iter().find(|hit| hit.id == Id::Update).unwrap();
            assert_eq!(hit.label, "Restart");
            // Over the language, on the page.
            let under = hits.iter().find(|hit| hit.id == Id::Language).unwrap();
            assert!(hit.rect.y + hit.rect.height as i32 <= under.rect.y);
            assert!(hit.rect.x >= 0 && hit.rect.x + hit.rect.width as i32 <= w as i32);
            assert!(under.rect.y + under.rect.height as i32 <= 720 + login.frame().limit);
            assert!(matches!(
                login.activate(Id::Update),
                Some(LoginAction::Update(UpdatePress::Restart))
            ));
        }
        language::sign_in(language::Locale::Pl);
    }

    #[test]
    fn a_page_says_nothing_of_what_comes_by_itself_until_asked() {
        use crate::updates::tests::{loading, offer};
        for step in [Step::Idle, Step::Looking, Step::Newest, loading()] {
            assert_eq!(told(&page(1280, step)), None);
        }
        let mut login = page(1280, Step::Offered(offer()));
        assert_eq!(told(&login).unwrap().1, "Download version 0.3.0");
        assert!(matches!(
            login.activate(Id::Update),
            Some(LoginAction::Update(UpdatePress::Go))
        ));
        login.update_status(Some(&status(loading())));
        let (about, link) = told(&login).unwrap();
        assert_eq!(about, "Downloading 0.3.0: 40 / 163 MB");
        assert!(link.is_empty());
        assert!(login.hits().iter().all(|hit| hit.id != Id::Update));
        language::sign_in(language::Locale::Pl);
    }
}
