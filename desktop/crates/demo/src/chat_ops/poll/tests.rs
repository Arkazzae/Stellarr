use super::*;

const POSTED: &str = "2026-12-21T10:00:00Z";
const ENDS: &str = "2026-12-22T10:00:00Z";

fn at(text: &str) -> Timestamp {
    clock::parse(text).unwrap()
}
fn poll(answers: &[(&str, u32)], voters: u32, mine: &[u32]) -> Poll {
    let mut id = 0;
    Poll {
        question: "Kiedy gramy?".into(),
        multiple: false,
        voters,
        answers: answers
            .iter()
            .map(|&(text, votes)| {
                id += 1;
                stellarr_client::chat_ops::Answer {
                    id,
                    text: text.into(),
                    emoji: None,
                    votes,
                }
            })
            .collect(),
        ends_at: ENDS.into(),
        ended_at: None,
        mine: Some(mine.to_vec()),
    }
}
fn open() -> Poll {
    poll(&[("Czwartek", 0), ("Piątek", 2), ("Sobota", 1)], 3, &[])
}
fn scene(w: u32) -> ChatScene {
    ChatScene::connected(w, 900, "Klub".into(), "Ja".into(), vec!["ogólny".into()])
}
/// Puts `p` in the room as the only message and reads it an hour after it
/// was posted.
fn post(c: &mut ChatScene, p: Poll, own: bool) {
    let raw = Arc::new(Wire {
        id: "m".into(),
        poll: Some(p),
        ..Default::default()
    });
    c.snapshot(
        0,
        [Message {
            raw: Some(&raw),
            id: "m",
            name: "Ada",
            author_id: "u1",
            created_at: POSTED,
            content: "",
            edited: false,
            own,
            reply: None,
            likes: 0,
            liked: false,
        }],
        false,
    );
    let read = at("2026-12-21T11:00:00Z");
    let (column, style) = (c.geometry.column(), c.appearance.style);
    let room = &mut c.rooms[0];
    room.messages[0].poll_card.as_mut().unwrap().now = read;
    // The machine's clock laid the row out, and may be past the poll's end.
    let height = room.messages[0].height(column, style);
    room.timeline.set_height(0, height);
    c.refresh();
    c.polls_at(0, read);
}
fn parts(c: &ChatScene) -> Vec<Part> {
    let part = |(c, _)| match c {
        Control::Poll(_, part) => part,
        _ => unreachable!(),
    };
    c.poll_controls(0).into_iter().map(part).collect()
}
fn point(c: &mut ChatScene, part: Part) {
    let list = c.poll_controls(0);
    let (_, r) = (list.iter())
        .find(|(k, _)| *k == Control::Poll(0, part))
        .unwrap_or_else(|| panic!("no {part:?}"));
    let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
    c.event(Event::Move(x, y), 0);
}
fn press(c: &mut ChatScene, part: Part) {
    point(c, part);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
}
fn asked(c: &mut ChatScene) -> Option<(u64, Op)> {
    match c.take_action()? {
        Action::Chat(0, Op::Tagged(tag, op)) => Some((tag, *op)),
        other => panic!("{other:?}"),
    }
}
fn answer(c: &mut ChatScene, tag: u64, view: ResultView) {
    c.chat_result(0, ResultView::Tagged(tag, Box::new(view)))
}
fn card(c: &ChatScene) -> &Card {
    c.rooms[0].messages[0].poll_card.as_deref().unwrap()
}
fn height(c: &ChatScene) -> u32 {
    let row = &c.rooms[0].messages[0];
    let height = row.height(c.geometry.column(), c.appearance.style);
    assert_eq!(c.rooms[0].timeline.tall(0), height, "the row fits its card");
    height.rounded()
}

