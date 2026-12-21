use super::*;
use crate::composer::chips::uploaded;
use crate::transcript::MenuEntry as Item;
use stellarr_client::chat_ops::Op;

fn scene_of(width: u32) -> ChatScene {
    let mut c = ChatScene::connected(
        width,
        800,
        "Klub".into(),
        "Ada".into(),
        vec!["ogólny".into(), "wypady".into()],
    );
    c.me_id("ada".into());
    c.status("Połączono");
    c
}
pub(crate) fn scene() -> ChatScene {
    scene_of(1280)
}

/// What the server has, written `minute` minutes past the hour.
pub(crate) fn has(id: &str, by: &str, minute: usize, words: &str) -> Wire {
    let mut m = Wire {
        id: id.into(),
        content: words.into(),
        created_at: format!("2026-12-19T17:{minute:02}:00Z"),
        ..Wire::default()
    };
    m.author.id = by.into();
    m.author.display_name = by.into();
    m
}
/// Twenty messages by two people, one a minute.
pub(crate) fn history() -> Vec<Arc<Wire>> {
    (0..20)
        .map(|i| has(&format!("m{i}"), ["emil", "mira"][i % 2], i, "Cześć"))
        .map(Arc::new)
        .collect()
}
pub(crate) fn read(c: &mut ChatScene, room: usize, rows: &[Arc<Wire>]) {
    let rows = rows.iter().map(|m| Message {
        own: m.author.id == "ada",
        ..line(m)
    });
    c.snapshot(room, rows, false)
}
/// Presses Enter on `words` and hands out what is asked of the server.
pub(crate) fn send(c: &mut ChatScene, words: &str) -> Option<Action> {
    if !words.is_empty() {
        c.event(Event::Text(words.into()), 0);
    }
    c.event(Event::Key(Key::Enter), 0);
    c.take_action()
}
/// Opens channel `n` from the rail.
pub(crate) fn go(c: &mut ChatScene, n: usize) {
    c.focus.focused = Some(Control::Channel(n));
    c.activate(Control::Channel(n));
    assert_eq!(c.take_action(), Some(Action::Select(n)));
}
/// The last `n` messages of the channel, in words.
pub(crate) fn tail(c: &ChatScene, n: usize) -> Vec<&str> {
    let rows = &c.room().messages;
    let from = rows.len().saturating_sub(n);
    rows[from..].iter().map(|row| row.body.as_str()).collect()
}
fn waiting(c: &ChatScene) -> usize {
    c.room().messages.iter().filter(|r| r.outgoing()).count()
}
pub(crate) fn last(c: &ChatScene) -> &Row {
    c.room().messages.last().unwrap()
}

#[test]
fn your_message_stands_at_the_end_before_the_server_answers() {
    let mut c = scene();
    let mut rows = history();
    read(&mut c, 0, &rows);
    c.scroll_by(-400);
    assert!(!c.at_bottom());
    let sent = send(&mut c, "  Idę!  ");
    assert!(matches!(sent, Some(Action::Send(0, words)) if words.trim() == "Idę!"));
    assert_eq!(tail(&c, 2), ["Cześć", "Idę!"]);
    assert!(c.at_bottom());
    // It is yours, with a head of its own and a time, and nothing says that
    // it waits. The field keeps the words until the answer.
    let row = last(&c);
    assert!(row.own() && !row.grouped && !row.stamp().is_empty());
    assert_eq!(c.room().draft.body, "  Idę!  ");
    // Another one waits for the answer.
    assert_eq!(send(&mut c, ""), None);
    assert_eq!(c.room().messages.len(), 21);

    // The list with the server's copy comes, then the answer.
    rows.push(Arc::new(has("m20", "ada", 20, "Idę!")));
    read(&mut c, 0, &rows);
    c.finish_send(0, None);
    assert_eq!(tail(&c, 2), ["Cześć", "Idę!"]);
    assert_eq!(c.room().messages.len(), 21);
    assert!(last(&c).has_id("m20"));
    assert!(c.at_bottom() && !c.missed());
    assert!(c.room().draft.body.is_empty());
}

