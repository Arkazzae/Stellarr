//! "Reduce motion" in the accessibility settings of macOS.
use super::Tell;
use stellarr_client::system;

pub(super) struct Watch;
impl Watch {
    pub(super) fn read(&self) -> Option<bool> {
        Some(system::reduced_motion())
    }
}

pub(super) fn watch(tell: Tell) -> Option<Watch> {
    tell.say(system::reduced_motion());
    system::watch_motion(move |calm| tell.say(calm));
    Some(Watch)
}
