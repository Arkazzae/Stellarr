//! What the app and the program that installs for it as root agree on.

use crate::Reason;

/// Why `stellarr-install-update` stopped, said by its exit code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Stopped {
    /// It was started in another way than the app starts it.
    Usage = 2,
    /// The package is not one a key of this build vouches for.
    Refused = 3,
    /// That version, or a later one, is installed.
    Older = 4,
    /// Another one is at work.
    Busy = 5,
    /// A file could not be read or written.
    Files = 6,
    /// The disk is full.
    Full = 7,
    /// The package manager did not install it.
    Manager = 8,
}

impl Stopped {
    const ALL: [Stopped; 7] = [
        Stopped::Usage,
        Stopped::Refused,
        Stopped::Older,
        Stopped::Busy,
        Stopped::Files,
        Stopped::Full,
        Stopped::Manager,
    ];

    /// What the exit code of `pkexec` says: its own, or that of the program it
    /// started. Nothing when a signal ended it.
    pub(crate) fn reason(code: Option<i32>) -> Reason {
        let known = Stopped::ALL.into_iter();
        match known
            .into_iter()
            .find(|stopped| code == Some(*stopped as i32))
        {
            Some(Stopped::Refused | Stopped::Older) => Reason::Refused,
            Some(Stopped::Busy) => Reason::Busy,
            Some(Stopped::Files) => Reason::Folder,
            Some(Stopped::Full) => Reason::Space,
            Some(Stopped::Usage | Stopped::Manager) => Reason::Manager,
            None => match code {
                Some(126) => Reason::Dismissed,
                Some(127) => Reason::NoPrompt,
                _ => Reason::Manager,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_end_has_its_reason() {
        for (code, reason) in [
            (3, Reason::Refused),
            (5, Reason::Busy),
            (6, Reason::Folder),
            (7, Reason::Space),
            (8, Reason::Manager),
            (100, Reason::Manager),
            (126, Reason::Dismissed),
            (127, Reason::NoPrompt),
        ] {
            assert_eq!(Stopped::reason(Some(code)), reason, "{code}");
        }
        assert_eq!(Stopped::reason(None), Reason::Manager);
    }
}
