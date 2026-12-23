use crate::{Keys, Version};

/// Where releases are, and who may sign them.
#[derive(Clone, Debug)]
pub struct Source {
    /// Gives the tags of the app's releases, as GitHub's API lists them.
    pub(crate) tags: String,
    /// Under this address a release's files are at `desktop-vX.Y.Z/name`.
    pub(crate) files: String,
    pub(crate) keys: Keys,
    /// Whether every connection has to be encrypted.
    pub(crate) https: bool,
    /// What this build takes itself for, when that is not its own version.
    pub version: Option<Version>,
}

impl Source {
    /// The app's own releases. Nothing changes these at run time: no setting,
    /// no variable, no file.
    #[cfg(not(feature = "rehearsal"))]
    pub fn of_this_build() -> Source {
        Source {
            tags: "https://api.github.com/repos/Arkazzae/Stellarr/git/matching-refs/tags/desktop-v"
                .into(),
            files: "https://github.com/Arkazzae/Stellarr/releases/download".into(),
            keys: Keys::read(include_str!("../keys.txt")),
            https: true,
            version: None,
        }
    }

    /// The releases a rehearsal makes for itself, written into the build when
    /// it is compiled. No package that is published has this feature: every
    /// one is searched for the mark `stellarr-rehearsal`.
    #[cfg(feature = "rehearsal")]
    pub fn of_this_build() -> Source {
        let server = env!("STELLARR_REHEARSAL_SERVER");
        // Not worked out by the compiler, or the mark is not in the program.
        assert!(server.ends_with(std::hint::black_box("/stellarr-rehearsal")));
        Source {
            tags: format!("{server}/tags"),
            files: format!("{server}/files"),
            keys: Keys::read(env!("STELLARR_REHEARSAL_KEYS")),
            https: false,
            version: env!("STELLARR_REHEARSAL_VERSION").parse().ok(),
        }
    }

    /// Who may sign them.
    pub fn keys(&self) -> Keys {
        self.keys.clone()
    }

    pub(crate) fn file(&self, version: Version, name: &str) -> String {
        format!("{}/desktop-v{version}/{name}", self.files)
    }
}

/// The page of a release, for whoever has to fetch a package by hand.
pub fn page(version: Version) -> String {
    format!("https://github.com/Arkazzae/Stellarr/releases/tag/desktop-v{version}")
}

#[cfg(all(test, not(feature = "rehearsal")))]
mod tests {
    use super::*;

    #[test]
    fn only_the_apps_own_releases_over_encrypted_connections() {
        let source = Source::of_this_build();
        assert!(source.https && source.version.is_none());
        assert_eq!(
            source.file(Version(0, 2, 0), "a.zip"),
            "https://github.com/Arkazzae/Stellarr/releases/download/desktop-v0.2.0/a.zip"
        );
        assert!(source.tags.starts_with("https://api.github.com/repos/"));
    }
}
