use super::*;
use stellarr_client::chat_ops::activities::{Board, Entry, Handle, Input, Library, Request, View};

pub(super) struct Game {
    place: String,
    handle: Handle,
    board: Board,
}
#[derive(Clone)]
pub(super) enum Step {
    Detail(String, Box<Entry>, bool),
    Answer(u64, usize),
    Restart(u64),
    Leave,
    Confirm,
    End,
    Back,
    Label,
}
fn local(label: impl Into<String>, step: Step) -> Choice {
    (label.into(), Pick::Activity(Box::new(step)))
}
fn list(label: impl Into<String>, place: String) -> Choice {
    run(label, Op::Activity(Request::List(place)))
}
pub(super) fn menu(scene: &ChatScene) -> Vec<Choice> {
    let mut rows = vec![list(
        tr!(
            "Aktywności   ·   dla mnie",
            "Activities   ·   for me",
            "Aktivitäten   ·   für mich"
        ),
        "personal".into(),
    )];
    if let Some(v) = &scene.voice
        && v.connected
        && v.direct().is_none()
        && let Some(room) = v.current.and_then(|i| v.rooms.get(i))
    {
        rows.push(list(
            tr_fmt!(
                "Aktywności   ·   {}",
                "Activities   ·   {}",
                "Aktivitäten   ·   {}",
                room.name
            ),
            room.id.clone(),
        ));
    }
    rows
}
fn text(body: &str, width: u32) -> Vec<Choice> {
    wrap(body, 15, width.saturating_sub(84).clamp(96, 472))
        .filter(|s| !s.is_empty())
        .map(|s| local(s, Step::Label))
        .collect()
}
fn category(key: &str) -> &str {
    match key {
        "games" => web!("activities.category.games"),
        "party" => tr!("Towarzyskie", "Party", "Gesellschaft"),
        "drawing" => web!("activities.category.drawing"),
        "quiz" => web!("activities.category.quiz"),
        "tools" => web!("activities.category.tools"),
        "media" => web!("room.tabMedia"),
        _ => tr!("Pozostałe", "Other", "Sonstige"),
    }
}
pub(super) fn catalogue(t: &mut Tools, place: String, mut l: Library, width: u32) {
    let mut rows = vec![];
    if let Some(live) = &l.live {
        rows.extend(text(
            &tr_fmt!(
                "Trwa gra   ·   {} os.",
                "Playing now   ·   {}",
                "Im Spiel   ·   {}",
                live.participants.len()
            ),
            width,
        ));
    }
    l.activities
        .sort_by_key(|a| (!a.running, !a.native(), a.name.clone()));
    for entry in l.activities {
        let status = if !entry.native() {
            tr!("brak obsługi", "unsupported", "nicht unterstützt")
        } else if entry.running {
            tr!("trwa", "in progress", "läuft")
        } else {
            tr!("graj", "play", "spielen")
        };
        let group = category(
            entry
                .categories
                .as_ref()
                .and_then(|c| c.first())
                .map_or("", String::as_str),
        );
        let available = l
            .live
            .as_ref()
            .is_none_or(|live| live.install == entry.install);
        rows.push(local(
            format!("{group}   ·   {}   ·   {status}", entry.name),
            Step::Detail(place.clone(), Box::new(entry), available),
        ));
    }
    if rows.is_empty() {
        rows.extend(text(
            tr!(
                "Brak zainstalowanych aktywności w tym trybie.",
                "No activities installed for this mode.",
                "Für diesen Modus sind keine Aktivitäten installiert."
            ),
            width,
        ))
    }
    for name in l.voice_only {
        rows.extend(text(
            &tr_fmt!(
                "{name}   ·   tylko na kanale głosowym",
                "{name}   ·   voice channel only",
                "{name}   ·   nur im Sprachkanal"
            ),
            width,
        ))
    }
    if let Some(owner) = l.owner {
        rows.extend(text(
            &tr_fmt!(
                "Aktywności instaluje {}",
                "Activities installed by {}",
                "Aktivitäten installiert von {}",
                owner.name
            ),
            width,
        ))
    }
    let title = if place == "personal" {
        tr!("Dla mnie", "For me", "Für mich")
    } else {
        tr!("Na kanale głosowym", "In voice channel", "Im Sprachkanal")
    };
    rows.push(list(refresh_label(), place.clone()));
    t.show(title, "", rows);
    if place != "personal" {
        t.watch = Some(stellarr_client::live::Target::Activities(place));
    }
}
fn detail(t: &mut Tools, place: String, entry: Entry, available: bool, width: u32) {
    let mut rows = vec![];
    if entry.native() && available {
        let label = if entry.running {
            tr!(
                "Dołącz ponownie lub przejmij własne miejsce",
                "Rejoin or reclaim your seat",
                "Erneut beitreten oder Platz übernehmen"
            )
        } else {
            tr!("Rozpocznij quiz", "Start quiz", "Quiz starten")
        };
        rows.push(run(
            label,
            Op::Activity(Request::Launch(place.clone(), Box::new(entry.clone()))),
        ));
    } else {
        rows.extend(text(
            if !entry.supported {
                tr!(
                    "Ta gra nie obsługuje komputerów.",
                    "This game does not support desktop.",
                    "Dieses Spiel unterstützt keine Computer."
                )
            } else if !entry.native() {
                tr!(
                    "Brak zgodnej wersji natywnej.",
                    "No compatible native version.",
                    "Keine kompatible native Version."
                )
            } else {
                tr!(
                    "Na kanale trwa inna aktywność.",
                    "Another activity is running in this channel.",
                    "Im Kanal läuft eine andere Aktivität."
                )
            },
            width,
        ));
    }
    rows.extend(text(
        entry.description.trim_start_matches("[native:quiz-v1] "),
        width,
    ));
    let count = entry
        .seats
        .map_or(tr!("bez limitu", "unlimited", "unbegrenzt").into(), |s| {
            s.to_string()
        });
    rows.extend(text(
        &tr_fmt!(
            "Od {} os.   ·   miejsc {}   ·   {}",
            "Minimum {}   ·   seats {}   ·   {}",
            "Ab {}   ·   Plätze {}   ·   {}",
            entry.min_players.unwrap_or(1),
            count,
            if entry.solo {
                tr!("solo i głos", "solo and voice", "allein und im Sprachkanal")
            } else {
                tr!("głos", "voice", "Sprachkanal")
            }
        ),
        width,
    ));
    if let Some(categories) = entry.categories {
        rows.extend(text(
            &categories
                .iter()
                .map(|c| category(c))
                .collect::<Vec<_>>()
                .join("   ·   "),
            width,
        ))
    }
    if let Some(a) = entry.author {
        rows.extend(text(
            &tr_fmt!(
                "Autor   ·   {}",
                "Author   ·   {}",
                "Autor   ·   {}",
                a.name
            ),
            width,
        ))
    }
    if let Some(devices) = entry.devices {
        rows.extend(text(
            &tr_fmt!(
                "Urządzenia   ·   {}",
                "Devices   ·   {}",
                "Geräte   ·   {}",
                devices.join(", ")
            ),
            width,
        ))
    }
    if !entry.permissions.is_empty() {
        rows.extend(text(
            &tr_fmt!(
                "Uprawnienia   ·   {}",
                "Permissions   ·   {}",
                "Rechte   ·   {}",
                entry.permissions.join(", ")
            ),
            width,
        ))
    }
    rows.push(list(
        tr!(
            "Wróć do katalogu",
            "Back to directory",
            "Zurück zum Katalog"
        ),
        place,
    ));
    t.show(format!("{}   ·   {}", entry.name, entry.version), "", rows)
}
fn board_rows(b: &Board, width: u32) -> Vec<Choice> {
    let mut rows = vec![];
    if b.finished() {
        rows.extend(text(
            &tr_fmt!(
                "Koniec rundy   ·   wynik {}/{}",
                "Round over   ·   score {}/{}",
                "Runde vorbei   ·   Punkte {}/{}",
                b.score,
                b.total
            ),
            width,
        ));
        rows.push(local(
            tr!("Zagraj ponownie", "Play again", "Noch einmal"),
            Step::Restart(b.revision),
        ));
    } else {
        rows.extend(text(&b.prompt, width));
        for (index, answer) in b.choices.iter().enumerate() {
            let label = format!("{}     {answer}", (b'A' + index as u8) as char);
            for line in wrap(&label, 15, width.saturating_sub(88).clamp(90, 470)) {
                rows.push(local(line, Step::Answer(b.revision, index)));
            }
        }
    }
    rows.extend(text(
        &tr_fmt!(
            "Punkty   {}     ·     Mój rekord   {}",
            "Score   {}     ·     Best   {}",
            "Punkte   {}     ·     Rekord   {}",
            b.score,
            b.best
        ),
        width,
    ));
    rows.extend(text(
        &tr_fmt!(
            "Grają   ·   {}",
            "Players   ·   {}",
            "Spieler   ·   {}",
            b.players.join(", ")
        ),
        width,
    ));
    rows.push(local(
        tr!("Opuść aktywność", "Leave activity", "Aktivität verlassen"),
        Step::Leave,
    ));
    if b.host {
        rows.push(local(
            tr!(
                "Zakończ dla wszystkich…",
                "End for everyone…",
                "Für alle beenden…"
            ),
            Step::Confirm,
        ))
    }
    rows
}
fn show_board(t: &mut Tools, place: &str, b: &Board, width: u32) {
    let title = format!(
        "{}   /   {}       {}",
        (b.answers.len() + 1).min(b.total),
        b.total,
        if place == "personal" {
            tr!("Quiz solo", "Solo quiz", "Soloquiz")
        } else {
            tr!("Quiz drużynowy", "Team quiz", "Teamquiz")
        }
    );
    let rows = board_rows(b, width);
    let first = rows.iter().position(|(_,p)| {
        matches!(p, Pick::Activity(step) if matches!(**step, Step::Answer(..) | Step::Restart(_)))
    }).unwrap_or(0);
    t.show(title, "", rows);
    t.choices.pop();
    t.selected = first;
    t.error = language::worker_message(b.warning.unwrap_or_default()).into();
}
fn play(t: &mut Tools, g: Game, width: u32) {
    show_board(t, &g.place, &g.board, width);
    t.game = Some(g)
}
pub(super) fn receive(t: &mut Tools, v: View, width: u32) {
    match v {
        View::Catalogue(place, l) if t.busy => catalogue(t, place, l, width),
        View::Playing(place, handle, board) if t.busy => play(
            t,
            Game {
                place,
                handle,
                board,
            },
            width,
        ),
        View::Update(id, board) if t.game.as_ref().is_some_and(|g| g.handle.id == id) => {
            let mut game = t.game.take().unwrap();
            game.board = board;
            play(t, game, width)
        }
        View::Closed(id, reason) if t.game.as_ref().is_some_and(|g| g.handle.id == id) => {
            let place = t.game.take().unwrap().place;
            t.show(
                language::worker_message(reason),
                "",
                vec![list(
                    tr!(
                        "Wróć do katalogu",
                        "Back to directory",
                        "Zurück zum Katalog"
                    ),
                    place,
                )],
            )
        }
        _ => {}
    }
}
pub(super) fn choose(t: &mut Tools, step: Step, width: u32) {
    let cmd = match step {
        Step::Detail(place, a, available) => return detail(t, place, *a, available, width),
        Step::Label => return,
        Step::Back => {
            if let Some(g) = t.game.take() {
                play(t, g, width)
            }
            return;
        }
        Step::Confirm => {
            let game = t.game.take();
            t.show(
                tr!(
                    "Zakończyć grę dla wszystkich?",
                    "End game for everyone?",
                    "Spiel für alle beenden?"
                ),
                "",
                vec![
                    local(web!("activities.back"), Step::Back),
                    local(web!("activities.endForAll"), Step::End),
                ],
            );
            t.game = game;
            return;
        }
        Step::Answer(r, i) => Input::Answer(r, i),
        Step::Restart(r) => Input::Restart(r),
        Step::Leave => Input::Leave,
        Step::End => Input::End,
    };
    if let Some(g) = &t.game {
        if g.handle.submit(cmd) {
            t.busy = true
        } else {
            t.error = tr!(
                "Sesja niedostępna. Zamknij okno i dołącz ponownie.",
                "Session unavailable. Close and rejoin.",
                "Sitzung nicht verfügbar. Schließen und erneut beitreten."
            )
            .into()
        }
    }
}