#[test]
fn a_pick_waits_for_the_button_and_a_refusal_keeps_it() {
    let mut c = scene(1280);
    post(&mut c, open(), false);
    let start = [
        Part::Answer(0),
        Part::Answer(1),
        Part::Answer(2),
        Part::Reveal,
    ];
    assert_eq!(parts(&c), start);
    press(&mut c, Part::Answer(0));
    press(&mut c, Part::Answer(2));
    assert!(asked(&mut c).is_none(), "a pick is not a vote");
    let plain = height(&c);
    press(&mut c, Part::Vote);
    let (tag, op) = asked(&mut c).unwrap();
    assert_eq!(op, Op::Vote("m".into(), vec![3]));
    assert!(
        parts(&c).is_empty(),
        "nothing is pressed while a vote is out"
    );
    c.event(Event::Leave, 0);
    assert_eq!(c.washed_entries(), [None; 2], "the button took no focus");
    // Another request's answer settles nothing here.
    c.chat_result(0, ResultView::Done);
    assert!(card(&c).busy);
    answer(&mut c, tag, ResultView::Error(polls::ENDED));
    assert_eq!(card(&c).problem, Some(polls::ENDED));
    assert_eq!(height(&c), plain + 26, "the refusal has a line of its own");
    assert!(!c.tools.is_open(), "it is said on the card");
    let told = crate::accessibility::live::at_once(&c);
    assert_eq!(told, [crate::language::worker_message(polls::ENDED)]);
    press(&mut c, Part::Vote);
    let (tag, op) = asked(&mut c).unwrap();
    assert_eq!(op, Op::Vote("m".into(), vec![3]));
    // The poll with the vote in it comes before the answer.
    post(
        &mut c,
        poll(&[("Czwartek", 0), ("Piątek", 2), ("Sobota", 2)], 4, &[3]),
        false,
    );
    answer(&mut c, tag, ResultView::Done);
    assert!(card(&c).problem.is_none() && card(&c).picked.is_empty());
    let done = [
        Part::Answer(0),
        Part::Answer(1),
        Part::Answer(2),
        Part::Change,
    ];
    assert_eq!(parts(&c), done);
}

#[test]
fn several_answers_toggle_and_go_out_in_order() {
    let mut c = scene(1280);
    let several = Poll {
        multiple: true,
        ..open()
    };
    post(&mut c, several, false);
    for n in [2, 1, 0, 1] {
        press(&mut c, Part::Answer(n));
    }
    press(&mut c, Part::Vote);
    assert_eq!(asked(&mut c).unwrap().1, Op::Vote("m".into(), vec![1, 3]));
}

#[test]
fn results_open_before_a_vote_and_a_given_one_can_change() {
    let mut c = scene(1280);
    post(&mut c, open(), false);
    let answers = height(&c);
    press(&mut c, Part::Reveal);
    // Three rows of 47.4 px in place of three of 36.
    assert_eq!(height(&c), answers + 34);
    press(&mut c, Part::Change);
    assert_eq!(height(&c), answers);
    assert!(parts(&c).contains(&Part::Reveal) && card(&c).picked.is_empty());

    post(&mut c, poll(&[("Tak", 1), ("Nie", 0)], 1, &[1]), false);
    press(&mut c, Part::Change);
    assert_eq!(card(&c).picked, [1]);
    let changing = [Part::Answer(0), Part::Answer(1), Part::Cancel, Part::Vote];
    assert_eq!(parts(&c), changing);
    press(&mut c, Part::Cancel);
    assert_eq!(parts(&c), [Part::Answer(0), Part::Answer(1), Part::Change]);
}

#[test]
fn it_closes_at_its_end_without_being_told() {
    let mut c = scene(1280);
    post(&mut c, open(), true);
    // The time left moves on each minute, and what reads the same draws
    // nothing.
    c.polls_at(0, at("2026-12-21T11:30:00Z"));
    assert_eq!(c.poll_deadline(), Some(60_000));
    assert!(!c.polls_at(60_000, at("2026-12-21T11:31:00Z")));
    assert!(c.polls_at(0, at("2026-12-22T09:59:30Z")));
    assert_eq!(c.poll_deadline(), Some(30_050));
    assert!(c.polls_at(30_050, at("2026-12-22T10:00:00.050Z")));
    assert!(
        c.poll_deadline().is_none(),
        "nothing wakes the window any more"
    );
    assert_eq!(parts(&c), [0, 1, 2].map(Part::Answer));
    height(&c);
}

