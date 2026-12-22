use super::super::tests::{click, load, rows, scene, threads};
use super::*;

/// The read a thread waits for.
fn asked(c: &mut ChatScene) -> (u64, String) {
    let Some(Action::Lookup(_, token, Some(Op::Thread(id)))) = c.take_action() else {
        panic!("a thread is read")
    };
    (token, id)
}
fn held(c: &ChatScene) -> usize {
    c.panel.reader.as_ref().map_or(0, |r| r.rows.len())
}
fn first(id: &str) -> Vec<Wire> {
    let mut rows = rows(1);
    rows[0].id = id.into();
    rows
}
fn has(c: &ChatScene, want: Control) -> bool {
    c.controls().iter().any(|(at, _)| *at == want)
}

/// The room with the first messages of a thread in it.
fn room(w: u32, h: u32) -> ChatScene {
    let mut c = scene(w, h);
    let posts: Vec<_> = rows(3).into_iter().map(Arc::new).collect();
    let post = posts.iter().map(|m| Message {
        raw: Some(m),
        id: &m.id,
        name: &m.author.display_name,
        created_at: &m.created_at,
        content: &m.content,
        edited: false,
        own: false,
        author_id: &m.author.id,
        reply: None,
        likes: 0,
        liked: false,
    });
    c.snapshot(0, post, false);
    c
}
/// The words typed now, if they go to the thread's field.
fn typed(c: &mut ChatScene) -> String {
    c.event(Event::Text("a".into()), 0);
    c.thread_caption().to_owned()
}

#[test]
fn a_message_opens_its_thread_with_what_the_room_has() {
    let mut c = room(1440, 900);
    c.open_thread(0, "0".into(), false);
    assert!(c.in_thread() && held(&c) == 3);
    assert!(c.panel.reply_target().is_some());
    // The rest of it follows, and what is there stays if that fails.
    let (token, id) = asked(&mut c);
    c.lookup_result(0, token, ResultView::Thread(id, rows(5)));
    assert_eq!(held(&c), 5);
    c.thread_result(ResultView::Error("offline"));
    assert_eq!(held(&c), 5);
    // A thread whose first message is older than the room opens once read.
    c.close_channel_panel();
    c.open_thread(0, "older".into(), false);
    assert!(!c.in_thread());
    let (token, id) = asked(&mut c);
    c.lookup_result(0, token, ResultView::Thread(id, first("older")));
    assert!(c.in_thread() && !c.panel.expanded());
}

/// The web's `useThreadFocus`: the keyboard goes to the thread's row in the
/// rail, whether its message opened it or the row itself.
#[test]
fn an_opened_thread_leaves_its_field_alone() {
    let mut c = room(1440, 900);
    c.channel_threads(0, threads(&[("b", 1), ("0", 1)]));
    c.focus.focused = Some(Control::Input);
    c.activate(Control::Thread(0));
    let row = Some(ThreadRow(0, 1));
    assert!(c.in_thread() && c.focus.focused == row);
    assert!(c.bar_shown(crate::shell::Scrolled::Rail));
    assert!(typed(&mut c).is_empty() && c.thread_editor().is_none());
    // The row leaves with the thread, and the keyboard with it.
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.in_thread() && c.focus.focused.is_none());
    c.toggle_threads(0);
    c.focus.focused = row;
    c.activate(ThreadRow(0, 1));
    let (token, id) = asked(&mut c);
    c.lookup_result(0, token, ResultView::Thread(id, rows(3)));
    assert!(c.panel.expanded() && c.focus.focused == row);
    assert!(typed(&mut c).is_empty());
    // A press in the field is what gives it the keys.
    let text = c.thread_box(c.thread_rect()).text;
    click(&mut c, text.x + 4, text.y + 4);
    assert_eq!(typed(&mut c), "a");
}

/// A thread without a row on screen: nobody has answered yet, or the rail
/// is a drawer.
#[test]
fn without_its_row_a_thread_leaves_the_keyboard_on_its_button() {
    let button = Some(Control::Thread(0));
    let open = |c: &mut ChatScene| {
        c.focus.focused = button;
        c.activate(Control::Thread(0));
        assert!(c.in_thread() && typed(c).is_empty());
    };
    let mut c = room(1440, 900);
    open(&mut c);
    assert_eq!(c.focus.focused, button);
    // From its menu, which takes the keyboard with it, it is nowhere.
    c.close_channel_panel();
    c.focus.focused = Some(Control::Input);
    c.open_entry_thread(0);
    assert!(c.in_thread() && c.focus.focused.is_none());
    // The button is out of sight under a thread as wide as the room, and
    // the keys that scrolled the room turn the thread.
    let mut c = room(420, 720);
    c.channel_threads(0, threads(&[("0", 40)]));
    open(&mut c);
    assert!(c.room_covered() && c.focus.focused.is_none());
    c.thread_result(ResultView::Thread("0".into(), rows(40)));
    let at = |c: &ChatScene| c.panel.reader.as_ref().unwrap().timeline.offset();
    let (room, end) = (c.room().timeline.offset(), at(&c));
    c.event(Event::Key(Key::PageUp), 0);
    assert!(at(&c) < end);
    c.event(Event::Key(Key::End), 0);
    assert_eq!((c.room().timeline.offset(), at(&c)), (room, end));
    // Ctrl+A takes the thread's words too, not the hidden room's.
    c.event(Event::Key(Key::SelectAll), 0);
    c.event(Event::Key(Key::Copy), 0);
    let Some(Action::Copy(words)) = c.take_action() else {
        panic!("nothing is copied")
    };
    assert!(words.matches("Kto idzie").count() > 1, "{words}");
}

