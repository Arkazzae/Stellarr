use super::*;
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Page {
    Account,
    Security,
    Sessions,
    Encryption,
    Privacy,
    #[default]
    Appearance,
    Language,
    Notifications,
    Sounds,
    Voice,
    Shortcuts,
    Advanced,
}
impl Page {
    /// The web's two groups and order: who you are, then what the app does.
    pub const GROUPS: [(bool, &'static [Self]); 2] = [
        (
            true,
            &[
                Self::Account,
                Self::Security,
                Self::Sessions,
                Self::Encryption,
                Self::Privacy,
            ],
        ),
        (
            false,
            &[
                Self::Appearance,
                Self::Language,
                Self::Notifications,
                Self::Sounds,
                Self::Voice,
                Self::Shortcuts,
                Self::Advanced,
            ],
        ),
    ];
    pub fn caption(account: bool) -> &'static str {
        if account {
            web!("settings.group.account")
        } else {
            web!("settings.group.app")
        }
    }
    /// Demo has no account, so only the panes that work offline remain.
    pub fn offline(self) -> bool {
        matches!(self, Self::Appearance | Self::Language)
    }
    pub fn labels(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Account => (
                web!("settings.account.title"),
                web!("settings.account.detail"),
                "at",
            ),
            Self::Security => (
                web!("settings.security.title"),
                web!("settings.security.detail"),
                "lock",
            ),
            Self::Sessions => (
                web!("settings.sessions.title"),
                web!("settings.sessions.detail"),
                "mobile",
            ),
            Self::Encryption => (
                web!("settings.encryption.title"),
                web!("settings.encryption.detail"),
                "lock",
            ),
            Self::Privacy => (
                web!("settings.privacy.title"),
                web!("settings.privacy.detail"),
                "shield",
            ),
            Self::Appearance => (
                web!("settings.appearance.title"),
                web!("settings.appearance.detail"),
                "palette",
            ),
            Self::Language => (
                web!("settings.language.title"),
                web!("settings.language.detail"),
                "language",
            ),
            Self::Notifications => (
                web!("settings.notifications.title"),
                web!("settings.notifications.detail"),
                "bell",
            ),
            Self::Sounds => (
                web!("settings.sounds.title"),
                web!("settings.sounds.detail"),
                "sound",
            ),
            Self::Voice => (
                web!("settings.voice.title"),
                web!("settings.voice.detail"),
                "mic",
            ),
            Self::Shortcuts => (
                web!("settings.shortcuts.title"),
                web!("settings.shortcuts.detail"),
                "sliders",
            ),
            Self::Advanced => (
                web!("settings.advanced.title"),
                web!("settings.advanced.detail"),
                "code",
            ),
        }
    }
}
impl ChatScene {
    /// Opens the voice shortcuts' dialog above the sheet. They live in the
    /// call, so without one the sheet says so instead.
    pub(super) fn open_shortcuts(&mut self) {
        if self.voice.is_none() {
            self.appearance.error = Some(tr!(
                "Najpierw dołącz do kanału głosowego",
                "Join a voice channel first",
                "Zuerst einem Sprachkanal beitreten"
            ));
            return;
        }
        self.sound_menu(true)
    }
}
