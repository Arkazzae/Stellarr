//! The updates in the person's words: how far a new version is and what can
//! be done about it, in the settings, in the rails and under a sign-in page.
use super::*;
use stellarr_client::chat_ops::agenda::clock::TimeZone;

/// What the button of a state does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Does {
    Look,
    /// Brings the version, has it installed or tries again.
    Go,
    Restart,
    /// Opens the page of that version in the browser.
    Page(Version),
}

/// The version a state is about.
pub(crate) fn offer(step: &Step) -> Option<&Offer> {
    match step {
        Step::Idle | Step::Looking | Step::Newest => None,
        Step::Offered(offer)
        | Step::Elsewhere(offer, _)
        | Step::Loading { offer, .. }
        | Step::Preparing(offer)
        | Step::Ready(offer)
        | Step::Installing(offer)
        | Step::Installed(offer) => Some(offer),
        Step::Failed(offer, _) => offer.as_ref(),
    }
}

fn managed(status: &Status) -> bool {
    status.kind.is_some_and(Kind::managed)
}

/// What there is to do in this state. Nothing while the app is at it.
pub(crate) fn does(status: &Status) -> Option<Does> {
    match &status.step {
        Step::Idle | Step::Newest => Some(Does::Look),
        Step::Looking | Step::Loading { .. } | Step::Preparing(_) | Step::Installing(_) => None,
        Step::Offered(_) | Step::Failed(..) => Some(Does::Go),
        Step::Elsewhere(offer, _) => Some(Does::Page(offer.version)),
        Step::Ready(_) if managed(status) => Some(Does::Go),
        Step::Ready(_) | Step::Installed(_) => Some(Does::Restart),
    }
}

pub(crate) fn restart() -> &'static str {
    tr!("Uruchom ponownie", "Restart", "Neu starten")
}

/// The button of the state in the settings. It keeps its place, and the
/// keyboard on it, while the app is at something.
pub(crate) fn button(status: &Status) -> &'static str {
    match &status.step {
        Step::Idle | Step::Newest | Step::Looking => tr!(
            "Sprawdź aktualizacje",
            "Check for updates",
            "Nach Updates suchen"
        ),
        Step::Offered(_) | Step::Loading { .. } | Step::Preparing(_) => {
            tr!("Pobierz", "Download", "Herunterladen")
        }
        Step::Elsewhere(..) => {
            tr!(
                "Otwórz stronę wersji",
                "Open its page",
                "Seite der Version öffnen"
            )
        }
        Step::Ready(_) | Step::Installing(_) if managed(status) => {
            tr!("Zainstaluj", "Install", "Installieren")
        }
        Step::Ready(_) | Step::Installing(_) | Step::Installed(_) => restart(),
        Step::Failed(..) => tr!("Spróbuj ponownie", "Try again", "Erneut versuchen"),
    }
}

/// So many bytes, as a download is measured: whole megabytes.
fn mega(bytes: u64) -> u64 {
    bytes.div_ceil(1024 * 1024)
}

fn progress(have: u64, size: u64) -> String {
    format!("{} / {} MB", have / (1024 * 1024), mega(size))
}

