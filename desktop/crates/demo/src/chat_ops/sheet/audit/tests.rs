use super::super::tests::{ADMIN, act, choose, click, opened, press};
use super::*;
use crate::accessibility::{Snapshot, Target};
use stellarr_client::from_json;

const LOG: &str = r##"[
{"id":"a6","at":"2026-12-04T12:00:00Z","summary":"s","actor":{"id":"zofia","displayName":"Zofia"},"action":"member.role",
 "target":{"type":"member","name":"Kuba"},
 "changes":[{"field":"role","from":"Członek","to":"Moderator","fromColor":"#8b7cf6","toColor":"#1a9fff"}]},
{"id":"a5","at":"2026-12-04T11:00:00Z","summary":"s","actor":{"id":"luk","displayName":"Łukasz"},"action":"role.update",
 "target":{"type":"role","name":"Moderator"},
 "changes":[{"field":"permissions","added":["manageBans","teleport"],"removed":["connect"]},{"field":"color","from":"#8b7cf6","to":"#1a9fff"}]},
{"id":"a4","at":"2026-12-03T12:00:00Z","summary":"s","actor":{"id":"adam","displayName":"Adam"},"action":"channel.update",
 "target":{"type":"channel","name":"ogólny"},"changes":[{"field":"section","from":null,"to":"Głosowe"}]},
{"id":"a3","at":"2026-12-03T11:00:00Z","summary":"Zofia zmienia nazwę","actor":{"id":"zofia","displayName":"Zofia"}},
{"id":"a2","at":"2026-12-03T10:00:00Z","summary":"Zmieniono nazwę serwera","actor":{"id":"zofia","displayName":"Zofia"}},
{"id":"a1","at":"2026-12-03T09:00:00Z","summary":"s","action":"emoji.create","target":{"type":"emoji","name":"zaba"}}
]"##;

/// The log's pane holding `entries`, with nothing on its way.
fn log(entries: Vec<Entry>) -> ChatScene {
    let mut s = opened(1280, 800, ADMIN, "me", Pane::Audit);
    s.sheet.audit = None;
    s.sheet.newest_entries(entries);
    s
}
fn page(count: usize, newest: usize) -> Vec<Entry> {
    let entry = |n: usize| {
        let (hour, minute) = (n / 60, n % 60);
        format!(
            r#"{{"id":"e{n}","at":"2026-12-03T{hour:02}:{minute:02}:00Z","summary":"s","action":"server.update"}}"#
        )
    };
    let rows: Vec<_> = (0..count).map(|i| entry(newest - i)).collect();
    from_json(&format!("[{}]", rows.join(",")))
}
fn ids(s: &ChatScene) -> Vec<String> {
    let rows = s.sheet.audit.iter().flatten();
    rows.map(|e| e.id.clone()).collect()
}
/// What a reader hears of the entries on the pane.
fn lines(s: &ChatScene) -> Vec<Said> {
    let paint = s.sheet_frame().paint;
    let said = paint.iter().filter_map(|p| match p {
        Paint::Own(_, own) => Some(own.said()),
        _ => None,
    });
    said.filter(|s| !s.name.is_empty()).collect()
}
fn pick(s: &mut ChatScene, slot: usize, label: &str) {
    choose(s, slot, |o| o.label == label);
}
fn older_sent(s: &mut ChatScene) -> Option<String> {
    match s.take_action() {
        Some(Action::Chat(0, Op::Admin(Request::Access(Access::Audit(before))))) => before,
        _ => None,
    }
}
fn read(entries: Vec<Entry>) -> ResultView {
    ResultView::Admin(Panel::Access(Rules::Audit(entries)))
}

#[test]
fn days_and_times_are_the_readers_own() {
    let now: Timestamp = "2026-12-21T10:00:00Z".parse().unwrap();
    let late = "2026-12-20T23:30:00Z";
    let warsaw = TimeZone::get("Europe/Warsaw").unwrap();
    assert_eq!(day_of(late, now, &warsaw), web!("srv.audit.today"));
    assert_eq!(time_of(late, &warsaw), "00:30");
    assert_eq!(
        day_of(late, now, &TimeZone::UTC),
        web!("srv.audit.yesterday")
    );
    let before = "2026-12-01T12:00:00Z";
    assert_eq!(day_of(before, now, &warsaw), clock::short_date(before));
    assert_eq!(day_of("?", now, &warsaw), "");
}

