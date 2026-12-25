use super::*;
use Control::*;
use std::sync::Arc;
use stellarr_client::{
    Message as Wire, Reaction,
    chat_ops::{
        Answer, Attachment, Op, Poll, ResultView,
        integration::{Integration, Marker},
    },
    images::emoji::{Catalog, Icon},
};
use stellarr_ui::{motion::Reduce, text::wrap};

const ME: &str = "ada";

fn scene(w: u32, h: u32) -> ChatScene {
    let mut c = ChatScene::writing(
        w,
        h,
        "Klub Nocny".into(),
        "Ada Nowak".into(),
        vec!["ogólny".into()],
    );
    c.me_id(ME.into());
    c
}
fn wire(id: &str, author: &str, content: &str) -> Wire {
    let mut m = Wire {
        id: id.into(),
        channel_id: "c".into(),
        content: content.into(),
        created_at: "2026-12-19T17:40:00Z".into(),
        ..Default::default()
    };
    m.author.id = author.into();
    m.author.display_name = author.into();
    m
}
fn sync(c: &mut ChatScene, rows: &[Wire]) {
    let rows: Vec<_> = rows.iter().cloned().map(Arc::new).collect();
    c.snapshot(
        0,
        rows.iter().map(|m| Message {
            raw: Some(m),
            id: &m.id,
            name: &m.author.display_name,
            author_id: &m.author.id,
            created_at: &m.created_at,
            own: m.author.id == ME,
            edited: m.edited_at.is_some(),
            likes: 0,
            liked: false,
            reply: m.reply_to.as_ref().map(|q| q.preview.as_str()),
            content: &m.content,
        }),
        false,
    );
}
fn tools(c: &ChatScene, i: usize) -> Vec<Control> {
    c.toolbar_buttons(i).into_iter().map(|p| p.0).collect()
}
fn bot(id: &str, invoker: Option<&str>) -> Wire {
    let mut m = wire(id, "nocny-bot", "Pogoda: bezchmurnie");
    let invoker = invoker.map(|who| {
        let mut a = m.author.clone();
        a.id = who.into();
        a.display_name = who.into();
        a
    });
    m.integration = Some(Marker {
        kind: Integration::Bot,
        invoker,
        command: Some("pogoda".into()),
    });
    m
}

/// The line over a bot's reply names the command it answers. A message of the
/// bot's own right after it answers none, so it gets a head of its own.
#[test]
fn what_a_bot_says_next_does_not_stand_under_its_reply() {
    let mut c = scene(1280, 800);
    let mut own = bot("b", None);
    own.integration.as_mut().unwrap().command = None;
    let rows = [
        bot("a", Some("Ola K.")),
        own,
        bot("c", Some("Ola K.")),
        wire("d", "emil", "Dzięki"),
        wire("e", "emil", "Do jutra"),
    ];
    sync(&mut c, &rows);
    let grouped: Vec<_> = (c.rooms[0].messages.iter()).map(|m| m.grouped).collect();
    assert_eq!(grouped, [false, false, false, false, true]);
}

/// Every word the tree reads beside the controls, in its order.
fn read(c: &ChatScene) -> Vec<String> {
    crate::accessibility::Snapshot::new(1., None, Some(c))
        .items
        .iter()
        .filter(|i| i.node.role() == accesskit::Role::Label)
        .filter_map(|i| i.node.value().map(str::to_owned))
        .collect()
}

#[test]
fn a_reader_hears_a_message_as_it_is_on_screen() {
    let mut c = scene(1280, 1400);
    let at = |mut m: Wire, minute: u8| {
        m.created_at = format!("2026-12-19T17:{minute}:00Z");
        m
    };
    let mut edited = at(
        wire("b", "emil", "**Mapa** jest [tutaj](https://mapy.example/x)"),
        41,
    );
    edited.edited_at = Some(edited.created_at.clone());
    sync(
        &mut c,
        &[
            at(wire("a", "emil", "Hasło: token_1 \\*z gwiazdką\\*"), 40),
            edited,
            at(
                wire("c", "emil", "Kod:\n```rs\nlet a = **b;\n```\ni tyle"),
                42,
            ),
            at(wire("d", "mira", "@Emil :cat: ||**to** `on`||||ona||"), 43),
            at(bot("e", Some("Ola K.")), 44),
        ],
    );
    c.emoji_images(Catalog::from([(
        "cat".into(),
        Arc::new(Icon::new(1, 1, vec![255; 4])),
    )]));
    let words = read(&c);
    let has = |end: &str| words.iter().any(|w| w.ends_with(end));
    // A block's first message says whose it is and when; the ones that go
    // on it say their words alone. No sign that styles is read.
    let head = words.iter().find(|w| w.starts_with("emil, ")).unwrap();
    assert!(head.ends_with(": Hasło: token_1 *z gwiazdką*"), "{head}");
    assert!(words.contains(&"Mapa jest tutaj (edytowano)".to_owned()));
    assert!(words.contains(&"Kod:\nKod: rs\nlet a = **b;\ni tyle".to_owned()));
    // A spoiler is one label however it is styled, and its words are read
    // only once it is uncovered.
    let label = web!("message.spoiler");
    assert!(has(&format!(": @Emil :cat: {label} {label}")), "{words:?}");
    c.rooms[0].messages[3].toggle_spoiler(0);
    assert!(
        read(&c)
            .iter()
            .any(|w| w.ends_with(&format!(":cat: to on{label}")))
    );
    // The command a bot answers is a line of its own over its reply.
    let used = words.iter().position(|w| w == "Komenda /pogoda od Ola K.");
    assert!(words[used.unwrap() + 1].starts_with("nocny-bot, Bot, "));
    // The day stands over the first message.
    assert!(!words[0].starts_with("emil") && words[1].starts_with("emil"));
}

#[test]
fn a_reader_finds_what_a_message_carries_by_name() {
    let file = |name: &str, kind: &str| Attachment {
        id: name.into(),
        name: name.into(),
        size: 10,
        content_type: kind.into(),
        ..Default::default()
    };
    let mut c = scene(1280, 1400);
    let mut files = wire("a", "emil", "Z wczoraj");
    files.attachments = vec![
        file("niebo.png", "image/png"),
        file("plan.pdf", "application/pdf"),
        file("koncert.ogg", "audio/ogg"),
    ];
    let mut poll = wire("b", "mira", "");
    poll.poll = Some(Poll {
        question: "Kiedy gramy?".into(),
        multiple: false,
        voters: 0,
        answers: ["Dziś", "Jutro"]
            .iter()
            .zip(0..)
            .map(|(text, id)| Answer {
                id,
                text: (*text).into(),
                emoji: None,
                votes: 0,
            })
            .collect(),
        ends_at: "2999-01-01T00:00:00Z".into(),
        ended_at: None,
        mine: None,
    });
    sync(&mut c, &[files, poll]);
    let words = read(&c);
    let has = |end: &str| words.iter().any(|w| w.ends_with(end));
    // The picture, the recording's player and the poll have nodes with their
    // names, so the words leave them out.
    let carried = ": Z wczoraj\nZałącznik plan.pdf";
    assert!(has(carried), "{words:?}");
    let tree = crate::accessibility::Snapshot::new(1., None, Some(&c));
    for name in ["niebo.png", "koncert.ogg", "Kiedy gramy?", "Jutro"] {
        let named =
            |i: &crate::accessibility::Item| i.node.label().is_some_and(|l| l.contains(name));
        assert!(tree.items.iter().any(named), "{name}");
    }
}

/// The stops in the messages' words, as they are read: what each is, what it
/// is called and whether it has the keyboard, and the item it follows.
fn word_nodes(c: &ChatScene) -> Vec<(accesskit::Role, String, bool)> {
    use crate::accessibility::Target;
    crate::accessibility::Snapshot::new(1., None, Some(c))
        .items
        .iter()
        .filter(|i| matches!(i.target(), Target::Shell(Words(..))))
        .map(|i| {
            let name = i.node.label().or(i.node.value()).unwrap();
            (i.node.role(), name.to_owned(), i.focused)
        })
        .collect()
}

#[test]
fn links_and_covered_spoilers_in_a_message_take_the_keyboard() {
    use crate::inline::Button;
    use crate::inline::stops::Stop;
    use accesskit::Role;
    let order = |c: &ChatScene| -> Vec<Control> {
        let all = crate::accessibility::reading_order(c).into_iter();
        all.filter(|c| matches!(c, Words(..))).collect()
    };
    let mut c = scene(1280, 800);
    let words = "Zobacz [mapę nocy](https://mapy.example/noc) i \
                 ||to *tu* https://tajne.example/x||";
    let rows = [
        wire("a", "emil", words),
        wire("b", "mira", "```rs\nlet a = 1;\n```"),
    ];
    sync(&mut c, &rows);
    // One stop for a link whatever its styles, one for a spoiler, which
    // keeps the link under it to itself, the code's buttons and the code.
    let (link, spoiler) = (Words(0, Stop::Link(0)), Words(0, Stop::Spoiler(0)));
    let code = |button| Words(1, Stop::Code(0, button));
    let (language, copy) = (code(Button::Language), code(Button::Copy));
    let view = Words(1, Stop::View(0));
    assert_eq!(order(&c), [link, spoiler, language, copy, view]);
    // Read as the web's page has them, each after its message's words.
    let label = web!("message.spoiler");
    c.focus.focused = Some(link);
    assert_eq!(
        word_nodes(&c),
        [
            (Role::Link, "mapę nocy".to_owned(), true),
            (Role::Button, label.to_owned(), false),
            (
                Role::Button,
                format!("{}: Rust", web!("attachment.highlightLanguage")),
                false
            ),
            (Role::Button, web!("attachment.copyCode").to_owned(), false),
            (Role::Group, "Kod: Rust".to_owned(), false),
        ]
    );
    let tree = crate::accessibility::Snapshot::new(1., None, Some(&c));
    let said = |i: &crate::accessibility::Item| {
        i.node
            .value()
            .is_some_and(|w| w.ends_with(&format!(": Zobacz mapę nocy i {label}")))
    };
    let message = tree.items.iter().position(said).unwrap();
    let after = tree.items[message + 1..].iter().take(3);
    let after: Vec<_> = after.filter_map(|i| i.node.label()).collect();
    assert_eq!(after, ["Profil: emil", "emil", "mapę nocy"]);
    // A link takes Enter alone.
    c.take_action();
    c.event(Event::Text(" ".into()), 0);
    assert!(c.take_action().is_none());
    c.event(Event::Key(Key::Enter), 0);
    let map = Action::OpenWeb("https://mapy.example/noc".into());
    assert_eq!(c.take_action(), Some(map));
    // Space uncovers the spoiler for good. The keyboard stays there, on the
    // words it hid, and goes on to the link among them.
    c.focus.focused = Some(spoiler);
    for _ in 0..2 {
        c.event(Event::Text(" ".into()), 0);
        let hidden = "to tu https://tajne.example/x".to_owned();
        assert_eq!(word_nodes(&c)[1], (Role::Label, hidden, true));
    }
    let under = Words(0, Stop::Link(1));
    assert_eq!(order(&c)[..3], [link, spoiler, under]);
    // Left for the link, the words are the message's own again.
    crate::accessibility::read_control(&mut c, under);
    assert_eq!(order(&c)[..2], [link, under]);
    assert_eq!(word_nodes(&c).len(), 5);
    // An older message coming in over it leaves the keyboard on the link.
    let [a, b] = rows;
    sync(&mut c, &[wire("0", "emil", "Wcześniej"), a, b]);
    assert_eq!(c.focus.focused, Some(Words(1, Stop::Link(1))));
    c.focus.focused = Some(Words(2, Stop::Code(0, Button::Copy)));
    c.event(Event::Text(" ".into()), 0);
    let copied = c.take_action();
    assert!(matches!(copied, Some(Action::Copy(code)) if code.trim_end() == "let a = 1;"));
}

