use super::*;

fn control(scene: &ChatScene, c: Control) -> Rect {
    scene.controls().into_iter().find(|p| p.0 == c).unwrap().1
}
fn click(scene: &mut ChatScene, rect: Rect) {
    scene.event(Event::Move(rect.x + 1, rect.y + 1), 0);
    scene.event(Event::Down, 0);
    scene.event(Event::Up, 0);
}

#[test]
fn edit_polish_text_and_commit_once() {
    let mut scene = ChatScene::new(420, 580, 10);
    let text = scene.geometry.text;
    click(&mut scene, text);
    scene.event(Event::Text("żółć".into()), 0);
    // Later on, so not the second press in a row.
    scene.clicks.forget();
    click(&mut scene, text);
    assert_eq!(scene.room().messages.len(), 10);
    assert_eq!(scene.room().draft.caret, 0);
    for key in [Key::Right, Key::Delete, Key::Backspace] {
        scene.event(Event::Key(key), 0);
    }
    assert_eq!(scene.room().draft.body, "łć");
    scene.event(Event::Preedit("Ż".into()), 0);
    scene.event(Event::Key(Key::Enter), 0);
    assert_eq!(scene.room().messages.len(), 10);
    scene.event(Event::Text("Żó".into()), 0);
    scene.event(Event::Key(Key::End), 0);
    scene.event(Event::Text("!".into()), 0);
    scene.event(Event::Key(Key::Enter), 0);
    scene.event(Event::Key(Key::Enter), 0);
    assert_eq!(scene.room().messages[10].body, "Żółć!");
    assert_eq!(scene.room().messages.len(), 11);
    assert!(scene.room().draft.body.is_empty());
}

#[test]
fn switch_send_and_restore() {
    let mut scene = ChatScene::new(1280, 800, 100);
    let field = scene.geometry.text;
    click(&mut scene, field);
    assert!(scene.ime_position().is_some());
    scene.event(Event::Text("szkic".into()), 0);
    scene.event(Event::Key(Key::PageUp), 0);
    let offset = scene.room().timeline.offset();
    // Tab goes nowhere from the field, and asks for no frame.
    for reverse in [false, true] {
        assert!(!scene.event(Event::Tab { reverse }, 0));
        assert_eq!(scene.focus.focused, Some(Control::Input));
    }
    let channel = control(&scene, Control::Channel(3));
    click(&mut scene, channel);
    assert_eq!(scene.active, 3);
    click(&mut scene, field);
    assert!(scene.room().draft.body.is_empty());
    scene.event(Event::Text("Cześć!".into()), 0);
    let send = scene.geometry.send;
    click(&mut scene, send);
    assert_eq!(scene.room().messages.last().unwrap().body, "Cześć!");
    for i in [1, 3, 1] {
        let r = control(&scene, Control::Channel(i));
        click(&mut scene, r);
        assert_eq!(scene.active, i);
    }
    assert_eq!(scene.room().draft.body, "szkic");
    assert_eq!(scene.room().timeline.offset(), offset);
    assert_eq!(scene.rooms[3].messages.len(), 4);
}

#[test]
fn hover_interruption_and_drag_cancel() {
    let mut scene = ChatScene::new(420, 580, 1);
    assert!(!scene.tick(0));
    assert!(scene.event(Event::Move(16, 20), 10));
    assert!(scene.tick(75));
    assert!(!scene.event(Event::Move(17, 20), 76));
    scene.event(Event::Down, 80);
    scene.event(Event::Leave, 90);
    scene.event(Event::Up, 100);
    assert_eq!(scene.active, 1);
    assert!(scene.tick(120));
    assert!(!scene.tick(230));
    let held = scene.focus.focused;
    scene.event(Event::Blur, 240);
    assert!(scene.focus.hovered.is_none() && scene.focus.pressed.is_none());
    assert_eq!(scene.focus.focused, held);
}

#[test]
fn leaving_the_window_and_coming_back_keeps_typing_in_the_field() {
    let mut scene = ChatScene::new(1280, 800, 4);
    scene.focus.focused = Some(Control::Input);
    scene.event(Event::Text("ab".into()), 0);
    scene.event(Event::Preedit("ś".into()), 1);
    scene.event(Event::Blur, 2);
    assert!(scene.preedit.is_empty());
    assert_eq!(scene.focus.focused, Some(Control::Input));
    scene.event(Event::Text("cd".into()), 3);
    scene.event(Event::Key(Key::Backspace), 4);
    assert_eq!(scene.room().draft.body, "abc");
}