#[test]
fn a_sentence_has_who_and_to_whom_in_bold() {
    let rows: Vec<Entry> = from_json(LOG);
    let bold = |e: &Entry| -> Vec<String> {
        let line = Line::of(e, false, &TimeZone::UTC);
        line.spans
            .into_iter()
            .filter(|s| s.1)
            .map(|s| s.0)
            .collect()
    };
    assert_eq!(bold(&rows[0]), ["Zofia", "Kuba"]);
    assert_eq!(bold(&rows[2]), ["Adam", "#ogólny"]);
    assert_eq!(bold(&rows[5]), [web!("srv.audit.unknownActor"), ":zaba:"]);
    // An older line is what the server wrote, with who only if it lacks them.
    let plain = |e| Line::of(e, false, &TimeZone::UTC);
    assert_eq!(plain(&rows[3]).meta, "11:00");
    assert_eq!(plain(&rows[4]).meta, "10:00 · Zofia");
    assert_eq!(
        plain(&rows[4]).spans,
        [("Zmieniono nazwę serwera".to_owned(), false)]
    );
}

#[test]
fn a_long_sentence_breaks_within_its_width_and_keeps_its_words() {
    let spans = [
        ("Ola".to_owned(), true),
        (" zmienia rolę osoby ".to_owned(), false),
        (
            "Aleksandra-Maria-Konstancja z bardzo długą nazwą".to_owned(),
            true,
        ),
    ];
    let room = 90;
    let lines = wrapped(&spans, SAID, room);
    assert!(lines.len() > 3);
    for line in &lines {
        for run in line {
            let end = run.x + SAID.of(run.bold).run_advance(&run.text);
            assert!(end <= u64::from(room) * 64, "{run:?}");
        }
    }
    let words = |t: &str| t.split_whitespace().collect::<String>();
    let all: String = lines.iter().flatten().map(|r| r.text.as_str()).collect();
    let said: String = spans.iter().map(|s| s.0.as_str()).collect();
    assert_eq!(words(&all), words(&said));
}

#[test]
fn a_line_opens_to_what_changed() {
    let mut s = log(from_json(LOG));
    let opens = |a: &Act| matches!(a, Act::OpenEntry(id) if id == "a5");
    let closed = s.sheet_frame().max;
    let hit = act(&s, opens);
    click(&mut s, hit.clone());
    assert!(s.sheet_frame().max > closed);
    let said = lines(&s)
        .into_iter()
        .find(|l| l.open == Some(true))
        .unwrap();
    let detail = said.detail;
    assert!(detail.contains("+ teleport"), "{detail}");
    assert!(detail.contains(permission_name("connect")), "{detail}");
    let colour = format!("#8b7cf6 {} #1a9fff", web!("srv.audit.changedTo"));
    assert!(detail.ends_with(&colour), "{detail}");
    // A reader is told the same.
    let tree = Snapshot::new(1., None, Some(&s));
    let row = tree
        .items
        .iter()
        .find(|i| i.node.is_expanded() == Some(true))
        .unwrap();
    assert!(matches!(row.target(), Target::SheetStop(_)));
    assert_eq!(row.node.description(), Some(detail.as_str()));
    click(&mut s, hit);
    assert_eq!(s.sheet_frame().max, closed);
    let named = &lines(&s)[2].name;
    assert!(
        named.starts_with("Adam") && named.contains("ogólny"),
        "{named}"
    );
    // Lines that say all there is do not open.
    let targets = s.sheet_frame().targets;
    let rows = targets.iter();
    let rows = rows.filter(|t| matches!(t.1, Hit::Act(Act::OpenEntry(_))));
    assert_eq!(rows.count(), 3);
}

