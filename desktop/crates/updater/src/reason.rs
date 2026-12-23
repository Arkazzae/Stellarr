use serde::{Deserialize, Serialize};
use std::{fmt, io};

/// Why a new version did not come, in the terms a person can do something
/// about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reason {
    /// The release's server cannot be reached, or the download broke off.
    Network,
    /// The release's server answers no more questions from this address for
    /// now.
    Limited,
    /// What came is not what the release says it is.
    Refused,
    /// The disk is full.
    Space,
    /// The app's place cannot be written to by this person.
    Folder,
    /// The app does not stand in a place of its own: it runs from its disk
    /// image, or from where macOS put it for the time being.
    Moved,
    /// The package could not be unpacked, or what is in it does not start.
    Unpack,
    /// The system has nothing that asks for the administrator's password.
    NoPrompt,
    /// The person did not give the password.
    Dismissed,
    /// The system's package manager is busy with something else.
    Busy,
    /// The system's package manager would not install it.
    Manager,
    /// The new version did not start here, and this one was put back.
    FellBack,
}

impl fmt::Display for Reason {
    /// For the log.
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Reason::Network => "no connection, or it broke off",
            Reason::Limited => "asked too often from this address",
            Reason::Refused => "not what the release says it is",
            Reason::Space => "the disk is full",
            Reason::Folder => "the app's place cannot be written to",
            Reason::Moved => "the app does not stand in a place of its own",
            Reason::Unpack => "it cannot be unpacked, or does not start",
            Reason::NoPrompt => "nothing here asks for the password",
            Reason::Dismissed => "the password was not given",
            Reason::Busy => "the package manager is busy",
            Reason::Manager => "the package manager would not install it",
            Reason::FellBack => "it did not start here",
        })
    }
}

impl From<io::Error> for Reason {
    /// What went wrong with a file of the update.
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Reason::Space,
            _ => Reason::Folder,
        }
    }
}
