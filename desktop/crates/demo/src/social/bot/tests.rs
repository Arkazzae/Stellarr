use super::*;
use crate::accessibility::Snapshot;
use crate::chat_ops::confirm::Words;
use crate::social::composer::{dm_plain, dm_press};
use crate::social::tests::{person, row_of, state};
use accesskit::Role;
use serde_json::json;
use stellarr_client::chat_ops::ResultView;
use stellarr_client::chat_ops::admin::commands::{Unanswered, Why};
use stellarr_client::live::Heard;
use stellarr_client::social::{Encryption, Operator};
use talk::RowPart;

const HELIUM: &str = "helium-row";
const PAGE: &str = "https://example.org/boty";

fn helium() -> User {
    User {
        id: HELIUM.into(),
        username: "bot:4f1c".into(),
        display_name: "Helium".into(),
        ..Default::default()
    }
}
fn said(id: &str, author: User, content: &str) -> Message {
    Message {
        id: id.into(),
        channel_id: "dm".into(),
        author,
        content: content.into(),
        created_at: format!("2026-12-19T18:0{}:00Z", &id[1..]),
        encrypted: None,
        decrypted: false,
        system: None,
        attachments: vec![],
    }
}
fn list(available: bool) -> State {
    let mut list = state();
    let c = &mut list.conversations[0];
    c.peer = helium();
    c.encryption = Some(Encryption {
        state: "off".into(),
        requested_by_id: None,
        enabled_at: None,
        current_epoch_id: None,
    });
    c.program = Some(Box::new(Bot {
        slug: "helium".into(),
        operator: Operator {
            name: "Domowe Boty".into(),
            url: Some(PAGE.into()),
        },
        available,
    }));
    list
}
/// The conversation with a bot, open, where calls can be made.
fn talk(w: u32, h: u32, available: bool) -> ChatScene {
    let mut scene = dm_plain(w, h);
    scene.me_id("leon".into());
    scene.voice = Some(stellarr_client::voice::fixture());
    let page = Page {
        messages: vec![
            said("m1", person("leon"), "Co dziś w planach?"),
            said("m2", helium(), "Spacer o osiemnastej."),
            said("m3", person("leon"), "A jutro?"),
        ],
        next_cursor: None,
    };
    scene.social_result(View::Conversation(list(available), "dm".into(), page));
    scene.take_action();
    scene
}
/// What a reader of the screen is told, one thing after another.
fn told(scene: &ChatScene) -> Vec<String> {
    let tree = Snapshot::new(1., None, Some(scene));
    let words = tree.items.iter().map(|i| {
        let n = &i.node;
        let said = [n.label(), n.value(), n.description()];
        said.into_iter().flatten().collect::<Vec<_>>().join(", ")
    });
    words.collect()
}
fn tells(scene: &ChatScene, words: &str) -> bool {
    told(scene).iter().any(|said| said.contains(words))
}
fn offers(scene: &ChatScene, b: impl Fn(&Button) -> bool) -> bool {
    scene.social_buttons().iter().any(|(on, ..)| b(on))
}
/// Presses the control a reader hears as `words`.
fn press(scene: &mut ChatScene, words: &str) {
    let tree = Snapshot::new(1., None, Some(scene));
    let on = |i: &&crate::accessibility::Item| {
        i.node.role() == Role::Button && i.node.label() == Some(words)
    };
    let found = tree.items.iter().find(on).expect(words);
    assert!(found.focus(None, Some(scene)));
    scene.event(Event::Key(Key::Enter), 0);
}

#[test]
fn a_bot_is_nobody_to_call_or_to_befriend_and_nothing_is_encrypted() {
    let mut scene = talk(1440, 900, true);
    let calls = |b: &Button| matches!(b, Button::Call | Button::Camera | Button::Refused(_));
    assert!(!offers(&scene, calls));
    // The panel has who runs it and the way to be rid of it, no more.
    let u = scene.shown_person().expect("the panel is open");
    let rows: Vec<_> = scene.profile_rows(u).into_iter().map(|r| r.label).collect();
    assert_eq!(rows, [web!("common.block")]);
    let top = "Bez szyfrowania od końca do końca. To, co tu piszesz, trafia do";
    for there in ["O tym bocie", "@helium", "Domowe Boty", PAGE, top] {
        assert!(tells(&scene, there), "{there}: {:?}", told(&scene));
    }
    let of_it = |said: &&String| said.contains("Helium");
    for said in told(&scene).iter().filter(of_it) {
        let presence = [web!("presence.online"), web!("presence.offline")];
        assert!(!presence.iter().any(|word| said.contains(word)), "{said}");
    }
    assert!(!tells(&scene, "bot:4f1c"));
    dm_press(&mut scene, Button::Operator);
    assert_eq!(scene.take_action(), Some(Action::OpenWeb(PAGE.into())));
    // What is sent by the clock would call nobody.
    assert!(scene.dm_schedule_place().is_none() && scene.row_shown());
}

#[test]
fn what_a_bot_may_no_longer_answer_is_only_read() {
    let mut scene = talk(1280, 800, false);
    assert!(!scene.row_shown());
    assert!(tells(&scene, "Helium jest teraz niedostępny."));
    row_of(&scene, "m2");
    // It may again: the field is back with the list that says so.
    scene.social_result(View::Sync(list(true)));
    assert!(scene.row_shown());
    assert!(!tells(&scene, "niedostępny"));
}

