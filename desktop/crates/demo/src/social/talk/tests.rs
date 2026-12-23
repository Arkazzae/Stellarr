//! A conversation's rows against what the web's transcript does with them.
use super::super::tests::{chat, page, person, row_of, state, words_of};
use super::*;
use crate::accessibility::Snapshot;
use crate::chat_ops::clip_tests::{held, player, wave};
use crate::chat_ops::saves::Save;
use crate::select::List;
use crate::select::tests::{clicks, copied, drag, place};
use stellarr_client::chat_ops::saves::Step;
use stellarr_client::images::Wants;
use stellarr_client::media::{Fetched, Source};
use stellarr_client::social::Encryption;

fn message(id: &str, minute: usize, words: &str) -> Message {
    let (day, hour) = (1 + minute / 1440, minute / 60 % 24);
    Message {
        id: id.into(),
        channel_id: "dm".into(),
        author: person("maja"),
        content: words.into(),
        created_at: format!("2026-11-{day:02}T{hour:02}:{:02}:00Z", minute % 60),
        encrypted: None,
        decrypted: false,
        system: None,
        attachments: vec![],
    }
}
/// `count` messages a minute apart, the first one at `from`.
fn history(prefix: &str, from: usize, count: usize) -> Vec<Message> {
    (0..count)
        .map(|n| message(&format!("{prefix}{n}"), from + n, "Wiadomość"))
        .collect()
}
fn part(messages: Vec<Message>, cursor: Option<&str>) -> Page {
    Page {
        messages,
        next_cursor: cursor.map(Into::into),
    }
}
fn file(id: &str, kind: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id, "name": format!("{id}.bin"), "contentType": kind,
        "size": 512, "width": 320, "height": 200
    })
}
/// A conversation without encryption.
fn open(messages: Vec<Message>, cursor: Option<&str>) -> ChatScene {
    let mut scene = chat();
    scene.open_social();
    scene.take_action();
    scene.social_result(plain(messages, cursor));
    scene.give_field_keys(true);
    scene
}
/// The server's answer with that conversation.
fn plain(messages: Vec<Message>, cursor: Option<&str>) -> View {
    let mut list = state();
    list.conversations[0].encryption = Some(Encryption {
        state: "off".into(),
        requested_by_id: None,
        enabled_at: None,
        current_epoch_id: None,
    });
    View::Conversation(list, "dm".into(), part(messages, cursor))
}
fn row<'a>(scene: &'a ChatScene, id: &str) -> &'a Row {
    &scene.private_front().unwrap().messages[row_of(scene, id)]
}
fn press_at(scene: &mut ChatScene, (x, y): (i32, i32)) {
    for e in [Event::Move(x, y), Event::Down, Event::Up] {
        scene.event(e, 0);
    }
}
fn press_words(scene: &mut ChatScene, id: &str) {
    let at = words_of(scene, id);
    press_at(scene, at);
}
/// Where a part of the player under message `id` takes the pointer.
fn clip(scene: &ChatScene, id: &str, part: ClipPart) -> Rect {
    let wanted = RowPart::Clip(0, part);
    let mut controls = scene.social_buttons().into_iter();
    controls
        .find(|(b, ..)| matches!(b, Button::Row(of, at) if of.text() == id && *at == wanted))
        .map(|(_, r, _)| r)
        .unwrap_or_else(|| panic!("no {part:?} under {id}"))
}
fn press_clip(scene: &mut ChatScene, id: &str, part: ClipPart) {
    let r = clip(scene, id, part);
    press_at(scene, (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2));
}
/// The wheel over the messages.
fn wheel(scene: &mut ChatScene, delta: i64) {
    let view = scene.private_front().unwrap().view;
    scene.event(Event::Move(view.x + 100, view.y + 100), 0);
    scene.event(Event::Scroll(delta), 0);
}
/// The page a scene asks for, by its cursor.
fn asked(scene: &mut ChatScene) -> Option<String> {
    match scene.take_action()? {
        Action::Social(Op::Read(id, cursor)) if id == "dm" => cursor,
        other => panic!("{other:?}"),
    }
}
/// Every other pixel or so of the messages.
fn points(scene: &ChatScene) -> Vec<(i32, i32)> {
    let view = scene.front().view;
    let xs = (view.x + 4..view.x + view.width as i32).step_by(37);
    xs.flat_map(|x| {
        let ys = (view.y + 3..view.y + view.height as i32).step_by(19);
        ys.map(move |y| (x, y))
    })
    .collect()
}

#[test]
fn a_hidden_word_shows_once_it_is_pressed_and_stays_open() {
    let mut scene = open(vec![message("1", 0, "||tajne|| słowo")], None);
    let covered = |scene: &ChatScene| !row(scene, "1").spoken_body().contains("tajne");
    assert!(covered(&scene));
    press_words(&mut scene, "1");
    assert!(!covered(&scene));
    // What arrives after it, and a narrower window, leave it open.
    scene.incoming(message("2", 1, "Jesteś?"));
    scene.resize(700, 640);
    assert!(!covered(&scene));
    press_words(&mut scene, "1");
    assert!(!covered(&scene), "uncovered for good, as on the web");
}