/// The state in a sentence or two.
pub(crate) fn state(status: &Status, now: Timestamp, zone: &TimeZone) -> String {
    match &status.step {
        Step::Idle => looked(status, now, zone),
        Step::Looking => tr!("Sprawdzanie…", "Checking…", "Wird gesucht…").into(),
        Step::Newest => {
            let newest = tr!(
                "To najnowsza wersja.",
                "This is the newest version.",
                "Dies ist die neueste Version."
            );
            format!("{newest} {}", looked(status, now, zone))
        }
        Step::Offered(offer) => tr_fmt!(
            "Jest nowa wersja {}. Do pobrania: {} MB.",
            "There is a new version, {}. To download: {} MB.",
            "Es gibt eine neue Version, {}. Zum Herunterladen: {} MB.",
            offer.version,
            mega(offer.size)
        ),
        Step::Elsewhere(offer, why) => {
            let there = tr_fmt!(
                "Jest nowa wersja {}.",
                "There is a new version, {}.",
                "Es gibt eine neue Version, {}.",
                offer.version
            );
            let why = why.map_or(
                tr!(
                    "Tę kopię aktualizuje się ręcznie.",
                    "This copy is updated by hand.",
                    "Diese Kopie wird von Hand aktualisiert."
                ),
                reason,
            );
            format!("{there} {why}")
        }
        Step::Loading { offer, have, held } => {
            let progress = progress(*have, offer.size);
            let version = offer.version;
            match held {
                true => tr_fmt!(
                    "Pobieranie wersji {} czeka na koniec rozmowy: {}.",
                    "Downloading version {} waits until the call ends: {}.",
                    "Das Herunterladen von Version {} wartet auf das Ende des Anrufs: {}.",
                    version,
                    progress
                ),
                false => tr_fmt!(
                    "Pobieranie wersji {}: {}.",
                    "Downloading version {}: {}.",
                    "Version {} wird heruntergeladen: {}.",
                    version,
                    progress
                ),
            }
        }
        Step::Preparing(offer) => tr_fmt!(
            "Przygotowywanie wersji {}…",
            "Preparing version {}…",
            "Version {} wird vorbereitet…",
            offer.version
        ),
        Step::Ready(offer) if managed(status) => tr_fmt!(
            "Wersja {} jest pobrana. System zapyta o hasło administratora.",
            "Version {} is downloaded. The system will ask for the administrator's password.",
            "Version {} ist heruntergeladen. Das System fragt nach dem Administratorpasswort.",
            offer.version
        ),
        Step::Ready(offer) | Step::Installed(offer) => {
            let ready = tr_fmt!(
                "Wersja {} jest gotowa. Zacznie działać po ponownym uruchomieniu.",
                "Version {} is ready. It starts working after a restart.",
                "Version {} ist bereit. Sie gilt nach einem Neustart.",
                offer.version
            );
            match status.kind {
                Some(Kind::Mac) => format!("{ready} {}", keychain()),
                _ => ready,
            }
        }
        Step::Installing(offer) => tr_fmt!(
            "Instalowanie wersji {}. System może pytać o hasło administratora.",
            "Installing version {}. The system may ask for the administrator's password.",
            "Version {} wird installiert. Das System fragt eventuell nach dem Administratorpasswort.",
            offer.version
        ),
        Step::Failed(None, why) => reason(*why).into(),
        Step::Failed(Some(offer), why) => {
            let failed = tr_fmt!(
                "Wersja {} nie jest zainstalowana.",
                "Version {} is not installed.",
                "Version {} ist nicht installiert.",
                offer.version
            );
            format!("{failed} {}", reason(*why))
        }
    }
}

/// macOS takes a new build of an app without a certificate for another app,
/// and asks before that one reads what the first one kept.
fn keychain() -> &'static str {
    tr!(
        "macOS zapyta wtedy o hasło do Maca, żeby Stellarr mógł odczytać zapisane logowanie.",
        "macOS will then ask for your Mac's password, so that Stellarr can read the saved sign-in.",
        "macOS fragt dann nach dem Passwort des Macs, damit Stellarr die gespeicherte Anmeldung lesen kann."
    )
}

/// When the app last heard which version is the newest.
fn looked(status: &Status, now: Timestamp, zone: &TimeZone) -> String {
    let at = status.looked.and_then(|at| i64::try_from(at).ok());
    let Some(at) = at.and_then(|at| Timestamp::from_second(at).ok()) else {
        return tr!(
            "Jeszcze nie sprawdzano.",
            "Not checked yet.",
            "Noch nicht gesucht."
        )
        .into();
    };
    let time = clock::clock_label(at, zone);
    let day = clock::wall(at, zone).date;
    let when = if day == clock::wall(now, zone).date {
        tr_fmt!("dziś o {}", "today at {}", "heute um {}", time)
    } else {
        let day = clock::day_month(day, language::current());
        tr_fmt!("{} o {}", "{} at {}", "{} um {}", day, time)
    };
    tr_fmt!("Sprawdzono {}.", "Checked {}.", "Gesucht {}.", when)
}