#[test]
fn reflow_anchors_scrolled_rows_and_follows_end() {
    let mut scene = ChatScene::new(1280, 800, 100);
    scene.event(Event::Scroll(-2800), 0);
    let anchor = scene.room().timeline.visible().start;
    let y = scene.room().timeline.row_y(anchor);
    scene.resize(320, 300);
    assert_eq!(scene.room().timeline.visible().start, anchor);
    assert_eq!(scene.room().timeline.row_y(anchor), y);
    scene.event(Event::Key(Key::End), 0);
    scene.resize(900, 600);
    assert!(!scene.event(Event::Scroll(10), 0));
    assert_eq!(scene.room().timeline.visible().end, 100);
}

#[test]
fn tiny_draw_and_incremental_match() {
    let mut scene = ChatScene::new(320, 300, 30);
    for (w, h) in [
        (0, 0),
        (1, 1),
        (320, 300),
        (719, 410),
        (720, 410),
        (1280, 800),
    ] {
        scene.resize(w, h);
        let mut a = Surface::new(w, h);
        let mut b = Surface::new(w, h);
        scene.draw(&mut a);
        scene.scroll_and_draw(&mut a, -23);
        scene.draw(&mut b);
        assert!(a.pixels() == b.pixels());
    }
}

fn live_chat() -> ChatScene {
    ChatScene::writing(
        1280,
        800,
        "Serwer".into(),
        "Lena".into(),
        (0..6).map(|i| i.to_string()).collect(),
    )
}
fn rows(ids: &[String]) -> impl Iterator<Item = Message<'_>> {
    ids.iter().map(|id| Message {
        raw: None,
        id,
        name: "Zofia",
        created_at: "2026-07-14T16:30:00Z",
        content: "Witaj!",
        edited: false,
        own: false,
        reply: None,
        likes: 0,
        liked: false,
        author_id: "u",
    })
}

/// Where the words of message `i` start in the viewport.
fn words(scene: &ChatScene, i: usize) -> i64 {
    let room = scene.room();
    room.timeline.row_y(i) + i64::from(room.messages[i].head(scene.appearance.style))
}

#[test]
fn live_snapshots_reuse_heights_and_anchor_across_pages_and_edits() {
    let ids = (0..100).map(|i| i.to_string()).collect::<Vec<_>>();
    let mut scene = live_chat();
    scene.snapshot(0, rows(&ids[20..90]), true);
    scene.scroll_by(-1825);
    let at = scene.room().timeline.visible().start;
    let y = words(&scene, at);
    scene.snapshot(0, rows(&ids[20..]), true);
    assert_eq!(words(&scene, at), y);
    scene.snapshot(0, rows(&ids), false);
    assert_eq!(words(&scene, at + 20), y);
    let long = "długi tekst ".repeat(120);
    scene.snapshot(
        0,
        rows(&ids).enumerate().map(|(i, mut m)| {
            if i == 2 {
                m.content = &long;
                m.edited = true;
            }
            m
        }),
        false,
    );
    assert_eq!(words(&scene, at + 20), y);
    assert!(scene.room().timeline.height(2) > 72);
    scene.snapshot(0, rows(&ids[1..]), false);
    assert_eq!(words(&scene, at + 19), y);
    // Another channel, and this one again, open at the newest message.
    for i in [1, 0] {
        let r = control(&scene, Control::Channel(i));
        click(&mut scene, r);
        assert!(scene.room().messages.is_empty());
        scene.snapshot(i, rows(&ids[1..]), false);
        assert!(scene.at_bottom() && scene.latest_rect().is_none());
    }
}

#[test]
fn live_snapshots_reuse_prefix_and_keep_first_replacement() {
    let ids = (0..5).map(|i| i.to_string()).collect::<Vec<_>>();
    let mut scene = live_chat();
    scene.snapshot(0, rows(&ids), false);
    for order in [vec![0, 1, 4, 3], vec![0, 1], vec![], vec![3]] {
        let next: Vec<_> = order.iter().map(|&i: &usize| ids[i].clone()).collect();
        scene.snapshot(0, rows(&next), false);
        assert_eq!(scene.room().timeline.len(), next.len());
        assert!(
            scene
                .room()
                .messages
                .iter()
                .map(|r| &r.remote.as_ref().unwrap().id)
                .eq(&next)
        );
    }
}