#[test]
fn the_hub_and_the_answer_leave_one_message_in_either_order() {
    let rows = history();
    let copy = Arc::new(has("m20", "ada", 20, "Idę!"));
    for echo_first in [true, false] {
        let mut c = scene();
        read(&mut c, 0, &rows);
        send(&mut c, "Idę!");
        let mut all = rows.clone();
        all.push(copy.clone());
        if echo_first {
            read(&mut c, 0, &all);
            assert_eq!((c.room().messages.len(), waiting(&c)), (21, 0));
            // More of the channel comes before the answer does.
            all.push(Arc::new(has("m21", "emil", 21, "Super")));
            read(&mut c, 0, &all);
            assert_eq!(tail(&c, 3), ["Cześć", "Idę!", "Super"]);
            c.finish_send(0, None);
        } else {
            c.finish_send(0, None);
            all.push(Arc::new(has("m21", "emil", 21, "Super")));
        }
        read(&mut c, 0, &all);
        assert_eq!(tail(&c, 3), ["Cześć", "Idę!", "Super"]);
        assert_eq!((c.room().messages.len(), waiting(&c)), (22, 0));
    }
}

#[test]
fn your_message_takes_the_list_over_from_a_jump() {
    let mut c = scene();
    read(&mut c, 0, &history());
    crate::smooth_scrolling(true);
    c.jump_to(0, "m3".into());
    c.smooth_tick(0);
    assert!(c.smooth_tick(100) && !c.at_bottom());
    send(&mut c, "Idę!");
    assert!(!c.smooth_tick(200) && c.at_bottom());
    crate::smooth_scrolling(false);
}

#[test]
fn a_failed_message_goes_and_the_same_one_is_sent_again() {
    let mut c = scene();
    let mut rows = history();
    read(&mut c, 0, &rows);
    let mode = Mode::Reply("m19".into(), "Cześć".into());
    c.rooms[0].mode = Some(mode);
    let first = send(&mut c, "Idę!");
    assert!(matches!(&first, Some(Action::Reply(0, id, _)) if id == "m19"));
    let quote = last(&c).wire().unwrap().reply_to.clone().unwrap();
    assert_eq!(
        (quote.id.as_str(), quote.preview.as_str()),
        ("m19", "Cześć")
    );
    assert_eq!(quote.author_name, "mira");
    c.finish_send(0, Some("offline"));
    // Nothing of it is left in the list; the field has all of it.
    assert_eq!(c.room().messages.len(), 20);
    assert_eq!(c.room().draft.body, "Idę!");
    assert!(c.room().mode.is_some());
    // The line under the field says so in the web's words.
    assert_eq!(c.rooms[0].refusal, web!("composer.sendFailed"));
    // A list read after the failure does not bring it back.
    read(&mut c, 0, &rows);
    assert_eq!(c.room().messages.len(), 20);

    assert_eq!(send(&mut c, ""), first);
    assert_eq!(tail(&c, 2), ["Cześć", "Idę!"]);
    let mut copy = has("m20", "ada", 20, "Idę!");
    copy.reply_to = Some(quote);
    rows.push(Arc::new(copy));
    read(&mut c, 0, &rows);
    c.finish_send(0, None);
    assert_eq!((c.room().messages.len(), waiting(&c)), (21, 0));
    assert!(c.room().draft.body.is_empty() && c.room().mode.is_none());
}

#[test]
fn a_message_that_landed_though_its_answer_was_lost_is_not_shown_twice() {
    let mut c = scene();
    let mut rows = history();
    read(&mut c, 0, &rows);
    send(&mut c, "Idę!");
    c.finish_send(0, Some("timeout"));
    rows.push(Arc::new(has("m20", "ada", 20, "Idę!")));
    read(&mut c, 0, &rows);
    // Sent again it is the same message to the server too.
    send(&mut c, "");
    assert_eq!((c.room().messages.len(), waiting(&c)), (21, 0));
    c.finish_send(0, None);
    read(&mut c, 0, &rows);
    assert_eq!(c.room().messages.len(), 21);
}