#[test]
fn the_keyboard_stays_on_a_file_or_a_links_card_as_messages_come_in() {
    use stellarr_client::chat_ops::Embed;
    let mut m = wire("a", "emil", "https://mapy.example/noc");
    m.embeds.push(Embed {
        url: m.content.clone(),
        domain: "mapy.example".into(),
        title: Some("Nocna wyprawa".into()),
        ..Default::default()
    });
    m.attachments.push(Attachment {
        id: "plan".into(),
        name: "trasa.pdf".into(),
        size: 4096,
        content_type: "application/pdf".into(),
        ..Default::default()
    });
    let wants: [fn(&Control) -> bool; 2] = [
        |c| matches!(c, Control::Preview(0, _)),
        |c| matches!(c, Control::Fetch(0, _)),
    ];
    for want in wants {
        let mut c = scene(1280, 800);
        sync(&mut c, std::slice::from_ref(&m));
        let mut stops = vec![];
        c.entry_stops(&mut stops);
        let on = stops.into_iter().map(|(c, _)| c).find(want).unwrap();
        c.focus.focused = Some(on);
        sync(&mut c, &[wire("0", "emil", "Wcześniej"), m.clone()]);
        assert_eq!(c.focus.focused, Some(entry_moved(on, 1)));
    }
}

#[test]
fn the_answered_message_and_the_author_take_the_keyboard() {
    use crate::accessibility::{Item, Snapshot, Target};
    let mut c = scene(1280, 800);
    c.members(vec![("ola".into(), "ola".into(), true)]);
    let mut answer = wire("b", "ola", "zgoda");
    answer.reply_to = Some(stellarr_client::Quote {
        id: "a".into(),
        author_name: "Ada".into(),
        preview: "idziemy?".into(),
    });
    sync(&mut c, &[wire("a", ME, "idziemy?"), answer]);
    let stops = [HeadStop::Reply, HeadStop::Face, HeadStop::Name].map(|stop| Head(1, stop));
    let mut list = vec![];
    c.entry_stops(&mut list);
    let from = list.iter().position(|(c, _)| *c == stops[0]).unwrap();
    let order: Vec<_> = list[from..].iter().map(|(c, _)| *c).take(3).collect();
    assert_eq!(order, stops);
    // The line that quotes is the button itself; the author's two come after
    // the message, before anything in its words.
    c.focus.focused = Some(stops[1]);
    let tree = Snapshot::new(1., None, Some(&c)).items;
    let named = |i: &Item| i.node.label().or(i.node.value()).unwrap_or("").to_owned();
    let quote = tree
        .iter()
        .position(|i| *i.target() == Target::Shell(stops[0]));
    let read: Vec<_> = tree[quote.unwrap()..][..4].iter().map(named).collect();
    let quoted = "@Ada idziemy?";
    assert_eq!(
        [&*read[0], &read[2], &read[3]],
        [quoted, "Profil: ola", "ola"]
    );
    assert!(read[1].ends_with(": zgoda"), "{read:?}");
    assert_eq!(tree.iter().filter(|i| named(i) == quoted).count(), 1);
    // The keyboard is over the message, not in it, so its toolbar stays away.
    assert_eq!(c.toolbar_rows(), [None; 2]);
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.shell.card.is_some());
    c.shell.card = None;
    c.focus.focused = Some(stops[0]);
    c.event(Event::Text(" ".into()), 0);
    assert!(c.flash(0).is_some());
}

#[test]
fn a_message_being_rewritten_reads_whose_it_is_and_leaves_the_words_to_its_field() {
    let mut c = scene(1280, 800);
    sync(&mut c, &[wire("a", ME, "Stare słowa")]);
    c.activate(Edit(0));
    assert!(c.room().messages[0].edit.is_some());
    let words = read(&c);
    assert!(words.iter().any(|w| w.starts_with("ada, ")));
    assert!(
        words.iter().all(|w| !w.contains("Stare słowa")),
        "{words:?}"
    );
}

#[test]
fn a_server_notice_is_the_servers_and_is_only_answered() {
    let mut c = scene(1280, 800);
    sync(
        &mut c,
        &[wire("m", "system", "Witaj"), wire("n", "emil", "Hej")],
    );
    let rows = &c.room().messages;
    assert_eq!(
        (c.author_of(&rows[0]), c.author_of(&rows[1])),
        ("Klub Nocny", "emil")
    );
    // Not even a moderator pins or deletes what the server said.
    c.composer_permissions(vec!["addReactions".into(), "manageMessages".into()]);
    assert_eq!(tools(&c, 0), [Pick(0), Reply(0), Thread(0)]);
    assert!(c.message_entries(0).is_empty() && !c.message_entries(1).is_empty());
    // Its name opens nobody's card.
    let y = c.row_y(0) + c.room().messages[0].author_top(c.appearance.style) as i32 + 8;
    c.pointer = Some((c.geometry.viewport.x + c.geometry.padding() + 60, y));
    assert!(c.author_target(0).is_none());
}

/// The line of a day is 19.1875 px tall in the browser: eight days in a row
/// stand a pixel and a half further down than whole ones would.
#[test]
fn the_lines_between_messages_add_up_in_fractions() {
    let mut c = scene(1280, 800);
    let day = |i: usize| Wire {
        created_at: format!("2026-12-1{i}T17:40:00Z"),
        ..wire(&format!("m{i}"), "ola", "Hej")
    };
    sync(&mut c, &(0..9).map(day).collect::<Vec<_>>());
    let front = c.front();
    let one = front.timeline.tall(1).rounded() as i32;
    let tops: Vec<_> = (0..9)
        .map(|i| front.row_top(i) - front.row_top(0) - i as i32 * one)
        .collect();
    assert_eq!(tops, [0, 0, 0, 1, 1, 1, 1, 1, 2]);
    // An author's name is where its own place rounds to, 49.1875 px down.
    let names: Vec<_> = (0..9).map(|i| front.row_y(i) - front.row_top(i)).collect();
    assert_eq!(names, [0, 0, 1, 0, 0, 0, 0, 1, 0]);
}

/// `.msg-pinned` stands on a line of the page's own, as the author's name.
#[test]
fn a_pin_takes_a_line_as_tall_as_the_name() {
    let mut c = scene(1280, 800);
    let mut pinned = wire("m0", "ola", "Hej");
    let words = |c: &ChatScene| c.front().words(0).1 - c.front().author(0).unwrap()[1].y;
    sync(&mut c, &[pinned.clone()]);
    let plain = (words(&c), c.room().timeline.tall(0));
    pinned.pinned_at = Some("2026-12-19T18:00:00Z".into());
    sync(&mut c, &[pinned]);
    let line = c.front().author(0).unwrap()[1].height;
    assert_eq!(words(&c), plain.0 + line as i32);
    assert_eq!(c.room().timeline.tall(0), plain.1.grown(line as i32));
}

/// `--person-name` has one tone, which the light theme keeps.
#[test]
fn an_author_has_the_same_colour_in_both_themes() {
    use stellarr_client::chat_ops::appearance::Theme;
    let mut c = scene(1280, 800);
    sync(&mut c, &[wire("m0", "ola", "Hej")]);
    c.receive_theme(Some(Theme {
        system: true,
        ..Default::default()
    }));
    let ink = view::identity("ola").1;
    for light in [false, true] {
        c.system_scheme(light);
        assert_eq!(c.appearance.light(), light);
        let mut s = Surface::new(1280, 800);
        c.draw(&mut s);
        let [_, name] = c.front().author(0).unwrap();
        let pixels = s.pixels().as_chunks::<4>().0;
        let inside = |(x, y)| {
            name.contains(x, y) && pixels[(y * 1280 + x) as usize][..3] == [ink.r, ink.g, ink.b]
        };
        let all = (0..800).flat_map(|y| (0..1280).map(move |x| (x, y)));
        assert!(all.filter(|&at| inside(at)).count() > 10, "light: {light}");
    }
}

#[test]
fn toolbar_offers_what_the_viewer_may_do_in_the_web_order() {
    let mut c = scene(1280, 800);
    sync(
        &mut c,
        &[
            wire("a", "emil", "Hej"),
            wire("b", ME, "Cześć"),
            bot("c", Some(ME)),
        ],
    );
    // Without permissions: no quick row and no pin; your own message is
    // yours to edit and delete, a bot's reply to your command yours to
    // delete only.
    assert_eq!(tools(&c, 0), [Pick(0), Reply(0), Thread(0)]);
    assert_eq!(
        tools(&c, 1),
        [Pick(1), Reply(1), Thread(1), Edit(1), Delete(1)]
    );
    assert_eq!(tools(&c, 2), [Pick(2), Reply(2), Thread(2), Delete(2)]);
    // Reactions bring the quick row before the picker; moderators pin and
    // delete anyone's.
    c.composer_permissions(vec!["addReactions".into(), "manageMessages".into()]);
    assert_eq!(
        tools(&c, 0),
        [
            Quick(0, 0),
            Quick(0, 1),
            Quick(0, 2),
            Pick(0),
            Reply(0),
            Thread(0),
            Pin(0),
            Delete(0)
        ]
    );
    // Somebody else's command: the bot's reply is not yours.
    sync(&mut c, &[bot("c", Some("emil"))]);
    c.composer_permissions(vec![]);
    assert_eq!(tools(&c, 0), [Pick(0), Reply(0), Thread(0)]);
    // The pill: 38 px tall, 17 px over the entry, flush with its right
    // edge, 28 px buttons two apart with a rule after the picker.
    c.composer_permissions(vec!["addReactions".into()]);
    let bar = c.toolbar_rect(0).unwrap();
    let e = c.entry_rect(0);
    assert_eq!((bar.height, bar.y), (38, e.y - 17));
    assert_eq!(bar.x + bar.width as i32, e.x + e.width as i32);
    let b = c.toolbar_buttons(0);
    assert!(b.iter().all(|(_, r)| r.width == 28 && r.height == 28));
    assert_eq!(b[0].1.x, bar.x + 9);
    assert_eq!(b[1].1.x - b[0].1.x, 30);
    assert_eq!(b[4].1.x - b[3].1.x, 30 + 9, "the rule and its gap");
    // The demo has no server: no threads, no pins, every reaction.
    let demo = ChatScene::new(1280, 680, 8);
    let own = demo.room().messages.iter().position(Row::own).unwrap();
    let kinds: Vec<_> = demo.toolbar_buttons(own).into_iter().map(|p| p.0).collect();
    assert_eq!(kinds.len(), 3 + 4);
    assert!(kinds.contains(&Edit(own)) && kinds.contains(&Delete(own)));
    assert!(!kinds.iter().any(|k| matches!(k, Thread(_) | Pin(_))));
}

