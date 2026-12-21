use super::*;
use stellarr_client::chat_ops::activities::{
    Author, Board, FINISHED, LEFT, Live, Owner, Phase, STOPPED, TAKEN,
};
use stellarr_client::live::{Changes, Page, Read};

const VOICE: &str = "6d7c1c38-5a4e-4b8a-9d0e-0c1f2a3b4c5d";
const QUIZ: &str = "4f1b2a9e-3c8d-4b7a-9e2f-1a2b3c4d5e6f";
const BOARD: &str = "9a8b7c6d-5e4f-4a3b-8c2d-1e0f9a8b7c6d";
const FARM: &str = "1c2d3e4f-5a6b-4c7d-8e9f-0a1b2c3d4e5f";
const TUBE: &str = "2b3c4d5e-6f70-4182-9394-a5b6c7d8e9f0";

fn entry(install: &str, name: &str, description: &str, categories: &[&str], solo: bool) -> Entry {
    Entry {
        install: install.into(),
        name: name.into(),
        version: "1.0.0".into(),
        description: description.into(),
        running: false,
        supported: install != FARM,
        devices: None,
        seats: Some(8),
        min_players: Some(1),
        categories: Some(categories.iter().map(|c| c.to_string()).collect()),
        author: Some(Author {
            name: "Stellarr".into(),
        }),
        permissions: vec![],
        solo,
    }
}
fn library(live: Option<Live>) -> Library {
    Library {
        activities: vec![
            entry(
                QUIZ,
                "Orbita",
                "[native:quiz-v1] Pięć pytań o kosmos.",
                &["quiz"],
                true,
            ),
            entry(
                BOARD,
                "Whiteboard",
                "Rysujcie razem na jednej tablicy.",
                &["drawing", "tools"],
                true,
            ),
            entry(FARM, "Farm it!", "Farma na telefon.", &["games"], false),
            entry(
                TUBE,
                "SyncTube",
                "Filmy z YouTube razem.",
                &["media"],
                false,
            ),
        ],
        live,
        voice_only: vec!["SyncTube".into()],
        owner: Some(Owner {
            id: "owner".into(),
            name: "Ola".into(),
        }),
        viewer_is_owner: false,
    }
}
fn live(install: &str, participants: &[&str], host: &str) -> Live {
    Live {
        install: install.into(),
        participants: participants.iter().map(|p| p.to_string()).collect(),
        host: host.into(),
        name: "Orbita".into(),
        seats: Some(3),
    }
}
fn board() -> Board {
    Board {
        revision: 3,
        answers: vec![1],
        score: 1,
        total: 4,
        prompt: "Jak długo światło ze Słońca leci na Ziemię?".into(),
        choices: vec![
            "Około 8 sekund".into(),
            "Około 8 minut".into(),
            "Około 8 godzin".into(),
        ],
        ..Board::default()
    }
}
fn people() -> Presence {
    Presence {
        players: vec!["Iga".into(), "Wojtek".into()],
        inside: 2,
        ..Presence::default()
    }
}
fn state(presence: Presence, board: Board) -> Box<State> {
    Box::new(State {
        presence,
        content: Content::Quiz(board),
        phase: Phase::Ready,
    })
}
fn playing() -> Box<State> {
    state(people(), board())
}
fn scene(w: u32) -> ChatScene {
    let mut c = ChatScene::connected(w, 760, "Serwer".into(), "Ja".into(), vec!["ogólny".into()]);
    c.me_id("me".into());
    c
}
fn deliver(c: &mut ChatScene, view: View) {
    // Activity results reach the activity whichever channel they came from.
    c.chat_result(7, ResultView::Activity(Box::new(view)))
}
fn click(c: &mut ChatScene, r: Rect) {
    c.event(
        Event::Move(r.x + r.width as i32 / 2, r.y + r.height as i32 / 2),
        0,
    );
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
}
fn picker_target(c: &ChatScene, t: picker::Target) -> Option<Rect> {
    c.picker_layout()
        .targets()
        .into_iter()
        .find(|(k, _)| *k == t)
        .map(|(_, r)| r)
}
fn session_target(c: &ChatScene, t: window::Target) -> Option<Rect> {
    let parts = c.session_parts()?;
    if let window::Target::Choice(i) = t {
        let s = c.activity.session.as_ref()?;
        return window::quiz_layout(parts.content, s)
            .choices
            .get(i)
            .map(|(r, _)| *r);
    }
    parts.targets.iter().find(|(k, _)| *k == t).map(|(_, r)| *r)
}
/// Draws the scene, and with STELLARR_ACTIVITY_PPM set writes it there.
fn shot(c: &ChatScene, name: &str) {
    let (w, h) = (c.geometry.w, c.geometry.h);
    let mut s = Surface::new(w, h);
    c.draw(&mut s);
    if let Some(dir) = std::env::var_os("STELLARR_ACTIVITY_PPM") {
        let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
        for px in s.pixels().as_chunks::<4>().0 {
            out.extend_from_slice(&px[..3])
        }
        std::fs::write(std::path::Path::new(&dir).join(format!("{name}.ppm")), out).unwrap();
    }
}
fn launched(c: &mut ChatScene) -> Option<(String, String)> {
    match c.take_action() {
        Some(Action::Chat(_, Op::Activity(Request::Launch(place, e)))) => Some((place, e.install)),
        _ => None,
    }
}
#[test]
fn picker_lays_out_joins_in_one_click_and_refuses_undeclared_cards() {
    for w in [320, 680, 1280] {
        let mut c = scene(w);
        c.open_activities(VOICE.into(), "Głośny".into());
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(_, Op::Activity(Request::List(p)))) if p == VOICE
        ));
        shot(&c, &format!("picker-loading-{w}"));
        deliver(
            &mut c,
            View::Catalogue(VOICE.into(), library(Some(live(QUIZ, &["a", "b"], "a")))),
        );
        let layout = c.picker_layout();
        // Only a category row too long for the screen goes past its edge.
        let moves = layout.strip.is_some_and(|(_, most)| most > 0);
        assert_eq!(moves, w == 320);
        for (t, r) in layout.targets() {
            if moves && matches!(t, picker::Target::Group(_)) {
                continue;
            }
            assert!(r.x >= 0 && r.x + r.width as i32 <= w as i32, "{w}: {r:?}");
        }
        // The category wraps with the pills instead of running off the card.
        for (card, end) in layout.category_ends() {
            assert!(
                end <= card.x + card.width as i32 - 14,
                "{w}: {card:?} {end}"
            );
        }
        shot(&c, &format!("picker-{w}"));
        // A web-only card says why and never asks the server.
        let web = c
            .activity
            .picker
            .as_ref()
            .unwrap()
            .library
            .as_ref()
            .unwrap()
            .activities[1]
            .clone();
        assert_eq!(
            unsupported(&web),
            Some(language::worker_message(Support::Undeclared.reason()))
        );
        let card = picker_target(&c, picker::Target::Card(1));
        if let Some(r) = card.filter(|r| r.y + 20 < layout.body.y + layout.body.height as i32) {
            // Its top, which is on screen even when the rest is not.
            click(&mut c, Rect::new(r.x, r.y, r.width, 20));
            assert!(c.take_action().is_none());
            assert!(c.activity.picker.is_some());
        }
        // The running quiz is one click away.
        let join = picker_target(&c, picker::Target::Join).unwrap();
        click(&mut c, join);
        assert_eq!(launched(&mut c), Some((VOICE.into(), QUIZ.into())));
        shot(&c, &format!("picker-launching-{w}"));
        deliver(
            &mut c,
            View::Refused(
                VOICE.into(),
                Some(QUIZ.into()),
                "Wszystkie miejsca są zajęte.",
            ),
        );
        assert!(c.activity.launching.is_none());
        let p = c.activity.picker.as_ref().unwrap();
        assert_eq!(
            p.refused,
            vec![(QUIZ.to_string(), "Wszystkie miejsca są zajęte.")]
        );
        // The refusal may mean the list changed: it is read again at once.
        assert!(matches!(
            c.poll_activity(0),
            Some((_, Op::Activity(Request::List(p)))) if p == VOICE
        ));
        c.event(Event::Key(Key::Escape), 0);
        assert!(c.activity.picker.is_none());
    }
}