/// Why a version did not come, and what helps.
fn reason(why: Reason) -> &'static str {
    match why {
        Reason::Network => tr!(
            "Nie udało się połączyć z GitHubem albo połączenie się zerwało.",
            "GitHub cannot be reached, or the connection broke off.",
            "GitHub ist nicht erreichbar, oder die Verbindung ist abgebrochen."
        ),
        Reason::Limited => tr!(
            "GitHub dostał z tego adresu za dużo zapytań. Spróbuj za godzinę.",
            "GitHub got too many requests from this address. Try again in an hour.",
            "GitHub hat von dieser Adresse zu viele Anfragen bekommen. In einer Stunde geht es wieder."
        ),
        Reason::Refused => tr!(
            "Pobrany plik nie ma właściwego podpisu, więc został odrzucony.",
            "The file that came is not signed as it should be, so it was refused.",
            "Die geladene Datei ist nicht richtig signiert und wurde abgelehnt."
        ),
        Reason::Space => tr!(
            "Na dysku brakuje miejsca. Zwolnij około 600 MB.",
            "The disk is full. Free about 600 MB.",
            "Der Speicherplatz reicht nicht. Etwa 600 MB freigeben."
        ),
        Reason::Folder => tr!(
            "Stellarr nie może zapisywać w swoim folderze.",
            "Stellarr cannot write to its own folder.",
            "Stellarr kann nicht in den eigenen Ordner schreiben."
        ),
        Reason::Moved => tr!(
            "Przenieś Stellarr do folderu Aplikacje, a będzie aktualizował się sam.",
            "Move Stellarr to the Applications folder, and it will update itself.",
            "Im Ordner Programme aktualisiert sich Stellarr von selbst."
        ),
        Reason::Unpack => tr!(
            "Nie uruchamia się na tym komputerze.",
            "It does not start on this computer.",
            "Sie startet auf diesem Computer nicht."
        ),
        Reason::NoPrompt => tr!(
            "Ten system nie ma programu, który pyta o hasło administratora.",
            "This system has no program that asks for the administrator's password.",
            "Dieses System hat kein Programm, das nach dem Administratorpasswort fragt."
        ),
        Reason::Dismissed => tr!(
            "Nie podano hasła administratora.",
            "The administrator's password was not given.",
            "Das Administratorpasswort wurde nicht eingegeben."
        ),
        Reason::Busy => tr!(
            "System właśnie instaluje coś innego. Spróbuj, gdy skończy.",
            "The system is installing something else. Try again once it is done.",
            "Das System installiert gerade etwas anderes. Danach geht es wieder."
        ),
        Reason::Manager => tr!(
            "Menedżer pakietów jej nie przyjął. Zainstaluj ją ręcznie.",
            "The package manager did not take it. Install it by hand.",
            "Die Paketverwaltung hat sie nicht angenommen. Bitte von Hand installieren."
        ),
        Reason::FellBack => tr!(
            "Nie uruchomiła się tutaj, więc wróciła poprzednia.",
            "It did not start here, so the one before is back.",
            "Sie ist hier nicht gestartet, daher ist die vorherige zurück."
        ),
    }
}

/// The switch, and what it means that the app looks by itself.
pub(crate) fn automatic() -> (&'static str, &'static str) {
    (
        tr!(
            "Aktualizuj automatycznie",
            "Update automatically",
            "Automatisch aktualisieren"
        ),
        tr!(
            "Stellarr sprawdza na GitHubie, czy jest nowa wersja, i sam ją pobiera. Twój serwer się o tym nie dowiaduje. Gdy wyłączone, sprawdza tylko po naciśnięciu przycisku.",
            "Stellarr checks on GitHub whether there is a new version, and downloads it. Your server does not learn of it. When off, it checks only when you press the button.",
            "Stellarr sieht auf GitHub nach, ob es eine neue Version gibt, und lädt sie herunter. Der eigene Server erfährt davon nichts. Wenn ausgeschaltet, nur auf Knopfdruck."
        ),
    )
}