#[test]
fn the_keyboard_and_a_reader_reach_what_a_message_holds() {
    use accesskit::Role;
    let words = "[strona](https://example.org/a) i ||tajne||";
    let mut scene = open(vec![message("1", 0, words)], None);
    let id = row(&scene, "1").private().unwrap().id().clone();
    let (link, hidden) = (Stop::Link(0), Stop::Spoiler(0));
    let mut walk = vec![];
    for _ in 0..60 {
        scene.event(Event::Tab { reverse: false }, 0);
        if let Some(Button::Row(of, part)) = &scene.social.home.focus
            && !walk.contains(part)
        {
            assert_eq!(*of, id);
            walk.push(*part);
        }
    }
    use RowPart::{Author, Word};
    assert_eq!(
        walk,
        [Author(true), Author(false), Word(link), Word(hidden)]
    );
    // Read after the message, in the log and before the field.
    let on = |scene: &mut ChatScene, stop| {
        scene.social.home.focus = Some(Button::Row(id.clone(), Word(stop)));
    };
    on(&mut scene, link);
    let tree = Snapshot::new(1., None, Some(&scene)).items;
    let role = |role| tree.iter().position(|i| i.node.role() == role).unwrap();
    let log = role(Role::Log);
    let inside: Vec<_> = tree.iter().filter(|i| i.inside == Some(log)).collect();
    let last = &inside[inside.len() - 5..];
    let roles: Vec<_> = last.iter().map(|i| i.node.role()).collect();
    use Role::{Button as Press, Label, Link};
    assert_eq!(roles, [Label, Press, Press, Link, Press]);
    assert_eq!(last[3].node.label(), Some("strona"));
    assert_eq!(last[4].node.label(), Some(web!("message.spoiler")));
    assert!(last[3].focused && log < role(Role::MultilineTextInput));
    // The language of a draft that is code stands with the field too.
    scene.toggle_code();
    let tree = Snapshot::new(1., None, Some(&scene)).items;
    let within =
        |i: &crate::accessibility::Item| i.inside.is_some_and(|k| tree[k].node.role() == Role::Log);
    let last = tree.iter().rposition(within).unwrap();
    let name = crate::composer::writing_name(Control::Language);
    let language = tree.iter().position(|i| i.node.label() == name);
    assert!(last < language.unwrap());
    // Tab stays in the code, so a reader is told the way out.
    let field = tree
        .iter()
        .rfind(|i| i.node.role() == Role::MultilineTextInput);
    let told = field.and_then(|i| i.node.description()).unwrap();
    assert!(told.contains("Escape"), "{told}");
    scene.toggle_code();
    // The space bar uncovers a word and writes nothing; a link takes Enter.
    on(&mut scene, hidden);
    scene.event(Event::Text(" ".into()), 0);
    assert!(row(&scene, "1").spoken_body().contains("tajne"));
    on(&mut scene, link);
    scene.event(Event::Text(" ".into()), 0);
    assert!(scene.take_action().is_none() && scene.social.field.body.is_empty());
    scene.event(Event::Key(Key::Enter), 0);
    let there = Action::OpenWeb("https://example.org/a".into());
    assert_eq!(scene.take_action(), Some(there));
}

/// Where the dots of message `id` take the pointer.
fn dots(scene: &ChatScene, id: &str) -> Option<Rect> {
    let mut controls = scene.social_buttons().into_iter();
    controls
        .find(|(b, ..)| matches!(b, Button::Row(of, RowPart::More) if of.text() == id))
        .map(|(_, r, _)| r)
}
fn press_dots(scene: &mut ChatScene, id: &str) {
    let r = dots(scene, id).unwrap();
    press_at(scene, (r.x + 20, r.y + r.height as i32 / 2));
}
/// What the phone's sheet lists, its cross first.
fn listed(scene: &ChatScene) -> Vec<&'static str> {
    let (_, stops) = scene.action_sheet_nodes().unwrap_or_default();
    stops.into_iter().map(|stop| stop.1).collect()
}

#[test]
fn a_phones_dots_open_what_a_message_offers() {
    use accesskit::Role;
    let mut said = vec![message("1", 0, "Hej"), message("2", 1, "Zobacz")];
    said[1].attachments = vec![file("p", "image/png")];
    let mut scene = open(said, None);
    // They keep 34 px of every message, up to the width a phone ends at.
    let taken = |scene: &ChatScene| {
        let f = scene.private_front().unwrap();
        f.view.width - f.bar - 2 * f.pad as u32 - 52 - f.column
    };
    scene.resize(768, 720);
    assert!(dots(&scene, "1").is_none() && taken(&scene) == 0);
    scene.resize(420, 720);
    assert!(taken(&scene) == 34 && dots(&scene, "").is_none());
    // Short messages stand closer than the dots are tall: no two share a
    // pixel, and none lies on the words.
    let (first, second) = (dots(&scene, "1").unwrap(), dots(&scene, "2").unwrap());
    assert!(first.intersection(second).is_none());
    let front = scene.private_front().unwrap();
    assert!(first.x >= front.text() + front.column as i32);

    press_dots(&mut scene, "2");
    let (close, save) = (web!("common.close"), web!("common.download"));
    let (picture, link) = (web!("media.copyImage"), web!("media.copyImageLink"));
    let words = web!("message.action.copyText");
    assert_eq!(listed(&scene), [close, save, picture, link, words]);
    // Nothing behind it is read, and nothing is written there.
    let tree = Snapshot::new(1., None, Some(&scene)).items;
    let has = |role| tree.iter().any(|i| i.node.role() == role);
    assert!(has(Role::Dialog) && !has(Role::Log) && !has(Role::MultilineTextInput));
    scene.event(Event::Text("x".into()), 0);
    assert!(scene.social.field.body.is_empty());
    scene.press_sheet_action(words);
    assert_eq!(scene.take_action(), Some(Action::Copy("Zobacz".into())));

    // The dots have the keyboard again, which opens it and walks it too.
    let held = |scene: &ChatScene| {
        let on = Button::Row(PrivateId("2".into()), RowPart::More);
        listed(scene).is_empty() && scene.social.home.focus == Some(on)
    };
    assert!(held(&scene));
    scene.event(Event::Key(Key::Enter), 0);
    scene.event(Event::Tab { reverse: false }, 0);
    scene.event(Event::Key(Key::Enter), 0);
    let saved = scene.take_action();
    assert!(matches!(saved, Some(Action::Social(Op::SaveFile(f))) if f.id == "p"));
    // Escape and a press beside it close it and do nothing else.
    scene.event(Event::Key(Key::Enter), 0);
    assert!(!listed(&scene).is_empty());
    scene.event(Event::Key(Key::Escape), 0);
    assert!(held(&scene) && scene.social.conversation.is_some());
    press_dots(&mut scene, "2");
    let mut buttons = scene.social_buttons().into_iter();
    let (_, menu, _) = buttons.find(|(b, ..)| *b == Button::Drawer).unwrap();
    press_at(&mut scene, (menu.x + 10, menu.y + 10));
    assert!(held(&scene) && scene.take_action().is_none());
    assert!(!scene.social.home.drawer);
}

#[test]
fn the_dots_are_a_stop_by_name_and_their_sheet_goes_with_the_message() {
    use accesskit::HasPopup;
    let mut scene = open(vec![message("1", 0, "Hej")], None);
    scene.resize(420, 720);
    let name = web!("message.actions");
    let tree = Snapshot::new(1., None, Some(&scene)).items;
    let named = |i: &&crate::accessibility::Item| i.node.label() == Some(name);
    let node = &tree.iter().find(named).unwrap().node;
    assert_eq!(node.has_popup(), Some(HasPopup::Dialog));
    press_dots(&mut scene, "1");
    assert_eq!(listed(&scene).len(), 2);
    // Sealed again, a message has nothing to copy, and its sheet is gone.
    let mut sealed = message("1", 0, "Hej");
    sealed.encrypted = Some(Default::default());
    scene.social_result(plain(vec![sealed], None));
    assert!(listed(&scene).is_empty() && dots(&scene, "1").is_none());
    scene.give_field_keys(true);
    scene.event(Event::Text("x".into()), 0);
    assert_eq!(scene.social.field.body, "x", "it takes no input either");
}