#[test]
fn a_full_channel_and_a_web_only_activity_offer_no_join() {
    let mut c = scene(1280);
    c.open_activities(VOICE.into(), "Głośny".into());
    c.take_action();
    deliver(
        &mut c,
        View::Catalogue(
            VOICE.into(),
            library(Some(live(QUIZ, &["a", "b", "c"], "a"))),
        ),
    );
    assert!(picker_target(&c, picker::Target::Join).is_none());
    // Somebody already inside keeps their seat.
    deliver(
        &mut c,
        View::Catalogue(
            VOICE.into(),
            library(Some(live(QUIZ, &["a", "me", "c"], "a"))),
        ),
    );
    assert!(picker_target(&c, picker::Target::Join).is_some());
    deliver(
        &mut c,
        View::Catalogue(VOICE.into(), library(Some(live(BOARD, &["a"], "a")))),
    );
    assert!(picker_target(&c, picker::Target::Join).is_none());
    shot(&c, "picker-web-only-running");
}

#[test]
fn solo_pill_search_and_categories() {
    let mut c = scene(1280);
    c.open_activities(VOICE.into(), "Głośny".into());
    c.take_action();
    deliver(&mut c, View::Catalogue(VOICE.into(), library(None)));
    let p = c.activity.picker.as_ref().unwrap();
    assert_eq!(
        p.tabs(),
        vec!["all", "games", "drawing", "media", "quiz", "tools"]
    );
    let solo = picker_target(&c, picker::Target::Solo(0)).unwrap();
    click(&mut c, solo);
    assert_eq!(launched(&mut c), Some((PERSONAL.into(), QUIZ.into())));
    c.activity.launching = None;
    c.event(Event::Text("tabl".into()), 0);
    assert_eq!(c.activity.picker.as_ref().unwrap().shown(), vec![1]);
    shot(&c, "picker-search");
    c.event(Event::Text("xyz".into()), 0);
    assert!(c.activity.picker.as_ref().unwrap().shown().is_empty());
    let clear = picker_target(&c, picker::Target::Clear).unwrap();
    click(&mut c, clear);
    let group = picker_target(&c, picker::Target::Group(4)).unwrap();
    click(&mut c, group);
    assert_eq!(c.activity.picker.as_ref().unwrap().shown(), vec![0]);
    // On a phone the categories are one row that moves sideways.
    let mut c = scene(320);
    c.open_activities(VOICE.into(), "Głośny".into());
    c.take_action();
    deliver(&mut c, View::Catalogue(VOICE.into(), library(None)));
    let (row, most) = c.picker_layout().strip.unwrap();
    assert!(most > 0);
    let last = picker_target(&c, picker::Target::Group(5)).unwrap();
    let first = picker_target(&c, picker::Target::Group(0)).unwrap();
    assert_eq!((first.y, last.y), (row.y, row.y));
    assert!(last.x >= row.x + row.width as i32);
    // The wheel over the row brings it in.
    c.event(Event::Move(row.x + 40, row.y + 20), 0);
    c.event(Event::Scroll(10_000), 0);
    assert_eq!(c.activity.picker.as_ref().unwrap().shift, most);
    let last = picker_target(&c, picker::Target::Group(5)).unwrap();
    assert!(last.x + last.width as i32 <= row.x + row.width as i32 - 12);
    click(&mut c, last);
    assert_eq!(c.activity.picker.as_ref().unwrap().group, 5);
    shot(&c, "picker-categories-320");
    // Tab to the first category moves the row back.
    c.activity.picker.as_mut().unwrap().focus = Some(picker::Target::Search);
    c.event(Event::Tab { reverse: false }, 0);
    assert_eq!(
        c.activity.picker.as_ref().unwrap().focus,
        Some(picker::Target::Group(0))
    );
    assert_eq!(c.activity.picker.as_ref().unwrap().shift, 0);
}