#[test]
fn voters_are_asked_for_once_for_each_count() {
    use stellarr_client::chat_ops::agenda::{Request, View as Agenda, Voters};
    let person = |id: &str| Person {
        id: id.into(),
        display_name: id.to_uppercase(),
    };
    let ask = |op: Op| matches!(op, Op::Agenda(Request::Voters(m, 2, None)) if m == "m");
    let mut c = scene(1280);
    post(&mut c, poll(&[("Tak", 0), ("Nie", 5)], 5, &[2]), false);
    point(&mut c, Part::Answer(0));
    assert!(asked(&mut c).is_none(), "nobody chose it");
    point(&mut c, Part::Answer(1));
    let (tag, op) = asked(&mut c).unwrap();
    assert!(ask(op) && asked(&mut c).is_none());
    // A refusal is not asked again until the pointer comes back.
    answer(
        &mut c,
        tag,
        ResultView::Error("Brak połączenia z serwerem."),
    );
    assert!(asked(&mut c).is_none() && !c.tools.is_open());
    point(&mut c, Part::Change);
    assert!(asked(&mut c).is_none());
    point(&mut c, Part::Answer(1));
    let (tag, _) = asked(&mut c).unwrap();
    let voters = ["ada", "ola", "kuba", "zoe"].map(person).to_vec();
    let page = Voters {
        voters,
        next_cursor: None,
    };
    answer(
        &mut c,
        tag,
        ResultView::Agenda(Agenda::Voters("m".into(), 2, page)),
    );
    let tip = |c: &ChatScene| {
        let row = &c.rooms[0].messages[0];
        row.poll_tip(&c.poll_place(0), Part::Answer(1))
            .unwrap()
            .words()
    };
    assert_eq!(tip(&c), "ADA, OLA, KUBA i 2 inne osoby");
    point(&mut c, Part::Change);
    point(&mut c, Part::Answer(1));
    assert!(asked(&mut c).is_none(), "the names are kept");
    post(&mut c, poll(&[("Tak", 0), ("Nie", 6)], 6, &[2]), false);
    assert!(asked(&mut c).is_some_and(|(_, op)| ask(op)));
    assert_eq!(tip(&c), web!("poll.voters.loading"));
}

#[test]
fn the_author_and_a_moderator_end_it_after_a_question() {
    let mut c = scene(1280);
    let voted = || poll(&[("Tak", 1), ("Nie", 0)], 1, &[1]);
    post(&mut c, voted(), false);
    assert!(!parts(&c).contains(&Part::End));
    c.composer_permissions(vec!["manageMessages".into()]);
    c.polls_at(0, at("2026-12-21T11:00:01Z"));
    assert!(parts(&c).contains(&Part::End));
    c.composer_permissions(vec![]);
    post(&mut c, voted(), true);
    press(&mut c, Part::End);
    assert!(c.tools.is_open() && c.take_action().is_none());
}

#[test]
fn the_card_is_as_tall_as_the_browsers() {
    let now = at("2026-12-21T11:00:00Z");
    let tall = |p: &Poll, w| layout(p, &Card::new(true, now), w).height;
    // 222.85, 209.65 and, with a question of two lines, 324.7 px in Chrome,
    // under a margin of 4.
    assert_eq!(tall(&open(), 480), 227);
    assert_eq!(tall(&poll(&[("Tak", 2), ("Nie", 1)], 3, &[1]), 480), 214);
    let long = Poll {
        question: "Co zamawiamy na sobotnie spotkanie? Zaznacz wszystko, co zjesz, bo dzwonię"
            .into(),
        ..poll(&[("A", 1), ("B", 1), ("C", 1), ("D", 1)], 3, &[1])
    };
    assert_eq!(tall(&long, 480), 329);
    // Too narrow for one line, the buttons go under the words, at the right.
    let (p, c) = (open(), Card::new(true, now));
    let narrow = layout(&p, &c, 280);
    assert_eq!(narrow.height, 227 + 21);
    let last = narrow.buttons.last().unwrap().rect;
    assert_eq!(last.x + last.width as i32, 280 - 15);
    assert!(last.y > narrow.count.2 as i32 / 100 + 19);
}