/// A thread is no drawer on the web: the settings open over it at every
/// width, and nothing pasted there reaches its field.
#[test]
fn a_thread_waits_under_the_settings() {
    for w in [700, 1100, 1440] {
        let mut c = scene(w, 900);
        c.channel_threads(0, threads(&[("0", 2)]));
        load(&mut c, false, 3);
        c.panel.focused = true;
        assert!(c.pastes_files(), "{w}");
        c.activate(Control::Admin);
        assert!(c.appearance.open && c.in_thread(), "{w}");
        assert!(!c.pastes_files(), "{w}");
        c.close_settings();
        assert!(c.in_thread() && held(&c) == 3 && c.pastes_files(), "{w}");
    }
}

#[test]
fn the_room_stays_until_a_thread_from_the_rail_is_read() {
    let mut c = scene(1440, 900);
    c.channel_threads(0, threads(&[("0", 2), ("b", 1)]));
    load(&mut c, false, 3);
    c.choose_thread(0, 1);
    assert_eq!(held(&c), 3);
    assert_eq!(c.shows_thread(0, "0"), Some(true));
    assert_eq!(c.shows_thread(0, "b"), Some(false));
    let (token, id) = asked(&mut c);
    c.lookup_result(0, token, ResultView::Thread(id, first("b")));
    assert_eq!(c.shows_thread(0, "b"), Some(true));
    assert!(c.shows_thread(0, "0").is_none() && c.panel.expanded());
    // One that cannot be read changes nothing.
    c.choose_thread(0, 0);
    let (token, _) = asked(&mut c);
    c.lookup_result(0, token, ResultView::Error("offline"));
    assert_eq!(c.shows_thread(0, "b"), Some(true));
    assert!(c.panel.opening.is_none());
    // The channel's own row leads out of both, and a late answer is nothing.
    c.choose_thread(0, 0);
    let (token, id) = asked(&mut c);
    c.focus.focused = Some(Channel(0));
    c.activate(Channel(0));
    c.lookup_result(0, token, ResultView::Thread(id, rows(3)));
    assert!(!c.panel.open);
    // A list beside the room goes at once.
    c.open_channel_panel(1);
    c.take_action();
    c.choose_thread(0, 0);
    assert!(!c.panel.open && c.panel.opening.is_some());
}

#[test]
fn an_unsent_reply_to_a_message_without_answers_waits_in_the_rail() {
    let mut c = scene(1440, 900);
    // Beside its message nothing moves in the rail while words are typed.
    load(&mut c, false, 1);
    c.event(Event::Text("secret".into()), 0);
    assert!(c.thread_count(0) == 0 && !has(&c, ThreadList(0)));
    c.close_channel_panel();
    assert!(c.thread_count(0) == 1 && has(&c, ThreadList(0)));
    let (words, about) = c.thread_words(0, 0).unwrap();
    assert!(!words.contains("secret") && about.len() == 1);
    c.toggle_threads(0);
    assert!(has(&c, ThreadRow(0, 0)));
    // Opened from there it keeps its row, also when it cannot be read: then
    // the words can be dropped.
    c.choose_thread(0, 0);
    let (token, _) = asked(&mut c);
    c.lookup_result(0, token, ResultView::Error("Brak dostępu do kanału."));
    assert!(c.in_thread() && c.panel.error.is_some());
    assert!(c.thread_count(0) == 1 && c.shows_thread(0, "0") == Some(true));
    let r = c.panel_rect();
    for _ in 0..2 {
        click(&mut c, r.x + 60, r.y + 110);
    }
    assert!(!c.panel.open && !c.has_drafts());
    assert!(c.thread_count(0) == 0 && !has(&c, ThreadList(0)));
    // A file alone waits there too; an answer makes it an ordinary thread.
    let place = Place {
        room: 0,
        thread: Some("0".into()),
    };
    let file = stellarr_client::chat_ops::uploads::Source::Path("a.png".into());
    assert!(c.chips.add(place, file));
    assert_eq!(c.thread_count(0), 1);
    c.focus.focused = Some(ThreadRow(0, 0));
    c.channel_threads(0, threads(&[("b", 1)]));
    assert_eq!(c.focus.focused, Some(ThreadRow(0, 1)));
    c.channel_threads(0, threads(&[("0", 1), ("b", 1)]));
    assert_eq!(c.thread_count(0), 2);
}

#[test]
fn the_rail_holds_every_thread_of_a_channel_with_hundreds() {
    let mut c = scene(1440, 900);
    let names: Vec<String> = (0..300).map(|n| format!("t{n:03}")).collect();
    let list: Vec<_> = names.iter().map(|n| (n.as_str(), 1)).collect();
    c.channel_threads(0, threads(&list));
    c.toggle_threads(0);
    assert_eq!(c.listed_threads(0), 300);
    assert!(has(&c, ThreadRow(0, 0)) && !has(&c, ThreadRow(0, 299)));
    // Rows of 41.48 px, each from the pixel the browser rounds it to.
    let row = |n| c.controls().into_iter().find(|p| p.0 == ThreadRow(0, n));
    let tops = [0, 1, 2, 3, 4, 5, 6].map(|n| row(n).unwrap().1.y);
    assert_eq!(tops.map(|y| y - tops[0]), [0, 41, 83, 124, 166, 207, 249]);
    c.shell.rail_y = i32::MAX / 2;
    c.clamp_rail_scroll();
    assert!(has(&c, ThreadRow(0, 299)));
}