#[test]
fn a_link_opens_at_once_and_asks_only_when_its_words_name_another_place() {
    let words = "[strona](https://example.org/a)";
    let mut scene = open(vec![message("1", 0, words)], None);
    press_words(&mut scene, "1");
    let there = Action::OpenWeb("https://example.org/a".into());
    assert_eq!(scene.take_action(), Some(there));

    let words = "[bank.example](https://example.org/a)";
    let mut scene = open(vec![message("1", 0, words)], None);
    press_words(&mut scene, "1");
    assert!(scene.tools.is_open() && scene.take_action().is_none());
    // Nothing behind the question is read, and its answer opens the page.
    let tree = Snapshot::new(1., None, Some(&scene));
    let named = |i: &crate::accessibility::Item| {
        i.node.label() == Some("bank.example") || i.node.value() == Some("bank.example")
    };
    assert!(!tree.items.iter().any(named));
    let choices = scene.choice_labels();
    let open = choices.iter().position(|l| *l == "Otwórz w przeglądarce");
    for _ in 0..open.unwrap() {
        scene.event(Event::Key(Key::Down), 0);
    }
    scene.event(Event::Key(Key::Enter), 0);
    assert_eq!(
        scene.take_action(),
        Some(Action::OpenWeb("https://example.org/a".into()))
    );
    assert!(!scene.tools.is_open() && scene.social.open);
}

#[test]
fn a_message_that_is_a_gif_asks_for_it_only_when_it_may() {
    let page = "https://giphy.com/gifs/test-Xy1";
    let words = [page.into(), format!("Zobacz {page}"), format!("||{page}||")];
    let said = || -> Vec<_> {
        let each = words.iter().enumerate();
        each.map(|(i, words)| message(&i.to_string(), 10 * i, words))
            .collect()
    };
    let mut scene = open(said(), None);
    scene.gifs = crate::gifs::Browser::held();
    scene.refresh_private_gifs();
    let cards = |id| row(&scene, id).cards().len();
    assert_eq!(["0", "1", "2"].map(cards), [1, 0, 0]);
    // The account has GIPHY off: it hears of the message once this one GIF
    // is asked for, and the card leads to its page meanwhile.
    scene.tick_gifs(0);
    assert_eq!(scene.gifs.wanted(), None);
    let press = |scene: &mut ChatScene, part| {
        let wanted = |b: &Button| matches!(b, Button::Row(_, at) if *at == part);
        let mut buttons = scene.social_buttons().into_iter();
        let (_, r, _) = buttons.find(|(b, ..)| wanted(b)).unwrap();
        press_at(scene, (r.x + 3, r.y + 3));
    };
    press(&mut scene, RowPart::Card(1));
    assert_eq!(scene.take_action(), Some(Action::OpenWeb(page.into())));
    press(&mut scene, RowPart::Card(0));
    scene.tick_gifs(16);
    assert_eq!(scene.gifs.wanted(), Some("Xy1"));
    // The next time it is as it was.
    assert!(scene.leave_direct());
    scene.settle_talk();
    scene.open_social();
    scene.take_action();
    scene.social_result(plain(said(), None));
    scene.tick_gifs(32);
    assert_eq!(scene.gifs.wanted(), None);
    assert_eq!(row(&scene, "0").cards()[0].loads(), None);
}

#[test]
fn code_is_copied_whole_from_its_button() {
    let source = "fn main() {\n    let x = 1;\n}";
    let fence = "`".repeat(3);
    let words = format!("{fence}rust\n{source}\n{fence}");
    let mut scene = open(vec![message("1", 0, &words)], None);
    let words = scene.talk_words(row_of(&scene, "1"));
    let copy = Stop::Code(0, crate::inline::Button::Copy);
    let (_, boxes) = words.iter().find(|(stop, _)| *stop == copy).unwrap();
    press_at(&mut scene, (boxes[0].x + 9, boxes[0].y + 9));
    assert_eq!(scene.take_action(), Some(Action::Copy(source.into())));
}

/// What copying gives after a drag between two places in the words.
fn picked(scene: &mut ChatScene, ends: [(usize, &str, usize); 2]) -> Option<String> {
    let [from, to] = ends.map(|(i, text, k)| place(scene, List::Private, i, text, k));
    drag(scene, from, to);
    let opened = matches!(scene.take_action(), Some(Action::OpenWeb(_)));
    assert!(!opened, "a drag opens nothing");
    copied(scene)
}

#[test]
fn a_conversations_words_are_selected_as_a_channels() {
    let mut messages = history("a", 0, 30);
    messages[28].content = "Alfa beta gamma".into();
    messages[29].content = "Mapa [na stronie](https://example.org/a) i ||tajne|| tutaj".into();
    let mut scene = open(messages, None);
    let (over, under) = (row_of(&scene, "a28"), row_of(&scene, "a29"));
    // Over two messages, with nothing of what a spoiler hides.
    let ends = [(over, "beta", 0), (under, "tutaj", 3)];
    let text = "beta gamma\nMapa na stronie i  tut";
    assert_eq!(picked(&mut scene, ends).as_deref(), Some(text));
    // It stays on its words.
    wheel(&mut scene, -400);
    scene.incoming(message("b", 40, "Jesteś?"));
    scene.tick(80);
    assert_eq!(copied(&mut scene).as_deref(), Some(text));
    // A press in the field ends it.
    let mut buttons = scene.social_buttons().into_iter();
    let field = buttons.find(|(b, ..)| *b == Button::Input).unwrap().1;
    let middle = (field.x + field.width as i32 / 2, field.y + 20);
    clicks(&mut scene, middle, 1);
    assert_eq!(copied(&mut scene), None);
    // So does Ctrl+A in the field, and a dialog keeps the words under it to
    // itself.
    wheel(&mut scene, 10_000);
    assert_eq!(picked(&mut scene, ends).as_deref(), Some(text));
    scene.confirm_link("https://example.org/b".into());
    assert_eq!(copied(&mut scene), None);
    scene.event(Event::Key(Key::Escape), 0);
    assert_eq!(copied(&mut scene).as_deref(), Some(text));
    // Outside it Ctrl+A takes every message, as in a channel.
    scene.event(Event::Key(Key::SelectAll), 0);
    let all = copied(&mut scene).unwrap();
    assert!(all.starts_with("Wiadomość\n") && all.ends_with("\nJesteś?"));
    scene.give_field_keys(true);
    scene.event(Event::Key(Key::SelectAll), 0);
    assert_eq!(copied(&mut scene), None);
    // So does a press on a link, which opens it.
    wheel(&mut scene, 10_000);
    let link = place(&scene, List::Private, under, "stronie", 0);
    let ends = [(under, "stronie", 0), (under, "Mapa", 1)];
    assert_eq!(picked(&mut scene, ends).as_deref(), Some("apa na "));
    // An arrow with Shift carries it on.
    scene.event(Event::Extend(Key::Left), 0);
    assert_eq!(copied(&mut scene).as_deref(), Some("Mapa na "));
    scene.picked.clear();
    clicks(&mut scene, link, 1);
    let there = Action::OpenWeb("https://example.org/a".into());
    assert_eq!(scene.take_action(), Some(there));
}