#[test]
fn the_line_that_a_bot_writes_goes_with_its_answer_its_end_or_its_time() {
    let mut scene = talk(1280, 800, true);
    let view = |scene: &ChatScene| scene.private_front().unwrap().view.height;
    let whole = view(&scene);
    let hears = |scene: &mut ChatScene, talk: &str, id: &str| {
        scene.on_private_typing(talk, id.into(), "Helium".into(), 5000)
    };
    assert!(!hears(&mut scene, "elsewhere", HELIUM));
    assert!(!hears(&mut scene, "dm", "maja"));
    let writes = |scene: &mut ChatScene| {
        assert!(hears(scene, "dm", HELIUM));
        assert!(tells(scene, "Helium pisze…"));
        assert!(view(scene) < whole, "the line has a place of its own");
    };
    let quiet = |scene: &ChatScene| {
        assert!(!tells(scene, "Helium pisze…"));
        assert_eq!(view(scene), whole);
    };
    writes(&mut scene);
    scene.incoming(said("m4", helium(), "Jutro nic."));
    quiet(&scene);
    writes(&mut scene);
    scene.hear(Heard::Unanswered(end("m3", Why::Timeout)));
    quiet(&scene);
    writes(&mut scene);
    scene.tick(6000);
    quiet(&scene);
}
/// The server need not say which bot it was: there is only one.
fn end(message: &str, why: Why) -> Unanswered {
    Unanswered {
        id: format!("i-{message}"),
        message: message.into(),
        reply: false,
        conversation: Some("dm".into()),
        bot: None,
        why,
    }
}

#[test]
fn a_private_message_without_an_answer_says_so_until_the_note_is_closed() {
    let mut scene = talk(1280, 800, true);
    let tall = |scene: &ChatScene| {
        let front = scene.private_front().unwrap();
        front.timeline.tall(row_of(scene, "m1")).rounded()
    };
    let before = tall(&scene);
    let refused = Why::Declined(Some("Limit na dziś".into()));
    scene.hear(Heard::Unanswered(end("m1", refused)));
    let words = "Helium odmówił odpowiedzi.\nPowód podany przez bota: Limit na dziś";
    assert!(tells(&scene, words), "{:?}", told(&scene));
    assert!(tall(&scene) > before);
    // Read anew, the conversation still has it.
    scene.social_result(View::Sync(list(true)));
    let close = |scene: &ChatScene| {
        let mut all = scene.social_buttons().into_iter().map(|(b, ..)| b);
        all.find(|b| matches!(b, Button::Row(_, RowPart::Note(_))))
    };
    let cross = close(&scene).expect("a way to close it");
    dm_press(&mut scene, cross);
    assert!(close(&scene).is_none() && tall(&scene) == before);
}

/// Words a bot labels a link with do not hide where it goes, here as in a
/// channel. A person's do as they always did.
#[test]
fn a_bot_s_links_say_where_they_go() {
    let mut scene = talk(1280, 800, true);
    let link = format!("[tutaj]({PAGE})");
    scene.incoming(said("m4", helium(), &link));
    scene.incoming(said("m5", person("leon"), &link));
    let spoken = |id: &str| {
        let front = scene.private_front().unwrap();
        front.messages[row_of(&scene, id)].spoken_body()
    };
    assert!(spoken("m4").contains("example.org"), "{}", spoken("m4"));
    assert!(!spoken("m5").contains("example.org"), "{}", spoken("m5"));
}

#[test]
fn the_card_of_a_bot_that_answers_in_private_leads_to_its_conversation() {
    let mut scene = dm_plain(1280, 800);
    let card = |direct: bool| {
        let card = json!({"id": HELIUM, "name": "Helium", "kind": "bot", "active": true,
            "slug": "helium", "operator": null, "direct": direct});
        ResultView::Integration(Box::new(serde_json::from_value(card).unwrap()))
    };
    let words = "Napisz wiadomość";
    let anchor = || roster::Anchor::Fixed(Rect::new(300, 200, 40, 40));
    scene.open_bot(HELIUM.into(), "Helium".into(), anchor());
    scene.take_action();
    scene.chat_result(0, card(false));
    assert!(!tells(&scene, words));
    scene.open_bot(HELIUM.into(), "Helium".into(), anchor());
    scene.take_action();
    scene.chat_result(0, card(true));
    press(&mut scene, words);
    let opens = Action::Social(Op::Open(HELIUM.into()));
    assert_eq!(scene.take_action(), Some(opens));
    assert!(scene.shell.card.is_none());
}

#[test]
fn blocking_a_bot_asks_about_a_bot_and_lists_it_as_one() {
    let mut scene = talk(1440, 900, true);
    dm_press(&mut scene, Button::Ask(Op::Block(HELIUM.into())));
    assert!(tells(&scene, Words::block_bot().title) && tells(&scene, "@helium"));
    scene.answer_in_private(true);
    let blocked = Action::Social(Op::Block(HELIUM.into()));
    assert_eq!(scene.take_action(), Some(blocked));
    let mut without = State::default();
    without.blocked.push(helium());
    scene.social_result(View::List(without));
    scene.social.leave_conversation();
    scene.social.home.tab = Tab::Blocked;
    let words = "nie napiszesz do niego prywatnie";
    assert!(tells(&scene, words), "{:?}", told(&scene));
    assert!(!tells(&scene, "bot:4f1c"));
    // Its name leads to its own card, not to a person's.
    dm_press(&mut scene, Button::Profile(HELIUM.into()));
    use stellarr_client::chat_ops::Op::BotCard;
    let asks = scene.take_action();
    assert!(matches!(asks, Some(Action::Chat(_, BotCard(id))) if id == HELIUM));
}
