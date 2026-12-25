//! What went wrong with a call, in the web's kinds (`voiceProblems.ts`), and
//! where it happened, so the notice can offer the way back into that room.
use super::{
    CONNECT, DENIED, DEVICE, ENCRYPTION, KICKED, LOST, REPLACED, REVOKED, Source, UNFOLLOWED,
};

/// The chosen microphone would not open or went away, and the call went
/// on with the system's.
pub(super) const SWITCHED: &str =
    "Wybrany mikrofon jest niedostępny. Rozmowa korzysta z domyślnego mikrofonu systemu.";
/// The microphone just chosen would not open, and the call goes on with the
/// one before it (voiceClient.micSwapFailed).
pub(super) const KEPT: &str =
    "Nie udało się przełączyć mikrofonu. Poprzedni mikrofon nadal działa.";
/// No microphone opens: there is none, or something else holds it. The call
/// goes on, as below.
pub(super) const NO_MICROPHONE: &str =
    "Nie znaleziono mikrofonu albo używa go inna aplikacja. Podłącz go lub wybierz inny.";
/// The microphone has not opened yet: the system may be asking the person.
pub(super) const LATE: &str =
    "Mikrofon jeszcze się nie otworzył. Jeśli system pyta o dostęp do niego, zezwól.";
/// No speaker opens.
pub(super) const NO_SPEAKER: &str =
    "Nie znaleziono głośnika albo używa go inna aplikacja. Podłącz go lub wybierz inny.";
/// The call could not replace its lost media session, and keeps its seat
/// (voiceClient.mediaServerLost).
pub(super) const MEDIA_LOST: &str = "Utracono połączenie z serwerem mediów. Połącz się ponownie.";
/// The hub refused the seat a lost connection had held
/// (voiceClient.rejoinFailed).
pub(super) const REJOIN_FAILED: &str =
    "Nie udało się wrócić do kanału głosowego. Spróbuj dołączyć ponownie.";
/// The hub would not pass on how this side stands
/// (voiceClient.signalingFailed).
pub(super) const SIGNAL_FAILED: &str =
    "Sygnalizacja głosowa zawiodła. Sprawdź połączenie i dołącz ponownie.";
/// The call goes on without somebody's sound (voiceClient.incomingAudioMissing).
const UNHEARD: &str = "Połączenie z serwerem mediów działa, ale dźwięk od co najmniej jednej osoby do Ciebie nie dociera.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The microphone could not be opened.
    Mic,
    /// The same of the speaker.
    Speaker,
    /// The call could not be set up or the server stopped answering.
    Signaling,
    /// The media link dropped.
    Transport,
    /// The media link stands, but somebody's sound does not come over it.
    Unheard,
    /// The same account took the call on another device.
    Replaced,
    /// A moderator disconnected you.
    Kicked,
    /// The channel is no longer yours to join.
    Revoked,
    Camera,
    Screen,
    Encryption,
}

/// The seat a failure ended, so trying again joins that room or calls that person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seat {
    Room(String),
    Direct {
        id: String,
        name: String,
        peer: String,
        encrypted: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub kind: Kind,
    /// The worker's sentence. A kind's own sentence is shown instead unless
    /// `specific` says this one names the cause better, as on the web.
    pub message: &'static str,
    /// The seat it ended; none while the call goes on without a camera or share.
    pub seat: Option<Seat>,
}