#[test]
fn the_pointer_is_a_beam_over_a_conversations_words() {
    let words = "Mapa [strona](https://example.org/a)";
    let mut scene = open(vec![message("1", 0, words)], None);
    let i = row_of(&scene, "1");
    let at = |text| place(&scene, List::Private, i, text, 1);
    let (words, link) = (at("Mapa"), at("strona"));
    let beside = (link.0 + 400, link.1);
    for (at, cursor) in [
        (words, Cursor::Text),
        (link, Cursor::Pointer),
        (beside, Cursor::Default),
    ] {
        scene.event(Event::Move(at.0, at.1), 0);
        assert_eq!(scene.cursor(), cursor, "{at:?}");
    }
}

#[test]
fn nothing_stays_selected_of_a_conversation_that_locked_or_was_left() {
    let unlocked = || {
        let mut scene = chat();
        scene.open_social();
        scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        scene
    };
    let mut scene = unlocked();
    let i = row_of(&scene, "3");
    let ends = [(i, "Pamiętasz", 0), (i, "ten", 3)];
    let text = "Pamiętasz ten";
    assert_eq!(picked(&mut scene, ends).as_deref(), Some(text));
    scene.social_result(View::AccountChanged);
    assert_eq!(copied(&mut scene), None);
    let mut scene = unlocked();
    assert_eq!(picked(&mut scene, ends).as_deref(), Some(text));
    scene.social.open = false;
    scene.tick(80);
    assert_eq!(copied(&mut scene), None);
}

#[test]
fn the_keyboard_stops_in_the_words_of_a_message() {
    let words = "||tajne|| i [strona](https://example.org/a)";
    let mut scene = open(vec![message("1", 0, words)], None);
    let on = |scene: &ChatScene| match &scene.social.home.focus {
        Some(Button::Row(_, RowPart::Word(stop))) => Some(*stop),
        _ => None,
    };
    let tab = |scene: &mut ChatScene| {
        for _ in 0..40 {
            scene.event(Event::Tab { reverse: false }, 0);
            if on(scene).is_some() {
                return;
            }
        }
        panic!("no stop in the words");
    };
    tab(&mut scene);
    assert_eq!(on(&scene), Some(Stop::Spoiler(0)));
    scene.event(Event::Key(Key::Enter), 0);
    assert!(row(&scene, "1").spoken_body().contains("tajne"));
    tab(&mut scene);
    assert_eq!(on(&scene), Some(Stop::Link(0)));
    scene.event(Event::Key(Key::Enter), 0);
    let there = Action::OpenWeb("https://example.org/a".into());
    assert_eq!(scene.take_action(), Some(there));
}

#[test]
fn the_keyboard_stops_on_code_whose_words_are_the_pointers() {
    let mut scene = open(vec![message("1", 0, "```rs\nlet a = 1;\n```")], None);
    let words = scene.talk_words(row_of(&scene, "1"));
    let code = |(stop, boxes): &(Stop, Vec<Rect>)| (*stop == Stop::View(0)).then(|| boxes[0]);
    let r = words.iter().find_map(code).unwrap();
    // Past the padding and the line's number.
    scene.event(Event::Move(r.x + 55, r.y + 20), 0);
    assert_eq!(scene.cursor(), Cursor::Text);
    let controls = scene.social_buttons();
    let part = |b: &Button| matches!(b, Button::Row(_, RowPart::Word(Stop::View(0))));
    assert!(controls.iter().any(|(b, ..)| part(b)));
}

#[test]
fn older_pages_come_while_scrolling_and_leave_the_reader_in_place() {
    let mut scene = open(history("m", 600, 100), Some("c1"));
    let stands = |scene: &ChatScene, id: &str| {
        let front = scene.private_front().unwrap();
        front.row_end(row_of(scene, id))
    };
    let opens = |scene: &ChatScene| {
        let front = scene.private_front().unwrap();
        front.messages[0].private().unwrap().id().text().to_owned()
    };
    // Far from the top nothing is asked, and no intro claims a beginning.
    assert_eq!(asked(&mut scene), None);
    assert_eq!(opens(&scene), "m0");
    wheel(&mut scene, -100_000);
    assert_eq!(asked(&mut scene).as_deref(), Some("c1"));
    wheel(&mut scene, 5);
    assert_eq!(asked(&mut scene), None, "it is on its way");
    // An answer to a question from before goes to nobody.
    let late = View::Older("dm".into(), "c0".into(), part(history("x", 0, 3), None));
    scene.social_result(late);
    assert_eq!(opens(&scene), "m0");
    let stood = stands(&scene, "m0");
    let older = part(history("o", 400, 100), Some("c2"));
    scene.social_result(View::Older("dm".into(), "c1".into(), older));
    assert_eq!(opens(&scene), "o0");
    assert_eq!(stands(&scene, "m0"), stood);
    assert_eq!(asked(&mut scene), None, "the top is far again");

    // One that cannot be read is asked for again by the button, or by
    // coming back to the top, and not over and over by staying there.
    wheel(&mut scene, -100_000);
    assert_eq!(asked(&mut scene).as_deref(), Some("c2"));
    let failed = || View::NoOlder("dm".into(), "c2".into());
    scene.social_result(failed());
    wheel(&mut scene, 5);
    wheel(&mut scene, -5);
    assert_eq!(asked(&mut scene), None);
    let button = scene.older_place().unwrap();
    press_at(&mut scene, (button.x + 8, button.y + 8));
    assert_eq!(asked(&mut scene).as_deref(), Some("c2"));
    scene.social_result(failed());
    wheel(&mut scene, 1500);
    assert_eq!(asked(&mut scene), None);
    wheel(&mut scene, -1500);
    assert_eq!(asked(&mut scene).as_deref(), Some("c2"));
    // The last page brings the conversation's beginning with it.
    let first = part(history("f", 0, 100), None);
    scene.social_result(View::Older("dm".into(), "c2".into(), first));
    assert_eq!(opens(&scene), "");
    assert!(scene.older_place().is_none());
    wheel(&mut scene, -100_000);
    assert_eq!(asked(&mut scene), None);
}