#[test]
fn activities_board() {
    let mut scene = ChatScene::new(1080, 720, 40);
    let b = Board {
        revision: 2,
        answers: vec![1, 0],
        score: 2,
        best: 4,
        total: 5,
        prompt: "Jak długo światło ze Słońca leci na Ziemię?".into(),
        choices: vec![
            "Około 8 sekund".into(),
            "Około 8 godzin".into(),
            "Około 8 minut".into(),
        ],
        players: vec!["Iga".into(), "Wojtek".into()],
        host: false,
        warning: None,
    };
    show_board(&mut scene.tools, "voice", &b, 1080);
    let t = &scene.tools;
    assert!(
        matches!(&t.choices[t.selected].1,Pick::Activity(s) if matches!(**s,Step::Answer(2,0)))
    );
    assert!(
        !t.choices
            .iter()
            .any(|(_, p)| matches!(p,Pick::Activity(s) if matches!(**s,Step::Confirm)))
    );
    let mut surface = Surface::new(1080, 720);
    scene.draw(&mut surface);
    if let Some(path) = std::env::var_os("STELLARR_ACTIVITY_PPM") {
        let mut rgb = b"P6\n1080 720\n255\n".to_vec();
        for rgba in surface.pixels().as_chunks::<4>().0 {
            rgb.extend_from_slice(&rgba[..3])
        }
        std::fs::write(path, rgb).unwrap();
    }
}

impl ChatScene {
    pub(crate) fn stage_activities(&mut self) {
        if self.tools.is_open() || self.social.open || self.live.is_none() {
            return;
        }
        let Some(v) = self
            .voice
            .as_mut()
            .filter(|v| v.connected && v.direct().is_none())
        else {
            return;
        };
        let Some(room) = v.current.map(|i| v.rooms[i].id.clone()) else {
            return;
        };
        v.talk(false);
        v.monitor(false);
        self.shell.media_open = false;
        self.shell.stage_full = false;
        self.tools.show(
            web!("activities.title"),
            "",
            vec![list(refresh_label(), room)],
        );
        self.choose(0);
    }
}

fn refresh_label() -> &'static str {
    tr!(
        "Odśwież katalog",
        "Refresh catalog",
        "Katalog aktualisieren"
    )
}