impl Problem {
    /// A call that stopped with the worker's `message`.
    pub(super) fn ended(message: &'static str, seat: Option<Seat>) -> Self {
        let kind = match message {
            DEVICE => Kind::Mic,
            LOST => Kind::Transport,
            REPLACED => Kind::Replaced,
            KICKED => Kind::Kicked,
            REVOKED => Kind::Revoked,
            ENCRYPTION => Kind::Encryption,
            _ if seat.as_ref().is_some_and(|s| {
                matches!(
                    s,
                    Seat::Direct {
                        encrypted: true,
                        ..
                    }
                )
            }) && message != CONNECT
                && message != crate::NETWORK
                && message != crate::INVALID =>
            {
                Kind::Encryption
            }
            _ => Kind::Signaling,
        };
        Self {
            kind,
            message,
            // There is no room to go back to: the seat was in another one.
            seat: seat.filter(|_| message != UNFOLLOWED),
        }
    }
    /// A camera or share that failed while the call goes on.
    pub(super) fn video(source: Source, message: &'static str) -> Self {
        Self {
            kind: match source {
                Source::Camera => Kind::Camera,
                Source::Screen => Kind::Screen,
            },
            message,
            seat: None,
        }
    }
    /// The media server was lost for good while the seat stays: joining
    /// again starts over.
    pub(super) fn media_lost(seat: Option<Seat>) -> Self {
        Self {
            kind: Kind::Transport,
            message: MEDIA_LOST,
            seat,
        }
    }
    /// The hub would not give the seat back after a lost connection: joining
    /// again starts over.
    pub(super) fn rejoin_failed(seat: Option<Seat>) -> Self {
        Self {
            kind: Kind::Signaling,
            message: REJOIN_FAILED,
            seat,
        }
    }
    /// The others may not know how this side stands: joining again says it.
    pub(super) fn signal_failed(seat: Option<Seat>) -> Self {
        Self {
            kind: Kind::Signaling,
            message: SIGNAL_FAILED,
            seat,
        }
    }
    /// Somebody's sound is not arriving: joining again may bring it.
    pub(super) fn unheard(seat: Option<Seat>) -> Self {
        Self {
            kind: Kind::Unheard,
            message: UNHEARD,
            seat,
        }
    }
    /// A microphone's or a speaker's trouble the call goes on through.
    pub(super) fn device(message: &'static str) -> Self {
        Self {
            kind: if message == NO_SPEAKER {
                Kind::Speaker
            } else {
                Kind::Mic
            },
            message,
            seat: None,
        }
    }
    /// The server ended this seat, rather than the link or this device: the
    /// web leaves the room then, with its leave sound.
    pub fn server_ended(&self) -> bool {
        matches!(self.kind, Kind::Replaced | Kind::Kicked | Kind::Revoked)
            || self.message == UNFOLLOWED
    }
    /// It has happened and is over, or was put right already, where the
    /// others last for as long as their notice stands.
    pub fn passing(&self) -> bool {
        matches!(self.kind, Kind::Camera | Kind::Screen) || self.recovered() || self.server_ended()
    }
    /// A microphone did not open or went away, and the call has another.
    pub(super) fn recovered(&self) -> bool {
        [SWITCHED, KEPT].contains(&self.message)
    }
    /// The call goes without a device, and is told so until one opens.
    pub fn lacking(&self) -> bool {
        [NO_MICROPHONE, DENIED, LATE, NO_SPEAKER].contains(&self.message)
    }
    /// The system keeps the microphone from the app, as the web's
    /// `mic-denied`.
    pub fn denied(&self) -> bool {
        self.message == DENIED
    }
    /// Whether the worker's sentence says more than the kind's own: a failed
    /// camera or share, encryption, a device the call lacks, or a cause the
    /// kinds do not name.
    pub fn specific(&self) -> bool {
        matches!(self.kind, Kind::Camera | Kind::Screen | Kind::Encryption)
            || self.lacking()
            || self.recovered()
            || self.message == MEDIA_LOST
            || self.kind == Kind::Signaling
                && ![CONNECT, UNFOLLOWED, crate::NETWORK, crate::INVALID].contains(&self.message)
    }
}

#[test]
fn failures_read_as_the_web_kinds() {
    let room = || Some(Seat::Room("r".into()));
    let kind = |m| Problem::ended(m, room()).kind;
    assert_eq!(kind(DEVICE), Kind::Mic);
    assert!(!Problem::ended(DEVICE, room()).specific());
    // What a call goes on without is told until it is there.
    for (message, kind) in [
        (NO_MICROPHONE, Kind::Mic),
        (DENIED, Kind::Mic),
        (LATE, Kind::Mic),
        (NO_SPEAKER, Kind::Speaker),
    ] {
        let lacks = Problem::device(message);
        assert!(lacks.kind == kind && lacks.lacking() && lacks.specific());
        assert!(!lacks.passing() && lacks.seat.is_none());
        assert_eq!(lacks.denied(), message == DENIED);
    }
    assert_eq!(kind(LOST), Kind::Transport);
    assert_eq!(kind(CONNECT), Kind::Signaling);
    assert_eq!(kind(crate::NETWORK), Kind::Signaling);
    assert_eq!(kind(REPLACED), Kind::Replaced);
    assert_eq!(kind(KICKED), Kind::Kicked);
    assert_eq!(kind(REVOKED), Kind::Revoked);
    assert_eq!(kind(ENCRYPTION), Kind::Encryption);
    // A move that could not be followed leaves no seat to come back to, and
    // reads as any trouble with the hub, as on the web.
    let moved = Problem::ended(UNFOLLOWED, room());
    assert!(moved.kind == Kind::Signaling && !moved.specific());
    assert!(moved.server_ended() && moved.seat.is_none());
    assert!(!Problem::ended(LOST, room()).server_ended());
    assert!(!Problem::ended(CONNECT, room()).specific());
    // A private encrypted call's own failure is about its encryption.
    let direct = Some(Seat::Direct {
        id: "d".into(),
        name: "Ala".into(),
        peer: "p".into(),
        encrypted: true,
    });
    let e2ee = Problem::ended("Klucze się nie zgadzają.", direct.clone());
    assert!(e2ee.kind == Kind::Encryption && e2ee.specific());
    assert_eq!(Problem::ended(CONNECT, direct).kind, Kind::Signaling);
    let camera = Problem::video(Source::Camera, "x");
    assert!(camera.kind == Kind::Camera && camera.seat.is_none() && camera.specific());
    assert!(camera.passing());
    for message in [SWITCHED, KEPT] {
        let over = Problem::device(message);
        assert!(over.passing() && over.specific() && !over.lacking());
    }
    assert!(!Problem::unheard(room()).passing());
    // A media server lost for good says so, and offers the seat back.
    let lost = Problem::media_lost(room());
    assert!(lost.kind == Kind::Transport && lost.specific() && !lost.server_ended());
    assert!(lost.seat.is_some());
}
