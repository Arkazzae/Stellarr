//! What the app says of its own new versions and what the person does about
//! them: a row at the foot of either rail, its rows in the settings, a line
//! under a sign-in page, and a question before a restart would cut something
//! off. Looking, downloading and changing the version is the work of
//! `stellarr-updater`, which the app runs; a scene only hears how far it is.
use super::*;
use controls::Asking;
use stellarr_client::chat_ops::agenda::clock::{self, Timestamp};
use stellarr_updater::{Kind, Offer, Reason, Status, Step, Version};

mod ask;
mod rail;
#[cfg(test)]
pub(crate) mod tests;
pub(crate) mod words;
pub(crate) use words::Does;

/// What the person wants of the updates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdatePress {
    /// To know whether there is a new version.
    Look,
    /// To have it brought or installed, or another try at that.
    Go,
    /// The app to start again as the version that is ready.
    Restart,
    /// The app to look by itself, or not to.
    Automatic(bool),
    /// Nothing more on a version that was taken back.
    Told,
}

/// What a scene knows of the updates.
#[derive(Default)]
pub(crate) struct Updates {
    /// Nothing in a build that looks for none.
    status: Option<Status>,
    /// The version whose row the person put away, until the app starts again.
    away: Option<Version>,
    /// The one they pressed for, and are told more of.
    asked: Option<Version>,
    /// The question before a restart.
    asking: Option<Asking>,
    /// The rails keep room for the row.
    row: bool,
    /// For the app, apart from the scene's one request.
    outbox: Vec<UpdatePress>,
}

impl ChatScene {
    /// Says how far the updates are, in a build that looks for any.
    pub fn update_status(&mut self, status: Option<&Status>) {
        if self.updates.status.as_ref() == status {
            return;
        }
        self.updates.status = status.cloned();
        if self.update_does() != Some(Does::Restart) {
            self.updates.asking = None;
        }
        self.follow_update_row();
    }
    /// A restart now would cut something of the person's off, which only
    /// their word may do.
    pub fn restart_cuts(&self) -> bool {
        !self.update_losses().is_empty()
    }
    /// Takes over what the person said of a version from the scene this one
    /// replaces.
    pub fn adopt_updates(&mut self, old: &mut Self) {
        self.updates = std::mem::take(&mut old.updates);
        self.updates.row = false;
        self.follow_update_row();
    }
    pub(crate) fn updates_shown(&self) -> Option<&Status> {
        self.updates.status.as_ref()
    }
    fn update_does(&self) -> Option<Does> {
        self.updates.status.as_ref().and_then(words::does)
    }
    /// The app is at something, and there is nothing to press meanwhile.
    pub(crate) fn update_busy(&self) -> bool {
        self.updates.status.is_some() && self.update_does().is_none()
    }
    fn ask_updates(&mut self, press: UpdatePress) {
        self.updates.outbox.push(press)
    }
    /// What the person pressed, for the app to carry out.
    pub fn take_update_press(&mut self) -> Option<UpdatePress> {
        let outbox = &mut self.updates.outbox;
        (!outbox.is_empty()).then(|| outbox.remove(0))
    }
    /// The one button that fits the state was pressed.
    pub(crate) fn update_pressed(&mut self) {
        let Some(status) = &self.updates.status else {
            return;
        };
        match words::does(status) {
            Some(Does::Look) => self.ask_updates(UpdatePress::Look),
            Some(Does::Go) => {
                self.updates.asked = words::offer(&status.step).map(|offer| offer.version);
                self.updates.away = None;
                self.ask_updates(UpdatePress::Go)
            }
            Some(Does::Restart) => self.restart_pressed(),
            Some(Does::Page(version)) => {
                self.action = Some(Action::OpenWeb(stellarr_updater::page(version)))
            }
            None => {}
        }
    }
    /// The switch was pressed. It turns at once, and the app says the same.
    pub(crate) fn update_switched(&mut self) {
        if let Some(status) = &mut self.updates.status {
            status.automatic = !status.automatic;
            let on = status.automatic;
            self.ask_updates(UpdatePress::Automatic(on))
        }
    }
    /// The state as a screen reader hears it when it changes, without the
    /// numbers of a download, which change all the time.
    pub(crate) fn update_said(&self) -> Option<String> {
        let status = self.updates.status.as_ref()?;
        let Some((title, detail)) = self.update_row_words() else {
            // What came of a press in the settings.
            let pressed = matches!(
                status.step,
                Step::Looking | Step::Newest | Step::Failed(..) | Step::Preparing(_)
            );
            let told = pressed && self.version_shown();
            return told.then(|| words::state(status, Timestamp::now(), &clock::zone()));
        };
        Some(match status.step {
            Step::Loading { .. } => title,
            _ => format!("{title}. {detail}"),
        })
    }
}
