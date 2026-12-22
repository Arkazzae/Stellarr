//! The notification centre of macOS and the count on the app in the Dock.
//! Whether a notification stays up is the person's choice in the system's
//! settings; an app cannot ask for it.
use super::*;
use stellarr_client::{
    attention::macos::{self, State},
    badge,
};

pub(super) type Handle = macos::Shown;

pub(super) fn show(notice: Notice, reply: Reply) -> Option<Handle> {
    macos::show(&notice.words.title, &notice.words.body, move |fate| {
        reply.send(match fate {
            macos::Fate::Opened => Fate::Opened,
            macos::Fate::Gone => Fate::Gone,
            macos::Fate::Failed => Fate::Failed,
        })
    })
}
pub(super) fn probe(answer: Answer) {
    macos::probe(move |state| {
        answer.send(match state {
            State::Unknown => Popups::Unknown,
            State::Ready => Popups::Ready,
            State::Blocked => Popups::Blocked,
            State::Missing => Popups::Missing,
        })
    })
}
pub(super) fn settle(patience: std::time::Duration) {
    macos::settle(patience)
}
pub(super) fn count(_: &winit::window::Window, unread: u32) {
    badge::dock(&match unread {
        0 => String::new(),
        1..=99 => unread.to_string(),
        _ => "99+".into(),
    })
}