#[test]
fn live_more_than_four_channels_after_resize() {
    let ids = (0..30).map(|i| i.to_string()).collect::<Vec<_>>();
    let mut scene = live_chat();
    scene.resize(420, 580);

    for i in 4..6 {
        if scene.geometry.w < 768 {
            let menu = control(&scene, Control::Menu);
            click(&mut scene, menu);
        }
        let r = control(&scene, Control::Channel(i));
        click(&mut scene, r);
        assert_eq!(scene.take_action(), Some(Action::Select(i)));
        scene.snapshot(0, rows(&ids), true);
        assert!(scene.room().timeline.is_empty());
        scene.snapshot(i, rows(&ids), true);
        assert!(scene.room().following());
        let older = scene.older_rect().unwrap();
        click(&mut scene, older);
        assert!(matches!(scene.take_action(), Some(Action::Lookup(n, _, None)) if n == i));
        for (w, h) in [(320, 300), (420, 580), (720, 410), (1280, 800)] {
            scene.resize(w, h);
            scene.draw(&mut Surface::new(w, h));
        }
    }
}

#[test]
fn server_ack_only_clears_the_submitted_text() {
    let mut scene = live_chat();
    scene.event(Event::Text("żółć".into()), 0);
    scene.event(Event::Key(Key::Enter), 0);
    assert_eq!(scene.take_action(), Some(Action::Send(0, "żółć".into())));
    scene.event(Event::Key(Key::Enter), 0);
    assert_eq!(scene.take_action(), None);
    assert_eq!(scene.room().messages.len(), 1);
    scene.finish_send(0, Some("Błąd"));
    assert!(scene.room().messages.is_empty());
    assert_eq!(scene.room().draft.body, "żółć");
    scene.event(Event::Key(Key::Enter), 0);
    scene.event(Event::Text(" !".into()), 0);
    scene.finish_send(0, None);
    assert_eq!(scene.room().draft.body, "!");
    assert_eq!(scene.room().draft.caret, 1);
    scene.event(Event::Key(Key::Enter), 0);
    scene.finish_send(0, None);
    assert!(scene.room().draft.body.is_empty());
}

#[test]
fn typing_during_a_pending_send_keeps_only_the_new_words() {
    let mut scene = live_chat();
    scene.event(Event::Text("hello".into()), 0);
    scene.event(Event::Key(Key::Enter), 0);
    assert_eq!(scene.take_action(), Some(Action::Send(0, "hello".into())));
    scene.event(Event::Text(" again".into()), 0);
    scene.finish_send(0, None);
    assert_eq!(scene.room().draft.body, "again");
    assert_eq!(scene.room().draft.caret, "again".len());
    // A draft changed in place before the answer stays whole.
    scene.event(Event::Key(Key::Enter), 0);
    assert_eq!(scene.take_action(), Some(Action::Send(0, "again".into())));
    scene.event(Event::Key(Key::Home), 0);
    scene.event(Event::Text("once ".into()), 0);
    scene.finish_send(0, None);
    assert_eq!(scene.room().draft.body, "once again");
}

#[test]
fn login_masks_its_password_and_sends_it_once() {
    let mut login = Login::new(320, 300, "https://localhost".into());
    login.event(Event::Text("Lena".into()));
    // From field to field, past the forgotten-password link.
    login.event(Event::Tab { reverse: false });
    assert!(login.ime_position().is_none());
    login.event(Event::Text("aą".into()));
    login.event(Event::Key(Key::Backspace));
    let mut a = Surface::new(320, 300);
    let mut b = Surface::new(320, 300);
    login.draw(&mut a, &DeviceTheme::default());
    login.event(Event::Key(Key::Backspace));
    login.event(Event::Text("ź".into()));
    login.draw(&mut b, &DeviceTheme::default());
    assert!(a.pixels() == b.pixels());
    let Some(LoginAction::Connect {
        password, username, ..
    }) = login.event(Event::Key(Key::Enter))
    else {
        panic!()
    };
    assert_eq!(username, "Lena");
    assert_eq!(password, "ź");
    assert!(login.event(Event::Key(Key::Enter)).is_none());
}

#[test]
fn a_message_deleted_at_the_top_leaves_the_next_one_where_it_is() {
    let ids = (0..60).map(|i| i.to_string()).collect::<Vec<_>>();
    let mut scene = live_chat();
    scene.snapshot(0, rows(&ids), false);
    scene.scroll_by(-600);
    let at = scene.room().timeline.visible().start;
    assert!(at > 0);
    let y = words(&scene, at + 1);
    scene.snapshot(0, rows(&ids[..at]).chain(rows(&ids[at + 1..])), false);
    assert_eq!(words(&scene, at), y);
}