#[test]
fn a_finger_gets_taller_answers_and_buttons() {
    let mut c = scene(1280);
    post(&mut c, open(), false);
    let mouse = height(&c);
    c.pointer_coarse(true);
    c.polls_at(0, at("2026-12-21T11:00:00Z"));
    // Three answers of 44 px for 36, and a foot of 36 px for 32.
    assert_eq!(height(&c), mouse + 3 * 8 + 4);
    let tall = |part| {
        let list = c.poll_controls(0).into_iter();
        { list }
            .find(|(k, _)| *k == Control::Poll(0, part))
            .map(|(_, r)| r.height)
    };
    assert_eq!(tall(Part::Answer(0)), Some(44));
    assert_eq!(tall(Part::Reveal), Some(36));
}

#[test]
fn the_ring_is_the_keyboards_alone() {
    let mut c = scene(1280);
    post(&mut c, open(), false);
    press(&mut c, Part::Answer(0));
    assert_eq!(c.focus.focused, Some(Control::Poll(0, Part::Answer(0))));
    assert_eq!(c.poll_place(0).focus, None, "a click draws no ring");
    c.event(Event::Tab { reverse: false }, 0);
    assert_eq!(c.poll_place(0).focus, None, "nor does Tab");
    c.event(Event::Key(Key::Right), 0);
    assert_eq!(c.poll_place(0).focus, Some(Part::Answer(0)));
}

#[test]
fn a_bar_grows_to_its_new_share_and_rests() {
    use stellarr_ui::motion::Reduce;
    for (reduce, moves) in [(Reduce::Off, true), (Reduce::System, false)] {
        let mut c = scene(1280);
        let mut s = Surface::new(420, 260);
        let mut draw = |c: &ChatScene, now| {
            let place = Place {
                w: 420,
                ..Default::default()
            };
            s.frame(now, reduce);
            c.paint_poll(&mut s, &c.rooms[0].messages[0], &place);
            s.next_frame()
        };
        post(&mut c, poll(&[("Tak", 1), ("Nie", 3)], 4, &[1]), false);
        assert_eq!(draw(&c, 1000), None, "the first results do not grow");
        post(&mut c, poll(&[("Tak", 2), ("Nie", 3)], 5, &[1]), false);
        assert_eq!(draw(&c, 2000), moves.then_some(2000));
        assert_eq!(draw(&c, 2070), moves.then_some(2070));
        assert_eq!(draw(&c, 2140), None);
    }
}

#[test]
fn times_and_counts_read_as_on_the_web() {
    let now = at("2026-12-21T11:00:00Z");
    let left = |end: &str| left_words(at(end), now);
    assert_eq!(left("2026-12-21T11:00:10Z"), "została 1 min");
    assert_eq!(left("2026-12-21T11:58:01Z"), "zostało 59 min");
    assert_eq!(left("2026-12-21T12:00:00Z"), "została 1 godz.");
    assert_eq!(left("2026-12-22T10:00:00Z"), "zostały 23 godz.");
    assert_eq!(left("2026-12-23T10:59:00Z"), "zostało 47 godz.");
    assert_eq!(left("2026-12-23T11:00:00Z"), "zostały 2 dni");
    let zone = clock::TimeZone::get("Europe/Warsaw").unwrap();
    let ended = |end: &str| ended_words(at(end), now, &zone);
    assert_eq!(ended("2026-12-21T08:05:00Z"), "zakończona dziś o 09:05");
    assert_eq!(ended("2026-12-20T22:59:00Z"), "zakończona wczoraj o 23:59");
    assert_eq!(
        ended("2026-12-19T22:59:00Z"),
        "zakończona 19 grudnia o 23:59"
    );
    let mut p = poll(&[("Tak", 2), ("Nie", 2)], 3, &[]);
    assert_eq!(count_words(&p), "3 głosy");
    p.multiple = true;
    assert_eq!(count_words(&p), "3 osoby");
    assert_eq!(
        (share(2, 3), share(1, 3), share(1, 8), share(0, 0)),
        (67, 33, 13, 0)
    );
    assert!(
        p.answers.iter().all(|a| leading(&p, a)),
        "a tie leads together"
    );
}