#[test]
fn filters_offer_what_occurs_and_can_be_cleared() {
    let mut s = log(from_json(LOG));
    let labels = |s: &ChatScene, slot| -> Vec<String> {
        let options = s.audit_options(slot).into_iter();
        options.map(|o| o.label).collect()
    };
    assert_eq!(
        labels(&s, WHO),
        [web!("srv.audit.everyone"), "Adam", "Łukasz", "Zofia"]
    );
    assert_eq!(
        labels(&s, WHAT),
        [
            web!("srv.audit.all"),
            web!("srv.audit.kind.channels"),
            web!("srv.audit.kind.roles"),
            web!("srv.audit.kind.members"),
            web!("srv.audit.kind.emoji"),
        ]
    );
    pick(&mut s, WHO, "Zofia");
    assert_eq!(lines(&s).len(), 3);
    pick(&mut s, WHAT, web!("srv.audit.kind.members"));
    assert_eq!(lines(&s).len(), 1);
    pick(&mut s, WHAT, web!("srv.audit.kind.emoji"));
    assert!(lines(&s).is_empty());
    press(&mut s, |a| *a == Act::ClearFilters);
    assert_eq!(lines(&s).len(), 6);
}

#[test]
fn older_entries_follow_and_a_failed_page_can_be_asked_for_again() {
    let mut s = log(page(PAGE, 200));
    press(&mut s, |a| *a == Act::Older);
    assert_eq!(older_sent(&mut s).as_deref(), Some("2026-12-03T02:31:00Z"));
    // One page at a time.
    press(&mut s, |a| *a == Act::Older);
    assert!(s.take_action().is_none());
    s.chat_result(0, ResultView::Error("Brak połączenia."));
    let failed = |s: &ChatScene| {
        let blocks = s.blocks();
        let mut alerts = blocks.iter().filter_map(|b| match b {
            Block::Alert(text) => Some(text.as_str()),
            _ => None,
        });
        alerts.any(|t| t == web!("srv.audit.olderFailed"))
    };
    assert!(failed(&s) && s.sheet.error.is_empty());
    press(&mut s, |a| *a == Act::Older);
    assert!(older_sent(&mut s).is_some());
    s.chat_result(0, read(page(3, 150)));
    assert!(!failed(&s));
    assert_eq!(ids(&s).len(), PAGE + 3);
    // A short page is the last one.
    let more = |s: &ChatScene| {
        let targets = s.sheet_frame().targets;
        targets.iter().any(|t| t.1 == Hit::Act(Act::Older))
    };
    assert!(!more(&s));
}

#[test]
fn the_newest_page_is_read_as_the_pane_opens_over_what_was_read() {
    let mut s = log(page(PAGE, 200));
    s.sheet.older_entries(page(3, 150));
    click(&mut s, Hit::Nav(Pane::Bans));
    click(&mut s, Hit::Nav(Pane::Audit));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(
            0,
            Op::Admin(Request::Access(Access::Audit(None)))
        ))
    ));
    // Two were added since; the older ones stay under them.
    s.chat_result(0, read(page(PAGE, 202)));
    let all: Vec<_> = (148..=202).rev().map(|n| format!("e{n}")).collect();
    assert_eq!(ids(&s), all);
    assert!(!s.sheet.audit_more);
    // More than a page was added: what lies between is not known.
    s.sheet.newest_entries(page(PAGE, 600));
    assert_eq!(ids(&s).len(), PAGE);
    assert!(s.sheet.audit_more);
}

/// A row takes 64.6875 px in Chrome with the line over it, so a log of whole
/// pixels ran away from the page by one with every row and a half.
#[test]
fn eight_lines_come_out_as_tall_as_in_the_browser() {
    let s = log(page(9, 400));
    let tops: Vec<_> = (s.sheet_frame().paint.iter())
        .filter_map(|p| match p {
            Paint::Own(r, own) if !own.said().name.is_empty() => Some(r.y),
            _ => None,
        })
        .collect();
    assert_eq!(tops.len(), 9);
    // 517.5 px, from any part of a pixel.
    let far = tops[8] - tops[0];
    assert!((517..=518).contains(&far), "{far}");
}

/// Chrome's lists over the log are 42.39 px tall, and the fraction goes to
/// what is under them.
#[test]
fn the_filters_hand_on_what_their_pixels_leave_out() {
    let mut f = log(vec![]).sheet_frame();
    f.rest = 0;
    let fields = [(WHO, String::new()), (WHAT, String::new())];
    let high = Box::new(Filters { fields }).place(&mut f, Rect::new(0, 0, 700, 0));
    // 42.39 and the 22 px under them.
    assert_eq!((high, f.spare), (64, 25));
}