fn press(scene: &mut ChatScene, c: Control) {
    let r = control(scene, c);
    click(scene, r)
}
/// Points at message `i`, which hangs its toolbar, and presses `c` on it.
fn tool(scene: &mut ChatScene, i: usize, c: Control) {
    let e = scene.entry_rect(i);
    scene.event(Event::Move(e.x + 20, e.y + e.height as i32 / 2), 0);
    let r = scene
        .toolbar_buttons(i)
        .into_iter()
        .find(|p| p.0 == c)
        .unwrap()
        .1;
    click(scene, r);
}
#[test]
fn desktop_drawer_search_and_independent_rail_scroll() {
    use Control::*;
    let mut scene = ChatScene::connected(
        1440,
        900,
        "Klub".into(),
        "Lena".into(),
        (0..80).map(|i| i.to_string()).collect(),
    );
    assert_eq!(scene.geometry.viewport.width, 860);
    press(&mut scene, Roster);
    assert_eq!(scene.geometry.roster.width, 60);
    scene.resize(420, 680);
    assert_eq!(scene.geometry.viewport.width, 420);
    press(&mut scene, Menu);
    press(&mut scene, Group(0));
    assert!(
        !scene
            .controls()
            .iter()
            .any(|(c, _)| matches!(c, Channel(_)))
    );
    press(&mut scene, Group(0));
    scene.event(Event::Scroll(i64::MAX), 0);
    press(&mut scene, Channel(79));
    assert_eq!(scene.take_action(), Some(Action::Select(79)));
    assert!(!scene.shell.drawer);
    let ids = (0..60).map(|i| i.to_string()).collect::<Vec<_>>();
    scene.snapshot(79, rows(&ids), false);
    press(&mut scene, Roster);
    press(&mut scene, Roster);
    scene.event(Event::Key(Key::Find), 0);
    scene.event(Event::Text("WITAJ".into()), 0);
    assert_eq!(scene.shell.found, Some(59));
    press(&mut scene, Prev);
    assert_eq!(scene.shell.found, Some(58));
    press(&mut scene, Next);
    assert_eq!(scene.shell.found, Some(59));
    scene.event(Event::Key(Key::Escape), 0);
    assert!(!scene.shell.search);
}
#[test]
fn local_actions_round_trip_and_keep_draft() {
    use Control::*;
    let mut scene = ChatScene::new(1280, 680, 8);
    tool(&mut scene, 7, Reply(7));
    scene.event(Event::Text("Cześć!".into()), 0);
    press(&mut scene, Send);
    assert!(
        scene.room().messages[8]
            .reply
            .as_ref()
            .unwrap()
            .contains("latarki")
    );
    // The message is rewritten where it sits; the composer keeps its draft.
    scene.event(Event::Text("szkic".into()), 0);
    tool(&mut scene, 8, Edit(8));
    assert_eq!(scene.focus.focused, Some(EditField(8)));
    scene.event(Event::Text("!".into()), 0);
    scene.event(Event::Key(Key::Enter), 0);
    assert_eq!(scene.room().draft.body, "szkic");
    assert_eq!(scene.room().messages[8].body, "Cześć!!");
    assert!(scene.room().messages[8].edit.is_none());
    tool(&mut scene, 8, Edit(8));
    scene.event(Event::Text("?".into()), 0);
    scene.event(Event::Key(Key::Escape), 0);
    assert_eq!(scene.room().messages[8].body, "Cześć!!");
    // The heart from the quick row, then back off from its chip.
    let heart = scene
        .quick_reactions()
        .iter()
        .position(|e| e == stellarr_client::HEART)
        .unwrap() as u8;
    tool(&mut scene, 8, Quick(8, heart));
    assert_eq!(scene.room().messages[8].likes, 1);
    let chip = scene.chip_rects(8)[0].1;
    click(&mut scene, chip);
    assert_eq!(scene.room().messages[8].likes, 0);
    // Copying lives in the message menu.
    let e = scene.entry_rect(8);
    scene.event(Event::Move(e.x + 20, e.y + 4), 0);
    scene.event(Event::Secondary, 0);
    let copy = scene
        .message_entries(8)
        .iter()
        .position(|i| *i == Some(transcript::MenuEntry::CopyText))
        .unwrap() as u8;
    scene.activate(EntryMenu(copy));
    assert_eq!(scene.take_action(), Some(Action::Copy("Cześć!!".into())));
    // Deleting asks first, Cancel focused.
    tool(&mut scene, 8, Delete(8));
    scene.event(Event::Key(Key::Enter), 0);
    assert_eq!(scene.room().messages.len(), 9);
    tool(&mut scene, 8, Delete(8));
    crate::accessibility::read_to_end(&mut scene);
    scene.event(Event::Key(Key::Enter), 0);
    assert_eq!(scene.room().messages.len(), 8);
}
#[test]
fn live_actions_target_ids_after_remote_prepend() {
    use Control::*;
    let mut scene = live_chat();
    scene.composer_permissions(vec!["addReactions".into()]);
    let ids = ["a".to_string(), "b".to_string(), "c".to_string()];
    let data = || {
        rows(&ids).map(|mut m| {
            m.own = m.id != "a";
            m
        })
    };
    scene.snapshot(0, data().skip(1), true);
    assert!(scene.room().messages[1].grouped);
    tool(&mut scene, 1, Reply(1));
    scene.event(Event::Text("Hej".into()), 0);
    press(&mut scene, Send);
    assert_eq!(
        scene.take_action(),
        Some(Action::Reply(0, "c".into(), "Hej".into()))
    );
    scene.finish_send(0, None);
    tool(&mut scene, 1, Edit(1));
    scene.event(Event::Text("!".into()), 0);
    // An older page arrives while the editor is open: it follows its row.
    scene.snapshot(0, data(), false);
    assert_eq!(scene.focus.focused, Some(EditField(2)));
    scene.event(Event::Key(Key::Enter), 0);
    assert_eq!(
        scene.take_action(),
        Some(Action::Edit(0, "c".into(), "Witaj!!".into()))
    );
    // A refusal keeps the editor and its text.
    scene.finish_send(0, Some("nie"));
    let edit = scene.room().messages[2].edit.as_ref().unwrap();
    assert_eq!(edit.draft.body, "Witaj!!");
    scene.event(Event::Key(Key::Escape), 0);
    assert!(scene.room().messages[2].edit.is_none());
    tool(&mut scene, 2, Quick(2, 1));
    assert_eq!(
        scene.take_action(),
        Some(Action::Chat(
            0,
            stellarr_client::chat_ops::Op::React("c".into(), "❤️".into(), true)
        ))
    );
    scene.chat_result(0, stellarr_client::chat_ops::ResultView::Done);
    tool(&mut scene, 2, Delete(2));
    assert_eq!(scene.take_action(), None);
    crate::accessibility::read_to_end(&mut scene);
    scene.event(Event::Key(Key::Enter), 0);
    assert_eq!(
        scene.take_action(),
        Some(Action::Chat(
            0,
            stellarr_client::chat_ops::Op::Remove("c".into())
        ))
    );
    // The card waits for the answer and keeps itself on a refusal.
    scene.chat_result(0, stellarr_client::chat_ops::ResultView::Error("nie"));
    assert!(scene.delete_question_open());
    scene.event(Event::Key(Key::Escape), 0);
    assert!(!scene.delete_question_open());
    let others: Vec<_> = scene.toolbar_buttons(0).into_iter().map(|p| p.0).collect();
    assert!(
        !others
            .iter()
            .any(|c| matches!(c, Edit(_) | Delete(_) | Pin(_)))
    );
}
#[test]
fn replacing_rows_during_mouse_press_cancels_message_action() {
    let mut scene = live_chat();
    let ids = ["a".to_string(), "b".to_string()];
    scene.snapshot(0, rows(&ids[..1]), false);
    let e = scene.entry_rect(0);
    scene.event(Event::Move(e.x + 20, e.y + 4), 0);
    let r = scene.toolbar_buttons(0)[0].1;
    scene.event(Event::Move(r.x + 1, r.y + 1), 0);
    scene.event(Event::Down, 0);
    scene.snapshot(0, rows(&ids[1..]), false);
    scene.event(Event::Up, 0);
    scene.event(Event::Key(Key::Enter), 0);
    assert_eq!(scene.take_action(), None);
    press(&mut scene, Control::Input);
    scene.event(Event::Text("Szkic".into()), 0);
    press(&mut scene, Control::Channel(1));
    assert!(scene.has_drafts());
}

