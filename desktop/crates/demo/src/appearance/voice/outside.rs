//! The shortcuts outside the app's window, a box of their own among the
//! shortcuts: which of them work there, and what the system has to say about
//! it. The web has none of this: a browser keeps such keys from its pages.
use super::*;
use crate::appearance::rows::{Rows, SENTENCE};
use crate::controls::Place;
use stellarr_client::voice::outside::{Way, Which};

pub(super) fn heading() -> &'static str {
    tr!(
        "Poza oknem Stellarr",
        "Outside the Stellarr window",
        "Außerhalb des Stellarr-Fensters"
    )
}
fn name(which: Which) -> &'static str {
    match which {
        Which::Talk => tr!("Klawisz mówienia", "Talk key", "Sprechtaste"),
        Which::Mutes => tr!(
            "Wyciszanie mikrofonu i dźwięku",
            "Muting the microphone and sound",
            "Mikrofon und Ton stummschalten"
        ),
    }
}
pub(super) fn detail(which: Which) -> &'static str {
    match which {
        Which::Talk => tr!(
            "Działa też, gdy na wierzchu jest inny program, na przykład gra.",
            "Also works while another program, such as a game, is in front.",
            "Wirkt auch, wenn ein anderes Programm im Vordergrund ist, zum Beispiel ein Spiel."
        ),
        Which::Mutes => tr!(
            "Inne programy mogą mieć te same skróty. Wciśnięty w nich skrót zmieni też wyciszenie w rozmowie.",
            "Other programs may have the same shortcuts. One pressed there changes your mute in the call too.",
            "Andere Programme können dieselben Tastenkürzel haben. Dort gedrückt, ändern sie auch die Stummschaltung im Anruf."
        ),
    }
}
/// What is looked for, and that nothing else is kept.
fn watched(way: &Way) -> &'static str {
    match way {
        Way::Desktop(_) => tr!(
            "Tych klawiszy pilnuje pulpit i mówi Stellarr tylko o nich, tylko podczas rozmowy.",
            "The desktop watches for these keys and tells Stellarr about them alone, only during a call.",
            "Der Desktop achtet auf diese Tasten und meldet Stellarr nur sie, nur während eines Anrufs."
        ),
        _ => tr!(
            "Stellarr sprawdza tylko te klawisze i tylko podczas rozmowy. Tego, co piszesz, nie zapisuje.",
            "Stellarr checks only these keys, and only during a call. What you type is not recorded.",
            "Stellarr prüft nur diese Tasten und nur während eines Anrufs. Was du tippst, wird nicht aufgezeichnet."
        ),
    }
}
fn no_way() -> &'static str {
    tr!(
        "Ten pulpit nie daje programom klawiszy poza ich oknem. Skróty rozmowy działają, gdy okno Stellarr jest na wierzchu.",
        "This desktop gives programs no keys outside their window. The call's shortcuts work while the Stellarr window is in front.",
        "Dieser Desktop gibt Programmen keine Tasten außerhalb ihres Fensters. Die Kürzel für Anrufe wirken, solange das Stellarr-Fenster im Vordergrund ist."
    )
}
pub(super) fn refused() -> &'static str {
    tr!(
        "Pulpit nie przydzielił klawisza, więc przełącznik jest znów wyłączony.",
        "The desktop gave no key, so the switch is off again.",
        "Der Desktop hat keine Taste vergeben, daher ist der Schalter wieder aus."
    )
}
/// A talk key that writes, and works outside: what comes of that, under the
/// row where it is chosen.
pub(super) fn writes(v: &Controller) -> Option<&'static str> {
    v.keys
        .talk()
        .filter(|key| key.writes() && v.talks_outside())?;
    Some(match v.outside_way() {
        Way::Desktop(_) => tr!(
            "Tym klawiszem też się pisze, a podczas rozmowy pulpit może nie dać go innym programom. Lepiej wybierz taki, którym nie piszesz, na przykład F8.",
            "This key also types, and during a call the desktop may keep it from other programs. Better choose one you don't type with, such as F8.",
            "Diese Taste schreibt auch, und während eines Anrufs kann der Desktop sie anderen Programmen vorenthalten. Wähle besser eine, mit der du nicht schreibst, zum Beispiel F8."
        ),
        _ => tr!(
            "Tym klawiszem też się pisze: podczas rozmowy każde jego użycie w innym programie otworzy mikrofon. Lepiej wybierz taki, którym nie piszesz, na przykład F8.",
            "This key also types: during a call, every use of it in another program opens your microphone. Better choose one you don't type with, such as F8.",
            "Diese Taste schreibt auch: Während eines Anrufs öffnet jeder Druck in einem anderen Programm dein Mikrofon. Wähle besser eine, mit der du nicht schreibst, zum Beispiel F8."
        ),
    })
}
/// What the system has to say, and whether it is something wrong.
fn state(v: &Controller) -> Option<(String, bool)> {
    let on = [Which::Talk, Which::Mutes]
        .into_iter()
        .any(|which| v.works_outside(which));
    let words = match v.outside_way() {
        _ if v.was_outside_refused() => return Some((refused().into(), true)),
        Way::Free if cfg!(windows) => tr!(
            "Gdy na wierzchu jest program uruchomiony jako administrator, Windows nie mówi o klawiszach i te skróty nie działają.",
            "While a program run as administrator is in front, Windows tells nothing about keys and these shortcuts do not work.",
            "Solange ein als Administrator gestartetes Programm im Vordergrund ist, meldet Windows keine Tasten und diese Kürzel wirken nicht."
        ),
        Way::Leave(false) if on => {
            let words = tr!(
                "macOS na to nie pozwala. Włącz Stellarr w ustawieniach systemu: Prywatność i ochrona, Monitorowanie wprowadzania. Po aktualizacji Stellarr trzeba to zrobić ponownie.",
                "macOS does not allow this. Turn Stellarr on in the system settings: Privacy & Security, Input Monitoring. After an update of Stellarr it has to be done again.",
                "macOS erlaubt das nicht. Schalte Stellarr in den Systemeinstellungen ein: Datenschutz & Sicherheit, Eingabeüberwachung. Nach einem Update von Stellarr ist das erneut nötig."
            );
            return Some((words.into(), true));
        }
        Way::Leave(false) => tr!(
            "macOS zapyta o pozwolenie na monitorowanie wprowadzania. Węższego nie ma, choć Stellarr sprawdza tylko te klawisze.",
            "macOS will ask you to allow input monitoring. It has nothing narrower, though Stellarr checks only these keys.",
            "macOS fragt nach der Erlaubnis zur Eingabeüberwachung. Eine engere gibt es nicht, obwohl Stellarr nur diese Tasten prüft."
        ),
        Way::Desktop(keys) if on && !keys.is_empty() => {
            let key = |(i, key): &(usize, String)| {
                let key = match key.as_str() {
                    "" => tr!("bez klawisza", "no key", "keine Taste"),
                    key => key,
                };
                format!("{} ({key})", keys::shortcut_name(*i))
            };
            let keys = keys.iter().map(key).collect::<Vec<_>>().join(", ");
            let words = tr_fmt!(
                "Pulpit przydzielił: {}. Klawisze zmienisz w jego ustawieniach.",
                "The desktop gave: {}. The keys can be changed in its settings.",
                "Der Desktop hat vergeben: {}. Ändern lassen sich die Tasten in seinen Einstellungen.",
                keys
            );
            return Some((words, false));
        }
        Way::Desktop(_) => tr!(
            "Pulpit zapyta Cię o zgodę i sam wybierze klawisze. Program na wierzchu może ich wtedy nie dostawać.",
            "The desktop asks you first and decides on the keys itself. The program in front may then not get them.",
            "Der Desktop fragt dich zuerst und entscheidet selbst über die Tasten. Das Programm im Vordergrund bekommt sie dann womöglich nicht."
        ),
        _ => return None,
    };
    Some((words.into(), false))
}
pub(super) fn permit_button() -> Button<'static> {
    let words = tr!("Otwórz ustawienia", "Open settings", "Einstellungen öffnen");
    Button::new(Look::Quiet, words).small()
}

impl ChatScene {
    pub(super) fn outside_rows(&self, r: &mut Rows, v: &Controller) {
        r.group(heading(), |r| {
            let way = v.outside_way();
            if *way == Way::None {
                r.form(&[(no_way(), SENTENCE)], None, false);
                return;
            }
            for which in [Which::Talk, Which::Mutes] {
                let knob = Target::Voice(Knob::Outside(which));
                r.switch(knob, name(which), detail(which), None);
                r.rule();
            }
            let state = state(v);
            let mut copy = vec![(watched(way), SENTENCE)];
            if let Some((words, wrong)) = &state {
                let how = if *wrong { SENTENCE.tint(RED) } else { SENTENCE };
                copy.push((words, how));
            }
            let permit = permit_button();
            let wrong = state.as_ref().is_some_and(|(_, wrong)| *wrong);
            let button = (wrong && matches!(way, Way::Leave(_))).then(|| {
                let high = r.tall(Place::Sheet.height(&permit));
                (Place::Sheet.width(&permit), 64 * high as i32)
            });
            if let Some(seat) = r.form(&copy, button, true) {
                r.control(seat, Target::Voice(Knob::Permit), permit.label)
            }
        });
    }
}
