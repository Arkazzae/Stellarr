use super::*;
use crate::language::{Locale, sign_in};
use stellarr_client::chat_ops::agenda::{
    Place as Where,
    events::{Entry, Page, Person},
};

/// Long after and long before any test runs, so its clock does not matter.
const SOON: &str = "2098-11-29T19:00:00Z";
const BEGUN: &str = "2026-11-26T11:00:00Z";

pub(crate) fn meeting(id: &str, starts: &str, ends: Option<&str>) -> Meeting {
    Meeting {
        revision: 1,
        time_zone: "Europe/Warsaw".into(),
        repeat: "none".into(),
        id: id.into(),
        server_id: "s1".into(),
        occurrence_id: format!("{id}-o"),
        name: format!("Event {id}"),
        place: Where {
            channel_id: None,
            text: Some("Park".into()),
        },
        starts_at: starts.into(),
        ends_at: ends.map(Into::into),
        state: "upcoming".into(),
        mine: Some("none".into()),
        ..Default::default()
    }
}
pub(in crate::chat_ops) fn at(s: &str) -> Timestamp {
    s.parse().unwrap()
}
pub(in crate::chat_ops) fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").unwrap()
}
/// A voice event running on the fixture's channel, where Mira Lis, Norbert
/// Rak and Stefan Król are.
pub(in crate::chat_ops) fn running(signed_up: u64) -> Meeting {
    let mut e = meeting("v", BEGUN, None);
    e.place = Where {
        channel_id: Some("Przy ognisku".into()),
        text: None,
    };
    e.signed_up = signed_up;
    e
}
fn scene(w: u32) -> ChatScene {
    let mut c = ChatScene::connected(w, 900, "Klub".into(), "Ja".into(), vec!["ogólny".into()]);
    c.shell.me_id = "me".into();
    c
}
/// Puts the announcement of `e` in the room as the only message.
fn post(c: &mut ChatScene, e: Meeting) {
    let raw = Arc::new(Wire {
        id: "m".into(),
        event: Some(Box::new(e)),
        ..Default::default()
    });
    c.snapshot(
        0,
        [Message {
            raw: Some(&raw),
            id: "m",
            name: "Ada",
            author_id: "u1",
            created_at: "2026-11-20T10:00:00Z",
            content: "",
            edited: false,
            own: false,
            reply: None,
            likes: 0,
            liked: false,
        }],
        false,
    );
    c.sync_events();
}
fn card(c: &ChatScene) -> &Card {
    c.rooms[0].messages[0].event_card.as_deref().unwrap()
}
fn parts(c: &ChatScene) -> Vec<Part> {
    let part = |(c, _)| match c {
        Control::Meeting(_, part) => part,
        _ => unreachable!(),
    };
    c.event_controls(0).into_iter().map(part).collect()
}
fn point(c: &mut ChatScene, part: Part) {
    let list = c.event_controls(0);
    let (_, r) = (list.iter())
        .find(|(k, _)| *k == Control::Meeting(0, part))
        .unwrap_or_else(|| panic!("no {part:?}"));
    let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
    c.event(Event::Move(x, y), 0);
}
fn press(c: &mut ChatScene, part: Part) {
    point(c, part);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
}
fn asked(c: &mut ChatScene) -> Option<(u64, wire::Request)> {
    match c.take_action()? {
        Action::Chat(0, Op::Tagged(tag, op)) => match *op {
            Op::Agenda(request) => Some((tag, request)),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}
fn answer(c: &mut ChatScene, tag: u64, view: ResultView) {
    c.chat_result(0, ResultView::Tagged(tag, Box::new(view)))
}
fn read(e: Meeting) -> ResultView {
    ResultView::Agenda(wire::View::Meeting(Box::new(e)))
}
fn height(c: &ChatScene) -> u32 {
    let row = &c.rooms[0].messages[0];
    let height = row.height(c.geometry.column(), c.appearance.style);
    let held = c.rooms[0].timeline.tall(0);
    assert_eq!(held, height, "the row fits its card");
    height.rounded()
}
fn said(c: &ChatScene) -> String {
    let foot = layout(card(c), 420).foot;
    foot.map_or(String::new(), |f| f.status.text.join(" "))
}
fn button(c: &ChatScene) -> Option<String> {
    card(c).button().map(|(label, _)| label)
}

#[test]
fn an_announcement_is_a_card_that_signs_up_in_place() {
    sign_in(Locale::Pl);
    let mut c = scene(1280);
    post(&mut c, meeting("e", SOON, None));
    let row = &c.rooms[0].messages[0];
    assert_eq!(row.event_tag(), Some("Wydarzenie"));
    assert_eq!(said(&c), "Nikt się jeszcze nie zapisał");
    let plain = height(&c);
    press(&mut c, Part::Act);
    let (tag, request) = asked(&mut c).unwrap();
    assert!(matches!(&request, wire::Request::Attend(id, o, true) if id == "e" && o == "e-o"));
    assert!(parts(&c).is_empty(), "nothing is pressed until it answers");
    assert!(!c.tools.is_open(), "and no window opens for it");
    // Another request's answer settles nothing here.
    c.chat_result(0, ResultView::Done);
    assert!(card(&c).busy);
    let mut signed = meeting("e", SOON, None);
    (signed.revision, signed.signed_up) = (2, 1);
    signed.mine = Some("signed".into());
    answer(&mut c, tag, read(signed));
    assert_eq!(button(&c).as_deref(), Some(web!("event.signedUpButton")));
    assert_eq!(said(&c), "1 osoba zapisana · przypomnienie 15 min przed");
    // A refusal has a line of its own on the card.
    press(&mut c, Part::Act);
    let (tag, request) = asked(&mut c).unwrap();
    assert!(matches!(request, wire::Request::Attend(_, _, false)));
    let tall = height(&c);
    answer(&mut c, tag, ResultView::Error(api::OVER));
    assert_eq!(card(&c).problem, Some(api::OVER));
    assert_eq!(height(&c), tall + 30);
    let told = crate::accessibility::live::at_once(&c);
    assert_eq!(told, [crate::language::worker_message(api::OVER)]);
    assert!(tall >= plain && !c.tools.is_open());
    press(&mut c, Part::Act);
    assert_eq!(height(&c), tall, "the next press takes the refusal away");
}

#[test]
fn what_the_hub_says_reaches_the_card_at_once() {
    sign_in(Locale::Pl);
    let mut c = scene(1280);
    let mut e = meeting("e", SOON, None);
    (e.seats, e.mine) = (Some(2), None);
    post(&mut c, e.clone());
    (e.revision, e.signed_up, e.waiting) = (5, 2, 1);
    c.hear(Heard::Event(Box::new(e.clone())));
    assert_eq!(button(&c).as_deref(), Some(web!("event.joinWaitlist")));
    assert_eq!(said(&c), "Komplet · 1 osoba czeka");
    c.hear(Heard::Signup(wire::Signup {
        event_id: "e".into(),
        occurrence_id: "e-o".into(),
        revision: 6,
        mine: "waiting".into(),
        my_position: Some(2),
    }));
    assert_eq!(button(&c).as_deref(), Some(web!("event.onWaitlist")));
    assert_eq!(said(&c), "Jesteś 2. w kolejce");
    // An older copy with the message, as a list read before sends it.
    e.revision = 1;
    (e.signed_up, e.waiting) = (0, 0);
    post(&mut c, e);
    assert_eq!(said(&c), "Jesteś 2. w kolejce");
    // Cancelled: nobody to show, nothing to press.
    let mut off = card(&c).event.clone();
    (off.revision, off.state) = (9, "cancelled".into());
    let tall = height(&c);
    c.hear(Heard::Event(Box::new(off)));
    assert!(parts(&c).is_empty() && height(&c) < tall);
}

#[test]
fn it_starts_and_ends_without_being_told() {
    let mut c = scene(1280);
    let mut e = meeting("e", "2026-11-26T19:00:00Z", Some("2026-11-26T21:00:00Z"));
    e.place = running(0).place;
    c.voice = Some(stellarr_client::voice::fixture());
    post(&mut c, e);
    c.events_at(Some(1000), at("2026-11-26T18:59:00Z"));
    assert_eq!(card(&c).phase(), Phase::Upcoming);
    assert_eq!(c.event_deadline(), Some(61_000));
    assert!(c.events_at(Some(61_000), at("2026-11-26T19:00:00Z")));
    assert_eq!(card(&c).phase(), Phase::Live);
    assert_eq!(button(&c).as_deref(), Some("Dołącz do Przy ognisku"));
    assert_eq!(c.event_deadline(), Some(61_000 + 2 * 3_600_000));
    assert!(!c.events_at(Some(62_000), at("2026-11-26T19:00:01Z")));
    assert!(c.events_at(Some(1), at("2026-11-26T21:00:00Z")));
    assert_eq!((card(&c).phase(), button(&c)), (Phase::Ended, None));
    assert_eq!(c.event_deadline(), None, "an ended event wakes nothing");
}

/// Who holds a seat or waits, as the sign-ups read answers.
fn signups(e: &Meeting, people: &[(&str, &str)]) -> ResultView {
    let entry = |(id, state): &(&str, &str)| Entry {
        user: Person {
            id: (*id).into(),
            display_name: (*id).into(),
        },
        state: (*state).into(),
        position: None,
    };
    ResultView::Agenda(wire::View::People(Page {
        people: people.iter().map(entry).collect(),
        next_cursor: None,
        event: Some(Version::from(e)),
    }))
}
#[test]
fn a_running_voice_event_counts_who_signed_up_and_is_not_there() {
    sign_in(Locale::Pl);
    let mut c = scene(1280);
    c.voice = Some(stellarr_client::voice::fixture());
    let e = running(4);
    post(&mut c, e.clone());
    let (tag, request) = asked(&mut c).expect("who holds a seat");
    assert!(
        matches!(request, wire::Request::Calendar(Calendar::People(v, None)) if v == Version::from(&e))
    );
    assert!(c.take_action().is_none(), "asked for once");
    assert_eq!(said(&c), "4 osoby zapisane");
    let people = [
        ("Mira Lis", "signed"),
        ("Ola", "signed"),
        ("Ewa", "signed"),
        ("Jan", "waiting"),
    ];
    answer(&mut c, tag, signups(&e, &people));
    // Mira is on the channel and Jan only waits: two are missing.
    assert_eq!(said(&c), "2 zapisane osoby jeszcze nie dołączyły");
    // Its words stay whole however little room the button leaves them.
    for w in 240..420 {
        let status = layout(card(&c), w).foot.unwrap().status.text;
        assert_eq!(status.join(" "), said(&c), "{w}: {status:?}");
    }
    // New sign-ups: the old answer no longer counts, and it is read again.
    let mut more = e.clone();
    (more.revision, more.signed_up) = (2, 5);
    c.hear(Heard::Event(Box::new(more.clone())));
    assert_eq!(said(&c), "5 osób zapisanych");
    let (tag, _) = asked(&mut c).expect("read again");
    let everyone = [("Mira Lis", "signed"), ("Norbert Rak", "signed")];
    answer(&mut c, tag, signups(&more, &everyone));
    assert_eq!(said(&c), "5 osób zapisanych", "all of them are there");
    // Its button enters the channel, as the rail does.
    press(&mut c, Part::Act);
    let room = c.voice.as_ref().unwrap().current;
    assert_eq!(room, c.voice_room("Przy ognisku").map(|(i, ..)| i));
    // Coming, or elsewhere than on a voice channel: nothing to read.
    let mut soon = running(4);
    soon.starts_at = SOON.into();
    for e in [soon, meeting("p", BEGUN, None)] {
        let mut c = scene(1280);
        post(&mut c, e);
        assert!(c.take_action().is_none());
    }
}

#[test]
fn whoever_made_it_changes_and_cancels_it_from_its_menu() {
    use crate::roster::{MenuItem as Item, Origin, Slot};
    let mut c = scene(1280);
    let mut e = meeting("e", SOON, None);
    post(&mut c, e.clone());
    assert_eq!(parts(&c), [Part::Act], "only its creator or a manager");
    e.created_by = Some("me".into());
    e.revision = 2;
    c.hear(Heard::Event(Box::new(e.clone())));
    assert_eq!(parts(&c), [Part::More, Part::Act]);
    press(&mut c, Part::More);
    let menu = c.shell.menu.as_ref().unwrap();
    assert_eq!((menu.origin, menu.id.as_str()), (Origin::Event, "e"));
    assert_eq!(menu.cursor, Slot::Item(Item::EditEvent));
    // A new count under it leaves the menu open.
    (e.revision, e.signed_up) = (3, 4);
    c.hear(Heard::Event(Box::new(e.clone())));
    c.event(Event::Key(Key::Enter), 0);
    assert!(matches!(
        c.take_action(),
        Some(Action::Chat(_, Op::Agenda(wire::Request::Calendar(Calendar::Edit(Some(v))))))
            if v == Version::from(&e)
    ));
    c.tools = Tools::default();
    // Cancelling asks first, over the room and without the event's window.
    press(&mut c, Part::More);
    c.event(Event::Key(Key::Down), 0);
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.tools.is_open() && c.window_event().is_none());
    assert!(c.take_action().is_none());
    c.event(Event::Tab { reverse: false }, 0);
    c.event(Event::Key(Key::Enter), 0);
    assert!(matches!(
        c.take_action(),
        Some(Action::Chat(_, Op::Agenda(wire::Request::Calendar(Calendar::Cancel(v))))) if v.id == "e"
    ));
    let done = wire::View::Changed("Odwołano wydarzenie", wire::Request::Events);
    c.chat_result(0, ResultView::Agenda(done));
    assert!(!c.tools.is_open() && c.take_action().is_none());
    assert_eq!(card(&c).phase(), Phase::Cancelled);
}

#[test]
fn its_address_opens_and_a_finger_gets_a_taller_button() {
    let mut c = scene(1280);
    let mut e = meeting("e", SOON, None);
    e.place.text = Some("https://meet.example/klub".into());
    post(&mut c, e);
    press(&mut c, Part::Link);
    assert!(
        matches!(c.take_action(), Some(Action::OpenWeb(url)) if url == "https://meet.example/klub")
    );
    let button = |c: &ChatScene| c.event_controls(0).last().unwrap().1.height;
    assert_eq!(button(&c), BUTTON.0);
    let tall = height(&c);
    c.shell.coarse = true;
    c.sync_events();
    assert_eq!((button(&c), height(&c)), (BUTTON.1, tall + 10));
}

#[test]
fn the_ring_is_the_keyboards_alone() {
    let mut c = scene(1280);
    post(&mut c, meeting("e", SOON, None));
    c.focus.focused = Some(Control::Meeting(0, Part::Act));
    assert_eq!(c.event_place(0).focus, None, "a click draws no ring");
    c.event(Event::Tab { reverse: true }, 0);
    assert_ne!(c.event_place(0).focus, Some(Part::Act));
    c.event(Event::Tab { reverse: false }, 0);
    assert_eq!(c.event_place(0).focus, Some(Part::Act));
}

/// The browser takes the focus from a button that is turned off.
#[test]
fn a_press_that_signs_up_lights_its_message_no_longer_than_the_pointer() {
    let mut c = scene(1280);
    post(&mut c, meeting("e", SOON, None));
    press(&mut c, Part::Act);
    assert_eq!(c.washed_entries(), [None, Some(0)]);
    c.event(Event::Leave, 0);
    assert_eq!(c.washed_entries(), [None; 2]);
    // The keyboard keeps its place.
    let mut c = scene(1280);
    post(&mut c, meeting("e", SOON, None));
    c.focus.focused = Some(Control::Meeting(0, Part::Act));
    c.event(Event::Key(Key::Enter), 0);
    assert!(card(&c).busy);
    assert_eq!(c.focus.focused, Some(Control::Meeting(0, Part::Act)));
}

#[test]
fn a_long_card_wraps_and_cuts_its_description() {
    let mut e = meeting("e", SOON, None);
    let plain = Card::new(e.clone(), at("2026-11-26T12:00:00Z")).height(420);
    e.description = Some("Koc\n\ni termos\na potem\njeszcze ognisko\ni śpiewy".into());
    let c = Card::new(e, at("2026-11-26T12:00:00Z"));
    let l = layout(&c, 420);
    assert_eq!(l.about.text, ["Koc", "", "i termos", "a potem…"]);
    // Four lines of 20.25 px and the 12 px under them.
    assert_eq!(l.height, plain + 81 + 12);
    for w in [180, 232, 300, 420] {
        let l = layout(&c, w);
        let foot = l.foot.as_ref().unwrap();
        let (r, ..) = foot.button.as_ref().unwrap();
        assert!(r.x > 0 && r.x + r.width as i32 <= w as i32 - 12);
        assert!(r.y + (r.height as i32) < l.height as i32);
        assert!(layout(&c, w).height >= layout(&c, 420).height);
    }
}

#[test]
fn the_card_says_what_the_web_card_says() {
    sign_in(Locale::Pl);
    let now = at("2026-11-26T12:00:00Z");
    let mut e = meeting("e", "2026-11-28T19:00:00Z", Some("2026-11-28T21:00:00Z"));
    e.repeat = "weekly".into();
    let status = |e: &Meeting| status(e, now, None);
    assert_eq!(phase(&e, now), Phase::Upcoming);
    assert_eq!(
        when(&e, now, &warsaw(), None),
        "sobota, 28 listopada · 20:00–22:00 · co tydzień"
    );
    assert_eq!(leaf(&e.starts_at, &warsaw()), ("SOB".into(), "28".into()));
    assert_eq!(deed(&e, now), Deed::SignUp);
    assert_eq!(status(&e), "Nikt się jeszcze nie zapisał");
    e.seats = Some(10);
    e.signed_up = 8;
    assert_eq!(status(&e), "8 z 10 miejsc zajętych");
    assert_eq!(
        list_line(&e, &warsaw(), "Park"),
        "co tydzień · 20:00 · Park · 8 z 10 miejsc"
    );
    e.mine = Some("signed".into());
    assert_eq!(deed(&e, now), Deed::SignedUp);
    assert_eq!(status(&e), "8 z 10 · przypomnienie 15 min przed");
    e.mine = None;
    e.signed_up = 10;
    e.waiting = 2;
    assert_eq!(deed(&e, now), Deed::JoinWaitlist);
    assert_eq!(status(&e), "Komplet · 2 osoby czekają");
    e.mine = Some("waiting".into());
    e.my_position = Some(3);
    assert_eq!(deed(&e, now), Deed::OnWaitlist);
    assert_eq!(status(&e), "Jesteś 3. w kolejce");
    // Running on a voice channel: since when, and the door to it.
    let mut live = running(5);
    live.live_since = Some("2026-11-26T11:05:00Z".into());
    assert_eq!(phase(&live, now), Phase::Live);
    assert_eq!(
        when(&live, now, &warsaw(), Some(2)),
        "od 12:05 · 2 osoby na kanale"
    );
    assert_eq!(deed(&live, now), Deed::Join("Przy ognisku".into()));
    assert_eq!(status(&live), "5 osób zapisanych");
    // The clock ends it before the server says so.
    let ended = meeting("x", "2026-11-26T09:00:00Z", Some("2026-11-26T10:00:00Z"));
    assert_eq!(phase(&ended, now), Phase::Ended);
    assert_eq!(deed(&ended, now), Deed::None);
    sign_in(Locale::En);
    assert_eq!(
        when(&e, now, &warsaw(), None),
        "Saturday 28 November · 20:00–22:00 · every week"
    );
    assert_eq!(status(&live), "5 people signed up");
    sign_in(Locale::De);
    assert_eq!(leaf(&e.starts_at, &warsaw()), ("SA".into(), "28".into()));
    assert_eq!(
        when(&e, now, &warsaw(), None),
        "Samstag, 28. November · 20:00–22:00 · jede Woche"
    );
    sign_in(Locale::Pl);
}