#[test]
fn the_scrolling_keys_move_a_conversation_as_they_move_a_channel() {
    use crate::smooth::{LINE_STEP, page_step, smooth_scrolling};
    let mut scene = open(history("m", 600, 100), Some("c1"));
    let page = page_step(scene.private_front().unwrap().view.height);
    let above = |scene: &ChatScene| {
        let (at, end) = scene.talk_way();
        (end - at) as i64
    };
    // A page is the messages' with the caret in the field too, which has the
    // other keys to itself.
    scene.event(Event::Key(Key::PageUp), 0);
    assert_eq!(above(&scene), page);
    for key in [Key::Up, Key::Home, Key::Down, Key::End] {
        scene.event(Event::Key(key), 0);
        assert_eq!(above(&scene), page, "{key:?}");
    }
    scene.give_field_keys(false);
    scene.event(Event::Key(Key::Up), 0);
    assert_eq!(above(&scene), page + LINE_STEP);
    scene.event(Event::Key(Key::PageDown), 0);
    assert_eq!(above(&scene), LINE_STEP);
    scene.event(Event::Key(Key::End), 0);
    assert_eq!(above(&scene), 0);
    // They ease on a channel's curve, and no further than the end.
    smooth_scrolling(true);
    scene.event(Event::Key(Key::PageUp), 1000);
    assert_eq!(above(&scene), 0);
    assert!(scene.smooth_tick(1075));
    assert!((1..page).contains(&above(&scene)));
    assert!(!scene.smooth_tick(1150));
    assert_eq!(above(&scene), page);
    scene.event(Event::Key(Key::End), 2000);
    assert!(!scene.smooth_tick(2150));
    assert_eq!(above(&scene), 0);
    smooth_scrolling(false);
    // The first message brings the page before it.
    scene.take_action();
    scene.event(Event::Key(Key::Home), 3000);
    assert_eq!(scene.talk_way().0, 0.);
    assert_eq!(asked(&mut scene).as_deref(), Some("c1"));
}

#[test]
fn a_short_history_goes_on_asking_until_the_room_is_full() {
    let mut scene = open(history("m", 600, 3), Some("c1"));
    assert_eq!(asked(&mut scene).as_deref(), Some("c1"));
    let older = part(history("o", 400, 3), Some("c2"));
    scene.social_result(View::Older("dm".into(), "c1".into(), older));
    assert_eq!(asked(&mut scene).as_deref(), Some("c2"));
    let older = part(history("p", 0, 300), Some("c3"));
    scene.social_result(View::Older("dm".into(), "c2".into(), older));
    assert_eq!(asked(&mut scene), None);
    assert!(scene.social.talk_at_end());
}

#[test]
fn the_thumb_drags_the_messages_and_takes_its_room_only_while_they_overflow() {
    let short = open(history("m", 0, 2), None);
    let front = short.private_front().unwrap();
    assert_eq!((front.bar, short.talk_bar().is_none()), (0, true));
    let mut scene = open(history("m", 0, 120), None);
    let front = scene.private_front().unwrap();
    assert_eq!(front.strip().width + 8, front.view.width);
    let bar = scene.talk_bar().unwrap();
    let (x, y) = (bar.thumb().x + 4, bar.thumb().y + 5);
    scene.event(Event::Move(x, y), 0);
    scene.event(Event::Down, 0);
    // The hold goes on beside the bar.
    scene.event(Event::Move(x - 200, y - 90), 10);
    let at = scene.talk_bar().unwrap().at;
    assert_eq!(at, bar.under(bar.thumb().y - 90));
    assert!(!scene.social.talk_at_end());
    scene.event(Event::Up, 20);
    scene.event(Event::Move(x, y), 30);
    assert_eq!(scene.talk_bar().unwrap().at, at);
    // A press under the thumb turns a page.
    let bar = scene.talk_bar().unwrap();
    let foot = bar.track().y + bar.track().height as i32 - 2;
    scene.event(Event::Move(x, foot), 40);
    scene.event(Event::Down, 40);
    assert_eq!(scene.talk_bar().unwrap().at, bar.paged(foot));
}

#[test]
fn a_long_conversation_is_laid_out_once_and_drawn_by_the_screenful() {
    let mut scene = open(history("m", 0, 3000), None);
    // A row made anew has its words somewhere else.
    let made = |scene: &ChatScene| -> Vec<_> {
        let rows = scene.private_front().unwrap().messages.iter();
        rows.map(|r| r.body.as_ptr()).collect()
    };
    let before = made(&scene);
    assert_eq!(before.len(), 3001);
    assert!(scene.private_front().unwrap().timeline.visible().len() < 60);
    let drawn = |scene: &ChatScene| {
        let mut s = Surface::recorder(960, 640);
        scene.draw(&mut s);
        s.commands().len()
    };
    let (long, short) = (drawn(&scene), drawn(&open(history("m", 0, 60), None)));
    assert!(long < short + short / 4, "{long} against {short}");
    wheel(&mut scene, -20_000);
    scene.tick(16);
    scene.incoming(message("new", 3000, "Jesteś?"));
    assert_eq!(made(&scene)[..3001], before[..]);
    // Another width measures them, and still makes none of them again.
    scene.resize(700, 640);
    assert_eq!(made(&scene)[..3001], before[..]);
}

#[test]
fn a_message_that_failed_goes_again_as_the_same_one() {
    let mut scene = open(history("m", 0, 3), None);
    scene.event(Event::Text("Cześć".into()), 0);
    let send = |scene: &mut ChatScene| {
        scene.event(Event::Key(Key::Enter), 0);
        match scene.take_action() {
            Some(Action::Social(Op::Send { text, key, .. })) => (text, key),
            other => panic!("{other:?}"),
        }
    };
    let first = send(&mut scene);
    scene.social_result(View::Error("offline"));
    assert_eq!(scene.social.field.body, "Cześć");
    // It never stood among the messages, as on the web.
    assert_eq!(scene.private_front().unwrap().messages.len(), 4);
    assert_eq!(send(&mut scene), first);
    let sent = Message {
        author: person("leon"),
        ..message("sent", 9, "Cześć")
    };
    scene.social_result(View::Sent(sent));
    assert_eq!(row(&scene, "sent").body, "Cześć");
    assert!(scene.social.field.body.is_empty());
}