#[test]
fn toolbar_hangs_from_the_pointer_and_a_phone_has_dots_instead() {
    let mut c = scene(1280, 800);
    sync(
        &mut c,
        &[wire("a", "emil", "Hej"), wire("b", "mira", "Hej")],
    );
    assert_eq!(c.toolbar_rows(), [None; 2]);
    let e = c.entry_rect(1);
    c.event(Event::Move(e.x + 20, e.y + 4), 0);
    assert_eq!(c.toolbar_rows(), [None, Some(1)]);
    assert_eq!(c.washed_entries(), [None, Some(1)]);
    // Up onto the pill, which hangs over the row above: it stays.
    let (_, reply) = c.toolbar_buttons(1)[1];
    c.event(Event::Move(reply.x + 4, reply.y + 4), 0);
    assert_eq!(c.toolbar_rows(), [None, Some(1)]);
    assert_eq!(c.focus.hovered, Some(Reply(1)));
    // Focus on another message hangs its own beside the pointer's.
    c.focus.focused = Some(Reply(0));
    assert_eq!(c.toolbar_rows(), [Some(0), Some(1)]);
    // Its menu takes the keyboard, and neither hangs while the pointer
    // rests where it raised it.
    c.event(Event::Secondary, 0);
    assert!(c.entries.menu.is_some());
    assert_eq!(c.toolbar_rows(), [None; 2]);
    // A phone shows the dots instead.
    let mut c = scene(400, 800);
    sync(&mut c, &[wire("a", ME, "Hej")]);
    let e = c.entry_rect(0);
    c.event(Event::Move(e.x + 20, e.y + 4), 0);
    assert_eq!(c.toolbar_rows(), [None; 2]);
    assert!(c.toolbar_buttons(0).is_empty());
    let more = c.more_rect(0).unwrap();
    assert_eq!((more.width, more.height), (44, 44));
}

#[test]
fn a_phones_sheet_lights_what_comes_up_under_the_pointer() {
    let mut c = scene(400, 800);
    sync(&mut c, &[wire("a", ME, "Hej")]);
    let more = c.more_rect(0).unwrap();
    let mut s = Surface::new(400, 800);
    let mut shot = |c: &ChatScene| {
        c.draw(&mut s);
        s.pixels().to_vec()
    };
    // The dots are where the sheet covers them.
    c.event(Event::Move(more.x + 22, more.y + 22), 0);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
    let (_, stops) = c.action_sheet_nodes().unwrap();
    assert!(stops.iter().any(|s| s.0.contains(more.x + 22, more.y + 22)));
    let lit = shot(&c);
    c.event(Event::Leave, 10);
    assert!(lit != shot(&c), "the action under the pointer is lit");
}

#[test]
fn a_phones_sheet_takes_the_keyboard_and_gives_it_back_to_the_dots() {
    let mut c = scene(400, 300);
    sync(&mut c, &[wire("a", ME, "Hej"), wire("b", "mira", "Hej")]);
    c.activate(More(0));
    let stops = |c: &ChatScene| {
        let (card, stops) = c.action_sheet_nodes().unwrap();
        let at = stops.iter().position(|s| s.3).unwrap();
        let names: Vec<_> = stops.iter().map(|s| s.1).collect();
        (card, names, at, stops[at].0)
    };
    let (card, names, at, _) = stops(&c);
    assert_eq!(
        names,
        [
            web!("common.close"),
            web!("message.action.chooseReaction"),
            web!("message.action.reply"),
            web!("message.action.thread"),
            web!("message.action.edit"),
            web!("message.action.delete"),
        ]
    );
    assert_eq!(at, 0);
    // As tall as a low window lets it be, 12 px from its edges.
    assert_eq!(
        (card.x, card.y, card.width, card.height),
        (12, 12, 376, 276)
    );
    // It scrolls to what a reader finds past its edge; Tab moves nothing.
    assert!(c.action_sheet_focus(5));
    c.event(Event::Tab { reverse: false }, 0);
    let (_, _, at, r) = stops(&c);
    assert_eq!((at, r.y + r.height as i32), (5, 288 - 7));
    assert!(c.action_sheet_focus(0));
    assert_eq!(stops(&c).2, 0);
    // Escape and a press beside it close it, back to the dots.
    c.event(Event::Key(Key::Escape), 0);
    assert!(c.action_sheet_nodes().is_none());
    assert_eq!(c.focus.focused, Some(More(0)));
    c.activate(More(0));
    c.event(Event::Move(3, 3), 0);
    c.event(Event::Down, 0);
    assert!(c.action_sheet_nodes().is_none());
    // An action closes it first; the picker gives focus back to the dots.
    c.activate(More(1));
    c.press_sheet_action(web!("message.action.chooseReaction"));
    assert_eq!(c.engaged(), Some((Source::Channel, "b")));
    c.event(Event::Key(Key::Escape), 0);
    assert_eq!(c.focus.focused, Some(More(1)));
    // It goes with its message.
    c.activate(More(1));
    sync(&mut c, &[wire("a", ME, "Hej")]);
    assert!(c.action_sheet_nodes().is_none());
    c.event(Event::Move(3, 3), 0);
    assert!(!c.entry_layer_open());
}

/// The alpha the toolbars leave at `(x, y)` in the frame at `now`.
fn toolbar_alpha(c: &ChatScene, s: &mut Surface, now: u64, (x, y): (i32, i32)) -> u8 {
    let reduce = if c.images.reduce {
        Reduce::Setting
    } else {
        Reduce::Off
    };
    s.frame(now, reduce);
    s.clear(Color::default());
    c.paint_toolbar(s);
    s.pixels()[(y as usize * c.geometry.w as usize + x as usize) * 4 + 3]
}
/// Two messages, the pointer on the second, and a place in its toolbar that
/// the first one's leaves alone.
fn hung() -> (ChatScene, Surface, (i32, i32)) {
    let mut c = scene(1280, 800);
    sync(
        &mut c,
        &[wire("a", "emil", "Hej"), wire("b", "mira", "Hej")],
    );
    let e = c.entry_rect(1);
    c.event(Event::Move(e.x + 20, e.y + 4), 0);
    let bar = c.toolbar_rect(1).unwrap();
    let at = (bar.x + bar.width as i32 / 2, bar.y + bar.height as i32 - 3);
    (c, Surface::new(1280, 800), at)
}

#[test]
fn toolbar_fades_in_and_the_one_left_fades_out_under_it() {
    let (mut c, mut s, at) = hung();
    let mut alpha = |c: &ChatScene, now| {
        let a = toolbar_alpha(c, &mut s, now, at);
        (a, s.next_frame().is_some())
    };
    assert_eq!(alpha(&c, 1000), (0, true));
    let (rising, _) = alpha(&c, 1045);
    let whole = alpha(&c, 1090);
    assert!(rising > 0 && rising < whole.0, "{rising} of {whole:?}");
    assert!(!whole.1, "nothing is drawn once it hangs");
    // To the row above: the old pill goes out as the new one comes in.
    let e = c.entry_rect(0);
    c.event(Event::Move(e.x + 20, e.y + 4), 2000);
    assert_eq!(c.toolbar_rows(), [None, Some(0)]);
    assert_eq!(alpha(&c, 2000), (whole.0, true));
    let (fading, _) = alpha(&c, 2045);
    assert!(fading > 0 && fading < whole.0, "{fading} of {whole:?}");
    assert_eq!(alpha(&c, 2090), (0, false));
    // Off the transcript it goes out too, and then asks for no frames.
    c.event(Event::Leave, 3000);
    assert_eq!(c.toolbar_rows(), [None; 2]);
    assert!(alpha(&c, 3000).1);
    assert!(!alpha(&c, 3090).1);
}

#[test]
fn the_wash_of_an_entry_comes_and_goes_with_the_pointer() {
    let (mut c, mut s, _) = hung();
    let e = c.entry_rect(1);
    let at = ((e.y as u32 + e.height / 2) * 1280 + e.x as u32 + 3) as usize * 4;
    let mut ground = |c: &mut ChatScene, now| {
        s.frame(now, Reduce::Off);
        c.draw(&mut s);
        [s.pixels()[at], s.pixels()[at + 1], s.pixels()[at + 2]]
    };
    c.event(Event::Leave, 0);
    // The room itself fades in with its first frame.
    ground(&mut c, 0);
    let bare = ground(&mut c, 900);
    c.event(Event::Move(e.x + 20, e.y + 4), 1000);
    assert_eq!(ground(&mut c, 1000), bare);
    let washed = ground(&mut c, 1090);
    assert_ne!(washed, bare);
    c.event(Event::Leave, 2000);
    assert_eq!(ground(&mut c, 2000), washed);
    assert_eq!(ground(&mut c, 2090), bare);
}

