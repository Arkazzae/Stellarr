//! What a line about a conversation's encryption says, in the web's words
//! (`lineText`). Colon forms keep Polish free of the actor's gender.
use super::*;

/// Who a line is about, and what became of it since.
pub(super) struct About<'a> {
    pub actor: &'a str,
    pub peer: &'a str,
    /// The actor is the reader.
    pub own: bool,
    /// A request that still waits for its answer.
    pub live: bool,
}
/// The words for a line of `kind`; None for one the web has no words for.
pub(super) fn line_text(kind: &str, about: &About) -> Option<String> {
    let About { actor, peer, .. } = about;
    Some(match (kind, about.own) {
        ("encryption_requested", true) if about.live => tr_fmt!(
            "Prośba o szyfrowanie wysłana. Zacznie działać, gdy {peer} ją potwierdzi.",
            "Encryption request sent. It starts once {peer} confirms it.",
            "Anfrage gesendet. Die Verschlüsselung beginnt, sobald {peer} zustimmt."
        ),
        ("encryption_requested", true) => web!("e2ee.line.requestedSelfPast").into(),
        ("encryption_requested", false) if about.live => tr_fmt!(
            "{actor} chce szyfrować tę rozmowę end-to-end.",
            "{actor} wants to encrypt this conversation end to end.",
            "{actor} möchte dieses Gespräch Ende-zu-Ende verschlüsseln."
        ),
        ("encryption_requested", false) => tr_fmt!(
            "{actor}: prośba o szyfrowanie end-to-end",
            "{actor}: request for end-to-end encryption",
            "{actor}: Anfrage für Ende-zu-Ende-Verschlüsselung"
        ),
        ("encryption_request_cancelled", true) => web!("e2ee.line.cancelledSelf").into(),
        ("encryption_request_cancelled", false) => tr_fmt!(
            "{actor}: prośba o szyfrowanie wycofana",
            "{actor}: encryption request withdrawn",
            "{actor}: Verschlüsselungsanfrage zurückgezogen"
        ),
        ("encryption_enabled", _) => web!("e2ee.line.enabled").into(),
        ("encryption_disabled", true) => web!("e2ee.line.disabledSelf").into(),
        ("encryption_disabled", false) => tr_fmt!(
            "{actor}: szyfrowanie end-to-end wyłączone. Nowe wiadomości są zapisane na serwerze bez szyfrowania.",
            "{actor}: end-to-end encryption off. New messages are stored on the server without encryption.",
            "{actor}: Ende-zu-Ende-Verschlüsselung aus. Neue Nachrichten werden auf dem Server ohne Verschlüsselung gespeichert."
        ),
        ("device_added", true) => web!("e2ee.line.deviceSelf").into(),
        ("device_added", false) => tr_fmt!(
            "Rejestracja nowego urządzenia na koncie {actor}",
            "{actor} registered a new device",
            "{actor} hat ein neues Gerät registriert"
        ),
        ("keys_reset", true) => web!("e2ee.line.resetSelf").into(),
        ("keys_reset", false) => tr_fmt!(
            "Kod bezpieczeństwa się zmienił: {actor} ma nowe klucze.",
            "The safety code changed: {actor} has new keys.",
            "Der Sicherheitscode wurde geändert: {actor} hat neue Schlüssel."
        ),
        _ => return None,
    })
}