#[test]
fn a_file_is_a_picture_or_a_card_that_saves_it() {
    let mut with = message("1", 0, "Zobacz");
    with.attachments = vec![file("photo", "image/png"), file("plan", "text/plain")];
    let mut scene = open(vec![with], None);
    let (wants, _kept) = Wants::new();
    scene.picture_wants(wants.clone());
    scene.tick(16);
    assert_eq!(wants.list(), ["/assets/photo"]);
    let i = row_of(&scene, "1");
    let places: Vec<_> = scene.placed_files(i).map(|(_, r)| r).collect();
    assert_eq!((places[0].width, places[0].height), (322, 202));
    let (_, save) = scene.file_buttons(i)[0];
    press_at(&mut scene, (save.x + 6, save.y + 6));
    assert!(matches!(
        scene.take_action(),
        Some(Action::Social(Op::SaveFile(f))) if f.id == "plan"
    ));
    press_at(&mut scene, (places[0].x + 20, places[0].y + 20));
    assert!(scene.gallery_open());
}

#[test]
fn a_file_is_saved_beside_everything_else_and_its_button_tells_how() {
    let mut with = message("1", 0, "");
    with.attachments = vec![file("plan", "text/plain")];
    let mut scene = open(vec![with], None);
    let (_, r) = scene.file_buttons(row_of(&scene, "1"))[0];
    let save = |scene: &mut ChatScene| {
        press_at(scene, (r.x + 6, r.y + 6));
        match scene.take_action() {
            Some(Action::Social(op)) => Some(op),
            None => None,
            other => panic!("{other:?}"),
        }
    };
    let op = save(&mut scene).unwrap();
    // The conversation waits for nothing meanwhile, and the file goes once.
    assert!(!scene.social.busy());
    let half = Step::Got {
        got: 256,
        size: 512,
    };
    scene.saving("plan", half, 0);
    assert_eq!(scene.save_of("plan"), Some(Save::Running(0.5)));
    assert!(save(&mut scene).is_none());
    // One that could not start says why, and may be tried again.
    scene.social_result(op.refused("Poczekaj na ponowne połączenie."));
    assert!(matches!(scene.save_of("plan"), Some(Save::Failed(_))));
    assert!(scene.social.notice.is_empty());
    assert!(save(&mut scene).is_some());
    // Words and a file are sent while it goes on.
    scene.social.home.focus = None;
    scene.give_field_keys(true);
    scene.event(Event::Text("Dalej".into()), 0);
    scene.event(Event::Drop("file".into()), 0);
    files::all_up(&mut scene);
    scene.event(Event::Key(Key::Enter), 0);
    assert!(matches!(
        scene.take_action(),
        Some(Action::Social(Op::SendFile { text, files, .. })) if text == "Dalej" && files.len() == 1
    ));
    assert!(matches!(scene.save_of("plan"), Some(Save::Running(_))));
    scene.saving("plan", Step::Saved("plan.bin".into()), 0);
    assert!(matches!(scene.save_of("plan"), Some(Save::Saved(_))));
}

#[test]
fn an_encrypted_sound_plays_here_and_stops_with_the_keys() {
    let mut scene = chat();
    held(&mut scene);
    let (wants, _kept) = Wants::new();
    scene.sound_wants(wants.clone());
    scene.open_social();
    let opened = || {
        let mut opened = page(true);
        opened.messages[5].attachments = vec![serde_json::json!({
            "id": "note", "name": "próba.wav", "contentType": "audio/wav",
            "size": 512, "durationSeconds": 1.0
        })];
        View::Unlocked("dm".into(), opened)
    };
    scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
    scene.social_result(opened());
    while scene.take_action().is_some() {}
    scene.tick(16);
    // Its shape is asked for by what opens it here, and by no address.
    let sealed = "sealed:note";
    assert_eq!(wants.list(), [sealed]);
    press_clip(&mut scene, "5", ClipPart::Play);
    let Some(Action::Social(Op::Play(f))) = scene.take_action() else {
        panic!("the press asks for the file")
    };
    assert_eq!(f.id, sealed);
    let came = |result| {
        View::Media(Fetched {
            attachment: sealed.into(),
            result,
        })
    };
    scene.social_result(came(None));
    assert!(player(&scene, sealed).unwrap().loading);
    scene.social_result(came(Some(Ok(Source::Sound(wave(1.))))));
    assert!(player(&scene, sealed).unwrap().playing);
    // The pointer takes the waveform, then the keys do.
    let track = clip(&scene, "5", ClipPart::Seek);
    let x = track.x + track.width as i32 * 3 / 4;
    press_at(&mut scene, (x, track.y + 5));
    let at = |scene: &ChatScene| player(scene, sealed).unwrap().position;
    assert!((at(&scene) - 0.75).abs() < 0.02, "{}", at(&scene));
    scene.event(Event::Key(Key::Home), 0);
    assert_eq!(at(&scene), 0.);
    // It is saved from here too, and is no file of a channel's.
    press_clip(&mut scene, "5", ClipPart::Download);
    let Some(Action::Social(Op::Download(.., id))) = scene.take_action() else {
        panic!("the press saves the file")
    };
    assert_eq!(id, "note");
    assert!(scene.save_of(sealed).is_some() && scene.save_of("note").is_none());
    // Without the keys it is gone, and what comes late goes to nobody.
    scene.social_result(View::AccountChanged);
    scene.tick(32);
    assert!(player(&scene, sealed).is_none() && wants.list().is_empty());
    scene.social_result(came(Some(Ok(Source::Sound(wave(1.))))));
    assert!(player(&scene, sealed).is_none());
}

#[test]
fn a_video_fills_the_window_and_gives_the_keyboard_back() {
    let mut film = file("film", "video/mp4");
    film["posterUrl"] = "/assets/film/poster".into();
    let mut with = message("1", 0, "Zobacz");
    with.attachments = vec![film];
    let mut scene = open(vec![with], None);
    let (wants, _kept) = Wants::new();
    scene.picture_wants(wants.clone());
    scene.tick(16);
    assert_eq!(wants.list(), ["/assets/film/poster"]);
    // Between the controls their band takes the press.
    let (seek, play) = (
        clip(&scene, "1", ClipPart::Seek),
        clip(&scene, "1", ClipPart::Play),
    );
    press_at(&mut scene, (seek.x + 4, play.y - 1));
    assert!(scene.take_action().is_none());
    press_clip(&mut scene, "1", ClipPart::Surface);
    assert!(matches!(
        scene.take_action(),
        Some(Action::Social(Op::Play(f))) if f.id == "film"
    ));
    press_clip(&mut scene, "1", ClipPart::Full);
    assert!(scene.clip_fullscreen());
    let mut s = Surface::new(1100, 640);
    scene.draw(&mut s);
    scene.event(Event::Key(Key::Escape), 0);
    assert!(!scene.clip_fullscreen() && scene.social.open);
    let full = RowPart::Clip(0, ClipPart::Full);
    assert!(scene.social.home.focus == Some(Button::Row(PrivateId("1".into()), full)));
    scene.draw(&mut s);
    // Another conversation on screen stops it.
    assert!(player(&scene, "film").is_some());
    scene.leave_direct();
    scene.tick(32);
    assert!(player(&scene, "film").is_none());
}