#[test]
fn recent_reactions_outlive_the_app_in_their_file() {
    let dir = std::env::temp_dir().join(format!("stellarr-quick-{}", std::process::id()));
    let file = dir.join("recent-reactions.json");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&file, r#"["🎉", "🔥"]"#).unwrap();
    let start = |file: &std::path::Path| {
        let mut c = scene(1280, 800);
        c.recent_reactions(Some(file.to_owned()));
        sync(&mut c, &[wire("a", "emil", "Hej")]);
        c
    };
    let mut c = start(&file);
    assert_eq!(c.quick_reactions(), ["🎉", "🔥", "👍"]);
    c.toggle_reaction(0, "😮");
    assert_eq!(start(&file).quick_reactions(), ["😮", "🎉", "🔥"]);
    // A damaged file starts with the common three and the next reaction
    // writes a sound list over it.
    std::fs::write(&file, b"{not json").unwrap();
    let mut c = start(&file);
    assert_eq!(c.quick_reactions(), QUICK);
    c.toggle_reaction(0, "🎉");
    assert_eq!(stellarr_client::recent_reactions::read(&file), ["🎉"]);
    // Without a file the list lives as long as the scene.
    let mut c = scene(1280, 800);
    sync(&mut c, &[wire("a", "emil", "Hej")]);
    c.toggle_reaction(0, "🔥");
    assert_eq!(c.quick_reactions()[0], "🔥");
    assert_eq!(stellarr_client::recent_reactions::read(&file), ["🎉"]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_composer_pick_is_a_recent_the_reaction_picker_offers_first() {
    let mut c = scene(1280, 800);
    sync(&mut c, &[wire("a", "emil", "Hej")]);
    c.event(Event::Text("Hej ".into()), 0);
    c.activate(Control::Emoji);
    c.event(Event::Text("uśmiech".into()), 0);
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(c.room().draft.body, "Hej 😀 ");
    c.activate(Control::Emoji);
    assert!(!c.emoji.is_open());
    assert_eq!(c.entries.recent, ["😀"]);
    assert_eq!(c.quick_reactions()[0], "😀");
    // The reaction picker opens with it first: Enter reacts with it.
    c.take_action();
    c.open_reaction_picker(0, None);
    c.event(Event::Key(Key::Enter), 0);
    assert!(matches!(
        c.take_action(),
        Some(Action::Chat(_, Op::React(id, e, true))) if id == "a" && e == "😀"
    ));
}

/// The picker takes every key, so a click a reader still had on the channel
/// would react with whatever is picked in it.
#[test]
fn a_reader_reaches_nothing_under_the_reaction_picker() {
    use crate::accessibility::{Item, Snapshot, Target};
    let mut c = scene(1280, 800);
    sync(&mut c, &[wire("a", "emil", "Hej")]);
    let under = |c: &ChatScene| {
        let tree = Snapshot::new(1., None, Some(c));
        let stop = |i: &&Item| {
            i.node.supports_action(accesskit::Action::Focus)
                && !matches!(i.target(), Target::Emoji(_))
        };
        tree.items.iter().filter(stop).count()
    };
    assert!(under(&c) > 0);
    c.open_reaction_picker(0, None);
    assert_eq!(under(&c), 0);
}

#[test]
fn reduced_motion_shows_and_hides_the_toolbar_at_once() {
    let (mut c, mut s, at) = hung();
    c.images.reduce = true;
    assert!(toolbar_alpha(&c, &mut s, 0, at) > 0);
    assert_eq!(s.next_frame(), None);
    let e = c.entry_rect(0);
    c.event(Event::Move(e.x + 20, e.y + 4), 10);
    assert_eq!(toolbar_alpha(&c, &mut s, 10, at), 0);
    assert_eq!(s.next_frame(), None);
}

#[test]
fn a_chip_pops_when_its_count_changes_where_it_is_seen() {
    let chip = |emoji: &str, count| Reaction {
        emoji: emoji.into(),
        count,
        mine: false,
    };
    let mut c = scene(1280, 800);
    let mut s = Surface::new(1280, 800);
    let mut moves = |c: &ChatScene, now| {
        s.frame(now, Reduce::Off);
        c.paint_reaction_chips(&mut s, &c.channel_front(), 0);
        s.next_frame().is_some()
    };
    let mut m = wire("a", "emil", "Hej");
    sync(&mut c, &[m.clone()]);
    assert!(!moves(&c, 0));
    // The first chips on a message are simply there.
    m.reactions = vec![chip("👍", 1), chip("🎉", 1)];
    sync(&mut c, &[m.clone()]);
    assert!(!moves(&c, 1000));
    m.reactions[0].count = 2;
    sync(&mut c, &[m.clone()]);
    let pops = |c: &ChatScene| c.room().messages[0].remote.as_ref().unwrap().pops.len();
    assert_eq!(pops(&c), 1);
    assert!(moves(&c, 2000) && moves(&c, 2239));
    // The same reactions in a fresh copy do not play it again.
    sync(&mut c, &[m.clone()]);
    assert!(!moves(&c, 2240));
    // Out of view it is over before anyone scrolls to it.
    let mut rows = vec![m];
    rows.extend((0..60).map(|i| wire(&format!("r{i}"), "mira", "Hej")));
    sync(&mut c, &rows);
    assert!(c.room().timeline.visible().start > 0);
    rows[0].reactions[1].count = 5;
    sync(&mut c, &rows);
    assert_eq!(pops(&c), 0);
}

#[test]
fn message_menu_follows_the_same_rules_and_groups() {
    let mut c = scene(1280, 800);
    sync(&mut c, &[wire("a", "emil", "Hej"), wire("b", ME, "Cześć")]);
    use MenuEntry as M;
    assert_eq!(
        c.message_entries(0),
        [Some(M::Reply), Some(M::Thread), None, Some(M::CopyText)]
    );
    assert_eq!(
        c.message_entries(1),
        [
            Some(M::Reply),
            Some(M::Thread),
            Some(M::Edit),
            None,
            Some(M::CopyText),
            None,
            Some(M::Delete)
        ]
    );
    c.composer_permissions(vec!["manageMessages".into()]);
    c.set_developer_mode(true);
    assert_eq!(
        c.message_entries(0),
        [
            Some(M::Reply),
            Some(M::Thread),
            Some(M::Pin(false)),
            None,
            Some(M::CopyText),
            Some(M::CopyId),
            None,
            Some(M::Delete)
        ]
    );
    // A right click opens it at the pointer; the keyboard walks it.
    let e = c.entry_rect(0);
    c.event(Event::Move(e.x + 30, e.y + 6), 0);
    c.event(Event::Secondary, 0);
    assert!(c.entries.menu.is_some());
    // Its first entry is lit.
    c.event(Event::Key(Key::Down), 0);
    c.event(Event::Text(" ".into()), 0);
    assert!(matches!(
        c.take_action(),
        Some(Action::Lookup(0, _, Some(Op::Thread(ref id)))) if id == "a"
    ));
    assert!(c.entries.menu.is_none());
    // The menu key on a focused toolbar button opens it too, at the
    // first entry.
    c.focus.focused = Some(Reply(0));
    c.event(Event::Key(Key::Menu), 0);
    assert!(c.entries.menu.is_some());
    c.event(Event::Key(Key::Escape), 0);
    assert!(c.entries.menu.is_none());
}

#[test]
fn the_menu_lights_one_entry_and_a_press_beside_it_still_lands() {
    let mut c = scene(1280, 800);
    sync(
        &mut c,
        &[wire("a", "emil", "Hej"), wire("b", "mira", "Hej")],
    );
    let lit = |c: &ChatScene| {
        let (card, stops) = c.message_menu_nodes().unwrap();
        let lit: Vec<_> = stops.iter().filter(|s| s.3).map(|s| (s.2, s.1)).collect();
        assert_eq!(lit.len(), 1);
        (card, lit[0])
    };
    let e = c.entry_rect(0);
    c.event(Event::Move(e.x + 30, e.y + 6), 0);
    c.event(Event::Secondary, 0);
    let (card, (first, row)) = lit(&c);
    assert_eq!(first, web!("message.action.reply"));
    // The pointer moves the light, which stays when it leaves the card.
    c.event(Event::Move(row.x + 5, row.y + 40), 0);
    assert_eq!(lit(&c).1.0, web!("message.action.thread"));
    let r = c.toolbar_buttons(1)[1].1;
    assert!(!card.contains(r.x + 4, r.y + 4));
    c.event(Event::Move(r.x - 300, r.y + 30), 0);
    c.event(Event::Move(r.x + 4, r.y + 4), 0);
    assert_eq!(lit(&c).1.0, web!("message.action.thread"));
    c.event(Event::Down, 0);
    assert!(c.entries.menu.is_none());
    c.event(Event::Up, 0);
    assert!(c.room().mode.is_some(), "the reply it was pressed on");
    // On a phone it lies at the window's foot, clear of its edges.
    let mut c = scene(400, 300);
    sync(&mut c, &[wire("a", ME, "Hej")]);
    c.set_developer_mode(true);
    let e = c.entry_rect(0);
    c.event(Event::Move(e.x + 30, e.y + 6), 0);
    c.event(Event::Secondary, 0);
    let (card, (_, row)) = lit(&c);
    assert_eq!((card.x, card.width, row.height), (12, 376, 44));
    assert_eq!((card.y + card.height as i32, card.height), (288, 210));
    // What does not fit is scrolled to by the arrows.
    c.event(Event::Key(Key::Up), 0);
    let (_, (last, row)) = lit(&c);
    assert_eq!(last, web!("message.action.deleteMessage"));
    assert!(row.y > card.y && row.y + 44 <= card.y + card.height as i32);
}

#[test]
fn the_menu_saves_the_file_under_the_pointer_else_the_first_one() {
    let file = |id: &str, name: &str| stellarr_client::chat_ops::Attachment {
        id: id.into(),
        name: name.into(),
        size: 2048,
        content_type: "application/pdf".into(),
        ..Default::default()
    };
    let mut c = scene(1280, 800);
    let mut m = wire("a", "emil", "Hej");
    m.attachments = vec![file("f1", "plan.pdf"), file("f2", "mapa.pdf")];
    sync(&mut c, &[m]);
    let saves = |c: &mut ChatScene, at: Option<(i32, i32)>| {
        if let Some((x, y)) = at {
            c.event(Event::Move(x, y), 0);
            c.event(Event::Secondary, 0);
        } else {
            c.focus.focused = Some(Reply(0));
            c.event(Event::Key(Key::Menu), 0);
        }
        let (_, stops) = c.message_menu_nodes().unwrap();
        let save = stops.iter().find(|s| s.2 == web!("common.download"));
        c.activate(EntryMenu(save.unwrap().0));
        let file = match c.take_action() {
            Some(Action::Chat(0, Op::Download(m, f))) if m == "a" => f,
            other => panic!("{other:?}"),
        };
        // It is in, so the next press asks for it again.
        let step = stellarr_client::chat_ops::saves::Step::Saved("plan.pdf".into());
        c.saving(&file, step, 0);
        file
    };
    let (_, second) = c.placed_files(0).nth(1).unwrap();
    assert_eq!(saves(&mut c, Some((second.x + 9, second.y + 9))), "f2");
    let e = c.entry_rect(0);
    assert_eq!(saves(&mut c, Some((e.x + 30, e.y + 6))), "f1");
    assert_eq!(saves(&mut c, None), "f1");
    // On its way it is given up in the same place.
    c.start_save("a", "f1");
    c.take_action().unwrap();
    c.focus.focused = Some(Reply(0));
    c.event(Event::Key(Key::Menu), 0);
    let (_, stops) = c.message_menu_nodes().unwrap();
    let stop = crate::chat_ops::saves::stop_words();
    let stop = stops.iter().find(|s| s.2 == stop).unwrap().0;
    assert!(!stops.iter().any(|s| s.2 == web!("common.download")));
    c.activate(EntryMenu(stop));
    assert_eq!(c.take_action(), Some(Action::StopSave("f1".into())));
}

#[test]
fn a_picture_is_copied_from_the_menu_and_so_is_its_address() {
    use stellarr_client::images::Want;
    let file = |id: &str, kind: &str| stellarr_client::chat_ops::Attachment {
        id: id.into(),
        content_type: kind.into(),
        width: Some(200),
        height: Some(100),
        ..Default::default()
    };
    let mut c = scene(1280, 800);
    let mut m = wire("a", "emil", "Hej");
    m.attachments = vec![file("niebo", "image/png"), file("plan", "application/pdf")];
    sync(&mut c, &[m]);
    let raise = |c: &mut ChatScene, n: usize| {
        let (_, r) = c.placed_files(0).nth(n).unwrap();
        c.event(Event::Move(r.x + 9, r.y + 9), 0);
        c.event(Event::Secondary, 0);
        c.message_menu_nodes().unwrap().1
    };
    let names = |stops: &[menu::MenuStop]| stops.iter().map(|s| s.2).collect::<Vec<_>>();
    let copying = [web!("media.copyImage"), web!("media.copyImageLink")];
    let stops = raise(&mut c, 0);
    let first = names(&stops).iter().position(|&n| n == copying[0]).unwrap();
    assert_eq!(names(&stops)[first - 1], web!("common.download"));
    assert_eq!(names(&stops)[first + 1], copying[1]);
    c.activate(EntryMenu(stops[first].0));
    let action = c.take_action();
    assert!(
        matches!(&action, Some(Action::Photo(p)) if p.source == "/assets/niebo" && p.want == Want::Copy),
        "{action:?}"
    );
    raise(&mut c, 0);
    c.activate(EntryMenu(stops[first + 1].0));
    let address = Action::CopyAddress("/assets/niebo".into());
    assert_eq!(c.take_action(), Some(address));
    // Any other file is only saved.
    let stops = raise(&mut c, 1);
    assert!(!names(&stops).iter().any(|n| copying.contains(n)));
}

#[test]
fn reactions_toggle_against_the_server_and_wrap_at_the_column() {
    let mut c = scene(1280, 800);
    c.composer_permissions(vec!["addReactions".into()]);
    let mut m = wire("a", "emil", "Hej");
    m.reactions = vec![
        Reaction {
            emoji: "👍".into(),
            count: 2,
            mine: true,
        },
        Reaction {
            emoji: "🎉".into(),
            count: 1,
            mine: false,
        },
    ];
    sync(&mut c, &[m.clone()]);
    let chips = c.chip_rects(0);
    assert_eq!(chips.len(), 2);
    assert!(chips.iter().all(|(_, r)| r.height == 24));
    assert_eq!(chips[1].1.x - (chips[0].1.x + chips[0].1.width as i32), 6);
    // Yours comes off, somebody else's is added.
    c.activate(ReactionChip(0, 0));
    assert_eq!(
        c.take_action(),
        Some(Action::Chat(0, Op::React("a".into(), "👍".into(), false)))
    );
    c.chat_result(0, ResultView::Done);
    c.activate(ReactionChip(0, 1));
    assert_eq!(
        c.take_action(),
        Some(Action::Chat(0, Op::React("a".into(), "🎉".into(), true)))
    );
    c.chat_result(0, ResultView::Done);
    // The server's answer is what the chips show.
    m.reactions[0].count = 1;
    m.reactions[0].mine = false;
    m.reactions[1].count = 2;
    m.reactions[1].mine = true;
    sync(&mut c, &[m.clone()]);
    let mine: Vec<_> = c.room().messages[0].reactions().map(|r| r.2).collect();
    assert_eq!(mine, [false, true]);
    // One digit or another, a chip keeps its width.
    let widths = |chips: &[(Control, Rect)]| [chips[0].1.width, chips[1].1.width];
    assert_eq!(widths(&c.chip_rects(0)), widths(&chips));
    // A reaction just added leads the quick row.
    assert_eq!(c.quick_reactions()[0], "🎉");
    // Many reactions wrap onto more rows, 6 px apart, and the row grows.
    let one = c.room().messages[0].chip_height(c.geometry.column(), c.appearance.style);
    m.reactions = ["😀", "😃", "😄", "😁", "😆", "😅", "🤣", "😂", "🙂", "🙃"]
        .iter()
        .cycle()
        .take(40)
        .enumerate()
        .map(|(n, e)| Reaction {
            emoji: (*e).into(),
            count: 100 + n as u32,
            mine: false,
        })
        .collect();
    sync(&mut c, &[m]);
    let rows = c.chip_rects(0);
    let column = c.geometry.column() as i32;
    let left = rows[0].1.x;
    assert!(
        rows.iter()
            .all(|(_, r)| r.x + r.width as i32 <= left + column)
    );
    assert!(rows.last().unwrap().1.y >= rows[0].1.y + 30);
    assert!(c.room().messages[0].chip_height(c.geometry.column(), c.appearance.style) > one);
}

/// What follows a name or an emoji on its line begins where that ends, not
/// on the next whole pixel.
#[test]
fn words_follow_what_is_before_them_to_a_fraction_of_a_pixel() {
    use stellarr_ui::{paint::Command, text::Face};
    let (small, figures) = (Face::regular(13), Face::new(12, 400).tabular());
    for name in ["Ola", "Marek", "Zuzanna"] {
        let mut c = scene(1280, 800);
        let mut m = wire("b", name, "zgoda");
        m.reply_to = Some(stellarr_client::Quote {
            id: "a".into(),
            author_name: name.into(),
            preview: "idziemy?".into(),
        });
        m.reactions = ["🔥", "👍"]
            .map(|emoji| Reaction {
                emoji: emoji.into(),
                count: 20,
                mine: false,
            })
            .to_vec();
        sync(&mut c, &[wire("a", "me", "idziemy?"), m]);
        let mut s = Surface::recorder(1280, 800);
        c.draw(&mut s);
        // Whether these letters stand from `pen`, in 1/64 pixels, on.
        let mut shows = |pen: u64, face: Face, words: &str| {
            let drawn = s.commands().len();
            face.draw_run(&mut s, pen as i64, 0, words, INK);
            let (all, want) = s.commands().split_at(drawn);
            let same = |a: &Command, b: &Command| (a.rect.x, a.mask) == (b.rect.x, b.mask);
            all.windows(want.len())
                .any(|w| w.iter().zip(want).all(|(a, b)| same(a, b)))
        };
        let text = (c.front().text() as u64) << 6;
        let quoted = Face::new(13, 550).run_advance(&format!("@{name}"));
        assert!(shows(text + quoted + (6 << 6), small, "idziemy?"), "{name}");
        let author = Face::new(15, 600).run_advance(name);
        let stamp = c.room().messages[1].stamp();
        assert!(shows(text + author + (8 << 6), figures, stamp), "{name}");
        // The second chip ends where the browser rounds both and their gap.
        let chips = c.chip_rects(1);
        let glyphs = ["🔥", "👍"].map(|emoji| small.run_advance(emoji));
        let sum = glyphs[0] + glyphs[1] + 2 * figures.run_advance("20") + ((2 * 23 + 6) << 6);
        let (from, last) = (chips[0].1.x, chips[1].1);
        let end = last.x + last.width as i32 - from;
        assert_eq!(end, ((sum + 32) >> 6) as i32);
        let count = ((from + 9 + 5) as u64) << 6;
        assert!(shows(count + glyphs[0], figures, "20"));
    }
}

#[test]
fn a_finger_gets_a_taller_reply_line_and_taller_chips() {
    let mut c = scene(1280, 800);
    let mut m = wire("b", "other", "zgoda");
    m.reply_to = Some(stellarr_client::Quote {
        id: "a".into(),
        author_name: "Ola".into(),
        preview: "idziemy?".into(),
    });
    m.reactions = vec![stellarr_client::Reaction {
        emoji: "👍".into(),
        count: 2,
        mine: false,
    }];
    sync(&mut c, &[wire("a", "me", "idziemy?"), m]);
    let sizes = |c: &ChatScene| {
        let (x, top) = (c.front().text(), c.row_y(1));
        let head = c.room().messages[1].head_top(c.appearance.style) as i32;
        let answers = (0..60)
            .filter(|y| c.answers_at(1, x, top + head + y))
            .count();
        let chip = c.chip_rects(1)[0].1;
        (c.room().timeline.height(1), answers, chip.height)
    };
    let plain = sizes(&c);
    assert_eq!((plain.1, plain.2), (23, 24));
    c.pointer_coarse(true);
    assert_eq!(sizes(&c), (plain.0 + 21 + 20, 44, 44));
    c.pointer_coarse(false);
    assert_eq!(sizes(&c), plain);
}

#[test]
fn quick_reactions_keep_their_places() {
    let has = |_: &str| true;
    assert_eq!(toolbar::quick_for(&[], has), ["👍", "❤️", "😂"]);
    let row = toolbar::quick_for(&["😂", "🎉"].map(String::from), has);
    assert_eq!(row, ["😂", "🎉", "👍"]);
    // The same three stay where they were.
    let kept = toolbar::keep_places(
        ["❤️", "👍", "😂"].map(String::from).to_vec(),
        &["👍", "❤️", "😂"].map(String::from),
    );
    assert_eq!(kept, ["👍", "❤️", "😂"]);
    // A server emoji the server no longer has drops out.
    let row = toolbar::quick_for(&[":kot:".to_string()], |code| code != "kot");
    assert_eq!(row, ["👍", "❤️", "😂"]);
}

#[test]
fn a_cheer_of_one_to_three_emoji_is_drawn_large() {
    let mut c = scene(1280, 800);
    let mut edited = wire("b", "emil", "🎉");
    edited.edited_at = Some("2026-12-19T17:41:00Z".into());
    let mut linked = wire("c", "emil", "🎉");
    linked.embeds.push(stellarr_client::chat_ops::Embed {
        url: "https://mapy.example/noc".into(),
        domain: "mapy.example".into(),
        title: Some("Mapa".into()),
        ..Default::default()
    });
    sync(
        &mut c,
        &[
            wire("a", "emil", "🎉🎉👍🏽"),
            edited,
            linked,
            wire("d", "emil", "hej 🎉"),
            wire("e", "emil", "**🎉**"),
            wire("f", "emil", ":kot: 🎉"),
            wire("g", "emil", "🎉🎉🎉🎉"),
        ],
    );
    c.emoji_images(Catalog::from([(
        "kot".into(),
        Arc::new(Icon::new(48, 48, vec![255; 48 * 48 * 4])),
    )]));
    let big: Vec<_> = c.room().messages.iter().map(Row::jumbo).collect();
    // The edited mark is a part of the words, which ends the cheer.
    assert_eq!(big, [true, false, false, false, false, true, false]);
    let style = c.appearance.style;
    let row = &c.room().messages[0];
    assert_eq!(row.body_type(style).size, jumbo::SIZE);
    assert_eq!(
        row.body_tall(c.geometry.column(), row.body_type(style)),
        Tall::parts(jumbo::LEADING)
    );
}

#[test]
fn a_long_link_and_text_without_spaces_wrap_inside_the_column() {
    let mut c = scene(680, 800);
    let url = format!("https://example.org/{}", "a1b2c3".repeat(47));
    assert!(url.len() >= 300);
    let cjk = "夜の散歩は八時半に門の前で会いましょう。".repeat(8);
    sync(&mut c, &[wire("a", "emil", &url), wire("b", "emil", &cjk)]);
    let column = c.geometry.column();
    let style = c.appearance.style;
    for (i, text) in [url.as_str(), cjk.as_str()].into_iter().enumerate() {
        let lines: Vec<_> = wrap(text, style.size, column).collect();
        assert!(lines.len() > 2, "{i} wraps");
        assert!(lines.iter().all(|l| width(l, style.size) <= column));
        assert_eq!(lines.concat(), text, "{i} keeps every character");
        let row = &c.room().messages[i];
        assert_eq!(
            row.body_height(column, style),
            style.lines(lines.len() as u32)
        );
    }
}

#[test]
fn the_older_button_sits_in_the_transcript_and_asks_for_a_page() {
    let mut c = scene(1280, 800);
    let rows = [wire("a", "emil", "Hej"), wire("b", "mira", "Hej")];
    let rows: Vec<_> = rows.into_iter().map(Arc::new).collect();
    let page = |c: &mut ChatScene, older| {
        c.snapshot(
            0,
            rows.iter().map(|m| Message {
                raw: Some(m),
                id: &m.id,
                name: &m.author.display_name,
                author_id: &m.author.id,
                created_at: &m.created_at,
                own: false,
                edited: false,
                likes: 0,
                liked: false,
                reply: None,
                content: &m.content,
            }),
            older,
        )
    };
    page(&mut c, false);
    assert!(c.older_rect().is_none());
    let plain = c.room().timeline.tall(0);
    page(&mut c, true);
    // Two messages sit in the top margin, so a page is asked for at once;
    // the button asks again after it.
    if let Some(Action::Lookup(0, token, None)) = c.take_action() {
        c.lookup_result(0, token, ResultView::Done);
    }
    let r = c.older_rect().unwrap();
    // 43.1875 px, which every message under it is lower by.
    let band = plain.grown_parts(2764);
    assert_eq!(c.room().timeline.tall(0), band);
    assert_eq!(r.height, 31);
    let v = c.geometry.viewport;
    assert_eq!(r.x + r.width as i32 / 2, v.x + v.width as i32 / 2);
    assert!(!c.controls().iter().any(|(k, _)| *k == Older));
    c.event(Event::Move(r.x + 4, r.y + 4), 0);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
    assert!(matches!(c.take_action(), Some(Action::Lookup(0, _, None))));
    // The first message sits under the band, not under the button.
    let e = c.entry_rect(0);
    assert!(e.y >= r.y + r.height as i32);
}

#[test]
fn tab_walks_each_message_toolbar_then_its_chips() {
    let mut c = scene(1280, 800);
    c.composer_permissions(vec!["addReactions".into()]);
    let mut m = wire("a", "emil", "Hej");
    m.reactions = vec![Reaction {
        emoji: "👍".into(),
        count: 1,
        mine: false,
    }];
    sync(&mut c, &[m, wire("b", "mira", "Cześć")]);
    let mut stops = vec![];
    c.entry_stops(&mut stops);
    let order: Vec<_> = stops.into_iter().map(|p| p.0).collect();
    assert_eq!(
        order,
        [
            Head(0, HeadStop::Face),
            Head(0, HeadStop::Name),
            Quick(0, 0),
            Quick(0, 1),
            Quick(0, 2),
            Pick(0),
            Reply(0),
            Thread(0),
            ReactionChip(0, 0),
            Head(1, HeadStop::Face),
            Head(1, HeadStop::Name),
            Quick(1, 0),
            Quick(1, 1),
            Quick(1, 2),
            Pick(1),
            Reply(1),
            Thread(1),
        ]
    );
    // A reader has them after their own message, before the next one.
    use crate::accessibility::{Snapshot, Target};
    let tree = Snapshot::new(1., None, Some(&c));
    let place = |t: Target| {
        let at = tree.items.iter().position(|i| *i.target() == t);
        at.expect("in the tree")
    };
    let chip = place(Target::Shell(ReactionChip(0, 0)));
    assert!(place(Target::Message("a".into())) < chip);
    assert!(chip < place(Target::Message("b".into())));
    // Focus on a button hangs its toolbar.
    c.focus.focused = Some(Reply(1));
    assert_eq!(c.toolbar_rows(), [Some(1), None]);
    assert_eq!(
        c.entry_control_name(&c.channel_front(), Quick(0, 1))
            .as_deref(),
        Some(tr_fmt!("Zareaguj: {}", "React: {}", "Reagieren: {}", "❤️").as_str())
    );
}

#[test]
fn deleting_waits_for_the_server_and_says_when_it_failed() {
    let mut c = scene(1280, 800);
    sync(&mut c, &[wire("a", ME, "Hej")]);
    c.activate(Delete(0));
    assert!(c.delete_question_open());
    // Cancel is focused first.
    c.event(Event::Key(Key::Enter), 0);
    assert!(!c.delete_question_open());
    c.activate(Delete(0));
    crate::accessibility::read_to_end(&mut c);
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(
        c.take_action(),
        Some(Action::Chat(0, Op::Remove("a".into())))
    );
    // While it is under way nothing closes it or sends it again.
    c.event(Event::Key(Key::Escape), 0);
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.delete_question_open());
    assert_eq!(c.take_action(), None);
    c.chat_result(0, ResultView::Error("refused"));
    assert_eq!(
        c.delete_refusal(),
        Some(web!("confirm.messageDeleteFailed"))
    );
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(
        c.take_action(),
        Some(Action::Chat(0, Op::Remove("a".into())))
    );
    c.chat_result(0, ResultView::Done);
    assert!(!c.delete_question_open());
}

/// The danger colour that fills is stronger than the one words are written
/// in, which is pale on dark and deep on light.
#[test]
fn the_button_that_deletes_is_red_in_both_schemes() {
    for light in [false, true] {
        let mut c = scene(1280, 800);
        c.receive_theme(Some(stellarr_client::chat_ops::appearance::Theme {
            system: true,
            ..Default::default()
        }));
        c.system_scheme(light);
        sync(&mut c, &[wire("a", ME, "Hej")]);
        c.activate(Delete(0));
        let r = c.delete_answer().unwrap();
        let mut s = Surface::new(1280, 800);
        c.draw(&mut s);
        let i = ((r.y + r.height as i32 / 2) * 1280 + r.x + 6) as usize * 4;
        let red = c.appearance.tones.danger_line;
        assert_eq!(s.pixels()[i..][..3], [red.r, red.g, red.b]);
    }
}

#[test]
fn a_refused_reaction_does_not_answer_for_the_deletion() {
    let mut c = scene(1280, 800);
    c.composer_permissions(vec!["addReactions".into()]);
    sync(&mut c, &[wire("a", ME, "Hej")]);
    c.activate(Quick(0, 0));
    assert!(matches!(
        c.take_action(),
        Some(Action::Chat(0, Op::React(..)))
    ));
    c.activate(Delete(0));
    crate::accessibility::read_to_end(&mut c);
    c.event(Event::Key(Key::Enter), 0);
    assert!(matches!(
        c.take_action(),
        Some(Action::Chat(0, Op::Remove(_)))
    ));
    // The reaction's answer comes first and leaves the card waiting.
    c.chat_result(0, ResultView::Error("refused"));
    assert!(c.delete_question_open());
    assert_eq!(c.delete_refusal(), None);
    c.chat_result(0, ResultView::Done);
    assert!(!c.delete_question_open());
}

#[test]
fn editing_in_place_keeps_the_composer_draft_and_survives_a_refusal() {
    let mut c = scene(1280, 800);
    sync(&mut c, &[wire("a", ME, "Hej")]);
    c.event(Event::Text("szkic".into()), 0);
    c.activate(Edit(0));
    assert_eq!(c.focus.focused, Some(EditField(0)));
    let tall = c.room().timeline.height(0);
    c.event(Event::Key(Key::End), 0);
    c.event(Event::Text(" wszystkim".into()), 0);
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(
        c.take_action(),
        Some(Action::Edit(0, "a".into(), "Hej wszystkim".into()))
    );
    c.finish_send(0, Some("refused"));
    let edit = c.room().messages[0].edit.as_ref().unwrap();
    assert_eq!(edit.draft.body, "Hej wszystkim");
    assert!(c.room().timeline.height(0) >= tall);
    assert_eq!(c.room().draft.body, "szkic");
    // Cancel closes it and leaves the message as it was.
    c.activate(EditCancel(0));
    assert!(c.room().messages[0].edit.is_none());
    assert_eq!(c.room().messages[0].body, "Hej");
    assert_eq!(c.room().draft.body, "szkic");
    assert_eq!(c.focus.focused, None, "the keyboard goes with the editor");
    c.activate(Edit(0));
    c.event(Event::Text("!".into()), 0);
    c.event(Event::Key(Key::Enter), 0);
    c.take_action();
    c.finish_send(0, None);
    assert!(c.room().messages[0].edit.is_none() && c.focus.focused.is_none());
    // Nobody edits somebody else's message or a bot's.
    sync(&mut c, &[wire("b", "emil", "Hej"), bot("c", Some(ME))]);
    c.activate(Edit(0));
    c.activate(Edit(1));
    assert!(c.room().messages.iter().all(|r| r.edit.is_none()));
}

#[test]
fn an_editor_is_as_wide_as_its_block_and_stays_so() {
    let mut c = scene(1600, 800);
    sync(&mut c, &[wire("a", ME, "witam na zlocie")]);
    c.activate(Control::Edit(0));
    for w in [1600, 1500, 900] {
        c.resize(w, 800);
        let field = c.inline_edit_controls(0)[0].1;
        let front = c.front();
        assert_eq!(
            (field.x - 11, field.x + field.width as i32 + 11),
            (front.text(), front.end - front.pad)
        );
        let row = &front.messages[0];
        let height = row.height(front.column, front.style);
        assert_eq!(front.timeline.tall(0), height);
    }
}

#[test]
fn an_editor_makes_room_for_a_finger_and_for_a_refusal() {
    let mut c = scene(1280, 800);
    sync(&mut c, &[wire("a", ME, "Hej")]);
    c.activate(Edit(0));
    let tall = |c: &ChatScene| c.room().timeline.height(0);
    let mouse = tall(&c);
    c.pointer_coarse(true);
    let parts = c.inline_edit_controls(0);
    assert!(parts[1..].iter().all(|(_, r)| r.height == 44));
    // The buttons grow by 16 px, and a line of 16 px type by two.
    let finger = mouse + 16 + 2;
    assert_eq!(tall(&c), finger);
    // The refusal stands in the box, in as many lines as it takes there.
    c.event(Event::Text("!".into()), 0);
    c.event(Event::Key(Key::Enter), 0);
    c.finish_send(0, Some("refused"));
    assert_eq!(tall(&c), finger + 8 + 20);
    c.resize(360, 800);
    assert!(tall(&c) >= finger + 8 + 39);
}

/// `.msg-edit-foot`: what the keys do breaks over two lines of 19.2 px where
/// the buttons leave no room for one, and those stand in the middle of them.
#[test]
fn an_editor_says_what_its_keys_do_on_two_lines_in_a_narrow_window() {
    crate::language::sign_in(crate::language::Locale::Pl);
    let mut c = scene(1280, 800);
    sync(&mut c, &[wire("a", ME, "Hej")]);
    c.activate(Edit(0));
    let foot = |c: &ChatScene| {
        let parts = c.inline_edit_controls(0);
        let (field, save) = (parts[0].1, parts[2].1);
        let over = save.y - field.y - field.height as i32;
        (over, c.room().timeline.height(0))
    };
    let (over, wide) = foot(&c);
    assert_eq!(over, 8);
    c.resize(400, 720);
    assert_eq!(foot(&c), (8 + 5, wide + 10));
    c.resize(1280, 800);
    assert_eq!(foot(&c), (8, wide));
}

/// More words than a message takes go as a block of code, tabs and all. What
/// no message holds, the fence counted, stays in the editor, which says why.
#[test]
fn a_long_edit_goes_as_code_and_one_too_long_stays() {
    use crate::code::{fenced, languages::Language};
    let mut c = scene(1280, 800);
    sync(&mut c, &[wire("a", ME, "Hej")]);
    let rewrite = |c: &mut ChatScene, text: String| {
        c.event(Event::Key(Key::SelectAll), 0);
        c.event(Event::Text(text), 0);
        c.event(Event::Key(Key::Enter), 0);
        c.take_action()
    };
    let sent = |text: String| Some(Action::Edit(0, "a".into(), text));
    let code = "fn f() {\n\tg();\n}\n".repeat(1_500);
    c.activate(Edit(0));
    let block = fenced(Language::guess(&code).id(), &code);
    assert_eq!(rewrite(&mut c, code), sent(block));
    c.finish_send(0, None);
    c.activate(Edit(0));
    let tall = |c: &ChatScene| c.room().timeline.height(0);
    // Up to what a message of words takes they go as they are.
    let most = "a".repeat(20_000);
    assert_eq!(rewrite(&mut c, most.clone()), sent(most));
    c.finish_send(0, Some("refused"));
    for units in [99_999, 100_001] {
        c.event(Event::Text("b".into()), 0);
        let before = tall(&c);
        assert_eq!(rewrite(&mut c, "a".repeat(units)), None);
        let edit = c.room().messages[0].edit.as_ref().unwrap();
        assert_eq!(edit.problem(), Draft::refused(&"a".repeat(100_001)));
        assert!(edit.problem().is_some() && !edit.saving());
        assert_eq!(edit.draft.body.len(), units);
        assert!(tall(&c) > before);
    }
    assert_eq!(rewrite(&mut c, "Cześć".into()), sent("Cześć".into()));
}

#[test]
fn a_drag_in_the_editor_marks_words_and_the_input_method_follows_its_caret() {
    let mut c = scene(1280, 800);
    sync(&mut c, &[wire("a", ME, "witam na zlocie")]);
    c.activate(Edit(0));
    let field = c.inline_edit_controls(0)[0].1;
    assert!(c.typing());
    assert!(c.ime_position().unwrap().0 > field.x);
    c.event(Event::Move(field.x, field.y + 12), 0);
    c.event(Event::Down, 0);
    assert_eq!(c.ime_position().unwrap().0, field.x);
    c.event(Event::Move(field.x + 600, field.y + 12), 0);
    c.event(Event::Up, 0);
    let edit = |c: &ChatScene| {
        let edit = c.room().messages[0].edit.as_ref();
        edit.unwrap().draft.selection()
    };
    assert_eq!(edit(&c), 0..15);
    // A second press takes the word, and one with Shift goes on from it.
    c.event(Event::Move(field.x + 4, field.y + 12), 0);
    for now in [2000, 2100] {
        c.event(Event::Down, now);
        c.event(Event::Up, now);
    }
    assert_eq!(edit(&c), 0..5);
    c.hold_shift(true);
    c.event(Event::Move(field.x + 600, field.y + 12), 0);
    c.event(Event::Down, 4000);
    c.event(Event::Up, 4000);
    c.hold_shift(false);
    assert_eq!(edit(&c), 0..15);
    // What no longer fits in eight lines turns under the wheel, and the
    // messages stay.
    c.event(Event::Text("a\n".repeat(20)), 0);
    let field = c.inline_edit_controls(0)[0].1;
    assert_eq!(field.height, 8 * 24);
    c.event(Event::Move(field.x + 4, field.y + 4), 0);
    let (row, (_, caret)) = (c.row_y(0), c.ime_position().unwrap());
    assert!(c.event(Event::Scroll(-50), 0));
    assert_eq!(c.ime_position().unwrap().1, caret + 50);
    assert_eq!(c.row_y(0), row);
}

#[test]
fn readers_get_the_delete_question_and_the_message_menu() {
    use crate::accessibility::{Snapshot, Target};
    use accesskit::Role;
    let mut c = scene(1280, 800);
    sync(&mut c, &[wire("a", ME, "Hej")]);
    c.activate(Delete(0));
    let tree = Snapshot::new(1., None, Some(&c));
    assert_eq!(tree.items[0].node.role(), Role::Dialog);
    assert_eq!(tree.around(), Some(web!("message.delete.title")));
    let stops: Vec<_> = tree
        .items
        .iter()
        .filter(|i| matches!(i.target(), Target::DeleteQuestion(Some(_))))
        .collect();
    assert_eq!(stops.len(), 2);
    assert!(stops[0].focused, "Cancel first");
    // A reader moves to Delete and presses it.
    assert!(stops[1].focus(None, Some(&mut c)));
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(
        c.take_action(),
        Some(Action::Chat(0, Op::Remove("a".into())))
    );
    c.chat_result(0, ResultView::Done);
    // The menu is a menu of its entries.
    let e = c.entry_rect(0);
    c.event(Event::Move(e.x + 30, e.y + 6), 0);
    c.event(Event::Secondary, 0);
    let tree = Snapshot::new(1., None, Some(&c));
    assert_eq!(tree.items[0].node.role(), Role::Menu);
    let items: Vec<_> = tree.items[1..]
        .iter()
        .map(|i| i.node.label().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(items[0], web!("message.action.reply"));
    assert!(items.contains(&web!("message.action.deleteMessage").to_owned()));
    let copy = tree
        .items
        .iter()
        .find(|i| i.node.label() == Some(web!("message.action.copyText")))
        .unwrap();
    assert!(copy.focus(None, Some(&mut c)));
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(c.take_action(), Some(Action::Copy("Hej".into())));
}

#[test]
#[ignore = "writes transcript previews under STELLARR_PREVIEW_DIR"]
fn preview_transcript_entries() {
    use std::io::Write;
    let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
    for (w, h) in [(1280, 800), (400, 800)] {
        let mut c = scene(w, h);
        c.composer_permissions(vec!["addReactions".into(), "sendMessages".into()]);
        let mut rgba = Vec::new();
        for y in 0..168_u32 {
            for x in 0..280_u32 {
                let sky = [18 + y / 3, 22 + y / 4, 64 + y / 2];
                let hill = y > 110 + (x as i32 - 140).unsigned_abs() / 4;
                let star = (x * 31 + y * 17) % 211 == 3;
                let p = match (hill, star) {
                    (true, _) => [40, 34, 70],
                    (false, true) => [240, 232, 244],
                    _ => sky,
                };
                rgba.extend(p.map(|n| n as u8));
                rgba.push(255);
            }
        }
        c.image("/assets/thumbnail".into(), 280, 168, rgba);
        let mut first = wire("a", "emil", "Kto idzie dziś na nocny spacer?");
        first.created_at = "2026-12-19T17:40:00Z".into();
        let mut second = wire("b", "emil", "Trasa jest tutaj, zabierzcie latarki.");
        second.created_at = "2026-12-19T17:41:00Z".into();
        second.embeds.push(stellarr_client::chat_ops::Embed {
            url: "https://mapy.example/noc".into(),
            domain: "mapy.example".into(),
            title: Some("Nocna wyprawa do obserwatorium".into()),
            description: Some(
                "Spokojna trasa przez las. Początek przy zachodniej bramie, długość 12 km.".into(),
            ),
            thumbnail_url: Some("/assets/thumbnail".into()),
            ..Default::default()
        });
        second.reactions = vec![
            Reaction {
                emoji: "👍".into(),
                count: 3,
                mine: true,
            },
            Reaction {
                emoji: "🌙".into(),
                count: 1,
                mine: false,
            },
        ];
        let mut cheer = wire("c", "mira", "🎉🌟");
        cheer.created_at = "2026-12-19T17:45:00Z".into();
        cheer.reactions = vec![Reaction {
            emoji: "❤️".into(),
            count: 2,
            mine: false,
        }];
        let mut last = wire("d", ME, "Do zobaczenia przy bramie!");
        last.created_at = "2026-12-19T17:46:00Z".into();
        sync(&mut c, &[first, second, cheer, last]);
        let e = c.entry_rect(1);
        c.event(Event::Move(e.x + 60, e.y + 6), 0);
        let mut s = Surface::new(w, h);
        c.draw(&mut s);
        let mut file = std::io::BufWriter::new(
            std::fs::File::create(dir.join(format!("transcript-native-{w}.ppm"))).unwrap(),
        );
        write!(file, "P6\n{w} {h}\n255\n").unwrap();
        for p in s.pixels().as_chunks::<4>().0 {
            file.write_all(&p[..3]).unwrap()
        }
    }
}

/// The first and the last row of pixels anything is drawn on in `r`.
fn ink(s: &Surface, r: Rect) -> (f64, f64) {
    let d = s.device(r);
    let rows = s.pixels().as_chunks::<4>().0;
    let rows = rows.chunks(s.device_width() as usize).enumerate();
    let (from, to) = (d.x as usize, d.x as usize + d.width as usize);
    let rows = rows.skip(d.y as usize).take(d.height as usize);
    let drawn = rows.filter(|(_, row)| row[from..to].iter().any(|p| *p != row[from]));
    let drawn: Vec<_> = drawn.map(|(y, _)| y as f64).collect();
    (drawn[0], drawn[drawn.len() - 1])
}

/// On the page a block of messages starts on a whole device pixel, and what
/// is in it is laid out from there: 24.8 px of the answered line, then the
/// author's face 2 px down and the words 28 px down in a line of 24. The
/// first has a file besides, 6 px under them on a card 64.8 px tall without
/// its border, which takes whole device pixels.
#[test]
fn messages_stand_on_the_browsers_device_pixels() {
    let mut c = scene(1280, 800);
    let rows = ["emil", "mira", "ola"].map(|who| {
        let mut m = wire(who, who, "HHH");
        m.reply_to = (who != "ola").then(|| stellarr_client::Quote {
            id: "x".into(),
            author_name: "Iza".into(),
            preview: "Tak".into(),
        });
        if who == "emil" {
            m.attachments.push(Attachment {
                id: "f".into(),
                name: "trasa.gpx".into(),
                content_type: "application/gpx+xml".into(),
                size: 2048,
                ..Default::default()
            });
        }
        m
    });
    sync(&mut c, &rows);
    for scale in [1.25f32, 1.5, 1.75, 2.] {
        c.rescale(scale);
        let front = c.channel_front();
        let foot = f64::from(front.view.y + front.view.height as i32);
        let mut s = Surface::scaled(1280, 800, scale);
        c.draw(&mut s);
        let px = f64::from(scale);
        let round = |v: f64| (v + 0.5).floor();
        // How far over the view's foot each block starts, with the 8 px
        // under the last, and how far down in it its author's line is.
        let file = 6. + 64.8 + 2. * px.floor() / px;
        let first = 273.594 + file;
        for (i, over, down) in [(0, first, 33.797), (1, 176.797, 33.797), (2, 80., 9.)] {
            let block = round((foot - over) * px);
            let [face, _] = front.author(i).unwrap();
            let around = Rect::new(face.x - 1, face.y - 2, 42, 44);
            assert_eq!(
                ink(&s, around).0,
                round(block + (down + 2.) * px),
                "{i} at {scale}"
            );
            let (x, y) = front.words(i);
            let (ascent, descent) = (round(15. * px), round(3.9 * px));
            let lead = ((24. * px - ascent - descent) / 2.).floor();
            let base = round(block + (down + 28.) * px) + lead + ascent;
            assert_eq!(
                ink(&s, Rect::new(x - 1, y, 40, 24)).1,
                base - 1.,
                "{i} at {scale}"
            );
        }
    }
}

/// The day's 19.1875 px and four answered lines of 24.797 make this list
/// 0.375 px longer than whole ones of the page, which count its end for the
/// app. The browser goes on to the display's last one: at 200 % the last block
/// stands 80 px over the view's foot, not a device pixel lower.
#[test]
fn a_long_list_goes_on_to_the_last_device_pixel() {
    let mut c = scene(1280, 800);
    let rows: Vec<_> = (0..20)
        .map(|i| {
            let mut m = wire(&format!("m{i}"), ["emil", "mira"][i % 2], "HHH");
            m.reply_to = (i < 4).then(|| stellarr_client::Quote {
                id: "x".into(),
                author_name: "Iza".into(),
                preview: "Tak".into(),
            });
            m
        })
        .collect();
    sync(&mut c, &rows);
    for scale in [1.25f32, 1.5, 1.75, 2.] {
        c.rescale(scale);
        let front = c.channel_front();
        let mut s = Surface::scaled(1280, 800, scale);
        c.draw(&mut s);
        let px = f64::from(scale);
        let round = |v: f64| (v + 0.5).floor();
        let (top, down) = (f64::from(front.view.y), front.timeline.offset() as f64);
        let foot = top + f64::from(front.view.height);
        let tall = foot * px - round(top * px);
        let all = down + f64::from(front.view.height) + 0.375;
        let sent = round(all * px) - round(tall);
        let block = round(top * px) + round((all - 80.) * px - sent);
        if scale == 2. {
            assert_eq!(block, 2. * (foot - 80.));
        }
        let [face, _] = front.author(19).unwrap();
        let around = Rect::new(face.x - 1, face.y - 2, 42, 44);
        assert_eq!(ink(&s, around).0, round(block + 11. * px), "at {scale}");
    }
}

/// The channel's list comes with these bots: a name, an id and whether it
/// answers its name.
fn answering(c: &mut ChatScene, bots: &[(&str, &str, bool)]) {
    let bot = |(name, slug, mentions): &(&str, &str, bool)| {
        serde_json::json!({"installationId": slug, "name": name, "slug": slug,
            "authorId": format!("a-{slug}"), "mentions": mentions, "readsHistory": false, "online": true})
    };
    let bots: Vec<_> = bots.iter().map(bot).collect();
    let offer = serde_json::json!({"commands": [], "bots": bots});
    let token = c.next_offer();
    c.receive_offer(token, Some(serde_json::from_value(offer).unwrap()));
}
#[test]
fn a_bots_name_in_a_message_opens_its_card() {
    use crate::inline::stops::Stop;
    let mut c = scene(1280, 800);
    let member = |name: &str| stellarr_client::Member {
        id: name.into(),
        username: name.into(),
        display_name: name.into(),
        ..Default::default()
    };
    let people = [member("ada"), member("emil")];
    c.roster_members(&people);
    c.mention_members(&people);
    let mut posted = bot("d", None);
    posted.content = "@helium odpowiada".into();
    let rows = [
        wire("a", "emil", "Zapytaj @Helium."),
        wire("b", "emil", "@emil @cicho @helium.x a@helium"),
        wire("c", "emil", "@emil. i @helium"),
        posted,
    ];
    sync(&mut c, &rows);
    let stops = |c: &ChatScene| -> Vec<Control> {
        let all = crate::accessibility::reading_order(c).into_iter();
        all.filter(|c| matches!(c, Words(_, Stop::Bot(..))))
            .collect()
    };
    assert!(stops(&c).is_empty(), "an older server lists no bots");
    // The account has the name, and a bot that answers commands alone none.
    let bots = [
        ("Helium", "helium", true),
        ("Emil", "emil", true),
        ("Cicho", "cicho", false),
    ];
    answering(&mut c, &bots);
    let [first @ Words(0, _), Words(2, _)] = stops(&c)[..] else {
        panic!("{:?}", stops(&c))
    };
    let card = |c: &mut ChatScene| match c.take_action() {
        Some(Action::Chat(_, Op::BotCard(author))) => Some(author),
        _ => None,
    };
    // The keyboard gets there and a reader hears where it leads.
    c.take_action();
    c.focus.focused = Some(first);
    let name = "Otwórz kartę bota Helium".to_owned();
    assert_eq!(word_nodes(&c)[0], (accesskit::Role::Button, name, true));
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(card(&mut c).as_deref(), Some("a-helium"));
    assert!(c.shell.card.is_some());
    c.event(Event::Key(Key::Escape), 0);
    // A press on it does the same.
    let mut all = vec![];
    c.entry_stops(&mut all);
    let (_, at) = all.into_iter().find(|(c, _)| *c == first).unwrap();
    c.event(Event::Move(at.x + 4, at.y + 4), 0);
    assert_eq!(c.cursor(), Cursor::Pointer);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
    assert_eq!(card(&mut c).as_deref(), Some("a-helium"));
    c.event(Event::Key(Key::Escape), 0);
    // Without its permission the name is a word again.
    answering(&mut c, &[("Helium", "helium", false)]);
    assert!(stops(&c).is_empty());
}
/// The answer to a message that called a bot is a reply of its own: labelled,
/// under no command, and whoever called may take it away.
#[test]
fn an_answer_to_a_call_is_a_reply_that_its_caller_may_delete() {
    let answer = |id: &str, who: &str| {
        let mut m = bot(id, Some(who));
        m.integration.as_mut().unwrap().command = None;
        m.reply_to = Some(stellarr_client::Quote {
            id: "q".into(),
            author_name: who.into(),
            preview: "@helium co dziś?".into(),
        });
        m
    };
    let mut c = scene(1280, 800);
    sync(
        &mut c,
        &[
            wire("q", ME, "@helium co dziś?"),
            answer("a", ME),
            answer("b", "emil"),
        ],
    );
    let words = read(&c);
    assert!(!words.iter().any(|w| w.starts_with("Komenda")), "{words:?}");
    assert!(
        words.iter().any(|w| w.contains("nocny-bot, Bot, ")),
        "{words:?}"
    );
    let quotes: Vec<_> = (c.rooms[0].messages.iter())
        .map(|m| m.reply.is_some())
        .collect();
    assert_eq!(quotes, [false, true, true]);
    let deletes = [1, 2].map(|i| tools(&c, i).contains(&Delete(i)));
    assert_eq!(deletes, [true, false]);
}
#[test]
fn a_long_message_of_a_bot_folds_as_a_members_does() {
    let long = "Wers nocnej piosenki\n".repeat(120);
    let mut said = bot("a", None);
    said.integration.as_mut().unwrap().command = None;
    said.content = long.clone();
    let mut c = scene(1280, 800);
    sync(&mut c, &[said, wire("b", "emil", &long)]);
    let folds: Vec<_> = (0..2).map(|i| c.row_words(i).len()).collect();
    assert_eq!(folds[0], folds[1]);
    assert!(folds[0] > 0);
    let tall = |i| c.rooms[0].timeline.tall(i).rounded();
    assert!(tall(0) < 400, "{}", tall(0));
}