#[test]
fn a_list_that_fails_retries_later_and_later() {
    let mut c = scene(1280);
    c.open_activities(PERSONAL.into(), String::new());
    c.take_action();
    let down = "Brak połączenia z serwerem.";
    deliver(&mut c, View::Refused(PERSONAL.into(), None, down));
    c.tick(1000);
    assert_eq!(c.activity.picker.as_ref().unwrap().due, Some(4000));
    assert!(c.poll_activity(3999).is_none());
    assert!(c.poll_activity(4000).is_some());
    shot(&c, "picker-retry");
    deliver(&mut c, View::Refused(PERSONAL.into(), None, down));
    c.tick(5000);
    assert_eq!(c.activity.picker.as_ref().unwrap().due, Some(11000));
    // A request the app could not hand to the worker counts the same.
    assert!(c.poll_activity(11000).is_some());
    c.chat_result(0, ResultView::Error("Zajęte."));
    c.tick(12000);
    assert_eq!(c.activity.picker.as_ref().unwrap().due, Some(24000));
    deliver(&mut c, View::Catalogue(PERSONAL.into(), library(None)));
    assert!(c.activity.picker.as_ref().unwrap().failure.is_none());
    assert_eq!(super::picker::retry_delay(9), 30_000);
}

#[test]
fn your_own_activity_moves_between_window_room_full_screen_and_background() {
    let mut c = scene(1280);
    c.open_activities(PERSONAL.into(), String::new());
    c.take_action();
    let (handle, mut rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
    assert!(c.activity.picker.is_none());
    let mode = |c: &ChatScene| c.activity.session.as_ref().unwrap().mode;
    assert_eq!(mode(&c), Mode::Window);
    shot(&c, "window-1280");
    // Carry the window by its bar; it stays inside the app.
    let grab = session_target(&c, window::Target::Grab).unwrap();
    c.event(Event::Move(grab.x + 10, grab.y + 10), 0);
    c.event(Event::Down, 0);
    c.event(Event::Move(-5000, -5000), 0);
    c.event(Event::Up, 0);
    let frame = c.activity.session.as_ref().unwrap().frame;
    assert_eq!((frame.x, frame.y), (8, 8));
    let choice = session_target(&c, window::Target::Choice(2)).unwrap();
    click(&mut c, choice);
    assert!(matches!(rx.try_recv(), Ok(Input::Quiz(Move::Answer(3, 2)))));
    // Until the room answers, another press does nothing.
    click(&mut c, choice);
    assert!(rx.try_recv().is_err());
    let maximize = session_target(&c, window::Target::Maximize).unwrap();
    click(&mut c, maximize);
    assert_eq!(mode(&c), Mode::Room);
    shot(&c, "room-personal-1280");
    let full = session_target(&c, window::Target::Full).unwrap();
    click(&mut c, full);
    assert_eq!(mode(&c), Mode::Full);
    shot(&c, "full-1280");
    c.event(Event::Key(Key::Escape), 0);
    assert_eq!(mode(&c), Mode::Room);
    let restore = session_target(&c, window::Target::Restore).unwrap();
    click(&mut c, restore);
    assert_eq!(mode(&c), Mode::Window);
    let minimize = session_target(&c, window::Target::Minimize).unwrap();
    click(&mut c, minimize);
    assert_eq!(mode(&c), Mode::Hidden);
    shot(&c, "hidden-1280");
    // The picker offers it back, or closes it.
    c.open_activities(PERSONAL.into(), String::new());
    c.take_action();
    deliver(&mut c, View::Catalogue(PERSONAL.into(), library(None)));
    let show = picker_target(&c, picker::Target::Show).unwrap();
    click(&mut c, show);
    assert_eq!(mode(&c), Mode::Window);
    assert!(c.activity.picker.is_none());
    let close = session_target(&c, window::Target::Close).unwrap();
    click(&mut c, close);
    assert!(matches!(rx.try_recv(), Ok(Input::Leave)));
    assert!(c.activity.session.is_none());
    deliver(&mut c, View::Closed("room-1".into(), LEFT));
    assert_eq!(
        c.activity.notice.as_ref().unwrap().text,
        language::worker_message(LEFT)
    );
    // No floating windows on a narrow screen: the activity takes the room.
    let mut c = scene(680);
    let (handle, _rx) = Handle::fixture("room-2", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
    assert_eq!(c.activity_mode(), Some(Mode::Room));
    assert!(session_target(&c, window::Target::Restore).is_none());
    shot(&c, "room-personal-680");
}

#[test]
fn the_host_ends_for_everyone_and_others_see_who_hosts() {
    let mut c = scene(1280);
    let (handle, mut rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    let hosting = state(
        Presence {
            host: true,
            successor: "Ola".into(),
            others: true,
            ..people()
        },
        board(),
    );
    deliver(&mut c, View::Playing(VOICE.into(), handle, hosting.clone()));
    assert_eq!(c.activity_mode(), Some(Mode::Room));
    let more = session_target(&c, window::Target::More).unwrap();
    click(&mut c, more);
    assert!(c.handover().contains("Ola"));
    shot(&c, "room-voice-menu-1280");
    let end = session_target(&c, window::Target::End).unwrap();
    click(&mut c, end);
    assert!(c.activity.session.as_ref().unwrap().confirm);
    shot(&c, "confirm-1280");
    let (_, _, _, _, confirm) = c.confirm_box();
    click(&mut c, confirm);
    assert!(matches!(rx.try_recv(), Ok(Input::End)));
    assert!(c.activity.session.as_ref().unwrap().ending);
    // The server says somebody else hosts by now: nothing ended.
    deliver(
        &mut c,
        View::Update(
            "room-1".into(),
            state(
                Presence {
                    host: false,
                    host_name: "Ola".into(),
                    warning: Some("Tylko prowadzący może zakończyć grę."),
                    ..people()
                },
                board(),
            ),
        ),
    );
    let s = c.activity.session.as_ref().unwrap();
    assert!(!s.ending && !s.confirm);
    assert!(session_target(&c, window::Target::More).is_none());
    assert!(ChatScene::identity_line(s).contains("Ola"));
    // The host left mid-round: whoever was inside longest hosts now.
    deliver(&mut c, View::Update("room-1".into(), hosting));
    assert!(session_target(&c, window::Target::More).is_some());
    deliver(&mut c, View::Closed("room-1".into(), FINISHED));
    assert!(c.activity.session.is_none());
    assert_eq!(
        c.activity.notice.as_ref().unwrap().text,
        language::worker_message(FINISHED)
    );
    c.tick(100);
    c.tick(100 + NOTICE_MS);
    assert!(c.activity.notice.is_none());
}

#[test]
fn another_device_and_a_dropped_connection_end_with_their_reason() {
    let mut c = scene(1280);
    let (handle, mut rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(VOICE.into(), handle, playing()));
    // Offline, the answers wait.
    deliver(
        &mut c,
        View::Update(
            "room-1".into(),
            state(
                Presence {
                    offline: true,
                    ..people()
                },
                board(),
            ),
        ),
    );
    let choice = session_target(&c, window::Target::Choice(0)).unwrap();
    click(&mut c, choice);
    assert!(rx.try_recv().is_err());
    shot(&c, "room-voice-offline-1280");
    // The hub's hint makes the room ask who hosts.
    c.invalidate(Changes {
        activity: true,
        ..Default::default()
    });
    assert!(matches!(rx.try_recv(), Ok(Input::Check)));
    deliver(&mut c, View::Closed("room-1".into(), TAKEN));
    assert!(c.activity.session.is_none());
    assert_eq!(
        c.activity.notice.as_ref().unwrap().text,
        language::worker_message(TAKEN)
    );
    // A close for a session that is gone shows nothing new.
    deliver(&mut c, View::Closed("room-9".into(), STOPPED));
    assert_eq!(
        c.activity.notice.as_ref().unwrap().text,
        language::worker_message(TAKEN)
    );
}

#[test]
fn the_quiz_restarts_and_answers_from_the_keyboard() {
    let mut c = scene(680);
    let (handle, mut rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
    c.event(Event::Text("2".into()), 0);
    assert!(matches!(rx.try_recv(), Ok(Input::Quiz(Move::Answer(3, 1)))));
    let done = state(
        people(),
        Board {
            revision: 9,
            answers: vec![1, 1, 0, 2],
            score: 3,
            best: 3,
            ..board()
        },
    );
    deliver(&mut c, View::Update("room-1".into(), done));
    let s = c.activity.session.as_ref().unwrap();
    let parts = c.session_parts().unwrap();
    assert_eq!(window::quiz_layout(parts.content, s).choices.len(), 1);
    shot(&c, "room-finished-680");
    c.event(Event::Tab { reverse: false }, 0);
    c.event(Event::Key(Key::Enter), 0);
    assert!(matches!(rx.try_recv(), Ok(Input::Quiz(Move::Restart(9)))));
}

#[test]
fn surfaces_over_the_activity_take_the_input_first() {
    let mut c = scene(1280);
    let (handle, mut rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(VOICE.into(), handle, playing()));
    assert_eq!(c.activity_mode(), Some(Mode::Room));
    let choice = session_target(&c, window::Target::Choice(1)).unwrap();
    // The appearance settings are drawn over the room: a click and a digit
    // there are theirs, not answers.
    c.appearance.open = true;
    c.event(
        Event::Move(choice.x + 10, choice.y + choice.height as i32 / 2),
        0,
    );
    assert_eq!(c.activity_cursor(), None);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
    c.event(Event::Text("2".into()), 0);
    assert!(rx.try_recv().is_err());
    c.appearance.open = false;
    // So is the A/V panel.
    c.shell.media_open = true;
    c.event(Event::Text("2".into()), 0);
    assert!(rx.try_recv().is_err());
    c.shell.media_open = false;
    c.event(Event::Text("2".into()), 0);
    assert!(matches!(rx.try_recv(), Ok(Input::Quiz(Move::Answer(3, 1)))));
    // The social screen replaces even a full-screen activity, which then
    // neither shows nor takes keys until it closes.
    c.activity.session.as_mut().unwrap().mode = Mode::Full;
    c.social.open = true;
    assert_eq!(c.activity_mode(), None);
    assert!(!c.activity_event(&Event::Text("1".into()), 0));
    assert!(rx.try_recv().is_err());
    c.social.open = false;
    assert_eq!(c.activity_mode(), Some(Mode::Full));
}

#[test]
fn a_docked_channel_panel_sits_beside_a_room_activity() {
    for (w, docked) in [(1280, true), (1000, false)] {
        let mut c = scene(w);
        let (handle, mut rx) = Handle::fixture("room-1", QUIZ, "Orbita");
        deliver(&mut c, View::Playing(VOICE.into(), handle, playing()));
        assert_eq!(c.activity_mode(), Some(Mode::Room));
        c.open_channel_panel(1);
        // The dock takes its own column beside the room; the drawer covers
        // the room and takes the input first.
        assert!(c.panel.open);
        assert_eq!(c.activity_covered(Mode::Room), !docked);
        let choice = session_target(&c, window::Target::Choice(1)).unwrap();
        click(&mut c, choice);
        c.event(Event::Text("2".into()), 0);
        assert_eq!(rx.try_recv().is_ok(), docked);
    }
}

#[test]
fn the_open_voice_picker_follows_the_hub() {
    let mut c = scene(1280);
    c.open_activities(VOICE.into(), "Głośny".into());
    c.take_action();
    assert!(c.activity_watch().is_none());
    deliver(&mut c, View::Catalogue(VOICE.into(), library(None)));
    let target = c.activity_watch().unwrap();
    assert_eq!(target, Target::Activities(VOICE.into()));
    let channels = ["c1".to_string()];
    let read = Read {
        user: "me".into(),
        server: "s".into(),
        channel: "c1".into(),
        nonce: WATCH.into(),
        target,
    };
    c.refreshed(
        &channels,
        read,
        Ok(Page::Activities(library(Some(live(QUIZ, &["a"], "a"))))),
    );
    assert!(picker_target(&c, picker::Target::Join).is_some());
}

#[test]
fn tones_and_initials_match_the_web_client() {
    // toneOf in the web client: hash * 31 + code point, unsigned, mod 360.
    assert_eq!(tone("a"), 97);
    assert_eq!(tone(QUIZ), {
        let mut h: u32 = 0;
        for c in QUIZ.chars() {
            h = h.wrapping_mul(31).wrapping_add(c as u32);
        }
        h % 360
    });
    assert_eq!(initials("Orbita"), "OR");
    assert_eq!(initials("Farm it!"), "FI");
    assert_eq!(initials("  "), "?");
    assert_eq!(oklch(1.0, 0.0, 0), rgb(255, 255, 255));
    assert_eq!(listed(&["A".into(), "B".into(), "C".into()]), "A, B i C");
    assert_eq!(picker::players(Some(2), Some(2)), "2 gracze");
    assert_eq!(picker::players(None, Some(5)), "Do 5 graczy");
}