/// The button goes down on `r`, and comes up there once `update` arrived.
fn press_through(scene: &mut ChatScene, r: Rect, update: impl FnOnce(&mut ChatScene)) {
    scene.event(Event::Move(r.x + 1, r.y + 1), 0);
    scene.event(Event::Down, 0);
    update(scene);
    scene.event(Event::Up, 0);
}
#[test]
fn a_button_held_while_an_update_arrives_is_pressed() {
    let mut scene = live_chat();
    scene.event(Event::Text("Hej".into()), 0);
    let send = control(&scene, Control::Send);
    press_through(&mut scene, send, |scene| {
        assert!(scene.on_typing(0, "u".into(), "Zofia".into(), 9000));
    });
    assert_eq!(scene.take_action(), Some(Action::Send(0, "Hej".into())));
}
#[test]
fn a_press_on_a_message_goes_along_with_it() {
    let ids = (0..70).map(|i| i.to_string()).collect::<Vec<_>>();
    // Older ones come in above, and it has another number at the same place.
    // A newer one takes that place.
    for (then, answered) in [(&ids[..69], Some("68")), (&ids[10..], None)] {
        let mut scene = live_chat();
        scene.snapshot(0, rows(&ids[10..69]), true);
        let last = scene.room().messages.len() - 1;
        let e = scene.entry_rect(last);
        scene.event(Event::Move(e.x + 20, e.y + 4), 0);
        let mut tools = scene.toolbar_buttons(last).into_iter();
        let reply = tools.find(|b| b.0 == Control::Reply(last)).unwrap().1;
        press_through(&mut scene, reply, |scene| {
            scene.snapshot(0, rows(then), false)
        });
        let mode = scene.room().mode.as_ref();
        assert_eq!(mode.map(|shell::Mode::Reply(id, _)| id.as_str()), answered);
    }
}
#[test]
fn a_press_on_a_link_opens_that_link_alone() {
    let ids = ["a".to_string()];
    let show = |scene: &mut ChatScene, link: &'static str| {
        let linked = rows(&ids).map(|mut m| {
            m.content = link;
            m
        });
        scene.snapshot(0, linked, false)
    };
    let old = "https://example.org/a";
    for (link, opens) in [(old, true), ("https://example.org/b", false)] {
        let mut scene = live_chat();
        show(&mut scene, old);
        let (x, y) = scene.channel_front().words(0);
        press_through(&mut scene, Rect::new(x + 4, y + 7, 1, 1), |scene| {
            show(scene, link)
        });
        assert_eq!(scene.take_action().is_some(), opens, "{link}");
    }
}