#[test]
fn the_same_words_sent_twice_are_two_messages_in_order() {
    let mut c = scene();
    let mut rows = history();
    read(&mut c, 0, &rows);
    for (n, words) in ["tak", "tak", "nie"].into_iter().enumerate() {
        send(&mut c, words);
        assert_eq!((c.room().messages.len(), waiting(&c)), (21 + n, 1));
        // A list from before the message is no answer to it.
        read(&mut c, 0, &rows);
        assert_eq!((c.room().messages.len(), waiting(&c)), (21 + n, 1));
        let id = format!("m{}", 20 + n);
        rows.push(Arc::new(has(&id, "ada", 20 + n, words)));
        read(&mut c, 0, &rows);
        c.finish_send(0, None);
        assert_eq!((c.room().messages.len(), waiting(&c)), (21 + n, 0));
    }
    assert_eq!(tail(&c, 4), ["Cześć", "tak", "tak", "nie"]);
}

#[test]
fn what_others_write_meanwhile_stands_before_yours_and_counts_as_missed() {
    let mut c = scene();
    let mut rows = history();
    read(&mut c, 0, &rows);
    send(&mut c, "Idę!");
    // Someone else writes the very same words: that one is not yours.
    rows.push(Arc::new(has("m20", "emil", 20, "Idę!")));
    read(&mut c, 0, &rows);
    assert_eq!((c.room().messages.len(), waiting(&c)), (22, 1));
    assert!(last(&c).outgoing() && c.at_bottom() && !c.missed());
    c.scroll_by(-400);
    let first = c.room().timeline.visible().start;
    let y = c.room().timeline.row_y(first);
    // Your own message is nothing new to its reader.
    read(&mut c, 0, &rows);
    assert!(!c.missed());
    rows.push(Arc::new(has("m21", "mira", 21, "A ja nie")));
    read(&mut c, 0, &rows);
    assert!(c.missed() && last(&c).outgoing());
    assert_eq!(c.room().timeline.row_y(first), y);
    // It goes out of turn: the reader stays where they read.
    c.finish_send(0, Some("offline"));
    assert_eq!(tail(&c, 2), ["Idę!", "A ja nie"]);
    assert_eq!(c.room().timeline.row_y(first), y);
}

#[test]
fn a_channel_left_and_opened_again_still_has_the_waiting_message() {
    let mut c = scene();
    let rows = history();
    read(&mut c, 0, &rows);
    send(&mut c, "Idę!");
    go(&mut c, 1);
    let other = [Arc::new(has("n0", "emil", 1, "Inny kanał"))];
    read(&mut c, 1, &other);
    assert_eq!(tail(&c, 3), ["Inny kanał"]);
    go(&mut c, 0);
    read(&mut c, 0, &rows);
    assert_eq!(tail(&c, 2), ["Cześć", "Idę!"]);
    assert_eq!(waiting(&c), 1);
    // The answer comes while the other channel is open, and changes nothing
    // there.
    go(&mut c, 1);
    read(&mut c, 1, &other);
    c.finish_send(0, None);
    assert_eq!(tail(&c, 3), ["Inny kanał"]);
    go(&mut c, 0);
    let mut all = rows;
    all.push(Arc::new(has("m20", "ada", 20, "Idę!")));
    read(&mut c, 0, &all);
    assert_eq!((c.room().messages.len(), waiting(&c)), (21, 0));
}

#[test]
fn a_channel_still_empty_takes_your_first_message() {
    let mut c = scene();
    read(&mut c, 0, &[]);
    send(&mut c, "Pierwsza");
    assert_eq!(tail(&c, 2), ["Pierwsza"]);
    // An old message with the same words, read late, is not the copy.
    let mut old = has("m0", "ada", 0, "Pierwsza");
    old.created_at = "2020-01-01T12:00:00Z".into();
    let mut rows = vec![Arc::new(old)];
    read(&mut c, 0, &rows);
    assert_eq!((c.room().messages.len(), waiting(&c)), (2, 1));
    let mut copy = has("m1", "ada", 1, "Pierwsza");
    copy.created_at = Timestamp::now().to_string();
    rows.push(Arc::new(copy));
    read(&mut c, 0, &rows);
    c.finish_send(0, None);
    assert_eq!((c.room().messages.len(), waiting(&c)), (2, 0));
}