#[test]
fn an_encrypted_conversation_asks_nobody_for_what_it_holds() {
    let mut scene = chat();
    scene.gifs = crate::gifs::Browser::offering();
    let (wants, _kept) = Wants::new();
    scene.picture_wants(wants.clone());
    scene.open_social();
    let mut opened = page(true);
    opened.messages[2].content = "https://example.org/artykul".into();
    opened.messages[3].content = "https://orbit.example/g/star-1".into();
    let mut film = file("film", "video/mp4");
    film["posterUrl"] = "sealed:frame".into();
    opened.messages[4].attachments = vec![file("photo", "image/png"), film];
    // One that did not open shows nothing of what came with it.
    opened.messages[5].decrypted = false;
    opened.messages[5].content = "szyfrogram".into();
    opened.messages[5].attachments = vec![file("other", "image/png")];
    scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
    scene.social_result(View::Unlocked("dm".into(), opened));
    while scene.take_action().is_some() {}
    for now in [16, 32, 48] {
        scene.tick(now);
    }
    // The picture and the video's still are asked for by what opens them
    // here, and no address.
    assert_eq!(wants.list(), ["sealed:photo", "sealed:frame"]);
    // A message that is a GIF's page is that GIF, as on the web, and nothing
    // else it says leads anywhere.
    assert!(scene.gifs.wanted().is_none_or(|id| id == "star-1"));
    assert!(scene.take_action().is_none());
    let front = scene.private_front().unwrap();
    assert!(front.messages.iter().all(|row| row.wire().is_none()));
    let cards: Vec<_> = front.messages.iter().flat_map(Row::cards).collect();
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].loads(), Some("star-1"));
    let shut = row(&scene, "5");
    assert!(shut.notice().is_some() && shut.body.is_empty() && shut.files().is_empty());
    // The picture stands as a card, by its name, until it is opened here.
    let i = row_of(&scene, "4");
    assert_eq!(scene.file_buttons(i).len(), 1);
    assert_eq!(
        row(&scene, "4").stands(&row(&scene, "4").files()[0]),
        crate::chat_ops::parts::Stands::Card
    );
}

#[test]
fn an_encrypted_picture_shows_once_it_is_opened_here_and_goes_with_the_keys() {
    use crate::chat_ops::parts::Stands;
    let picture = || {
        let frame = stellarr_client::images::Frame {
            width: 160,
            height: 100,
            rgba: vec![200; 160 * 100 * 4],
            delay_ms: 0,
        };
        let frames = vec![frame];
        stellarr_client::images::Picture {
            frames,
            ..Default::default()
        }
    };
    let sealed = "sealed:photo".to_owned();
    let mut scene = chat();
    let (wants, _kept) = Wants::new();
    scene.picture_wants(wants.clone());
    scene.open_social();
    let opened = || {
        let mut opened = page(true);
        opened.messages[5].attachments = vec![file("photo", "image/png")];
        View::Unlocked("dm".into(), opened)
    };
    let stands = |scene: &ChatScene| {
        let row = row(scene, "5");
        row.stands(&row.files()[0])
    };
    scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
    scene.social_result(opened());
    while scene.take_action().is_some() {}
    scene.tick(16);
    assert_eq!(stands(&scene), Stands::Card);
    let end = |scene: &ChatScene| {
        let front = scene.private_front().unwrap();
        front.row_end(front.messages.len() - 1)
    };
    let stood = end(&scene);
    scene.still(sealed.clone(), Some(picture()));
    scene.tick(32);
    assert!(wants.list().is_empty() && stands(&scene) == Stands::Picture);
    // As large as its sender measured it, and the end stays on screen.
    let (_, place) = scene.placed_files(row_of(&scene, "5")).next().unwrap();
    assert_eq!((place.width, place.height), (322, 202));
    assert_eq!(end(&scene), stood);
    // A press opens the file itself, which this device fetches and decrypts.
    press_at(&mut scene, (place.x + 20, place.y + 20));
    let Some(Action::Social(Op::Preview(.., id))) = scene.take_action() else {
        panic!("no picture asked for")
    };
    assert_eq!(id, "photo");
    // Without the keys it is gone, and one still on its way stays away.
    scene.social_result(View::AccountChanged);
    scene.tick(48);
    scene.still(sealed.clone(), Some(picture()));
    assert!(!scene.images.stills.keeps(&sealed));
    while scene.take_action().is_some() {}
    scene.social_result(opened());
    scene.tick(64);
    assert_eq!(wants.list(), [sealed.as_str()]);
    // One that does not open stays the card that saves it.
    scene.still(sealed.clone(), None);
    scene.tick(80);
    assert!(wants.list().is_empty() && stands(&scene) == Stands::Card);
}

#[test]
fn a_lock_takes_the_words_out_of_the_rows() {
    let mut scene = chat();
    scene.open_social();
    scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
    scene.social_result(View::Unlocked("dm".into(), page(true)));
    assert!(row(&scene, "3").body.starts_with("Znalaz"));
    scene.social_result(View::AccountChanged);
    let rows = scene.private_front().unwrap().messages;
    assert!(rows.iter().all(|r| r.body.is_empty() && r.rich.is_none()));
}

