use super::*;
use stellarr_client::chat_ops::activities::{
    Author, Board, FINISHED, FULL, LEFT, Live, Owner, Phase, STOPPED, TAKEN,
};
use stellarr_client::live::{Changes, Page, Read};

/// The voice fixture's first room, which `in_call` joins.
pub(super) const VOICE: &str = "Przy ognisku";
const QUIZ: &str = "4f1b2a9e-3c8d-4b7a-9e2f-1a2b3c4d5e6f";
const BOARD: &str = "9a8b7c6d-5e4f-4a3b-8c2d-1e0f9a8b7c6d";
const FARM: &str = "1c2d3e4f-5a6b-4c7d-8e9f-0a1b2c3d4e5f";
const TUBE: &str = "2b3c4d5e-6f70-4182-9394-a5b6c7d8e9f0";

pub(super) fn entry(
    install: &str,
    name: &str,
    description: &str,
    categories: &[&str],
    solo: bool,
) -> Entry {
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
        artwork: Default::default(),
    }
}
pub(super) fn library(live: Option<Live>) -> Library {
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
/// Most tests run one activity, your own or the call's. These speak of it.
impl ChatScene {
    pub(super) fn one(&self) -> Option<&Session> {
        self.activity.sessions.both().next()
    }
    pub(super) fn one_mut(&mut self) -> Option<&mut Session> {
        self.activity.sessions.both_mut().next()
    }
    pub(super) fn one_side(&self) -> Side {
        self.one().map_or(Side::Own, Session::side)
    }
    pub(super) fn activity_mode(&self) -> Option<Mode> {
        self.mode_on(self.one_side())
    }
    pub(super) fn session_parts(&self) -> Option<window::Parts> {
        self.parts_on(self.one_side())
    }
    pub(super) fn session_fire(&mut self, t: window::Target) {
        self.fire_on(self.one_side(), t)
    }
    pub(super) fn dock_box(&self) -> (Rect, Vec<(window::Target, Rect)>) {
        self.dock_on(self.one_side())
    }
    pub(super) fn leave_activity(&mut self) {
        self.leave_on(self.one_side())
    }
}
fn live(install: &str, participants: &[&str], host: &str) -> Live {
    Live {
        install: install.into(),
        participants: participants.iter().map(|p| p.to_string()).collect(),
        host: host.into(),
        name: "Orbita".into(),
        seats: Some(3),
        icon: None,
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
pub(super) fn scene(w: u32) -> ChatScene {
    let mut c = ChatScene::connected(w, 760, "Serwer".into(), "Ja".into(), vec!["ogólny".into()]);
    c.me_id("me".into());
    c
}
/// Connected in the voice fixture's first room, as a call's activity needs.
fn in_call(w: u32) -> ChatScene {
    let mut c = scene(w);
    c.voice = Some(stellarr_client::voice::fixture());
    c.activate(Control::Voice(0));
    c.voice_update(stellarr_client::voice::Update::Connected(1));
    c.sync_body();
    c
}
/// A stage control pressed, then the body told, as after any event.
fn stage(c: &mut ChatScene, k: Control) {
    c.media_action(k);
    c.sync_body();
}
/// The room back at its channel, the call going on.
fn away(c: &mut ChatScene) {
    c.leave_call_view();
    c.sync_body();
}
/// Your own activity enlarged into the room column.
fn enlarge(c: &mut ChatScene) {
    c.one_mut().unwrap().mode = Mode::Room;
    c.sync_body();
}
pub(super) fn deliver(c: &mut ChatScene, view: View) {
    // Activity results reach the activity whichever channel they came from.
    c.chat_result(7, ResultView::Activity(Box::new(view)))
}
pub(super) fn click(c: &mut ChatScene, r: Rect) {
    c.event(
        Event::Move(r.x + r.width as i32 / 2, r.y + r.height as i32 / 2),
        0,
    );
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
}
pub(super) fn picker_target(c: &ChatScene, t: picker::Target) -> Option<Rect> {
    c.picker_layout()
        .targets()
        .into_iter()
        .find(|(k, _)| *k == t)
        .map(|(_, r)| r)
}
pub(super) fn session_target(c: &ChatScene, t: window::Target) -> Option<Rect> {
    let parts = c.session_parts()?;
    parts.targets.iter().find(|(k, _)| *k == t).map(|(_, r)| *r)
}
/// Your own activity's row in the rail's footer, or its cross.
fn rail_control(c: &ChatScene, k: Control) -> Option<Rect> {
    c.controls()
        .into_iter()
        .find(|(o, _)| *o == k)
        .map(|(_, r)| r)
}
/// A stop inside the running body: a quiz's answer.
fn choice(c: &ChatScene, i: usize) -> Rect {
    let parts = c.session_parts().unwrap();
    let s = c.one().unwrap();
    s.body.stops(parts.page())[i].0
}
/// Draws the scene, and with STELLARR_ACTIVITY_PPM set writes it there.
pub(super) fn shot(c: &ChatScene, name: &str) {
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
pub(super) fn launched(c: &mut ChatScene) -> Option<(String, String)> {
    match c.take_action() {
        Some(Action::Chat(_, Op::Activity(Request::Launch(place, e)))) => Some((place, e.install)),
        _ => None,
    }
}
#[test]
fn picker_lays_out_joins_in_one_click_and_refuses_undeclared_cards() {
    for w in [320, 680, 1280] {
        let mut c = in_call(w);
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
            .as_deref()
            .unwrap()
            .library
            .as_ref()
            .unwrap()
            .activities[1]
            .clone();
        assert_eq!(
            c.unsupported(&web),
            Some(language::worker_message(Support::Page.reason()))
        );
        let card = picker_target(&c, picker::Target::Card(1));
        if let Some(r) = card.filter(|r| r.y + 20 < layout.body.y + layout.body.height as i32) {
            // Its top, which is on screen even when the rest is not.
            click(&mut c, Rect::new(r.x, r.y, r.width, 20));
            assert!(c.take_action().is_none());
            assert!(c.activity.picker.is_some());
        }
        // A card starts its activity; the picker waits for the answer.
        let quiz = picker_target(&c, picker::Target::Card(0)).unwrap();
        click(&mut c, Rect::new(quiz.x, quiz.y, quiz.width, 20));
        assert_eq!(launched(&mut c), Some((VOICE.into(), QUIZ.into())));
        shot(&c, &format!("picker-launching-{w}"));
        deliver(&mut c, View::Refused(VOICE.into(), QUIZ.into(), FULL));
        assert!(c.activity.launching.is_none());
        let p = c.activity.picker.as_deref().unwrap();
        assert_eq!(p.refused, vec![(QUIZ.to_string(), FULL)]);
        // The refusal may mean the list changed: it is read again at once.
        assert!(matches!(
            c.poll_activity(0),
            Some((_, Op::Activity(Request::List(p)))) if p == VOICE
        ));
        // What runs on the call's channel is one press away, and the
        // picker goes with it.
        let join = picker_target(&c, picker::Target::Join).unwrap();
        click(&mut c, join);
        assert_eq!(launched(&mut c), Some((VOICE.into(), QUIZ.into())));
        assert!(c.activity.picker.is_none());
        c.activity.launching = None;
        c.open_activities(VOICE.into(), "Głośny".into());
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
    let p = c.activity.picker.as_deref().unwrap();
    assert_eq!(
        p.tabs(),
        vec!["all", "games", "drawing", "media", "quiz", "tools"]
    );
    let solo = picker_target(&c, picker::Target::Solo(0)).unwrap();
    click(&mut c, solo);
    assert_eq!(launched(&mut c), Some((PERSONAL.into(), QUIZ.into())));
    c.activity.launching = None;
    c.event(Event::Text("tabl".into()), 0);
    assert_eq!(c.activity.picker.as_deref().unwrap().shown(), vec![1]);
    shot(&c, "picker-search");
    c.event(Event::Text("xyz".into()), 0);
    assert!(c.activity.picker.as_deref().unwrap().shown().is_empty());
    let clear = picker_target(&c, picker::Target::Clear).unwrap();
    click(&mut c, clear);
    let group = picker_target(&c, picker::Target::Group(4)).unwrap();
    click(&mut c, group);
    assert_eq!(c.activity.picker.as_deref().unwrap().shown(), vec![0]);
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
    assert_eq!(c.activity.picker.as_deref().unwrap().shift, most);
    let last = picker_target(&c, picker::Target::Group(5)).unwrap();
    assert_eq!(last.x + last.width as i32, row.x + row.width as i32);
    click(&mut c, last);
    assert_eq!(c.activity.picker.as_deref().unwrap().group, 5);
    shot(&c, "picker-categories-320");
    // Tab to the first category moves the row back.
    c.activity.picker.as_deref_mut().unwrap().focus = Some(picker::Target::Search);
    assert!(c.typing(), "its letters are no talk key");
    c.event(Event::Tab { reverse: false }, 0);
    assert_eq!(
        c.activity.picker.as_deref().unwrap().focus,
        Some(picker::Target::Group(0))
    );
    assert_eq!(c.activity.picker.as_deref().unwrap().shift, 0);
}

#[test]
fn a_list_that_fails_retries_later_and_later() {
    let mut c = scene(1280);
    c.open_activities(PERSONAL.into(), String::new());
    c.take_action();
    let down = "Brak połączenia z serwerem.";
    deliver(&mut c, View::Unlisted(PERSONAL.into(), 502, down));
    c.tick(1000);
    assert_eq!(c.activity.picker.as_deref().unwrap().due, Some(4000));
    assert!(c.poll_activity(3999).is_none());
    assert!(c.poll_activity(4000).is_some());
    shot(&c, "picker-retry");
    deliver(&mut c, View::Unlisted(PERSONAL.into(), 502, down));
    c.tick(5000);
    assert_eq!(c.activity.picker.as_deref().unwrap().due, Some(11000));
    // A request the app could not hand to the worker counts the same, and
    // what fails beside it meanwhile is not the list's.
    let (_, asked) = c.poll_activity(11000).unwrap();
    c.chat_result(0, ResultView::Error("Nie ta odpowiedź."));
    assert!(c.activity.picker.as_deref().unwrap().loading);
    c.chat_result(0, asked.refused("Zajęte."));
    c.tick(12000);
    assert_eq!(c.activity.picker.as_deref().unwrap().due, Some(24000));
    deliver(&mut c, View::Catalogue(PERSONAL.into(), library(None)));
    assert!(c.activity.picker.as_deref().unwrap().failure.is_none());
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
    let mode = |c: &ChatScene| c.one().unwrap().mode;
    assert_eq!(mode(&c), Mode::Window);
    shot(&c, "window-1280");
    // Carry the window by its bar; it stays in the room's column.
    let grab = session_target(&c, window::Target::Grab).unwrap();
    // A finger takes the bar and the corner at once, and the page has its own
    // gestures.
    let page = c.session_parts().unwrap().page();
    assert!(c.grip_under(grab.x + 10, grab.y + 10));
    assert!(!c.grip_under(page.x + 20, page.y + 20) && c.page_under(page.x + 20, page.y + 20));
    assert!(!c.page_under(grab.x + 10, grab.y + 10));
    c.event(Event::Move(grab.x + 10, grab.y + 10), 0);
    c.event(Event::Down, 0);
    assert!(c.holds_pointer());
    c.event(Event::Move(-5000, -5000), 0);
    c.event(Event::Up, 0);
    assert!(!c.holds_pointer());
    let frame = c.one().unwrap().frame;
    assert_eq!((frame.x, frame.y), (c.geometry.viewport.x + 8, 8));
    let choice = choice(&c, 2);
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
    assert!(c.one().is_none());
    // Leaving on purpose says nothing.
    deliver(&mut c, View::Closed("room-1".into(), LEFT));
    assert!(c.activity.notice.is_none());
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
    let mut c = in_call(1280);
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
    assert_eq!(c.activity_mode(), Some(Mode::Stage));
    let more = session_target(&c, window::Target::More).unwrap();
    click(&mut c, more);
    assert!(ChatScene::handover(c.one().unwrap()).contains("Ola"));
    shot(&c, "stage-voice-menu-1280");
    let end = session_target(&c, window::Target::End).unwrap();
    click(&mut c, end);
    shot(&c, "confirm-1280");
    let card = c.activity_question_card().unwrap();
    click(&mut c, card.yes.unwrap());
    assert!(matches!(rx.try_recv(), Ok(Input::End)));
    // It stays until the server has said, whatever is pressed meanwhile.
    shot(&c, "confirm-busy-1280");
    click(&mut c, card.no);
    c.event(Event::Key(Key::Escape), 0);
    assert!(c.activity_question_card().is_some() && rx.try_recv().is_err());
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
    // The card says it did not work, and can be asked again or closed.
    let failure = web!("activities.error.generic");
    let (words, _) = c.end_asked().unwrap();
    assert!(!words.busy && words.failed == Some(failure));
    assert!(named(&c, failure));
    shot(&c, "confirm-failed-1280");
    c.event(Event::Key(Key::Escape), 0);
    assert!(c.activity_question_card().is_none());
    let s = c.one().unwrap();
    assert!(ChatScene::status_line(s).is_none());
    assert!(session_target(&c, window::Target::More).is_none());
    assert!(ChatScene::identity_line(s).contains("Ola"));
    // The host left mid-round: whoever was inside longest hosts now.
    deliver(&mut c, View::Update("room-1".into(), hosting));
    assert!(session_target(&c, window::Target::More).is_some());
    deliver(&mut c, View::Closed("room-1".into(), FINISHED));
    // The call's stage says what ended, for a moment.
    assert!(c.one().is_none() && c.activity.notice.is_none());
    let ended = "Aktywność Orbita się zakończyła.";
    assert_eq!(c.call_activity_ended(), Some(ended));
    c.tick(100);
    assert_eq!(c.activity_deadline(), Some(100 + NOTICE_MS));
    c.tick(99 + NOTICE_MS);
    assert_eq!(c.call_activity_ended(), Some(ended));
    assert!(c.tick(100 + NOTICE_MS) && c.call_activity_ended().is_none());
}

#[test]
fn the_end_question_leaves_even_after_the_activity_is_gone() {
    use stellarr_ui::motion::Reduce;
    let mut c = in_call(1280);
    let (handle, _rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    let hosting = Presence {
        host: true,
        ..people()
    };
    let playing = state(hosting, board());
    deliver(&mut c, View::Playing(VOICE.into(), handle, playing));
    let mut window = Surface::recorder(1280, 760);
    // How many groups are moving, and when the window needs its next frame.
    let mut frame = |c: &ChatScene, now| {
        window.frame(now, Reduce::Off);
        window.reset();
        c.paint_activity_top(&mut window);
        (window.layers().len(), window.next_frame())
    };
    assert_eq!(frame(&c, 1000), (0, None));
    c.session_fire(window::Target::End);
    assert_eq!(frame(&c, 1000), (0, Some(1000)));
    // The scrim with everything on it, and the card.
    assert_eq!(frame(&c, 1050), (2, Some(1050)));
    assert_eq!(frame(&c, 1200), (0, None));
    // The server ended it: the question fades with what it said.
    deliver(&mut c, View::Closed("room-1".into(), FINISHED));
    assert!(c.one().is_none());
    assert_eq!(frame(&c, 2000), (0, Some(2000)));
    assert_eq!(frame(&c, 2050), (2, Some(2050)));
    assert_eq!(frame(&c, 2200), (0, None));
}

#[test]
fn an_activity_taken_elsewhere_ends_by_its_name() {
    let mut c = in_call(1280);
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
    let choice = choice(&c, 0);
    click(&mut c, choice);
    assert!(rx.try_recv().is_err());
    shot(&c, "stage-voice-offline-1280");
    // The hub's hint makes the room ask who hosts.
    c.invalidate(Changes {
        activity: true,
        ..Default::default()
    });
    assert!(matches!(rx.try_recv(), Ok(Input::Check)));
    deliver(&mut c, View::Closed("room-1".into(), TAKEN));
    assert!(c.one().is_none());
    let ended = "Aktywność Orbita się zakończyła.";
    assert_eq!(c.call_activity_ended(), Some(ended));
    // A close for a session that is gone shows nothing new, and your own
    // activity's end is told over the app.
    deliver(&mut c, View::Closed("room-9".into(), STOPPED));
    assert!(c.activity.notice.is_none());
    let (handle, _rx) = Handle::fixture("room-2", QUIZ, "Kometa");
    deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
    assert!(c.call_activity_ended().is_none());
    deliver(&mut c, View::Closed("room-2".into(), STOPPED));
    assert_eq!(
        c.activity.notice.as_ref().unwrap().text,
        "Aktywność Kometa się zakończyła."
    );
}

/// The list of the call's channel, as the read behind the bar brings it.
fn bar_reads(c: &mut ChatScene, live: Option<Live>) {
    let channels = ["c1".to_string()];
    let reads = c.reads("me", "s", &channels, false);
    let target = Target::Activities(VOICE.into());
    let read = reads.into_iter().find(|r| r.target == target).unwrap();
    c.refresh_sent(c.pending_changes, false);
    c.refreshed(&channels, read, Ok(Page::Activities(library(live))));
}

#[test]
fn a_call_offers_its_live_activity_in_one_press() {
    let mut c = in_call(1280);
    // The call's list is read once it connects, and again on a change.
    assert!(c.live_activity().is_none());
    bar_reads(&mut c, Some(live(QUIZ, &["a", "b"], "a")));
    assert!(!c.pending_changes.activity);
    let now = c.live_activity().unwrap();
    assert_eq!((now.name, now.inside, now.seats), ("Orbita", 2, Some(3)));
    assert!(!now.full && !now.joining);
    c.join_live_activity();
    assert_eq!(launched(&mut c), Some((VOICE.into(), QUIZ.into())));
    assert!(c.live_activity().unwrap().joining);
    // A press while on the way in asks nothing more.
    c.join_live_activity();
    assert!(launched(&mut c).is_none());
    // A refusal is said by the bar for a moment, and the list read again.
    let refused = View::Refused(VOICE.into(), QUIZ.into(), FULL);
    deliver(&mut c, refused);
    assert_eq!(
        c.live_activity_error(),
        Some(language::worker_message(FULL))
    );
    assert!(c.activity.notice.is_none() && !c.live_activity().unwrap().joining);
    bar_reads(&mut c, Some(live(QUIZ, &["a", "b", "d"], "a")));
    assert!(c.live_activity().unwrap().full);
    c.join_live_activity();
    assert!(launched(&mut c).is_none());
    c.tick(100);
    c.tick(100 + NOTICE_MS);
    assert!(c.live_activity_error().is_none());
    // Inside there is nothing to join, and coming out asks again.
    let (handle, _rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(VOICE.into(), handle, playing()));
    assert!(c.live_activity().is_none() && c.activity_watch().is_none());
    c.pending_changes = Changes::default();
    c.leave_activity();
    c.sync_body();
    bar_reads(&mut c, None);
    assert!(c.live_activity().is_none());
    // An answer that another open channel lost is asked for again.
    let mut c = in_call(1280);
    c.pending_changes = Changes::default();
    c.active = 1;
    c.sync_body();
    assert!(c.pending_changes.activity);
}

/// The bar's way to the list becomes the way in while something runs: its
/// mark and a word, the mark alone in a narrow room.
#[test]
fn the_call_bar_leads_into_its_activity() {
    use crate::shell::Control::Tune;
    let slot = |c: &ChatScene| {
        let all = c.media_buttons();
        all.into_iter().find(|b| b.0 == Tune(26, true)).unwrap().1
    };
    for w in [1700, 1280, 900, 420] {
        let mut c = in_call(w);
        bar_reads(&mut c, None);
        assert!(slot(&c).width == 44 && named(&c, "Aktywności"), "{w}");
        let mut c = in_call(w);
        bar_reads(&mut c, Some(live(QUIZ, &["a", "b"], "a")));
        let at = slot(&c);
        let narrow = c.stage_rect().width <= 560;
        assert_eq!(at.width == 44, narrow, "{w}");
        let all = c.media_buttons();
        let over = all.iter().filter(|b| b.1.intersection(at).is_some());
        assert_eq!(over.count(), 1, "{w}: nothing under or over it");
        assert!(named(&c, "Dołącz do Orbita"), "{w}");
        shot(&c, &format!("bar-join-{w}"));
        click(&mut c, at);
        assert_eq!(launched(&mut c), Some((VOICE.into(), QUIZ.into())), "{w}");
        assert!(named(&c, "Dołączanie…") && !c.activity.picking(), "{w}");
        // A refusal stands over the slot and is read at once.
        let refused = View::Refused(VOICE.into(), QUIZ.into(), FULL);
        deliver(&mut c, refused);
        assert!(named(&c, language::worker_message(FULL)), "{w}");
        shot(&c, &format!("bar-refused-{w}"));
        // Without a seat it says so and leads nowhere.
        bar_reads(&mut c, Some(live(QUIZ, &["a", "b", "d"], "a")));
        assert!(named(&c, "Komplet, 3 z 3. Spróbuj, gdy ktoś wyjdzie."));
        let at = slot(&c);
        click(&mut c, at);
        assert!(launched(&mut c).is_none() && !c.activity.picking(), "{w}");
        shot(&c, &format!("bar-full-{w}"));
    }
}

/// The stage makes room for the line that its activity ended, and has the
/// room back when the line goes.
#[test]
fn the_call_stage_says_that_its_activity_ended() {
    for w in [1280, 420] {
        let mut c = in_call(w);
        let port = |c: &ChatScene| c.stage_port(c.voice.as_ref().unwrap());
        let before = port(&c);
        let (handle, _rx) = Handle::fixture("room-1", QUIZ, "Orbita");
        deliver(&mut c, View::Playing(VOICE.into(), handle, playing()));
        deliver(&mut c, View::Closed("room-1".into(), FINISHED));
        let after = port(&c);
        assert!(after.y >= before.y + 12 + 36, "{w}");
        let end = |r: Rect| r.y + r.height as i32;
        assert_eq!(end(after), end(before), "{w}: the bar stays");
        let words = "Aktywność Orbita się zakończyła.";
        assert!(named(&c, words), "{w}");
        shot(&c, &format!("stage-ended-{w}"));
        c.tick(100);
        c.tick(100 + NOTICE_MS);
        assert!(port(&c) == before && !named(&c, words), "{w}");
    }
}

#[test]
fn a_channel_activity_is_joined_through_its_call() {
    // The call's `run`-th change of channel connects.
    let connected = |c: &mut ChatScene, run: u64| {
        c.voice_update(stellarr_client::voice::Update::Connected(run));
        c.sync_body();
    };
    let outside = || {
        let mut c = scene(1280);
        c.voice = Some(stellarr_client::voice::fixture());
        c
    };
    // The call first; the activity follows once it connects and is known.
    let mut c = outside();
    c.join_channel_activity(VOICE);
    assert_eq!(c.voice.as_ref().unwrap().current, Some(0));
    assert!(launched(&mut c).is_none());
    connected(&mut c, 1);
    assert!(launched(&mut c).is_none());
    bar_reads(&mut c, Some(live(QUIZ, &["a", "b"], "a")));
    assert_eq!(launched(&mut c), Some((VOICE.into(), QUIZ.into())));
    // Already in the call it goes at once, once however often it is pressed.
    let mut c = in_call(1280);
    bar_reads(&mut c, Some(live(QUIZ, &["a", "b"], "a")));
    c.join_channel_activity(VOICE);
    assert_eq!(launched(&mut c), Some((VOICE.into(), QUIZ.into())));
    c.join_channel_activity(VOICE);
    assert!(launched(&mut c).is_none());
    // Leaving the call on the way gives the activity up too.
    let mut c = outside();
    c.join_channel_activity(VOICE);
    c.voice.as_mut().unwrap().select(None);
    c.sync_body();
    c.activate(Control::Voice(0));
    connected(&mut c, 3);
    bar_reads(&mut c, Some(live(QUIZ, &["a", "b"], "a")));
    assert!(launched(&mut c).is_none() && c.live_activity_error().is_none());
    // It stopped meanwhile: the call's bar says so.
    let mut c = outside();
    c.join_channel_activity(VOICE);
    connected(&mut c, 1);
    bar_reads(&mut c, None);
    assert!(launched(&mut c).is_none());
    assert_eq!(c.live_activity_error(), Some(web!("activities.error.seat")));
}

#[test]
fn a_page_keeps_its_shape_in_any_box() {
    let page = |w, h| {
        let r = page_rect(Rect::new(10, 20, w, h));
        (r.x - 10, r.y - 20, r.width, r.height)
    };
    // No taller than 16:10, no wider than 16:9, free between the two.
    assert_eq!(page(1600, 1200), (0, 100, 1600, 1000));
    assert_eq!(page(2000, 900), (200, 0, 1600, 900));
    assert_eq!(page(1600, 950), (0, 0, 1600, 950));
    // An upright box up to 550 px is the page's own; a wider one is not.
    assert_eq!(page(500, 800), (0, 0, 500, 800));
    assert_eq!(page(560, 800), (0, 225, 560, 350));
    assert_eq!(page(500, 400), (0, 44, 500, 312));
    assert_eq!(page(0, 0), (0, 0, 0, 0));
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
    let s = c.one().unwrap();
    let parts = c.session_parts().unwrap();
    assert_eq!(s.body.stops(parts.page()).len(), 1);
    shot(&c, "room-finished-680");
    c.event(Event::Tab { reverse: false }, 0);
    c.event(Event::Key(Key::Enter), 0);
    assert!(matches!(rx.try_recv(), Ok(Input::Quiz(Move::Restart(9)))));
}

#[test]
fn covers_and_icons_come_with_the_list() {
    let mut c = scene(1280);
    c.open_activities(PERSONAL.into(), String::new());
    c.take_action();
    let art = |install: &str, kind: &str| {
        format!(
            "/api/activities/personal/art/{install}/{}/{kind}",
            "c".repeat(64)
        )
    };
    let mut lib = library(None);
    lib.activities[0].artwork.cover = Some(art(QUIZ, "cover"));
    lib.activities[0].artwork.icon = Some(art(QUIZ, "icon"));
    // Only an icon: the card crops it to its picture.
    lib.activities[1].artwork.icon = Some(art(BOARD, "icon"));
    deliver(&mut c, View::Catalogue(PERSONAL.into(), lib));
    let pixel = |c: &ChatScene, (x, y): (i32, i32)| {
        let mut s = Surface::new(c.geometry.w, c.geometry.h);
        c.draw(&mut s);
        let i = ((y as u32 * c.geometry.w + x as u32) * 4) as usize;
        [s.pixels()[i], s.pixels()[i + 1], s.pixels()[i + 2]]
    };
    let solid = |w: u32, h: u32, [r, g, b]: [u8; 3]| -> Vec<u8> {
        (0..w * h).flat_map(|_| [r, g, b, 255]).collect()
    };
    let (red, green, blue) = ([200, 30, 40], [30, 200, 40], [40, 40, 220]);
    let card = |i| picker_target(&c, picker::Target::Card(i)).unwrap();
    let (quiz, board) = (card(0), card(1));
    let picture = |r: Rect| {
        (
            r.x + r.width as i32 / 2,
            r.y + (r.width * 9 / 16) as i32 / 2,
        )
    };
    let mark = |r: Rect| (r.x + 30, r.y + (r.width * 9 / 16) as i32 + 30);
    // The initials on the tone until the pictures arrive.
    assert_ne!(pixel(&c, picture(quiz)), red);
    c.image(art(QUIZ, "cover"), 384, 216, solid(384, 216, red));
    c.image(art(QUIZ, "icon"), 192, 192, solid(192, 192, green));
    c.image(art(BOARD, "icon"), 192, 192, solid(192, 192, blue));
    assert_eq!(pixel(&c, picture(quiz)), red);
    assert_eq!(pixel(&c, mark(quiz)), green);
    // The board does not run here: its picture is dimmed with its card.
    let [r, g, b] = pixel(&c, picture(board));
    assert!(b < blue[2] && b > 4 * r.max(g), "{:?}", [r, g, b]);
    // The card's corners stay round over its picture.
    assert_ne!(pixel(&c, (quiz.x, quiz.y)), red);
    shot(&c, "art-1280");
    // The window's mark is the same icon.
    let (handle, _rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
    let frame = c.session_parts().unwrap().frame;
    assert_eq!(pixel(&c, (frame.x + 21, frame.y + 20)), green);
}

#[test]
fn the_host_swaps_the_activity_after_a_question() {
    const KOMETA: &str = "8e9f0a1b-2c3d-4e5f-9a0b-1c2d3e4f5a6b";
    let mut c = in_call(1280);
    let (handle, mut rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    let hosting = state(
        Presence {
            host: true,
            others: true,
            roster: vec![("me".into(), "Ja".into()), ("iga".into(), "Iga".into())],
            ..people()
        },
        board(),
    );
    deliver(&mut c, View::Playing(VOICE.into(), handle, hosting));
    let mut lib = library(Some(live(QUIZ, &["me", "iga"], "me")));
    lib.activities.insert(
        1,
        entry(
            KOMETA,
            "Kometa",
            "[native:quiz-v1] Pytania o komety.",
            &["quiz"],
            true,
        ),
    );
    let change = |c: &mut ChatScene| {
        let more = session_target(c, window::Target::More).unwrap();
        click(c, more);
        shot(c, "stage-voice-change-menu-1280");
        let change = session_target(c, window::Target::Change).unwrap();
        click(c, change);
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(_, Op::Activity(Request::List(p)))) if p == VOICE
        ));
        deliver(c, View::Catalogue(VOICE.into(), lib.clone()));
    };
    change(&mut c);
    let p = c.activity.picker.as_deref().unwrap();
    assert!(p.change);
    // The row on top names who is inside; no card offers Solo meanwhile.
    assert_eq!(c.others_inside(p), ["Iga"]);
    assert!(picker_target(&c, picker::Target::Solo(0)).is_none());
    assert!(picker_target(&c, picker::Target::Show).is_some());
    shot(&c, "change-1280");
    // The running one only goes back to it.
    let orbita = picker_target(&c, picker::Target::Card(0)).unwrap();
    click(&mut c, orbita);
    assert!(c.activity.picker.is_none());
    assert!(c.take_action().is_none());
    change(&mut c);
    // Another asks first, and Cancel keeps everything as it was.
    let kometa = picker_target(&c, picker::Target::Card(1)).unwrap();
    click(&mut c, kometa);
    let (words, _) = c.swap_asked().unwrap();
    assert!(words.title.contains("Orbita") && words.detail.contains("Kometa"));
    assert!(words.about.unwrap().line.contains("Iga"));
    shot(&c, "swap-1280");
    let card = c.activity_question_card().unwrap();
    click(&mut c, card.no);
    assert!(c.activity_question_card().is_none());
    assert!(c.take_action().is_none());
    let swap = |c: &mut ChatScene| {
        click(c, kometa);
        let card = c.activity_question_card().unwrap();
        click(c, card.yes.unwrap());
        assert!(matches!(
            c.take_action(),
            Some(Action::Chat(_, Op::Activity(Request::Replace(p, e))))
                if p == VOICE && e.install == KOMETA
        ));
    };
    swap(&mut c);
    // Refused: the card says why and the running room stays as it was.
    let refusal = "Zmienić aktywność może tylko osoba, która prowadzi.";
    deliver(&mut c, View::Refused(VOICE.into(), KOMETA.into(), refusal));
    let p = c.activity.picker.as_deref().unwrap();
    assert_eq!(p.refused, [(KOMETA.to_string(), refusal)]);
    assert!(c.activity.replacing.is_none());
    assert!(c.one().is_some());
    swap(&mut c);
    // The new room takes the old one's place; the old one ends silently.
    let (next, _next_rx) = Handle::fixture("room-2", KOMETA, "Kometa");
    deliver(&mut c, View::Playing(VOICE.into(), next, playing()));
    assert!(matches!(rx.try_recv(), Ok(Input::Leave)));
    deliver(&mut c, View::Closed("room-1".into(), STOPPED));
    assert!(c.activity.notice.is_none());
    assert!(c.activity.picker.is_none());
    assert_eq!(c.one().unwrap().handle.title, "Kometa");
    // The old room may close before the new one opens: still no word.
    let (handle, _rx) = Handle::fixture("room-3", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(VOICE.into(), handle, playing()));
    c.activity.replacing = Some("room-3".into());
    deliver(&mut c, View::Closed("room-3".into(), STOPPED));
    assert!(c.one().is_none());
    assert!(c.activity.notice.is_none());
}

#[test]
fn surfaces_over_the_activity_take_the_input_first() {
    let mut c = scene(1280);
    let (handle, mut rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
    enlarge(&mut c);
    assert_eq!(c.activity_mode(), Some(Mode::Room));
    let choice = choice(&c, 1);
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
    c.event(Event::Text("2".into()), 0);
    assert!(matches!(rx.try_recv(), Ok(Input::Quiz(Move::Answer(3, 1)))));
    // A call that opens its view takes the room, and the keyboard with it.
    c.voice = Some(stellarr_client::voice::fixture());
    c.join_voice(0);
    assert_eq!(c.activity_mode(), Some(Mode::Window));
    c.event(Event::Text("2".into()), 0);
    assert!(rx.try_recv().is_err());
}

#[test]
fn an_enlarged_activity_takes_the_column_beside_the_room() {
    for w in [1280, 1000] {
        let mut c = scene(w);
        let (handle, mut rx) = Handle::fixture("room-1", QUIZ, "Orbita");
        deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
        c.open_channel_panel(1);
        assert!(c.panel.open);
        // The window stays over a docked panel, and a panel that is a
        // drawer slides over the window.
        assert_eq!(c.activity_covered(Mode::Window), w == 1000);
        // Enlarged it fills the window up to its right edge: the people and
        // the panel are out of sight, and it takes their input.
        enlarge(&mut c);
        assert_eq!(c.activity_mode(), Some(Mode::Room));
        let frame = c.session_parts().unwrap().frame;
        assert_eq!(frame.x + frame.width as i32, w as i32);
        assert!(!c.activity_covered(Mode::Room));
        let pick = choice(&c, 1);
        click(&mut c, pick);
        c.event(Event::Text("2".into()), 0);
        assert!(rx.try_recv().is_ok());
    }
}

/// Your own activity, started on this side and in this window.
fn own(w: u32) -> ChatScene {
    let mut c = scene(w);
    let (handle, _) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
    c
}

#[test]
fn another_place_takes_the_room_back_from_an_enlarged_activity() {
    let mode = |c: &ChatScene| c.one().unwrap().mode;
    // Channels, the messages side and the call's view take the room back,
    // even the channel that is open already.
    let away: [fn(&mut ChatScene); 4] = [
        |c| c.activate(Control::Channel(0)),
        |c| c.activate(Control::Channel(1)),
        |c| c.social.open = true,
        |c| {
            c.voice = Some(stellarr_client::voice::fixture());
            c.activate(Control::Voice(0));
            c.voice_update(stellarr_client::voice::Update::Connected(1));
            c.media_action(Control::Media);
        },
    ];
    for go in away {
        // It had a window, so it goes back into it.
        let mut c = own(1280);
        let maximize = session_target(&c, window::Target::Maximize).unwrap();
        click(&mut c, maximize);
        assert_eq!(c.activity_mode(), Some(Mode::Room));
        go(&mut c);
        c.sync_body();
        assert_eq!(c.activity_mode(), Some(Mode::Window));
        // The window floats over whatever is open and stays there.
        c.sync_body();
        assert_eq!(c.activity_mode(), Some(Mode::Window));
        // Where windows do not fit there is none to go back to.
        let mut c = own(680);
        assert_eq!(c.activity_mode(), Some(Mode::Room));
        go(&mut c);
        c.sync_body();
        assert_eq!(mode(&c), Mode::Hidden);
    }
}

#[test]
fn the_title_bar_carries_the_window_and_two_presses_enlarge_it() {
    use window::Target as T;
    let mut c = own(1280);
    // The web's bar: the title, the activity's tools, the window's buttons.
    let parts = c.session_parts().unwrap();
    let bar: Vec<_> = parts
        .targets
        .iter()
        .filter(|(t, _)| *t != T::Size)
        .collect();
    let order: Vec<_> = bar.iter().map(|(t, _)| *t).collect();
    let row = [
        T::Grab,
        T::Sound,
        T::Settings,
        T::Full,
        T::Minimize,
        T::Maximize,
        T::Close,
    ];
    assert_eq!(order, row);
    for pair in bar.windows(2) {
        let (a, b) = (pair[0].1, pair[1].1);
        assert!(a.x + (a.width as i32) < b.x, "{pair:?}");
    }
    // The page stands off the bar and the sides, on the window's foot.
    let (f, space) = (parts.frame, parts.content);
    assert_eq!((space.x - f.x, space.y - f.y), (16, 52));
    assert_eq!(space.y + space.height as i32, f.y + f.height as i32);
    let grab = session_target(&c, T::Grab).unwrap();
    let (x, y) = (grab.x + 60, grab.y + 10);
    let press = |c: &mut ChatScene, x: i32, now: u64| {
        c.event(Event::Move(x, y), now);
        assert_eq!(c.activity_cursor(), Some(Cursor::Grab));
        c.event(Event::Down, now);
        assert_eq!(c.activity_cursor(), Some(Cursor::Grabbing));
        c.event(Event::Up, now);
    };
    // Presses apart in time or in place only pick it up.
    press(&mut c, x, 1000);
    press(&mut c, x, 2000);
    press(&mut c, x + 40, 2100);
    assert_eq!(c.activity_mode(), Some(Mode::Window));
    press(&mut c, x + 40, 2300);
    assert_eq!(c.activity_mode(), Some(Mode::Room));
}

#[test]
fn a_window_that_no_longer_fits_moves_into_the_room_for_good() {
    let mut c = own(1280);
    assert_eq!(c.activity_mode(), Some(Mode::Window));
    c.resize(700, 760);
    c.sync_body();
    assert_eq!(c.activity_mode(), Some(Mode::Room));
    c.resize(1280, 760);
    c.sync_body();
    assert_eq!(c.activity_mode(), Some(Mode::Room));
}

#[test]
fn a_window_moved_in_by_its_column_stays_until_it_opens_again() {
    use window::Target as T;
    let mut c = own(1280);
    let first = c.session_parts().unwrap().frame;
    let resize = |c: &mut ChatScene, w: u32| {
        c.resize(w, 760);
        c.sync_body();
        c.session_parts().unwrap().frame
    };
    let moved_in = resize(&mut c, 900);
    assert!(moved_in.width < first.width);
    assert_eq!(resize(&mut c, 1280), moved_in);
    // Only a hand's move is remembered, so it opens where it was before.
    for (away, back) in [(T::Minimize, T::Show), (T::Maximize, T::Restore)] {
        resize(&mut c, 900);
        resize(&mut c, 1280);
        c.session_fire(away);
        c.session_fire(back);
        assert_eq!(c.session_parts().unwrap().frame, first, "{away:?}");
    }
}

#[test]
fn your_window_stays_on_the_messages_side() {
    let mut c = own(1280);
    c.social.open = true;
    c.sync_body();
    assert_eq!(c.activity_mode(), Some(Mode::Window));
    // It stands in the room between the rail and the profile.
    let (from, to) = c.room_span();
    let frame = c.session_parts().unwrap().frame;
    assert!(frame.x >= from + 8 && frame.x + frame.width as i32 <= to - 8);
    shot(&c, "window-messages-1280");
    let tree = read(&c);
    assert!(
        tree.items
            .iter()
            .any(|i| i.node.label() == Some("Zamknij Orbita"))
    );
    // Its buttons work there, and enlarged it fills the room beside the
    // rail.
    let maximize = session_target(&c, window::Target::Maximize).unwrap();
    click(&mut c, maximize);
    assert_eq!(c.activity_mode(), Some(Mode::Room));
    let frame = c.session_parts().unwrap().frame;
    assert_eq!((frame.x, frame.width), (from, 1280 - from as u32));
    shot(&c, "room-messages-1280");
    // Back on the servers' side the window comes with you.
    c.social.open = false;
    c.sync_body();
    assert_eq!(c.activity_mode(), Some(Mode::Window));
}

#[test]
fn an_enlarged_activity_has_the_calls_room_until_its_row_leads_back() {
    // A call's room on the server side, and a private call's conversation.
    let calls: [fn(u32) -> ChatScene; 2] = [in_call, |w| crate::social::in_call(w, 760)];
    let row = |c: &ChatScene| match c.social.open {
        true => crate::social::call_row(c),
        false => {
            let list = c.controls();
            let r = list
                .iter()
                .find(|(k, _)| *k == Control::Voice(0))
                .unwrap()
                .1;
            // Its people sit below the name.
            Rect::new(r.x, r.y, r.width, 28)
        }
    };
    for (call, w) in calls.into_iter().flat_map(|c| [(c, 1280), (c, 680)]) {
        let mut c = call(w);
        assert!(c.stage_shown());
        let line = c.dock_height();
        let (handle, mut rx) = Handle::fixture("room-1", QUIZ, "Orbita");
        deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
        if w == 1280 {
            // The window lies over the call.
            assert_eq!(c.activity_mode(), Some(Mode::Window));
            assert!(c.stage_shown());
            let maximize = session_target(&c, window::Target::Maximize).unwrap();
            click(&mut c, maximize);
            // Out of its room the call has its whole dock.
            assert!(c.dock_height() > line);
        }
        assert_eq!(c.activity_mode(), Some(Mode::Room));
        assert!(!c.stage_shown() && c.voice.as_ref().unwrap().current.is_some());
        let pick = choice(&c, 1);
        click(&mut c, pick);
        assert!(matches!(rx.try_recv(), Ok(Input::Quiz(_))));
        // Nothing that goes on in the call takes the room from it.
        c.voice_update(stellarr_client::voice::Update::Connected(1));
        c.sync_body();
        assert_eq!(c.activity_mode(), Some(Mode::Room));
        // The call's row in the rail leads back, over and over and while the
        // messages side still waits for an answer. The dock's line does it
        // too, once a screen is shared from the call.
        for by_row in [true, true, false] {
            if by_row {
                if w == 680 {
                    let rail = session_target(&c, window::Target::Rail).unwrap();
                    click(&mut c, rail);
                }
                let row = row(&c);
                click(&mut c, row);
            } else {
                let screen = Some(stellarr_client::voice::Source::Screen);
                c.voice.as_mut().unwrap().capture(screen);
                c.activate(Control::Call(crate::shell::Call::Status));
            }
            c.sync_body();
            assert!(c.stage_shown(), "{w} px, by its row: {by_row}");
            let behind = if w == 1280 {
                Mode::Window
            } else {
                Mode::Hidden
            };
            assert_eq!(c.one().map(|s| s.mode), Some(behind));
            let back = if w == 1280 {
                window::Target::Maximize
            } else {
                window::Target::Show
            };
            c.session_fire(back);
            c.sync_body();
            assert!(!c.stage_shown() && c.activity_mode() == Some(Mode::Room));
        }
        // Without the activity the room is the call's or the channel's.
        c.leave_activity();
        c.sync_body();
        assert_eq!(c.stage_shown(), c.social.open);
    }
}

/// What is under your window neither lights up nor says what it does.
#[test]
fn the_stage_does_not_answer_under_your_window() {
    let mut c = in_call(1280);
    let (handle, _rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
    assert!(c.stage_shown() && c.activity_mode() == Some(Mode::Window));
    let frame = c.session_parts().unwrap().frame;
    let mut counts = [0; 2];
    for (_, r, _) in c.media_buttons() {
        let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
        let under = frame.contains(x, y);
        c.event(Event::Move(x, y), 0);
        assert_eq!(c.stage_hit().is_none(), under, "{r:?}");
        counts[usize::from(under)] += 1;
    }
    assert!(counts.iter().all(|n| *n > 0), "{counts:?}");
}

#[test]
fn the_window_starts_where_it_was_left_after_a_restart() {
    let dir = std::env::temp_dir().join(format!(
        "stellarr-frame-{}",
        stellarr_client::new_message_id()
    ));
    let file = dir.join("activity-dock-v1.json");
    let start = || {
        let mut c = scene(1280);
        c.activity_dock(Some(file.clone()));
        let (handle, _) = Handle::fixture("room-1", QUIZ, "Orbita");
        deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
        c
    };
    let mut c = start();
    let first = c.session_parts().unwrap().frame;
    let grab = session_target(&c, window::Target::Grab).unwrap();
    let (x, y) = (grab.x + 20, grab.y + 10);
    c.event(Event::Move(x, y), 0);
    c.event(Event::Down, 0);
    c.event(Event::Move(x + 30, y + 12), 0);
    c.event(Event::Up, 0);
    let left = c.session_parts().unwrap().frame;
    assert_ne!(left, first);
    drop(c);
    assert_eq!(start().session_parts().unwrap().frame, left);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_drawer_over_a_room_activity_is_read() {
    let mut c = scene(680);
    let (handle, _rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
    assert_eq!(c.activity_mode(), Some(Mode::Room));
    let gear = web!("common.openSettings");
    assert!(!named(&c, gear));
    // The drawer lies over the activity, so its rows and the account row
    // are read, though they stand in the room's column.
    c.activate(Control::Menu);
    assert!(c.shell.drawer && named(&c, gear));
}

#[test]
fn surfaces_cover_only_a_room_activity_they_reach_into() {
    // A surface takes the activity's input only where it is drawn over it.
    // The formatting bar sits inside the composer, under a room activity;
    // the pickers, the suggestions and a person's card are drawn over a
    // room activity and under the window.
    #[derive(Clone, Copy, Debug)]
    enum Over {
        Format,
        Emoji,
        Gifs,
        Suggestions,
        ReaderEmoji,
        Card,
        Status,
        StatusEmoji,
    }
    let cases = [
        (Over::Format, Mode::Room, false),
        (Over::Format, Mode::Window, false),
        (Over::Emoji, Mode::Room, true),
        (Over::Emoji, Mode::Window, false),
        (Over::Gifs, Mode::Room, true),
        (Over::Gifs, Mode::Window, false),
        (Over::Suggestions, Mode::Room, true),
        (Over::Suggestions, Mode::Window, false),
        // The docked thread reader keeps its picker in its own column.
        (Over::ReaderEmoji, Mode::Window, false),
        (Over::Card, Mode::Room, true),
        (Over::Card, Mode::Window, false),
        // The account's panel keeps to the rail; its emoji grid does not.
        (Over::Status, Mode::Room, false),
        (Over::StatusEmoji, Mode::Room, true),
        (Over::StatusEmoji, Mode::Window, false),
    ];
    for (over, mode, covers) in cases {
        let mut c = scene(1280);
        c.open_activities(PERSONAL.into(), String::new());
        c.take_action();
        let (handle, mut rx) = Handle::fixture("room-1", QUIZ, "Orbita");
        deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
        if mode == Mode::Room {
            enlarge(&mut c);
        }
        assert_eq!(c.activity_mode(), Some(mode), "{over:?}");
        match over {
            Over::Format => c.shell.format = true,
            Over::Emoji => c.activate(Control::Emoji),
            Over::Status => c.toggle_account(),
            Over::StatusEmoji => {
                c.toggle_account();
                c.open_account_grid();
            }
            Over::Gifs => c.fixture_gifs(vec![0; 280 * 168 * 4]),
            Over::Suggestions => {
                c.one_mut().unwrap().focused = false;
                c.focus.focused = Some(Control::Input);
                c.event(Event::Text("/ban".into()), 0);
                c.composer_permissions(vec!["manageBans".into()]);
                c.event(Event::Key(Key::Backspace), 0);
                assert!(c.suggesting());
            }
            Over::ReaderEmoji => {
                c.open_read_thread(0, "0", false);
                assert!(c.panel.docked(c.geometry.w));
                c.activate(Control::Emoji);
            }
            // Opened from beside the answer, so it lies over the activity.
            Over::Card => {
                let at = choice(&c, 1);
                c.members(vec![("u-iga".into(), "Iga".into(), true)]);
                c.show_profile(0, Rect::new(at.x, at.y, 8, 8));
                let card = c.card_rect().unwrap();
                assert!(
                    card.intersection(c.session_parts().unwrap().page())
                        .is_some()
                );
            }
        }
        assert_eq!(c.activity_covered(mode), covers, "{over:?} {mode:?}");
        let pick = choice(&c, 1);
        click(&mut c, pick);
        let answered = matches!(rx.try_recv(), Ok(Input::Quiz(Move::Answer(_, 1))));
        assert_eq!(answered, !covers, "{over:?} {mode:?}");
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
    assert_eq!(listed(&["A".into(), "B".into()]), "A i B");
    assert_eq!(picker::players(Some(2), Some(2)), "2 gracze");
    assert_eq!(picker::players(None, Some(5)), "Do 5 graczy");
}

/// What the app told a stand-in body, in order, and whether the body keeps
/// full screen's bottom edge.
#[derive(Clone, Default)]
struct Log(
    std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    std::sync::Arc<std::sync::atomic::AtomicBool>,
);
impl Log {
    fn push(&self, line: String) {
        self.0.lock().unwrap().push(line)
    }
    fn hold(&self, hold: bool) {
        self.1.store(hold, std::sync::atomic::Ordering::Relaxed)
    }
    fn has(&self, line: &str) -> bool {
        self.0.lock().unwrap().iter().any(|l| l == line)
    }
    fn last(&self, prefix: &str) -> Option<String> {
        let lines = self.0.lock().unwrap();
        lines.iter().rev().find(|l| l.starts_with(prefix)).cloned()
    }
}
/// A body with no quiz in it: a number of stops, and a load it may not finish.
struct Probe {
    log: Log,
    stops: usize,
    focus: Option<usize>,
    ready: bool,
}
impl Body for Probe {
    fn speaks(&self) -> bool {
        false
    }
    fn update(&mut self, _: Content) {
        self.log.push("update".into())
    }
    fn presence(&mut self, p: &Presence) {
        self.log
            .push(format!("presence host={} offline={}", p.host, p.offline))
    }
    fn resize(&mut self, area: Rect, scale: f32) {
        self.log
            .push(format!("resize {}x{} @{scale}", area.width, area.height))
    }
    fn shown(&mut self, shown: bool) {
        self.log.push(format!("shown {shown}"))
    }
    fn volume(&mut self, level: f32) {
        self.log.push(format!("volume {level}"))
    }
    fn ready(&self) -> bool {
        self.ready
    }
    fn reload(&mut self) {
        self.log.push("reload".into())
    }
    fn holds_edge(&self) -> bool {
        self.log.1.load(std::sync::atomic::Ordering::Relaxed)
    }
    fn tab(&mut self, _: Rect, reverse: bool) -> Tab {
        self.focus = match (self.focus, reverse) {
            (None, false) => Some(0),
            (None, true) => self.stops.checked_sub(1),
            (Some(i), false) => (i + 1 < self.stops).then_some(i + 1),
            (Some(i), true) => i.checked_sub(1),
        };
        self.log.push(format!("focus {:?}", self.focus));
        if self.focus.is_some() {
            Tab::Took
        } else {
            Tab::Left
        }
    }
    fn blur(&mut self) {
        self.focus = None
    }
    fn focused(&self) -> bool {
        self.focus.is_some()
    }
    fn input(&mut self, _: Rect, event: &Event, _: Option<(i32, i32)>, _: &Handle) -> bool {
        self.log.push(format!("input {event:?}"));
        matches!(event, Event::Text(_) | Event::Key(_))
    }
    fn cursor(&self, _: Rect, _: (i32, i32)) -> Cursor {
        Cursor::Default
    }
    fn stops(&self, area: Rect) -> Vec<(Rect, String)> {
        (0..self.stops)
            .map(|i| {
                let r = Rect::new(area.x + 20, area.y + 80 + i as i32 * 40, 120, 32);
                (r, format!("stop {i}"))
            })
            .collect()
    }
    fn paint(&self, s: &mut Surface, area: Rect, _: Option<(i32, i32)>, _: bool) {
        for (r, _) in self.stops(area) {
            s.rounded(r, 8, rgb(40, 90, 70))
        }
    }
}
/// Puts a stand-in body into the running session, as if it had launched so.
fn install(c: &mut ChatScene, stops: usize, ready: bool) -> Log {
    let log = Log::default();
    let s = c.one_mut().unwrap();
    s.body = Box::new(Probe {
        log: log.clone(),
        stops,
        focus: None,
        ready,
    });
    s.placed = None;
    c.sync_body();
    log
}

#[test]
fn a_body_hears_its_box_its_visibility_its_sound_and_the_host() {
    let mut c = scene(1280);
    let (handle, mut rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
    let maximize = session_target(&c, window::Target::Maximize).unwrap();
    click(&mut c, maximize);
    assert_eq!(c.activity_mode(), Some(Mode::Room));
    let log = install(&mut c, 2, true);
    let content = c.session_parts().unwrap().page();
    let size = |scale: &str| format!("resize {}x{} @{scale}", content.width, content.height);
    assert!(log.has(&size("1")) && log.has("shown true"));
    c.rescale(2.0);
    assert!(log.has(&size("2")));
    // Hidden, it keeps running and keeps its sound, as on the web.
    let restore = session_target(&c, window::Target::Restore).unwrap();
    click(&mut c, restore);
    assert_eq!(c.activity_mode(), Some(Mode::Window));
    let hide = session_target(&c, window::Target::Minimize).unwrap();
    click(&mut c, hide);
    assert_eq!(log.last("shown"), Some("shown false".into()));
    assert!(log.last("volume").is_none());
    let row = rail_control(&c, Control::RailActivity).unwrap();
    click(&mut c, row);
    assert_eq!(log.last("shown"), Some("shown true".into()));
    let maximize = session_target(&c, window::Target::Maximize).unwrap();
    click(&mut c, maximize);
    // The bar mutes it; the settings set its level and unmute it.
    let sound = session_target(&c, window::Target::Sound).unwrap();
    click(&mut c, sound);
    assert_eq!(log.last("volume"), Some("volume 0".into()));
    let settings = session_target(&c, window::Target::Settings).unwrap();
    click(&mut c, settings);
    let slider = session_target(&c, window::Target::Volume).unwrap();
    shot(&c, "settings-1280");
    click(
        &mut c,
        Rect::new(slider.x + slider.width as i32 / 2 - 1, slider.y, 2, 20),
    );
    assert_eq!(log.last("volume"), Some("volume 0.5".into()));
    c.event(Event::Key(Key::Right), 0);
    assert_eq!(log.last("volume"), Some("volume 0.51".into()));
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.one().unwrap().settings);
    // A new host is pushed in.
    let hosting = Presence {
        host: true,
        ..people()
    };
    deliver(
        &mut c,
        View::Update("room-1".into(), state(hosting, board())),
    );
    assert!(log.has("presence host=true offline=false"));
    // Tab goes in at the first stop, through the body, and out to the bar;
    // going back enters at the last stop.
    let s = c.one_mut().unwrap();
    s.focus = None;
    s.focused = true;
    c.event(Event::Tab { reverse: false }, 0);
    c.event(Event::Tab { reverse: false }, 0);
    assert_eq!(log.last("focus"), Some("focus Some(1)".into()));
    c.event(Event::Text("x".into()), 0);
    assert!(log.has("input Text(\"x\")"));
    c.event(Event::Tab { reverse: false }, 0);
    let s = c.one().unwrap();
    assert!(s.focus.is_some_and(|f| f != window::Target::Body));
    c.event(Event::Tab { reverse: true }, 0);
    assert_eq!(log.last("focus"), Some("focus Some(1)".into()));
    assert_eq!(c.one().unwrap().focus, Some(window::Target::Body));
    // Esc is the app's: it leaves full screen and never reaches the body.
    let full = session_target(&c, window::Target::Full).unwrap();
    click(&mut c, full);
    c.event(Event::Key(Key::Escape), 0);
    assert_eq!(c.activity_mode(), Some(Mode::Room));
    assert!(!log.has("input Key(Escape)"));
    assert!(rx.try_recv().is_err());
}

#[test]
fn settings_hold_the_call_volume_the_dock_rule_and_the_voice_settings() {
    use accesskit::Role;
    use window::Target as T;
    let mut c = in_call(1280);
    let (handle, _rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(VOICE.into(), handle, playing()));
    assert_eq!(c.activity_mode(), Some(Mode::Stage));
    let settings = session_target(&c, T::Settings).unwrap();
    click(&mut c, settings);
    // The web client's rows in its order, inside the box and on screen.
    let parts = c.session_parts().unwrap();
    let r = parts.settings.unwrap();
    assert!(
        r.y >= 8 && r.y + r.height as i32 <= c.geometry.h as i32 - 8,
        "{r:?}"
    );
    let rows: Vec<_> = parts
        .targets
        .iter()
        .filter(|(t, _)| {
            matches!(
                t,
                T::Volume | T::Mute | T::CallVolume | T::DockAlways | T::Reload | T::VoiceSettings
            )
        })
        .collect();
    let order: Vec<_> = rows.iter().map(|(t, _)| *t).collect();
    assert_eq!(
        order,
        [
            T::Volume,
            T::Mute,
            T::CallVolume,
            T::DockAlways,
            T::Reload,
            T::VoiceSettings
        ]
    );
    for (t, at) in rows {
        assert_eq!(at.intersection(r), Some(*at), "{t:?}");
    }
    shot(&c, "settings-call-1280");
    // The call's volume is the voice settings' own; the game's stays.
    let track = session_target(&c, T::CallVolume).unwrap();
    click(
        &mut c,
        Rect::new(track.x + track.width as i32 / 2 - 1, track.y, 2, 20),
    );
    assert_eq!(c.voice.as_ref().unwrap().volume(), 50);
    c.event(Event::Key(Key::Right), 0);
    assert_eq!(c.voice.as_ref().unwrap().volume(), 51);
    let s = c.one().unwrap();
    assert!(s.settings && s.volume == 100 && !s.muted);
    let tree = read(&c);
    let call = tree
        .items
        .iter()
        .find(|i| i.node.label() == Some("Głośność rozmowy"));
    let call = call.unwrap();
    assert_eq!(call.node.role(), Role::Slider);
    assert_eq!(call.node.numeric_value(), Some(51.));
    // The dock's rule is a box to tick, and the settings stay open.
    let rule = session_target(&c, T::DockAlways).unwrap();
    click(&mut c, rule);
    assert!(c.activity.dock_always && c.one().unwrap().settings);
    press(&mut c, "Zawsze wysuwaj dok przy krawędzi");
    assert!(!c.activity.dock_always);
    // The voice settings open over the call's room, as from the call's own
    // panels, and the activity runs on under them.
    let voice = session_target(&c, T::VoiceSettings).unwrap();
    click(&mut c, voice);
    assert!(c.appearance.open && !c.one().unwrap().settings);
    assert!(c.call_covered() && !c.activity_slot().unwrap().hidden);
    c.event(Event::Key(Key::Escape), 0);
    c.sync_body();
    assert!(c.stage_panel() && !c.appearance.open && !c.call_covered());
    assert!(!c.activity_slot().unwrap().hidden);
    // Your own window has no call: only the game's sound and the rest.
    let mut c = scene(1280);
    c.voice = Some(stellarr_client::voice::fixture());
    let (handle, _rx) = Handle::fixture("room-2", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
    assert_eq!(c.activity_mode(), Some(Mode::Window));
    let settings = session_target(&c, T::Settings).unwrap();
    click(&mut c, settings);
    assert!(session_target(&c, T::CallVolume).is_none());
    assert!(session_target(&c, T::VoiceSettings).is_none());
    let r = c.session_parts().unwrap().settings.unwrap();
    assert!(r.y + r.height as i32 <= c.geometry.h as i32 - 8, "{r:?}");
    assert!(session_target(&c, T::DockAlways).is_some());
    shot(&c, "settings-window-1280");
}

#[test]
fn the_call_volume_is_kept_when_its_slider_is_let_go() {
    use stellarr_client::voice::fixture_kept;
    let dir = std::env::temp_dir().join(format!(
        "stellarr-voice-{}",
        stellarr_client::new_message_id()
    ));
    let file = dir.join("voice-v1.json");
    let mut c = scene(1280);
    let (mut voice, _saving) = fixture_kept(file.clone());
    // Its rooms, to be in a call there.
    voice.rooms = std::mem::take(&mut stellarr_client::voice::fixture().rooms);
    c.voice = Some(voice);
    c.activate(Control::Voice(0));
    c.voice_update(stellarr_client::voice::Update::Connected(1));
    let (handle, _rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(VOICE.into(), handle, playing()));
    let settings = session_target(&c, window::Target::Settings).unwrap();
    click(&mut c, settings);
    let track = session_target(&c, window::Target::CallVolume).unwrap();
    click(
        &mut c,
        Rect::new(track.x + track.width as i32 / 2 - 1, track.y, 2, 20),
    );
    let kept = || fixture_kept(file.clone()).0;
    assert_eq!(kept().volume(), 50);
    // A step with the keyboard is kept as well.
    c.event(Event::Key(Key::Right), 0);
    assert_eq!(kept().volume(), 51);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn full_screen_leaves_a_held_edge_unless_the_dock_always_comes() {
    use stellarr_client::chat_ops::activities::dock;
    let dir = std::env::temp_dir().join(format!(
        "stellarr-dock-{}",
        stellarr_client::new_message_id()
    ));
    let file = dir.join("activity-dock-v1.json");
    let mut c = scene(1280);
    c.activity_dock(Some(file.clone()));
    assert!(!c.activity.dock_always);
    let (handle, _rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
    let log = install(&mut c, 1, true);
    let bottom = c.geometry.h as i32 - 3;
    let edge = |c: &mut ChatScene| {
        c.event(Event::Move(640, bottom), 0);
        c.one().unwrap().dock
    };
    let dock = |c: &ChatScene| c.one().unwrap().dock;
    // Full screen shows the dock a moment; an activity that holds the edge
    // ends it at once, and the pointer there does not bring it back.
    let full = session_target(&c, window::Target::Full).unwrap();
    click(&mut c, full);
    assert!(dock(&c));
    log.hold(true);
    c.tick(100);
    assert!(!dock(&c));
    assert!(!edge(&mut c));
    c.event(Event::Key(Key::Escape), 0);
    // Entering again with the edge held shows nothing.
    let full = session_target(&c, window::Target::Full).unwrap();
    click(&mut c, full);
    assert!(!dock(&c));
    c.event(Event::Key(Key::Escape), 0);
    assert_eq!(c.activity_mode(), Some(Mode::Window));
    // The player's answer brings the dock over a held edge, and is kept.
    let settings = session_target(&c, window::Target::Settings).unwrap();
    click(&mut c, settings);
    let rule = session_target(&c, window::Target::DockAlways).unwrap();
    click(&mut c, rule);
    // The words have the hand and the browser's own box the arrow.
    assert_eq!(c.cursor(), crate::Cursor::Pointer);
    c.event(Event::Move(rule.x + 14, rule.y + 16), 0);
    assert_eq!(c.cursor(), crate::Cursor::Default);
    assert!(c.activity.dock_always && dock::always(&file));
    c.event(Event::Key(Key::Escape), 0);
    let full = session_target(&c, window::Target::Full).unwrap();
    click(&mut c, full);
    assert!(dock(&c));
    c.tick(3000);
    assert!(!dock(&c));
    assert!(edge(&mut c));
    // A new start reads it back; taking it back removes the file.
    let mut again = scene(1280);
    again.activity_dock(Some(file.clone()));
    assert!(again.activity.dock_always);
    c.event(Event::Key(Key::Escape), 0);
    let settings = session_target(&c, window::Target::Settings).unwrap();
    click(&mut c, settings);
    let rule = session_target(&c, window::Target::DockAlways).unwrap();
    click(&mut c, rule);
    assert!(!c.activity.dock_always && !file.exists());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn the_dock_stays_while_it_is_used_and_a_held_edge_has_a_handle() {
    let mut c = scene(1280);
    let (handle, _rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
    let log = install(&mut c, 1, true);
    let full = session_target(&c, window::Target::Full).unwrap();
    click(&mut c, full);
    let dock = |c: &ChatScene| c.one().unwrap().dock;
    let (rect, _) = c.dock_box();
    let (x, h) = (640, c.geometry.h as i32);
    // Under the pointer it outlives its moment, and off it drops soon after.
    c.event(Event::Move(x, rect.y + 2), 100);
    c.tick(5000);
    assert!(dock(&c));
    c.event(Event::Move(x, 300), 5000);
    assert_eq!(c.activity_deadline(), Some(5400));
    c.tick(5300);
    assert!(dock(&c));
    c.tick(5400);
    assert!(!dock(&c));
    // Only the last pixels of the edge bring it back.
    c.event(Event::Move(x, h - 10), 6000);
    assert!(!dock(&c));
    c.event(Event::Move(x, h - 3), 6000);
    assert!(dock(&c));
    // Its settings keep it; the app losing the focus closes them.
    let settings = session_target(&c, window::Target::Settings).unwrap();
    click(&mut c, settings);
    c.event(Event::Move(x, 300), 7000);
    c.tick(9000);
    assert!(dock(&c) && c.one().unwrap().settings);
    c.event(Event::Blur, 9000);
    c.tick(9400);
    assert!(!dock(&c) && !c.one().unwrap().settings);
    // A held edge leaves a handle, which shows the dock until it was used.
    log.hold(true);
    c.tick(9500);
    let grip = session_target(&c, window::Target::Raise).unwrap();
    assert_eq!(grip.y + grip.height as i32, h - 6);
    click(&mut c, grip);
    assert!(dock(&c) && session_target(&c, window::Target::Raise).is_none());
    c.tick(30_000);
    assert!(dock(&c));
    c.event(Event::Move(x, rect.y + 2), 30_000);
    c.event(Event::Move(x, 300), 30_000);
    c.tick(30_400);
    assert!(!dock(&c));
}

#[test]
fn loading_waits_for_the_body_then_a_failure_offers_a_reload() {
    let mut c = scene(1280);
    let (handle, mut rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
    c.tick(1000);
    let log = install(&mut c, 1, false);
    let parts = c.session_parts().unwrap();
    assert!(parts.card.is_none() && !parts.open());
    assert!(named(&c, "Wczytywanie…"));
    assert!(session_target(&c, window::Target::Retry).is_none());
    // Nothing inside takes the keyboard or the pointer while it loads.
    assert!(
        !c.session_order(c.one_side(), &parts)
            .contains(&window::Target::Body)
    );
    shot(&c, "loading-1280");
    assert_eq!(c.activity_deadline(), Some(1000 + LOAD_MS));
    let now = 1000 + LOAD_MS;
    c.tick(now);
    let s = c.one().unwrap();
    assert!(matches!(s.state(c.activity.clock), Some(Err(_))));
    shot(&c, "failed-1280");
    let press = |c: &mut ChatScene, r: Rect| {
        c.event(Event::Move(r.x + 4, r.y + 4), now);
        c.event(Event::Down, now);
        c.event(Event::Up, now);
    };
    let retry = session_target(&c, window::Target::Retry).unwrap();
    press(&mut c, retry);
    assert!(matches!(rx.try_recv(), Ok(Input::Reload)));
    assert!(log.has("reload"));
    // The room task says why the content failed: the card says it too.
    let mut failed = playing();
    failed.phase = Phase::Failed("Brak połączenia z serwerem.");
    deliver(&mut c, View::Update("room-1".into(), failed));
    let s = c.one().unwrap();
    assert_eq!(
        s.state(c.activity.clock),
        Some(Err(
            language::worker_message("Brak połączenia z serwerem.").into()
        ))
    );
    let quit = session_target(&c, window::Target::Quit).unwrap();
    press(&mut c, quit);
    assert!(matches!(rx.try_recv(), Ok(Input::Leave)));
    assert!(c.one().is_none());
}

#[test]
fn the_app_says_when_the_room_is_out_of_reach_over_any_body() {
    let mut c = in_call(1280);
    let (handle, _rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(VOICE.into(), handle, playing()));
    install(&mut c, 1, true);
    let offline = Presence {
        offline: true,
        ..people()
    };
    deliver(
        &mut c,
        View::Update("room-1".into(), state(offline, board())),
    );
    let s = c.one().unwrap();
    assert_eq!(
        ChatScene::status_line(s),
        Some(("wifi", web!("activities.reconnecting")))
    );
    shot(&c, "stage-offline-1280");
    stage(&mut c, Control::FullStage);
    assert_eq!(c.activity_mode(), Some(Mode::Full));
    shot(&c, "full-offline-1280");
    let warned = Presence {
        warning: Some("Ktoś odpowiedział wcześniej."),
        ..people()
    };
    deliver(
        &mut c,
        View::Update("room-1".into(), state(warned, board())),
    );
    let s = c.one().unwrap();
    assert_eq!(
        ChatScene::status_line(s).map(|(_, t)| t),
        Some(language::worker_message("Ktoś odpowiedział wcześniej."))
    );
}

/// The tree a screen reader gets now.
fn read(c: &ChatScene) -> crate::accessibility::Snapshot {
    crate::accessibility::Snapshot::new(1., None, Some(c))
}
fn roles(tree: &crate::accessibility::Snapshot) -> Vec<accesskit::Role> {
    tree.items.iter().map(|i| i.node.role()).collect()
}
/// A question and its two answers are all there is, beside the line that
/// tells how the call goes.
const QUESTION: [accesskit::Role; 4] = [
    accesskit::Role::Dialog,
    accesskit::Role::Button,
    accesskit::Role::Button,
    accesskit::Role::Status,
];
pub(super) fn named(c: &ChatScene, label: &str) -> bool {
    read(c).items.iter().any(|i| i.node.label() == Some(label))
}
/// What the tree says of the node named so, beyond its name.
fn described(c: &ChatScene, label: &str) -> Option<String> {
    let tree = read(c);
    let item = tree
        .items
        .into_iter()
        .find(|i| i.node.label() == Some(label))?;
    item.node.description().map(str::to_owned)
}
/// Presses what the tree names so, as a screen reader does: the focus
/// goes there, then Enter.
fn press(c: &mut ChatScene, label: &str) {
    let tree = read(c);
    let item = tree.items.iter().find(|i| i.node.label() == Some(label));
    assert!(
        item.unwrap_or_else(|| panic!("{label}"))
            .focus(None, Some(&mut *c))
    );
    c.event(Event::Key(Key::Enter), 0);
}
fn focused(c: &ChatScene) -> Option<String> {
    let tree = read(c);
    let item = tree.items.into_iter().find(|i| i.focused)?;
    item.node.label().map(str::to_owned)
}

#[test]
fn screen_readers_read_the_picker_and_the_swap_question() {
    use accesskit::Role;
    let mut c = scene(1280);
    c.open_activities(VOICE.into(), "Głośny".into());
    c.take_action();
    assert!(named(&c, "Wczytywanie…"));
    deliver(
        &mut c,
        View::Catalogue(VOICE.into(), library(Some(live(QUIZ, &["a", "b"], "a")))),
    );
    // The picker is all there is: the chat under it is not read.
    let tree = read(&c);
    assert_eq!(tree.items[0].node.role(), Role::Dialog);
    assert_eq!(tree.around(), Some("Aktywności"));
    // The search and the kinds beside it, then the open kind's own part.
    let part = |role: Role, name: &str| {
        let own =
            |i: &crate::accessibility::Item| i.node.role() == role && i.node.label() == Some(name);
        let at = tree.items.iter().position(own).expect(name);
        let held = tree.items.iter().filter(|i| i.inside == Some(at));
        (at, held.map(|i| i.node.role()).collect::<Vec<_>>())
    };
    let (beside, column) = part(Role::Navigation, web!("activities.title"));
    assert_eq!(column[1..], [Role::Group]);
    let (kinds, _) = part(Role::Group, web!("activities.categories"));
    let (open, body) = part(Role::Region, web!("activities.category.all"));
    assert!(beside < kinds && kinds < open);
    assert_eq!(body[0], Role::Heading);
    assert!(
        tree.items
            .iter()
            .all(|i| i.node.role() != Role::MultilineTextInput)
    );
    let web = tree.items.iter().find(|i| {
        i.node
            .label()
            .is_some_and(|l| l.starts_with("Whiteboard, "))
    });
    assert!(web.unwrap().node.is_disabled());
    assert!(named(&c, "Dołącz do Orbita"));
    assert!(named(&c, "Uruchom Orbita solo, w oknie"));
    // A card says what a press does and does it.
    press(&mut c, "Orbita, Uruchom na kanale Głośny");
    assert_eq!(launched(&mut c), Some((VOICE.into(), QUIZ.into())));
    // The host's change: the running card goes back, another asks first.
    const KOMETA: &str = "8e9f0a1b-2c3d-4e5f-9a0b-1c2d3e4f5a6b";
    let mut c = in_call(1280);
    let (handle, _rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    let hosting = Presence {
        host: true,
        others: true,
        roster: vec![("me".into(), "Ja".into()), ("iga".into(), "Iga".into())],
        ..people()
    };
    deliver(
        &mut c,
        View::Playing(VOICE.into(), handle, state(hosting, board())),
    );
    press(&mut c, "Więcej");
    assert_eq!(focused(&c).as_deref(), Some("Więcej"));
    press(&mut c, "Zmień aktywność");
    c.take_action();
    let mut lib = library(Some(live(QUIZ, &["me", "iga"], "me")));
    let kometa = entry(
        KOMETA,
        "Kometa",
        "[native:quiz-v1] O kometach.",
        &["quiz"],
        true,
    );
    lib.activities.insert(1, kometa);
    deliver(&mut c, View::Catalogue(VOICE.into(), lib));
    assert!(named(&c, "Orbita, Wróć"));
    assert!(named(&c, "Wróć do Orbita"));
    press(&mut c, "Kometa, Zamień");
    let tree = read(&c);
    assert_eq!(roles(&tree), QUESTION);
    assert_eq!(
        tree.items[0].node.label(),
        Some("Zamienić Orbita na Kometa?")
    );
    assert!(tree.items[0].node.description().unwrap().contains("Iga"));
    assert_eq!(focused(&c).as_deref(), Some("Anuluj"));
    press(&mut c, "Zamień");
    assert!(matches!(
        c.take_action(),
        Some(Action::Chat(_, Op::Activity(Request::Replace(p, e)))) if p == VOICE && e.install == KOMETA
    ));
}

#[test]
fn screen_readers_read_and_press_a_call_activity_and_its_bar() {
    use accesskit::Role;
    let mut c = in_call(1280);
    let (handle, mut rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    let hosting = Presence {
        host: true,
        successor: "Ola".into(),
        others: true,
        ..people()
    };
    deliver(
        &mut c,
        View::Playing(VOICE.into(), handle, state(hosting, board())),
    );
    // The stage's stop names the activity; what it says is read after it,
    // and the rail beside the stage, but nothing of the channel under it.
    let tree = read(&c);
    let slot = tree.items.iter().find(|i| i.node.label() == Some("Orbita"));
    assert_eq!(slot.unwrap().node.role(), Role::Button);
    assert!(tree.items.iter().all(|i| i.node.role() != Role::Region));
    let says =
        |c: &ChatScene, words: &str| read(c).items.iter().any(|i| i.node.value() == Some(words));
    assert!(says(&c, "Jak długo światło ze Słońca leci na Ziemię?"));
    assert!(says(&c, "Orbita, wynik 1 z 4"));
    assert!(named(&c, "ogólny"));
    assert!(
        tree.items
            .iter()
            .all(|i| i.node.role() != Role::MultilineTextInput)
    );
    assert!(named(&c, "Wyjdź z aktywności"));
    // An answer is pressed like any button: the stage gives the activity
    // the keyboard.
    press(&mut c, "Około 8 minut");
    assert!(matches!(rx.try_recv(), Ok(Input::Quiz(Move::Answer(3, 1)))));
    assert!(c.shell.stage.slot.keys);
    assert_eq!(focused(&c).as_deref(), Some("Około 8 minut"));
    // The host's menu, then the question before ending.
    press(&mut c, "Więcej");
    assert!(!c.shell.stage.slot.keys);
    assert_eq!(focused(&c).as_deref(), Some("Więcej"));
    assert!(named(&c, "Zmień aktywność"));
    assert!(says(&c, &ChatScene::handover(c.one().unwrap())));
    press(&mut c, "Zakończ dla wszystkich");
    let tree = read(&c);
    assert_eq!(roles(&tree), QUESTION);
    assert_eq!(focused(&c).as_deref(), Some("Anuluj"));
    press(&mut c, "Anuluj");
    assert!(c.activity_question_card().is_none());
    // Settings: the game's sound as a slider and a switch, the call's
    // volume, the dock's rule and the voice settings.
    press(&mut c, "Ustawienia aktywności");
    let tree = read(&c);
    let slider = tree.items.iter().find(|i| i.node.role() == Role::Slider);
    assert_eq!(slider.unwrap().node.numeric_value(), Some(100.));
    press(&mut c, "Wycisz dźwięk gry");
    assert!(c.one().unwrap().muted);
    assert!(named(&c, "Zawsze wysuwaj dok przy krawędzi"));
    assert!(named(&c, "Ustawienia głosu i wideo"));
    assert!(named(&c, "Głośność rozmowy"));
    // Out of view it is not read; the dock's line names the way back.
    away(&mut c);
    assert!(!named(&c, "Wyjdź z aktywności"));
    assert!(named(&c, "Wróć do Orbita"));
}

#[test]
fn screen_readers_read_a_window_the_rail_row_and_full_screen() {
    use accesskit::Role;
    let mut c = scene(1280);
    c.open_activities(PERSONAL.into(), String::new());
    c.take_action();
    let (handle, mut rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
    // A window floats over the chat, which is read with it.
    assert!(named(
        &c,
        "Przesuń Orbita: przeciągnij albo użyj strzałek, ze Shiftem zmieniają rozmiar"
    ));
    assert!(named(&c, "Zamknij Orbita"));
    let tree = read(&c);
    let input = tree
        .items
        .iter()
        .find(|i| i.node.role() == Role::MultilineTextInput)
        .unwrap();
    // The chat takes the keyboard back from the window.
    press(&mut c, "Dźwięk gry");
    assert!(c.one().unwrap().focused);
    assert!(input.focus(None, Some(&mut c)));
    assert!(!c.one().unwrap().focused);
    // The rail's row is named by what it shows, as the web's button, and
    // says what pressing it does; the keyboard stays on it.
    assert_eq!(
        described(&c, "Orbita, W oknie").as_deref(),
        Some("Zminimalizuj Orbita")
    );
    press(&mut c, "Zminimalizuj");
    assert_eq!(c.activity_mode(), Some(Mode::Hidden));
    assert!(!named(&c, "Orbita") && !named(&c, "Zminimalizuj"));
    assert_eq!(
        described(&c, "Orbita, W tle").as_deref(),
        Some("Wróć do Orbita")
    );
    press(&mut c, "Orbita, W tle");
    assert_eq!(c.activity_mode(), Some(Mode::Window));
    assert_eq!(focused(&c).as_deref(), Some("Orbita, W oknie"));
    assert!(!c.one().unwrap().focused);
    // Full screen: the dock is reached even while it is down.
    press(&mut c, "Aktywność na pełnym ekranie");
    assert_eq!(c.activity_mode(), Some(Mode::Full));
    c.one_mut().unwrap().dock = false;
    let tree = read(&c);
    assert!(
        tree.items
            .iter()
            .all(|i| i.node.role() != Role::MultilineTextInput)
    );
    let label = Some("Wyjdź z pełnego ekranu (Esc)");
    let leave = tree.items.iter().find(|i| i.node.label() == label);
    let dock = &tree.items[leave.unwrap().inside.unwrap()].node;
    assert_eq!(dock.label(), Some(web!("activities.dock")));
    press(&mut c, "Wyjdź z pełnego ekranu (Esc)");
    assert_eq!(c.activity_mode(), Some(Mode::Window));
    press(&mut c, "Zamknij Orbita");
    assert!(matches!(rx.try_recv(), Ok(Input::Leave)));
    // A name is read as it is, whatever it looks like.
    let mut c = scene(1280);
    let (handle, _rx) = Handle::fixture("room-2", QUIZ, "orbita.example.com");
    deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
    let tree = read(&c);
    let frame = tree.items.iter().find(|i| i.node.role() == Role::Region);
    assert_eq!(frame.unwrap().node.label(), Some("orbita.example.com"));
}

/// The slot the stage keeps for the activity, as a box.
fn slot_rect(c: &ChatScene) -> Rect {
    let k = c.activity_slot().unwrap();
    Rect::new(k.x, k.y, k.width, k.height)
}
/// Where the page stands in it.
fn slot_page(c: &ChatScene) -> Rect {
    page_rect(slot_rect(c))
}

#[test]
fn a_call_activity_takes_the_stage_with_its_controls_in_the_bar() {
    use window::Target as T;
    for w in [1600, 1280, 860, 380] {
        let mut c = in_call(w);
        c.voice.as_mut().unwrap().fixture_crowd(3, 0);
        let (handle, _rx) = Handle::fixture("room-1", QUIZ, "Orbita");
        let hosting = Presence {
            host: true,
            ..people()
        };
        deliver(
            &mut c,
            View::Playing(VOICE.into(), handle, state(hosting, board())),
        );
        // Launching or joining opens the call's view with the activity on
        // its stage, the people in a row under it.
        assert!(c.stage_panel(), "{w}");
        assert_eq!(c.activity_mode(), Some(Mode::Stage), "{w}");
        let k = c.activity_slot().unwrap();
        assert!(!k.hidden && !k.full && !k.cinema, "{w}");
        let slot = slot_rect(&c);
        assert_eq!(c.session_parts().unwrap().content, slot);
        // Inside an activity the bar has no way to pick one.
        let buttons = c.media_buttons();
        assert!(
            !buttons.iter().any(|b| b.0 == Control::Tune(26, true)),
            "{w}"
        );
        // What it is and its tools at the bar's left, the way out and the
        // host's menu at its right end: on screen, off the slot, clear of
        // the call's controls, in a row of their own at 920 px and below.
        let bar = c.activity_bar().unwrap();
        assert_eq!(bar.call.is_none(), c.stage_rect().width <= 920, "{w}");
        let hang = buttons.iter().find(|b| b.0 == Control::Hangup).unwrap().1;
        let parts = c.session_parts().unwrap();
        let own: Vec<_> = parts
            .targets
            .iter()
            .filter(|(t, _)| matches!(t, T::Sound | T::Settings | T::Leave | T::More))
            .collect();
        for t in [T::Settings, T::Leave, T::More] {
            assert!(own.iter().any(|(k, _)| *k == t), "{w} {t:?}");
        }
        for (t, r) in &own {
            assert!(r.x >= 0 && r.x + r.width as i32 <= w as i32, "{w} {t:?}");
            assert!(r.intersection(slot).is_none(), "{w} {t:?}");
            match bar.call {
                Some((l, e)) => assert!(r.x + r.width as i32 <= l || r.x >= e, "{w} {t:?}"),
                None => assert!(r.y + r.height as i32 <= hang.y, "{w} {t:?}"),
            }
            for (u, other) in &own {
                assert!(
                    t == u || r.intersection(*other).is_none(),
                    "{w} {t:?} {u:?}"
                );
            }
        }
        if let Some(id) = parts.identity {
            assert!(own.iter().all(|(_, r)| r.intersection(id).is_none()), "{w}");
        }
        // Cinema and full screen end the bar between the call's controls
        // and the way out, or wait in More at 920 px and below.
        let side: Vec<_> = buttons
            .iter()
            .filter(|b| matches!(b.0, Control::Cinema | Control::FullStage))
            .collect();
        assert_eq!(side.len(), if bar.call.is_some() { 2 } else { 0 }, "{w}");
        for b in side {
            assert!(
                own.iter().all(|(_, r)| r.intersection(b.1).is_none()),
                "{w}"
            );
            assert!(bar.call.is_some_and(|(_, e)| b.1.x >= e), "{w}");
        }
        shot(&c, &format!("stage-{w}"));
    }
}

#[test]
fn a_call_activity_runs_on_out_of_sight_and_leaves_with_the_call() {
    let mut c = in_call(1280);
    c.voice.as_mut().unwrap().fixture_crowd(3, 0);
    let (handle, mut rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(VOICE.into(), handle, playing()));
    let log = install(&mut c, 2, true);
    let size = |r: Rect, scale: &str| format!("resize {}x{} @{scale}", r.width, r.height);
    assert!(log.has(&size(slot_page(&c), "1")) && log.has("shown true"));
    // The window's scale reaches the body with the slot.
    c.stage_visibility(false, 2.);
    assert!(log.has(&size(slot_page(&c), "2")));
    // A screen takes the stage: the activity runs on out of sight.
    stage(&mut c, Control::Tile(0));
    assert!(c.activity_slot().unwrap().hidden);
    assert_eq!(log.last("shown"), Some("shown false".into()));
    let n = c.voice.as_ref().unwrap().tiles().len();
    stage(&mut c, Control::Tile(n));
    assert_eq!(log.last("shown"), Some("shown true".into()));
    // A hidden window hides it too.
    c.stage_visibility(true, 2.);
    assert_eq!(log.last("shown"), Some("shown false".into()));
    c.stage_visibility(false, 2.);
    assert_eq!(log.last("shown"), Some("shown true".into()));
    // Off the call's view it goes on, and the dock's line leads back.
    away(&mut c);
    assert!(!c.stage_panel() && c.one().is_some());
    assert_eq!(log.last("shown"), Some("shown false".into()));
    assert_eq!(c.activity_away(), Some("Orbita"));
    assert!(named(&c, "Wróć do Orbita"));
    shot(&c, "stage-away-1280");
    c.activate(Control::Call(crate::shell::Call::Status));
    c.sync_body();
    assert!(c.stage_panel() && c.activity_away().is_none());
    assert_eq!(log.last("shown"), Some("shown true".into()));
    // Leaving the call leaves its activity.
    c.event(Event::Key(Key::VoiceLeave), 0);
    assert!(c.one().is_none());
    assert!(matches!(rx.try_recv(), Ok(Input::Leave)));
    assert!(c.shell.stage.activity.is_none());
}

#[test]
fn a_call_activity_brings_a_popped_out_stage_back_to_the_main_window() {
    let mut c = in_call(1280);
    c.media_action(Control::Media);
    c.media_action(Control::PopOut);
    assert!(c.windows().popout && !c.stage_panel());
    // The list opens over the main window, and the stage goes back there.
    c.with_popout(|c| c.media_action(Control::Tune(26, true)));
    assert!(c.activity.picking());
    assert!(!c.windows().popout && c.stage_panel());
    // An activity that starts while the stage is out takes it back too.
    let mut c = in_call(1280);
    c.media_action(Control::Media);
    c.media_action(Control::PopOut);
    let (handle, _rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(VOICE.into(), handle, playing()));
    let log = install(&mut c, 1, true);
    assert_eq!(log.last("shown"), Some("shown false".into()));
    // The turn that closes the window shows the body in its slot, before
    // any input.
    assert!(!c.windows().popout && c.stage_panel());
    assert_eq!(c.activity_mode(), Some(Mode::Stage));
    assert_eq!(log.last("shown"), Some("shown true".into()));
    let r = slot_page(&c);
    assert_eq!(
        log.last("resize"),
        Some(format!("resize {}x{} @1", r.width, r.height))
    );
    assert!(!c.media_buttons().iter().any(|b| b.0 == Control::PopOut));
}

#[test]
fn the_stage_hands_the_body_its_input_and_takes_the_keyboard_back() {
    use window::Target as T;
    let mut c = in_call(1280);
    let (handle, mut rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(VOICE.into(), handle, playing()));
    // The quiz answers from the stage, and from the keyboard once a press
    // gave it that.
    let pick = choice(&c, 1);
    click(&mut c, pick);
    assert!(matches!(rx.try_recv(), Ok(Input::Quiz(Move::Answer(3, 1)))));
    assert!(c.shell.stage.slot.keys);
    shot(&c, "stage-quiz-1280");
    // A body sees the input at the place it has in the window.
    let log = install(&mut c, 2, true);
    let page = slot_page(&c);
    let (x, y) = (page.x + 40, page.y + 30);
    c.event(Event::Move(x, y), 0);
    assert!(log.has(&format!("input Move({x}, {y})")));
    c.event(Event::Text("x".into()), 0);
    assert!(log.has("input Text(\"x\")"));
    // Tab moves within it; Escape never reaches it and gives the stage
    // the keyboard back on the slot's stop.
    c.event(Event::Tab { reverse: false }, 0);
    assert_eq!(log.last("focus"), Some("focus Some(0)".into()));
    assert_eq!(c.one().unwrap().focus, Some(T::Body));
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.shell.stage.slot.keys && c.shell.media_focus == Some(Control::Slot));
    assert!(!log.has("input Key(Escape)") && c.stage_panel());
    assert_ne!(c.one().unwrap().focus, Some(T::Body));
    // From the slot Tab reaches its tools before the call's controls, and
    // its way out after them.
    let order: Vec<_> = c.media_buttons().into_iter().map(|b| b.0).collect();
    let at = |k: Control| order.iter().position(|c| *c == k).unwrap();
    let part = |t: T| Control::Act(ActivityPart(t));
    assert!(at(Control::Slot) < at(part(T::Sound)));
    assert!(at(part(T::Settings)) < at(Control::MicToggle));
    assert!(at(Control::Hangup) < at(part(T::Leave)));
    // The dots on the tiles beside it lie between the two, as on the web.
    let dots = at(part(T::Sound)) - at(Control::Slot) - 1;
    for _ in 0..dots {
        c.event(Event::Tab { reverse: false }, 0);
        assert!(matches!(c.shell.media_focus, Some(Control::TileMore(_))));
    }
    c.event(Event::Tab { reverse: false }, 0);
    assert_eq!(c.shell.media_focus, Some(part(T::Sound)));
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.one().unwrap().muted);
    assert_eq!(log.last("volume"), Some("volume 0".into()));
    c.event(Event::Tab { reverse: false }, 0);
    c.event(Event::Text(" ".into()), 0);
    assert!(c.one().unwrap().settings);
    // The settings' rows follow it; the arrows set the game's level.
    c.event(Event::Tab { reverse: false }, 0);
    assert_eq!(c.shell.media_focus, Some(part(T::Volume)));
    c.event(Event::Key(Key::Left), 0);
    assert_eq!(c.one().unwrap().volume, 99);
    shot(&c, "stage-settings-1280");
    // Escape closes them first, back on their button.
    c.event(Event::Key(Key::Escape), 0);
    let s = c.one().unwrap();
    assert!(!s.settings && c.stage_panel());
    assert_eq!(c.shell.media_focus, Some(part(T::Settings)));
    // The way out, by the pointer.
    let leave = session_target(&c, T::Leave).unwrap();
    click(&mut c, leave);
    assert!(c.one().is_none() && c.stage_panel());
    assert!(matches!(rx.try_recv(), Ok(Input::Leave)));
}

#[test]
fn full_screen_and_cinema_give_the_activity_the_stage() {
    let mut c = in_call(1600);
    c.voice.as_mut().unwrap().fixture_crowd(3, 0);
    let (handle, _rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(VOICE.into(), handle, playing()));
    let log = install(&mut c, 1, true);
    let before = slot_rect(&c);
    // Cinema and full screen end the call's bar, before the activity's way
    // out, as the web's.
    let buttons = c.media_buttons();
    let at = |k: Control| buttons.iter().find(|b| b.0 == k).unwrap().1;
    let (hang, cinema, full) = (
        at(Control::Hangup),
        at(Control::Cinema),
        at(Control::FullStage),
    );
    let leave = session_target(&c, window::Target::Leave).unwrap();
    assert!(hang.x < cinema.x && cinema.x < full.x);
    assert!(full.x + full.width as i32 <= leave.x);
    assert!(full.y < leave.y + leave.height as i32 && leave.y < full.y + full.height as i32);
    // Cinema: the activity alone on the stage, nobody under it. Escape
    // leaves cinema before the stage.
    assert!(named(&c, "Tryb kinowy"));
    let cinema = c
        .media_buttons()
        .into_iter()
        .find(|b| b.0 == Control::Cinema);
    click(&mut c, cinema.unwrap().1);
    let k = c.activity_slot().unwrap();
    assert!(k.cinema && slot_rect(&c).height > before.height);
    assert!(named(&c, "Wyjdź z trybu kinowego (Esc)"));
    let page = slot_page(&c);
    assert!(log.has(&format!("resize {}x{} @1", page.width, page.height)));
    shot(&c, "stage-cinema-1600");
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.activity_slot().unwrap().cinema && c.stage_panel());
    assert_eq!(slot_rect(&c), before);
    // Cinema is the call's: the next activity in the call keeps it.
    stage(&mut c, Control::Cinema);
    let (next, _next_rx) = Handle::fixture("room-2", QUIZ, "Kometa");
    deliver(&mut c, View::Playing(VOICE.into(), next, playing()));
    let a = c.shell.stage.activity.as_ref().unwrap();
    assert!(c.cinema() && a.name == "Kometa");
    stage(&mut c, Control::Cinema);
    // Full screen is the activity's alone with its dock; the window
    // follows the stage.
    let log = install(&mut c, 1, true);
    let full = c
        .media_buttons()
        .into_iter()
        .find(|b| b.0 == Control::FullStage);
    click(&mut c, full.unwrap().1);
    assert_eq!(c.activity_mode(), Some(Mode::Full));
    assert!(c.stage_fullscreen());
    let page = page_rect(Rect::new(0, 0, c.geometry.w, c.geometry.h));
    assert!(log.has(&format!("resize {}x{} @1", page.width, page.height)));
    assert!(c.one().unwrap().dock);
    shot(&c, "stage-full-1600");
    // In a call the dock has its microphone and headphones too.
    let order: Vec<_> = c.dock_box().1.into_iter().map(|(t, _)| t).collect();
    {
        use window::Target::*;
        assert_eq!(order, [Mic, Headphones, Settings, Exit, Leave]);
    }
    let muted = c.voice.as_ref().unwrap().muted;
    let mic = session_target(&c, window::Target::Mic).unwrap();
    click(&mut c, mic);
    assert_ne!(c.voice.as_ref().unwrap().muted, muted);
    let ears = session_target(&c, window::Target::Headphones).unwrap();
    click(&mut c, ears);
    assert!(c.voice.as_ref().unwrap().deaf);
    // Escape and the dock's way back both return to the stage.
    c.event(Event::Key(Key::Escape), 0);
    assert_eq!(c.activity_mode(), Some(Mode::Stage));
    assert!(!c.stage_fullscreen() && c.stage_panel());
    stage(&mut c, Control::FullStage);
    let exit = session_target(&c, window::Target::Exit).unwrap();
    click(&mut c, exit);
    assert_eq!(c.activity_mode(), Some(Mode::Stage));
    assert!(!c.stage_fullscreen());
}

#[test]
fn a_narrow_stage_keeps_cinema_in_more() {
    let mut c = in_call(860);
    c.voice.as_mut().unwrap().fixture_crowd(3, 0);
    let (handle, _rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(VOICE.into(), handle, playing()));
    // At 920 px and below the bar has no cinema of its own; More has it,
    // with full screen, as the web's compact bar.
    let buttons = c.media_buttons();
    assert!(
        !buttons
            .iter()
            .any(|b| matches!(b.0, Control::Cinema | Control::FullStage))
    );
    press(&mut c, "Więcej opcji rozmowy");
    press(&mut c, "Tryb kinowy");
    assert!(c.activity_slot().unwrap().cinema);
    press(&mut c, "Więcej opcji rozmowy");
    assert!(named(&c, "Wyłącz kino"));
}

#[test]
fn your_own_activity_has_a_row_in_the_rail_footer() {
    use window::Target as T;
    let mut c = scene(1280);
    let rail = c.geometry.rail;
    assert!(rail_control(&c, Control::RailActivity).is_none());
    c.open_activities(PERSONAL.into(), String::new());
    c.take_action();
    let (handle, mut rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
    // The row stands between the rail's list, which gives it room, and the
    // account row; its cross beside it.
    assert_eq!(c.geometry.rail.height, rail.height - 47);
    let row = rail_control(&c, Control::RailActivity).unwrap();
    let cross = rail_control(&c, Control::RailActivityClose).unwrap();
    let list_end = c.geometry.rail.y + c.geometry.rail.height as i32;
    assert!(row.y > list_end && row.y + row.height as i32 <= c.geometry.h as i32 - 78);
    assert!(cross.x >= row.x + row.width as i32 && row.intersection(cross).is_none());
    assert_eq!(
        c.next(Some(Control::RailActivity), false),
        Some(Control::RailActivityClose)
    );
    assert!(named(&c, "Orbita, W oknie") && named(&c, "Zamknij Orbita"));
    shot(&c, "rail-dock-1280");
    // In its window the row minimises it; in the background it shows it.
    click(&mut c, row);
    assert_eq!(c.activity_mode(), Some(Mode::Hidden));
    assert!(named(&c, "Orbita, W tle"));
    // With the keyboard on the row its cross shows, as on the web.
    c.focus.focused = Some(Control::RailActivity);
    shot(&c, "rail-dock-hidden-1280");
    c.focus.focused = None;
    click(&mut c, row);
    assert_eq!(c.activity_mode(), Some(Mode::Window));
    // Enlarged in the room, the row takes it back to its window.
    let maximize = session_target(&c, T::Maximize).unwrap();
    click(&mut c, maximize);
    assert_eq!(c.activity_mode(), Some(Mode::Room));
    assert!(named(&c, "Orbita, Powiększona"));
    click(&mut c, row);
    assert_eq!(c.activity_mode(), Some(Mode::Window));
    // The cross closes it, and the rail has its room back.
    click(&mut c, cross);
    assert!(c.one().is_none());
    assert!(matches!(rx.try_recv(), Ok(Input::Leave)));
    assert_eq!(c.geometry.rail, rail);
    assert!(rail_control(&c, Control::RailActivity).is_none());
    // An end from elsewhere takes the row away too.
    let (handle, _rx) = Handle::fixture("room-2", QUIZ, "Kometa");
    deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
    assert!(named(&c, "Kometa, W oknie"));
    deliver(&mut c, View::Closed("room-2".into(), STOPPED));
    assert!(c.one().is_none());
    assert_eq!(c.geometry.rail, rail);
    assert!(!named(&c, "Kometa, W oknie"));
    // In the background the cross is the one close on screen, and a
    // screen reader presses it.
    let (handle, mut rx) = Handle::fixture("room-3", QUIZ, "Gwiazda");
    deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
    let row = rail_control(&c, Control::RailActivity).unwrap();
    click(&mut c, row);
    assert_eq!(c.activity_mode(), Some(Mode::Hidden));
    press(&mut c, "Zamknij Gwiazda");
    assert!(c.one().is_none());
    assert!(matches!(rx.try_recv(), Ok(Input::Leave)));
}

#[test]
fn your_own_activity_and_the_calls_run_side_by_side() {
    use window::Target as T;
    let mut c = in_call(1280);
    let (own, mut mine) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(PERSONAL.into(), own, playing()));
    let (call, mut ours) = Handle::fixture("room-2", QUIZ, "Kometa");
    deliver(&mut c, View::Playing(VOICE.into(), call, playing()));
    // The call's leaves your own where it was, in its window over the stage.
    let modes = |c: &ChatScene| Side::BOTH.map(|side| c.mode_on(side));
    let both = [Some(Mode::Window), Some(Mode::Stage)];
    assert_eq!(modes(&c), both);
    assert!(mine.try_recv().is_err() && ours.try_recv().is_err());
    assert!(named(
        &c,
        "Przesuń Orbita: przeciągnij albo użyj strzałek, ze Shiftem zmieniają rozmiar"
    ));
    assert!(named(&c, web!("activities.leave")));
    shot(&c, "both-1280");
    // A finger on your window's bar carries it, whatever page is under it.
    let slot = c.parts_on(Side::Call).unwrap().page();
    let list = c.parts_on(Side::Own).unwrap().targets;
    let bar = list.iter().find(|(t, _)| *t == T::Grab).unwrap().1;
    let ((x, y), free) = ((bar.x + 10, bar.y + 10), (slot.x + 8, slot.y + 8));
    assert!(slot.contains(x, y) && c.grip_under(x, y) && !c.page_under(x, y));
    assert!(c.page_under(free.0, free.1));
    // The keyboard is where the last press was, in one of them.
    let answer = |c: &ChatScene, side| {
        let area = c.parts_on(side).unwrap().page();
        c.activity.sessions.on(side).unwrap().body.stops(area)[1].0
    };
    // The next question lets each answer again.
    let next = |c: &mut ChatScene| {
        for id in ["room-1", "room-2"] {
            deliver(c, View::Update(id.into(), playing()))
        }
    };
    let choice = answer(&c, Side::Own);
    click(&mut c, choice);
    assert!(matches!(mine.try_recv(), Ok(Input::Quiz(_))));
    next(&mut c);
    c.event(Event::Text("3".into()), 0);
    assert!(matches!(mine.try_recv(), Ok(Input::Quiz(_))));
    assert!(ours.try_recv().is_err());
    // Out of the way of the stage, whose answer is then pressed.
    c.fire_on(Side::Own, T::Minimize);
    c.sync_body();
    let choice = answer(&c, Side::Call);
    click(&mut c, choice);
    assert!(matches!(ours.try_recv(), Ok(Input::Quiz(_))));
    c.fire_on(Side::Own, T::Show);
    c.sync_body();
    assert_eq!(modes(&c), both);
    next(&mut c);
    c.event(Event::Text("3".into()), 0);
    assert!(matches!(ours.try_recv(), Ok(Input::Quiz(_))));
    assert!(mine.try_recv().is_err());
    // In full screen the call's is alone; your own is back after it.
    c.fire_on(Side::Call, T::Full);
    c.sync_body();
    assert_eq!(modes(&c), [None, Some(Mode::Full)]);
    c.fire_on(Side::Call, T::Exit);
    c.sync_body();
    assert_eq!(modes(&c), both);
    // Each is left by itself, and another of its kind takes its place alone.
    c.fire_on(Side::Call, T::Leave);
    c.sync_body();
    assert!(matches!(ours.try_recv(), Ok(Input::Leave)));
    assert!(mine.try_recv().is_err());
    let (call, mut ours) = Handle::fixture("room-3", QUIZ, "Kometa");
    deliver(&mut c, View::Playing(VOICE.into(), call, playing()));
    let (own, _mine) = Handle::fixture("room-4", QUIZ, "Gwiazda");
    deliver(&mut c, View::Playing(PERSONAL.into(), own, playing()));
    assert!(matches!(mine.try_recv(), Ok(Input::Leave)));
    assert!(ours.try_recv().is_err());
    // One that ends elsewhere takes only itself away.
    deliver(&mut c, View::Closed("room-3".into(), STOPPED));
    assert!(c.call_activity_ended().is_some() && c.activity.notice.is_none());
    assert_eq!(c.one().map(|s| s.handle.id.as_str()), Some("room-4"));
}

#[test]
fn the_calls_activity_ends_with_the_call_and_your_own_goes_on() {
    let mut c = in_call(1280);
    let (own, mut mine) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(PERSONAL.into(), own, playing()));
    let (call, mut ours) = Handle::fixture("room-2", QUIZ, "Kometa");
    deliver(&mut c, View::Playing(VOICE.into(), call, playing()));
    c.voice.as_mut().unwrap().select(None);
    c.sync_body();
    assert!(matches!(ours.try_recv(), Ok(Input::Leave)));
    assert!(mine.try_recv().is_err());
    let modes = Side::BOTH.map(|side| c.mode_on(side));
    assert_eq!(modes, [Some(Mode::Window), None]);
    let area = c.parts_on(Side::Own).unwrap().page();
    let own = c.activity.sessions.on(Side::Own).unwrap();
    let choice = own.body.stops(area)[1].0;
    click(&mut c, choice);
    assert!(matches!(mine.try_recv(), Ok(Input::Quiz(_))));
}

#[test]
fn the_rail_row_stands_over_the_call_dock_and_only_for_your_own_activity() {
    // A call's activity has no row: the call's dock leads to it.
    let mut c = in_call(1280);
    away(&mut c);
    let footer = c.footer_height();
    stage(&mut c, Control::Media);
    let (handle, _rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(VOICE.into(), handle, playing()));
    away(&mut c);
    assert!(!c.stage_panel() && c.one().is_some());
    assert!(rail_control(&c, Control::RailActivity).is_none());
    assert_eq!(c.footer_height(), footer);
    // Your own activity in a call: its row over the call's dock.
    let mut c = in_call(1280);
    let footer = c.footer_height();
    let (handle, _rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
    let hide = session_target(&c, window::Target::Minimize).unwrap();
    click(&mut c, hide);
    assert_eq!(c.footer_height(), footer + 47);
    let row = rail_control(&c, Control::RailActivity).unwrap();
    let hang = rail_control(&c, Control::Call(crate::shell::Call::Hang)).unwrap();
    assert!(row.y + row.height as i32 <= hang.y);
    // Its cross ends where the gear below does, beside the rail's edge line.
    let end = |k| rail_control(&c, k).map(|r| r.x + r.width as i32);
    assert_eq!(end(Control::RailActivityClose), end(Control::Admin));
    let g = &c.geometry;
    assert_eq!(
        g.rail.y + g.rail.height as i32 + c.footer_height() as i32,
        g.h as i32 - 78
    );
    shot(&c, "rail-dock-call-1280");
}

#[test]
fn in_a_drawer_the_row_brings_the_activity_into_the_room() {
    let mut c = scene(680);
    c.open_activities(PERSONAL.into(), String::new());
    c.take_action();
    let (handle, _rx) = Handle::fixture("room-1", QUIZ, "Orbita");
    deliver(&mut c, View::Playing(PERSONAL.into(), handle, playing()));
    assert_eq!(c.activity_mode(), Some(Mode::Room));
    // The rail and its footer are in the drawer.
    assert!(rail_control(&c, Control::RailActivity).is_none());
    c.activate(Control::Menu);
    assert!(c.shell.drawer);
    assert!(named(&c, "Orbita, Powiększona"));
    shot(&c, "rail-dock-680");
    let row = rail_control(&c, Control::RailActivity).unwrap();
    click(&mut c, row);
    assert!(!c.shell.drawer);
    assert_eq!(c.activity_mode(), Some(Mode::Room));
    // Another channel takes the room back, and from the background the
    // activity comes into it the same way.
    c.activate(Control::Menu);
    let channels = c.controls().into_iter();
    let mut channels = channels.filter(|(k, _)| matches!(k, Control::Channel(_)));
    let (_, channel) = channels.next().unwrap();
    click(&mut c, channel);
    assert_eq!(c.activity_mode(), Some(Mode::Hidden));
    c.activate(Control::Menu);
    assert!(named(&c, "Orbita, W tle"));
    let row = rail_control(&c, Control::RailActivity).unwrap();
    click(&mut c, row);
    assert!(!c.shell.drawer);
    assert_eq!(c.activity_mode(), Some(Mode::Room));
}