/// The two lines of the row in the rails: what a press does, and why.
/// `asked` is the version whose coming the person waits for.
pub(super) fn row(status: &Status, asked: Option<Version>) -> Option<(String, String)> {
    if let Some(version) = status.taken_back {
        return Some((
            tr_fmt!(
                "Wersja {} nie działa",
                "Version {} failed",
                "Version {} startet nicht",
                version
            ),
            tr!(
                "Wróciła poprzednia",
                "The one before is back",
                "Die vorherige ist zurück"
            )
            .into(),
        ));
    }
    let offer = offer(&status.step)?;
    let version = offer.version;
    let waits = asked == Some(version);
    let loading = || {
        tr_fmt!(
            "Pobieranie wersji {}",
            "Downloading {}",
            "Version {} wird geladen",
            version
        )
    };
    let ready = || {
        tr_fmt!(
            "Wersja {} jest gotowa",
            "Version {} is ready",
            "Version {} ist bereit",
            version
        )
    };
    let failed = tr!(
        "Aktualizacja się nie udała",
        "The update failed",
        "Update fehlgeschlagen"
    );
    Some(match &status.step {
        Step::Ready(_) if managed(status) => (
            tr_fmt!(
                "Zainstaluj wersję {}",
                "Install version {}",
                "Version {} installieren",
                version
            ),
            tr!(
                "Wymaga hasła i restartu",
                "Needs a password and restart",
                "Mit Passwort und Neustart"
            )
            .into(),
        ),
        Step::Ready(_) | Step::Installed(_) => (restart().into(), ready()),
        Step::Installing(_) => (
            tr_fmt!(
                "Instalowanie wersji {}",
                "Installing {}",
                "Version {} wird installiert",
                version
            ),
            tr!(
                "System może pytać o hasło",
                "You may be asked for a password",
                "Eventuell mit Passwort"
            )
            .into(),
        ),
        Step::Offered(_) => (
            tr_fmt!(
                "Pobierz wersję {}",
                "Download version {}",
                "Version {} laden",
                version
            ),
            format!("{} MB", mega(offer.size)),
        ),
        // The person was told when it happened.
        Step::Elsewhere(_, Some(Reason::FellBack)) => return None,
        // After a press of theirs and a password.
        Step::Elsewhere(_, Some(Reason::Manager)) => (
            tr_fmt!(
                "Zainstaluj {} ręcznie",
                "Install {} by hand",
                "{} von Hand installieren",
                version
            ),
            failed.into(),
        ),
        Step::Elsewhere(..) => (
            tr_fmt!(
                "Nowa wersja {}",
                "New version {}",
                "Neue Version {}",
                version
            ),
            tr!(
                "Zobacz, jak ją pobrać",
                "See how to get it",
                "So kommt sie her"
            )
            .into(),
        ),
        Step::Loading { have, .. } if waits => (loading(), progress(*have, offer.size)),
        Step::Preparing(_) if waits => (
            loading(),
            tr!("Przygotowywanie…", "Preparing…", "Wird vorbereitet…").into(),
        ),
        // One that comes by itself also fails by itself: the settings say it,
        // and the next try is the app's own.
        Step::Failed(_, why) if waits || installing(*why) => (
            tr!("Spróbuj ponownie", "Try again", "Erneut versuchen").into(),
            failed.into(),
        ),
        _ => return None,
    })
}

/// The same in the line under a sign-in page: what there is to say, and
/// what a press does, which is empty while there is nothing to press.
pub(crate) fn line(status: &Status, asked: Option<Version>) -> Option<(String, String)> {
    let status = &Status {
        taken_back: None,
        ..status.clone()
    };
    let (title, detail) = row(status, asked)?;
    Some(match does(status) {
        Some(Does::Page(_)) => (title, button(status).into()),
        Some(_) => (detail, title),
        None => match status.step {
            Step::Loading { .. } => (format!("{title}: {detail}"), String::new()),
            _ => (title, String::new()),
        },
    })
}

/// Whether that went wrong at a press of the person's, once the version was
/// here.
fn installing(why: Reason) -> bool {
    matches!(why, Reason::NoPrompt | Reason::Dismissed | Reason::Busy)
}