#[test]
fn multiline_ime_selection_and_formatting() {
    let mut scene = live_chat();
    let y = scene.geometry.field.y;
    scene.event(Event::Text("pierwsza\r\ndruga 👋🏽".into()), 0);
    assert_eq!(scene.geometry.field.y, y - 24);
    // The input method's window hangs under the second line.
    let second = scene.geometry.text.y + 6 + 24;
    assert!((second + 15..=second + 24).contains(&scene.ime_position().unwrap().1));
    scene.event(Event::Extend(Key::Left), 0);
    scene.event(Event::Key(Key::Cut), 0);
    assert_eq!(scene.take_action(), Some(Action::Copy("👋🏽".into())));
    assert_eq!(scene.room().draft.body, "pierwsza\ndruga ");
    scene.event(Event::Key(Key::Up), 0);
    scene.event(Event::Key(Key::Home), 0);
    scene.event(Event::Extend(Key::End), 0);
    scene.event(Event::Key(Key::Bold), 0);
    assert_eq!(scene.room().draft.body, "**pierwsza**\ndruga ");
    scene.event(Event::Key(Key::SelectAll), 0);
    scene.event(Event::Text("東京".into()), 0);
    assert_eq!(scene.geometry.field.y, y);
    scene.event(Event::Key(Key::Enter), 0);
    assert_eq!(scene.take_action(), Some(Action::Send(0, "東京".into())));
}

#[test]
fn voice_pointer_controls_and_compact_drawer() {
    use Control::*;
    use stellarr_client::voice::{Update, fixture};
    let mut scene = ChatScene::new(1280, 800, 12);
    scene.me_id("Stefan Król".into());
    scene.voice = Some(fixture());
    let original = scene.geometry.rail;
    let viewport = scene.geometry.viewport;
    press(&mut scene, Voice(0));
    assert_eq!(scene.voice.as_ref().unwrap().current, Some(0));
    // The dock takes the rail's foot: its line alone beside the call's room,
    // and its controls too once the room is back at a channel, which keeps
    // its height.
    assert_eq!(scene.geometry.rail.height + 53, original.height);
    scene.leave_call_view();
    assert_eq!(scene.geometry.viewport, viewport);
    assert_eq!(scene.geometry.rail.height + 97, original.height);
    // Muting answers while the call connects, and stays as it was chosen.
    let muted = |scene: &ChatScene| scene.voice.as_ref().unwrap().muted;
    assert!(!muted(&scene));
    press(&mut scene, Call(shell::Call::Mic));
    assert!(muted(&scene));
    scene.voice_update(Update::Connected(1));
    assert!(muted(&scene));
    press(&mut scene, Call(shell::Call::Mic));
    press(&mut scene, Call(shell::Call::Sound));
    assert!(scene.voice.as_ref().is_some_and(|v| v.deaf && !v.muted));
    scene.resize(420, 620);
    // A phone-sized window keeps the conversation whole; the drawer has the dock.
    assert_eq!(scene.geometry.viewport.y, TOP);
    press(&mut scene, Menu);
    assert!(scene.shell.drawer);
    press(&mut scene, Call(shell::Call::Sound));
    assert!(scene.voice.as_ref().is_some_and(|v| !v.deaf && !v.muted));
    press(&mut scene, Call(shell::Call::Hang));
    assert!(scene.voice.as_ref().unwrap().current.is_none());
    // Hanging up in the drawer leaves it open on the channels.
    assert!(scene.shell.drawer);
    press(&mut scene, Voice(1));
    assert!(!scene.shell.drawer);
    scene.voice_update(Update::Failed(3, "Błąd połączenia"));
    assert!(scene.voice.as_ref().unwrap().current.is_none());
}