#[test]
fn a_press_in_one_world_never_reaches_the_other() {
    let words = [
        "[strona](https://example.org/a)",
        "||tajne||",
        "zwykłe słowa",
        "x",
    ];
    let mut messages: Vec<_> = (words.iter().enumerate())
        .map(|(i, words)| message(&format!("d{i}"), 10 * i, words))
        .collect();
    messages[2].attachments = vec![file("note", "audio/ogg"), file("film", "video/mp4")];
    messages[3].attachments = vec![file("photo", "image/png"), file("plan", "text/plain")];
    let mut scene = open(messages, None);
    // The channel under it has as many rows, some of them your own.
    let raw = std::sync::Arc::new(stellarr_client::Message::default());
    let ids = ["c0", "c1", "c2", "c3", "c4"];
    let rows = ids.map(|id| crate::Message {
        raw: Some(&raw),
        id,
        name: "Ada",
        created_at: "2026-12-19 18:02",
        content: "||kanał|| https://example.org/b",
        edited: false,
        own: true,
        author_id: "u",
        reply: None,
        likes: 1,
        liked: false,
    });
    scene.snapshot(0, rows, false);
    scene.take_action();
    let channels = |a: &Action| {
        !matches!(
            a,
            Action::Social(_) | Action::Copy(_) | Action::OpenWeb(_) | Action::Photo(_)
        )
    };
    let revealed = |scene: &ChatScene| {
        let rows = scene.channel_front().messages.iter();
        rows.filter(|r| r.spoken_body().contains("kanał")).count()
    };
    assert_eq!(revealed(&scene), 0);
    let mut pressed = 0;
    for at in points(&scene) {
        press_at(&mut scene, at);
        scene.event(Event::Secondary, 0);
        for key in [Key::Escape, Key::Up, Key::Enter, Key::Escape, Key::Escape] {
            scene.event(Event::Key(key), 0);
            if let Some(action) = scene.take_action() {
                assert!(!channels(&action), "{action:?} at {at:?}");
                pressed += 1;
                scene.social_result(View::Error("x"));
            }
        }
        scene.shell.card = None;
    }
    assert!(pressed > 0);
    assert_eq!(revealed(&scene), 0, "a channel's hidden word opened");
    // And back in the channel nothing of the conversation answers.
    assert!(scene.leave_direct());
    scene.take_action();
    assert!(scene.private_front().is_none());
    let mut controls = vec![];
    scene.row_controls(&mut controls);
    assert!(controls.is_empty());
    assert!((scene.channel_front().messages.iter()).all(|r| r.private().is_none()));
    for at in points(&scene) {
        press_at(&mut scene, at);
        if let Some(action) = scene.take_action() {
            // A person's card and the server's emoji belong to the channel.
            let private = matches!(&action, Action::Social(op)
                if !matches!(op, Op::Profile(..) | Op::Emoji));
            assert!(!private, "{action:?} at {at:?}");
        }
        scene.event(Event::Key(Key::Escape), 0);
        scene.shell.card = None;
    }
}

#[test]
fn what_the_field_has_open_takes_the_pointer_from_the_messages() {
    use super::super::composer::dm_press;
    let mut messages = history("m", 0, 40);
    let mut last = message("p", 60, "");
    last.attachments = vec![file("photo", "image/png")];
    messages.push(last);
    let mut scene = open(messages, None);
    scene.resize(768, 720);
    // The picture reaches down behind the formatting bar once the wheel, which
    // needs the pointer over the messages, has turned them.
    let view = scene.private_front().unwrap().view;
    scene.event(Event::Move(view.x + 40, view.y + 40), 0);
    scene.event(Event::Scroll(-60), 0);
    assert_eq!(scene.social.talk.below(), 60);
    let bold = Button::Write(Control::Style(Key::Bold));
    dm_press(&mut scene, Button::Write(Control::Format));
    let buttons = scene.social_buttons();
    let (_, r, _) = buttons.iter().find(|(b, ..)| *b == bold).unwrap();
    let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
    scene.event(Event::Move(x, y), 0);
    assert!(scene.social.hover == Some(bold));
    assert_eq!(scene.washed_private(), [None, None]);
    // Between its buttons a press reaches nothing and leaves it open.
    let between = (r.x + r.width as i32, y);
    press_at(&mut scene, between);
    assert!(scene.take_action().is_none() && scene.social.format);
    scene.event(Event::Key(Key::Escape), 0);
    scene.event(Event::Move(x, y), 0);
    let picture = |b: &Button| matches!(b, Button::Row(_, RowPart::Picture(0)));
    assert!(scene.social.hover.as_ref().is_some_and(picture));
    assert!(scene.washed_private()[1].is_some());
    // The list of commands covers as much as it stands on.
    dm_press(&mut scene, Button::Browse);
    let card = scene.suggestion_rect();
    let (x, y) = (card.x + 40, card.y + 60);
    scene.event(Event::Move(x, y), 0);
    assert_eq!(scene.washed_private(), [None, None]);
    assert!(scene.private_row_at(x, y).is_none());
    scene.event(Event::Key(Key::Escape), 0);
    assert!(scene.private_row_at(x, y).is_some());
    // The emoji too, and beside them the wheel still turns the messages.
    dm_press(&mut scene, Button::Emoji);
    let grid = scene.field_emoji_place().rect;
    let (x, y) = (grid.x + 40, grid.y + 100);
    scene.event(Event::Move(x, y), 0);
    assert_eq!(scene.washed_private(), [None, None]);
    assert!(scene.private_row_at(x, y).is_none());
    scene.event(Event::Move(view.x + 4, view.y + 40), 0);
    scene.event(Event::Scroll(-60), 0);
    assert_eq!(scene.social.talk.below(), 120);
    assert!(scene.emoji.is_open());
    // And beside the month, which stays as well.
    scene.event(Event::Key(Key::Escape), 0);
    scene.open_dm_when();
    let card = scene.dm_when_card().unwrap().frame;
    for (at, turned) in [
        ((card.x + 40, card.y + 40), 120),
        ((view.x + 4, view.y + 40), 180),
    ] {
        scene.event(Event::Move(at.0, at.1), 0);
        assert_eq!(scene.private_row_at(at.0, at.1).is_some(), turned == 180);
        scene.event(Event::Scroll(-60), 0);
        assert_eq!(scene.social.talk.below(), turned);
    }
    assert!(scene.dm_when().is_some());
}

#[test]
fn translations_of_a_conversation_go_when_it_locks_or_is_left() {
    use crate::translation::{Line, tests::turn_on_watched};
    use stellarr_client::translation::{Choice, Language, Update};
    let choice = Choice {
        on: true,
        into: Language::English,
    };
    for left in [false, true] {
        let mut scene = chat();
        let wish = turn_on_watched(&mut scene, choice, true);
        let unlock = |scene: &mut ChatScene| {
            scene.open_social();
            scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
            scene.social_result(View::Unlocked("dm".into(), page(true)));
            assert!(wish().texts.is_empty());
            scene.tick(16);
            assert_eq!(row(scene, "5").line, Line::Waiting);
        };
        unlock(&mut scene);
        // The newest is the first.
        let words = "I will bring prints to the meeting on Saturday.";
        let made = Some(Secret::new(words.into()));
        scene.translation_update(Update::Done(wish().texts[0].id, made));
        assert_eq!(row(&scene, "5").line, Line::Shown);
        scene.tick(32);
        let late = wish().texts[0].id;
        if left {
            scene.social.open = false;
        } else {
            scene.social_result(View::AccountChanged);
        }
        scene.tick(48);
        assert!(wish().texts.is_empty());
        // What was under way comes to nobody.
        let made = Some(Secret::new(words.into()));
        scene.translation_update(Update::Done(late, made));
        unlock(&mut scene);
    }
}
