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
/// A native dialog that holds a pane's function until it is drawn inline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Link {
    Account,
    Security,
    Activity,
    Notices,
    Server,
    Media,
    Direct,
    Keys,
    Sounds,
}
impl Link {
    pub fn label(self) -> &'static str {
        match self {
            Self::Account => tr!(
                "Mój profil i preferencje",
                "My profile and preferences",
                "Profil und Einstellungen"
            ),
            Self::Security => tr!(
                "Bezpieczeństwo i sesje",
                "Security and sessions",
                "Sicherheit und Sitzungen"
            ),
            Self::Activity => tr!(
                "Historia zabezpieczeń",
                "Security history",
                "Sicherheitsverlauf"
            ),
            Self::Notices => tr!(
                "Moje wyciszenia kanałów",
                "My channel mutes",
                "Meine Kanalstummschaltungen"
            ),
            Self::Server => tr!(
                "Ustawienia serwera",
                "Server settings",
                "Servereinstellungen"
            ),
            Self::Media => tr!(
                "Urządzenia i jakość rozmowy",
                "Devices and call quality",
                "Geräte und Anrufqualität"
            ),
            Self::Direct => tr!(
                "Rozmowy prywatne i kopia E2EE",
                "Direct messages and E2EE backup",
                "Direktnachrichten und E2EE-Sicherung"
            ),
            Self::Keys => tr!("Skróty głosowe", "Voice shortcuts", "Sprachtasten"),
            Self::Sounds => tr!(
                "Tablica dźwięków i dźwięk wejścia",
                "Soundboard and join sound",
                "Soundboard und Beitrittston"
            ),
        }
    }
    /// One sentence on what the dialog does, so the row is not a bare name.
    pub fn detail(self) -> &'static str {
        match self {
            Self::Account => tr!(
                "Nazwa, status, opis, obrazy i przełączniki konta",
                "Name, status, bio, pictures and account switches",
                "Name, Status, Profiltext, Bilder und Kontoschalter"
            ),
            Self::Security => tr!(
                "Hasło, e-mail, MFA, zaufane urządzenia i sesje",
                "Password, email, MFA, trusted devices and sessions",
                "Passwort, E-Mail, MFA, vertraute Geräte und Sitzungen"
            ),
            Self::Activity => tr!(
                "Ostatnie logowania i zmiany zabezpieczeń",
                "Recent sign-ins and security changes",
                "Letzte Anmeldungen und Sicherheitsänderungen"
            ),
            Self::Notices => tr!(
                "Kanały tego serwera, które nie powiadamiają",
                "Channels on this server that stay quiet",
                "Kanäle dieses Servers ohne Benachrichtigung"
            ),
            Self::Server => tr!(
                "Profil, kanały i role bieżącego serwera",
                "Profile, channels and roles of this server",
                "Profil, Kanäle und Rollen dieses Servers"
            ),
            Self::Media => tr!(
                "Mikrofon, odtwarzanie, kamera i zapis lokalny",
                "Microphone, playback, camera and local saving",
                "Mikrofon, Wiedergabe, Kamera und lokales Speichern"
            ),
            Self::Direct => tr!(
                "Klucz rozmowy, kod bezpieczeństwa i kopia odzyskiwania",
                "Conversation key, safety code and recovery backup",
                "Gesprächsschlüssel, Sicherheitscode und Wiederherstellung"
            ),
            Self::Keys => tr!(
                "Mikrofon, odsłuch, rozłączenie i mówienie z klawisza",
                "Microphone, deafen, leave and push to talk",
                "Mikrofon, Ton aus, Verlassen und Push-to-Talk"
            ),
            Self::Sounds => tr!(
                "Klipy na kanale głosowym i Twój dźwięk wejścia",
                "Clips in the voice channel and your arrival sound",
                "Clips im Sprachkanal und dein Beitrittston"
            ),
        }
    }
    /// Voice dialogs work only during a call; the row says so instead of failing.
    pub fn needs_call(self) -> bool {
        matches!(self, Self::Media | Self::Keys | Self::Sounds)
    }
}
impl ChatScene {
    pub(super) fn page_links(&self) -> Vec<Link> {
        use Page::*;
        match self.appearance.page {
            Privacy => vec![Link::Account],
            Security => vec![Link::Security],
            Sessions => vec![Link::Security, Link::Activity],
            Encryption => vec![Link::Direct],
            Notifications => vec![Link::Account, Link::Notices],
            Sounds => vec![Link::Sounds],
            Voice => vec![Link::Media],
            Shortcuts => vec![Link::Keys],
            Advanced => vec![Link::Account, Link::Server],
            Account | Appearance | Language => vec![],
        }
    }
    /// Opens a dialog above the sheet. Conversations replace the scene, so
    /// the sheet closes first instead of waiting invisibly underneath.
    pub(super) fn open_link(&mut self, link: Link) {
        if link.needs_call() && self.voice.is_none() {
            self.appearance.error = Some(tr!(
                "Najpierw dołącz do kanału głosowego",
                "Join a voice channel first",
                "Zuerst einem Sprachkanal beitreten"
            ));
            return;
        }
        match link {
            Link::Account => self.setting_request(0),
            Link::Security => self.setting_request(1),
            Link::Notices => self.setting_request(2),
            Link::Server => self.setting_request(3),
            Link::Media => self.setting_request(4),
            Link::Activity => self.setting_request(5),
            Link::Keys => self.sound_menu(true),
            Link::Sounds => self.sound_menu(false),
            Link::Direct => {
                self.close_settings();
                self.open_social()
            }
        }
    }
}