#[test]
fn welcome_card_opens_server_settings_only_for_managers() {
    use stellarr_client::chat_ops::{Op, admin::Request};
    let mut c = ChatScene::connected(1280, 800, "Klub".into(), "Ja".into(), vec![]);
    // A member with nothing to manage is offered friends alone.
    assert!(
        !c.controls()
            .iter()
            .any(|(t, _)| *t == Control::Welcome(true))
    );
    c.composer_permissions(vec!["manageChannels".into()]);
    let server = control(&c, Control::Welcome(true));
    click(&mut c, server);
    assert!(c.sheet.open && !c.tools.is_open());
    assert!(matches!(
        c.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Sheet)))
    ));
}

#[test]
fn voice_only_server_has_no_transcript_composer_or_unread_receipts() {
    for (w, h) in [(320, 300), (1280, 800)] {
        let mut c = ChatScene::connected(w, h, "Klub".into(), "Ja".into(), vec![]);
        c.voice = Some(stellarr_client::voice::fixture());
        for event in [
            Event::Text("hidden".into()),
            Event::Key(Key::Enter),
            Event::Drop("file".into()),
        ] {
            c.event(event, 0);
        }
        assert!(c.take_action().is_none() && !c.has_drafts());
        assert!(!c.controls().iter().any(|(target, _)| matches!(
            target,
            Control::Input | Control::Attach | Control::Send | Control::Channel(_)
        )));
        let mut s = Surface::new(w, h);
        c.draw(&mut s);
        if w < 768 {
            let menu = control(&c, Control::Menu);
            click(&mut c, menu);
        }
        for target in [
            Control::Admin,
            Control::Voice(0),
            Control::Social,
            Control::AccountMenu,
        ] {
            control(&c, target);
        }
        let gear = control(&c, Control::Admin);
        click(&mut c, gear);
        assert!(c.appearance.open);
        c.event(Event::Key(Key::Escape), 0);
        let friends = control(&c, Control::Welcome(false));
        click(&mut c, friends);
        assert!(c.social.open);
    }
}

#[test]
fn sidebar_reorder_preserves_composer_and_message_targets() {
    let mut c = ChatScene::writing(
        1280,
        800,
        "Klub".into(),
        "Ja".into(),
        vec!["a".into(), "b".into()],
    );
    c.channels(vec![Default::default(); 2]);
    c.event(Event::Text("szkic".into()), 0);
    c.channel_order(vec![(1, "Nowa".into()), (0, "Stara".into())], vec![]);
    assert!(control(&c, Control::Channel(1)).y < control(&c, Control::Channel(0)).y);
    assert_eq!(c.group(0), "Stara");
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(c.take_action(), Some(Action::Send(0, "szkic".into())));
}

#[test]
fn escape_in_the_composer_keeps_the_field_the_draft_and_the_reply() {
    use Control::*;
    let mut scene = ChatScene::new(1280, 800, 8);
    scene.activate(Reply(7));
    scene.event(Event::Text("szkic".into()), 0);
    scene.event(Event::Key(Key::Escape), 0);
    assert_eq!(scene.focus.focused, Some(Input));
    assert!(matches!(scene.room().mode, Some(Mode::Reply(..))));
    scene.event(Event::Text("!".into()), 0);
    assert_eq!(scene.room().draft.body, "szkic!");
    // A removal being asked about is given up; the reply, the draft and
    // the field's keyboard stay.
    scene.activate(Delete(6));
    assert!(scene.delete_question_open());
    scene.event(Event::Key(Key::Escape), 0);
    assert!(!scene.delete_question_open());
    assert!(matches!(scene.room().mode, Some(Mode::Reply(..))));
    assert_eq!(scene.focus.focused, Some(Input));
    assert_eq!(scene.room().draft.body, "szkic!");
}