#[test]
fn files_go_out_with_their_previews() {
    let mut c = scene();
    let mut rows = history();
    read(&mut c, 0, &rows);
    c.event(Event::Drop("a.png".into()), 0);
    let chips = c.take_uploads();
    let Some((_, Op::Attach(chip, _))) = chips.into_iter().next() else {
        panic!()
    };
    c.chat_result(0, uploaded(chip, "f1"));
    assert!(matches!(send(&mut c, ""), Some(Action::Files { .. })));
    let row = last(&c);
    let shown = row.wire().unwrap().attachments.clone();
    assert_eq!(shown.len(), 1);
    // The picture the server took, not a card with a bare name.
    assert_eq!(
        (shown[0].id.as_str(), shown[0].content_type.as_str()),
        ("f1", "image/png")
    );
    assert!(row.material_height(c.geometry.column(), c.appearance.style) > 0);
    // A failure leaves the file in the field for the next try.
    c.finish_send(0, Some("offline"));
    assert_eq!(c.room().messages.len(), 20);
    assert!(c.chips.any(0));
    send(&mut c, "");
    assert_eq!(
        last(&c).wire().unwrap().attachments[0].content_type,
        "image/png"
    );
    let mut copy = has("m20", "ada", 20, "");
    copy.attachments = shown;
    rows.push(Arc::new(copy));
    read(&mut c, 0, &rows);
    c.finish_send(0, None);
    assert_eq!((c.room().messages.len(), waiting(&c)), (21, 0));
    assert!(!c.chips.any(0));
}

#[test]
fn nothing_can_be_asked_about_a_message_the_server_does_not_have() {
    for width in [1280, 390] {
        let mut c = scene_of(width);
        let mut rows = history();
        read(&mut c, 0, &rows);
        send(&mut c, "Idę!");
        let v = c.geometry.viewport;
        c.event(Event::Move(v.x + 100, v.y + v.height as i32 - 20), 0);
        assert!(c.toolbar_rect(20).is_none() && c.more_rect(20).is_none());
        let words = [Some(Item::CopyText)];
        assert!(c.message_entries(20) == words);
        c.open_more(20);
        assert!(c.action_sheet_nodes().is_none());
        // Once it is real it has what every message of yours has.
        rows.push(Arc::new(has("m20", "ada", 20, "Idę!")));
        read(&mut c, 0, &rows);
        assert_eq!(c.toolbar_rect(20).is_some(), width == 1280);
        assert_eq!(c.more_rect(20).is_some(), width == 390);
        assert!(c.message_entries(20).contains(&Some(Item::Delete)));
    }
}

#[test]
fn your_message_reads_what_is_above_it_unless_it_fails() {
    let mut c = scene();
    let rows = history();
    c.unread_from(0, Some("m15".into()));
    read(&mut c, 0, &rows);
    let unread = |c: &ChatScene| {
        let marked = |row: &&Row| row.remote.as_ref().is_some_and(|m| m.unread);
        c.room().messages.iter().find(marked).map(|row| row.id(0))
    };
    assert_eq!(unread(&c).as_deref(), Some("m15"));
    send(&mut c, "Idę!");
    assert_eq!(unread(&c), None);
    c.finish_send(0, Some("offline"));
    assert_eq!(unread(&c).as_deref(), Some("m15"));
}

#[test]
fn a_reader_hears_your_message_once_when_it_is_real() {
    let mut c = scene();
    let mut rows = history();
    read(&mut c, 0, &rows);
    let last_told = |c: &ChatScene| c.channel_log().rows.last().unwrap().0.clone();
    send(&mut c, "Idę!");
    assert_eq!(last_told(&c), "m19");
    rows.push(Arc::new(has("m20", "ada", 20, "Idę!")));
    read(&mut c, 0, &rows);
    assert_eq!(last_told(&c), "m20");
    c.finish_send(0, None);
    assert_eq!(c.channel_log().rows.len(), crate::accessibility::live::TAIL);
}

#[test]
fn times_compare_with_and_without_fractions() {
    assert!(utc("2026-12-19T17:40:00.5Z") > utc("2026-12-19T17:40:00Z"));
    assert!(utc("2026-12-19T17:40:01Z") > utc("2026-12-19T17:40:00.999Z"));
    assert!(utc("2026-12-19T17:40:00Z") >= utc("2026-12-19T17:40:00Z"));
}