#[test]
fn tab_goes_round_the_text_fields_of_a_form_past_everything_else() {
    use crate::editor::tab_field;
    let order = ["link", "name", "switch", "code", "save"];
    let field = |t: &&str| matches!(*t, "name" | "code");
    let on = |at: Option<&'static str>, reverse| tab_field(order, field, at.as_ref(), reverse);
    assert_eq!(
        [false, true].map(|r| on(None, r)),
        [Some("name"), Some("code")]
    );
    for (from, next, back) in [
        ("name", "code", "code"),
        ("code", "name", "name"),
        ("switch", "code", "name"),
        ("save", "name", "code"),
    ] {
        assert_eq!(on(Some(from), false), Some(next), "{from}");
        assert_eq!(on(Some(from), true), Some(back), "{from}");
    }
    // The only field keeps the keyboard.
    assert_eq!(
        tab_field(["name", "save"], field, Some(&"name"), false),
        None
    );
}

#[test]
fn tab_indents_code_whatever_came_before() {
    use Control::*;
    let mut scene = ChatScene::new(1280, 800, 8);
    let active = scene.active;
    scene.rooms[active].draft.code.on = true;
    scene.focus.focused = Some(Input);
    scene.event(Event::Tab { reverse: false }, 0);
    assert_eq!(scene.room().draft.body, "  ");
    assert_eq!(scene.focus.focused, Some(Input));
    // Escape leaves the field as it is, and Tab indents as before.
    scene.event(Event::Key(Key::Escape), 0);
    scene.event(Event::Tab { reverse: false }, 0);
    assert_eq!(scene.focus.focused, Some(Input));
    assert_eq!(scene.room().draft.body, "    ");
    scene.event(Event::Tab { reverse: true }, 0);
    assert_eq!(scene.room().draft.body, "  ");
}

/// What a busy server sends that only the rooms show leaves the stage's
/// own window as it was, so the app draws the main window alone for it.
#[test]
fn updates_only_the_rooms_show_leave_the_stage_window_as_it_was() {
    let mut c = ChatScene::call_fixture(1280, 800, 8, true, false);
    let rooms = c.rooms.len();
    c.live = Some(live::Session {
        server: "Klub".into(),
        me: "Ja".into(),
        names: (0..rooms).map(|i| format!("kanał-{i}")).collect(),
        notice: String::new(),
        reconnecting: false,
        older: false,
        pending: vec![None; rooms],
        edits: vec![false; rooms],
        reading: Default::default(),
    });
    let stage = |c: &mut ChatScene| {
        let mut s = Surface::new(POPOUT_SIZE.0, POPOUT_SIZE.1);
        c.draw_popout(&mut s);
        s.pixels().to_vec()
    };
    let main = |c: &ChatScene| {
        let mut s = Surface::new(1280, 800);
        c.draw(&mut s);
        s.pixels().to_vec()
    };
    let (window, room) = (stage(&mut c), main(&c));
    let m = std::sync::Arc::new(stellarr_client::Message::default());
    c.snapshot(
        0,
        [Message {
            raw: Some(&m),
            id: "1",
            name: "Ola",
            created_at: "2026-12-21 18:02",
            content: "Kto gra wieczorem?",
            edited: false,
            own: false,
            author_id: "u1",
            reply: None,
            likes: 0,
            liked: false,
        }],
        false,
    );
    c.unread((0..rooms as u32).collect());
    c.notice("Spróbuj ponownie.");
    c.social_presence("u1", "idle");
    c.on_typing(0, "u2".into(), "Ela".into(), 5_000);
    assert!(main(&c) != room, "the main window shows them");
    assert!(stage(&mut c) == window, "the stage's window does not");
    // The call's new pictures do reach it.
    c.fixture_pictures(1);
    assert!(stage(&mut c) != window);
}

mod pointer;

#[test]
fn text_in_a_size_that_is_not_baked_stops_a_test_without_being_quoted() {
    let draw = || stellarr_ui::text::Face::new(19, 700).width("Sekret Ady");
    let said = std::panic::catch_unwind(draw).unwrap_err();
    let said = said.downcast_ref::<String>().unwrap();
    assert!(said.contains("19 px and 700"), "{said}");
    assert!(!said.contains("Sekret"), "{said}");
}
