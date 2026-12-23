use super::super::chips;
use super::super::tests::{channel, press, rect, tap, thread};
use super::*;
use crate::outgoing::tests::{has, history, last, read, scene};
use std::sync::Arc;
use stellarr_client::{
    chat_ops::{Attachment, Op, uploads::Refusal},
    voice::memo::synthetic_recording,
};

/// A recording of three seconds with ten levels heard, in the open field.
pub(crate) fn tape(c: &mut ChatScene, fault: Option<Fault>) {
    c.open_recorder();
    assert!(c.tapes.row.is_some());
    c.put_tape(Ok(synthetic_recording(3., vec![0.5; 10], fault)));
    assert!(c.tick_tape(0));
}
/// A channel that knows whose messages are yours, with a microphone.
fn sending() -> ChatScene {
    let mut c = scene();
    c.voice = Some(stellarr_client::voice::fixture());
    c
}
/// Moves on until the recording has closed.
fn close(c: &mut ChatScene) {
    for now in 1..5_000 {
        c.tick_tape(now * 1_000);
        let row = c.tapes.row.as_ref().unwrap();
        if !matches!(row.phase, Phase::Taping(_)) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("the recording never closed")
}
/// A finished recording, to listen to or send.
pub(crate) fn take(c: &mut ChatScene) {
    tape(c, None);
    c.press_tape(Knob::Stop);
    close(c);
}
fn knobs(c: &ChatScene) -> Vec<Knob> {
    let list = c.controls().into_iter();
    list.filter_map(|(k, _)| match k {
        Control::Tape(k) => Some(k),
        _ => None,
    })
    .collect()
}
fn error(c: &ChatScene) -> &'static str {
    c.tapes.row.as_ref().unwrap().error
}
/// The number of the one voice message that starts to upload.
fn upload(c: &mut ChatScene) -> u64 {
    match &c.take_uploads()[..] {
        [(0, Op::Attach(chip, Source::Voice(_)))] => *chip,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_recording_takes_the_box_and_keeps_going_in_the_background() {
    let mut c = channel(1280, 800);
    let field = c.geometry.field;
    tape(&mut c, None);
    assert_eq!(c.geometry.field, field);
    assert_eq!(knobs(&c), [Knob::Drop, Knob::Stop]);
    // Neither the field nor its buttons are there meanwhile.
    for gone in [Control::Input, Control::Attach, Control::Emoji] {
        assert_eq!(rect(&c, gone), None, "{gone:?}");
    }
    c.event(Event::Text("Hej".into()), 0);
    assert_eq!(c.room().draft.body, "");
    // Another window taking the focus leaves it alone.
    c.event(Event::Blur, 0);
    assert_eq!(c.tapes.row.as_ref().unwrap().time, 3.);
    assert_eq!(c.tape_deadline(), Some(LOOK_MS));
    // Escape throws it away and gives the field back.
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.taping());
    assert_eq!(c.tape_deadline(), None);
    c.event(Event::Text("Hej".into()), 0);
    assert_eq!(c.room().draft.body, "Hej");
}

#[test]
fn the_last_half_minute_is_counted_down() {
    crate::language::sign_in(crate::language::Locale::Pl);
    let mut c = channel(1280, 800);
    let said = |c: &mut ChatScene, seconds| {
        c.open_recorder();
        c.put_tape(Ok(synthetic_recording(seconds, vec![], None)));
        c.tick_tape(0);
        let row = c.tapes.row.as_ref().unwrap();
        let seen = (row.words().into_owned(), row.near());
        c.close_tape();
        seen
    };
    assert_eq!(said(&mut c, 569.), ("Nagrywanie".into(), false));
    assert_eq!(said(&mut c, 575.5), ("Zostało 0:24".into(), true));
}

#[test]
fn a_take_uploads_posts_and_gives_the_box_back() {
    let mut c = channel(1280, 800);
    c.activate(Control::Reply(1));
    let answered = match &c.room().mode {
        Some(Mode::Reply(id, _)) => id.clone(),
        None => panic!("no reply"),
    };
    take(&mut c);
    assert_eq!(knobs(&c), [Knob::Drop, Knob::Play, Knob::Send]);
    assert_eq!(c.tapes.row.as_ref().unwrap().levels.len(), BARS);
    assert_eq!(c.tape_deadline(), None);
    tap(&mut c, Control::Tape(Knob::Send));
    // A second press sends nothing more.
    tap(&mut c, Control::Tape(Knob::Send));
    let chip = upload(&mut c);
    assert!(c.take_action().is_none());
    c.chat_result(0, chips::uploaded(chip, "voice"));
    let Some(Action::Files {
        room: 0,
        reply,
        content,
        files,
    }) = c.take_action()
    else {
        panic!("not posted")
    };
    assert_eq!((content.as_str(), &files[..]), ("", &["voice".into()][..]));
    assert_eq!(reply, Some(answered));
    assert!(c.taping());
    c.finish_send(0, None);
    assert!(!c.taping());
    assert!(c.room().mode.is_none());
    assert_eq!(c.focus.focused, Some(Control::Input));
}

#[test]
fn a_refused_message_keeps_its_recording_for_another_try() {
    let mut c = channel(1280, 800);
    let field = c.geometry.field;
    take(&mut c);
    c.press_tape(Knob::Send);
    let chip = upload(&mut c);
    let refusal = Refusal::Network;
    c.chat_result(0, ResultView::ChipFailed { chip, refusal });
    assert_eq!(error(&c), web!("recorder.sendFailed"));
    // The reason is a line of its own in the box, which grows upwards.
    let told = c.geometry.field;
    assert_eq!(told.y + told.height as i32, field.y + field.height as i32);
    assert!(told.height > field.height + 20);
    // It uploads again, is refused as a message, and is only posted then.
    c.press_tape(Knob::Send);
    assert_eq!(error(&c), "");
    let chip = upload(&mut c);
    c.chat_result(0, chips::uploaded(chip, "voice"));
    assert!(c.take_action().is_some());
    c.finish_send(0, Some("offline"));
    assert_eq!(error(&c), web!("recorder.sendFailed"));
    c.press_tape(Knob::Send);
    assert!(c.take_uploads().is_empty());
    assert!(matches!(
        c.take_action(),
        Some(Action::Files { files, .. }) if files == ["voice"]
    ));
}

#[test]
fn a_recording_leaves_with_its_channel_but_a_sent_one_arrives() {
    let mut c = channel(1280, 800);
    tape(&mut c, None);
    tap(&mut c, Control::Channel(1));
    assert!(c.tapes.row.is_none());
    c.take_action();
    tap(&mut c, Control::Channel(0));
    c.take_action();
    take(&mut c);
    c.press_tape(Knob::Send);
    let chip = upload(&mut c);
    tap(&mut c, Control::Channel(1));
    c.take_action();
    assert!(!c.taping());
    c.chat_result(0, chips::uploaded(chip, "voice"));
    assert!(matches!(
        c.take_action(),
        Some(Action::Files { room: 0, .. })
    ));
    c.finish_send(0, None);
    assert!(!c.tapes_waiting());
}

#[test]
fn a_thread_records_in_its_own_box_and_answers_its_first_message() {
    let mut c = thread(1280, 800);
    let laid = |c: &ChatScene| c.thread_box(c.thread_rect());
    let before = laid(&c).frame;
    take(&mut c);
    assert!(c.taping_thread() && !c.taping());
    let now = laid(&c);
    assert_eq!((now.frame, now.text), (before, Rect::default()));
    let list: Vec<_> = now.slots.iter().map(|s| s.0).collect();
    let row = [Knob::Drop, Knob::Play, Knob::Send].map(Control::Tape);
    assert_eq!(list, row);
    c.event(Event::Text("Hej".into()), 0);
    assert!(c.thread_draft().is_none_or(|d| d.body.is_empty()));
    let send = now.slots[2].1;
    press(&mut c, send);
    let chip = upload(&mut c);
    c.chat_result(0, chips::uploaded(chip, "voice"));
    assert!(matches!(
        c.take_action(),
        Some(Action::Files { reply: Some(root), .. }) if root == "0"
    ));
    c.finish_send(0, None);
    assert!(!c.taping_thread());
    c.event(Event::Text("Hej".into()), 0);
    assert_eq!(c.thread_draft().unwrap().body, "Hej");
}

#[test]
fn a_recording_that_failed_says_why_and_can_be_tried_again() {
    let mut c = channel(1280, 800);
    // The fixture has no microphone.
    tap(&mut c, Control::Record);
    assert_eq!(knobs(&c), [Knob::Drop, Knob::Retry]);
    assert_eq!(error(&c), web!("voice.microphoneNotWorking"));
    c.close_tape();
    for (fault, why) in [
        (Fault::Broken, web!("recorder.interrupted")),
        (Fault::Short, web!("recorder.tooShort")),
    ] {
        tape(&mut c, Some(fault));
        // The key that stopped it stays in the row.
        c.focus.focused = Some(Control::Tape(Knob::Stop));
        c.event(Event::Key(Key::Enter), 0);
        close(&mut c);
        assert_eq!(error(&c), why);
        assert_eq!(c.focus.focused, Some(Control::Tape(Knob::Drop)));
        c.close_tape();
    }
}

#[test]
fn tab_goes_on_from_the_button_that_began_a_recording() {
    let tab = |c: &mut ChatScene, reverse| {
        c.event(Event::Tab { reverse }, 0);
        c.focus.focused
    };
    let drop = Some(Control::Tape(Knob::Drop));
    let mut c = channel(1280, 800);
    tape(&mut c, None);
    assert_eq!(c.focus.focused, None);
    assert_eq!(tab(&mut c, false), drop);
    let before = tab(&mut c, true);
    assert!(before.is_some_and(|c| !matches!(c, Control::Tape(_))));
    c.focus.focused = None;
    assert_eq!(tab(&mut c, true), before);
    // The thread's box has the same row.
    let mut c = thread(1280, 800);
    tape(&mut c, None);
    for knob in [Knob::Drop, Knob::Stop] {
        c.event(Event::Tab { reverse: false }, 0);
        assert!(c.thread_tool_keyed(Control::Tape(knob)), "{knob:?}");
    }
}

#[test]
fn a_readers_press_records_and_sends_nothing_by_itself() {
    use crate::accessibility::press_by_reader;
    let mut c = sending();
    press_by_reader(&mut c, Control::Record);
    // The fixture has no microphone.
    assert_eq!(knobs(&c), [Knob::Drop, Knob::Retry]);
    press_by_reader(&mut c, Control::Tape(Knob::Retry));
    c.put_tape(Ok(synthetic_recording(3., vec![0.5; 10], None)));
    c.tick_tape(0);
    press_by_reader(&mut c, Control::Tape(Knob::Stop));
    close(&mut c);
    // The same press again plays what was said: Send waits for its own.
    assert_eq!(c.focus.focused, Some(Control::Tape(Knob::Play)));
    assert!(c.take_uploads().is_empty());
    press_by_reader(&mut c, Control::Tape(Knob::Send));
    upload(&mut c);
}

#[test]
fn a_voice_message_goes_alone() {
    let mut c = channel(1280, 800);
    assert!(c.recorder_available());
    c.event(Event::Text("Hej".into()), 0);
    assert!(!c.recorder_available());
    c.event(Event::Key(Key::Enter), 0);
    c.take_action();
    // Nor while the message before it is on its way.
    c.rooms[0].draft = Draft::default();
    assert!(!c.recorder_available());
    c.finish_send(0, None);
    assert!(c.recorder_available());
}

#[test]
fn the_bars_grow_in_from_the_right_and_fill_behind_the_playhead() {
    let mut c = channel(1280, 800);
    tape(&mut c, None);
    let wave = |c: &ChatScene| {
        let row = c.tapes.row.as_ref().unwrap();
        c.lay_tape(row, c.geometry.field).wave
    };
    // The columns with an accent bar in the middle row, from the left.
    let bars = |c: &ChatScene| {
        let r = wave(c);
        let mut s = Surface::new(1280, 800);
        c.draw(&mut s);
        let y = r.y as usize + 12;
        let at = |x: i32| {
            let i = (y * 1280 + x as usize) * 4;
            let p = &s.pixels()[i..i + 3];
            // Only the accent has far more blue than red.
            p[2] > p[0].saturating_add(40)
        };
        (0..r.width as i32)
            .filter(|x| at(r.x + x))
            .collect::<Vec<_>>()
    };
    let r = wave(&c);
    let seen = bars(&c);
    // Ten bars, three pixels apart, end at the right edge.
    assert_eq!(seen.last(), Some(&(r.width as i32 - 1)));
    assert!(seen[0] >= r.width as i32 - 30, "{seen:?}");
    c.press_tape(Knob::Stop);
    close(&mut c);
    assert!(bars(&c).is_empty());
    c.tapes.row.as_mut().unwrap().time = 1.5;
    let seen = bars(&c);
    let half = wave(&c).width as i32 / 2;
    assert!(seen[0] < 4 && (half - 6..=half + 2).contains(seen.last().unwrap()));
}

/// What the server says of the voice message it took.
fn on_the_server() -> Attachment {
    Attachment {
        id: "voice".into(),
        name: "voice.ogg".into(),
        content_type: "audio/ogg".into(),
        size: 4_096,
        is_voice_message: true,
        ..Attachment::default()
    }
}
/// Sends the take in the box and lets the server have its file.
fn post(c: &mut ChatScene) -> Option<Action> {
    c.press_tape(Knob::Send);
    let chip = upload(c);
    let file = Box::new(on_the_server());
    c.chat_result(0, ResultView::ChipReady { chip, file });
    c.take_action()
}

#[test]
fn a_voice_message_stands_in_the_list_as_soon_as_it_is_posted() {
    let mut c = sending();
    let mut rows = history();
    read(&mut c, 0, &rows);
    c.scroll_by(-400);
    take(&mut c);
    assert!(!c.at_bottom());
    assert!(matches!(post(&mut c), Some(Action::Files { room: 0, .. })));
    let shown = |c: &ChatScene| last(c).wire().unwrap().attachments.clone();
    assert!(last(&c).outgoing() && c.at_bottom());
    assert_eq!(shown(&c), [on_the_server()]);
    // Refused, it goes from the list and waits in the box.
    c.finish_send(0, Some("offline"));
    assert_eq!(c.room().messages.len(), 20);
    assert_eq!(error(&c), web!("recorder.sendFailed"));
    // The second try posts the file the server has, and shows it whole.
    c.press_tape(Knob::Send);
    assert!(c.take_uploads().is_empty() && c.take_action().is_some());
    assert_eq!(shown(&c), [on_the_server()]);
    // The server's copy takes its place, and the answer does not carry off
    // someone who reads further up.
    let mut copy = has("m20", "ada", 20, "");
    copy.attachments = vec![on_the_server()];
    rows.push(Arc::new(copy));
    read(&mut c, 0, &rows);
    c.scroll_by(-400);
    let place = c.room().timeline.offset();
    c.finish_send(0, None);
    assert!(!c.taping());
    assert_eq!(c.room().messages.len(), 21);
    assert!(last(&c).has_id("m20"));
    assert_eq!(c.room().timeline.offset(), place);
}

#[test]
fn a_voice_message_in_a_thread_stands_there_and_in_the_channel() {
    let mut c = sending();
    read(&mut c, 0, &history());
    c.open_thread(0, "m0".into(), false);
    let Some(Action::Lookup(0, token, Some(Op::Thread(id)))) = c.take_action() else {
        panic!("the thread is not asked for")
    };
    let root = has("m0", "emil", 0, "Cześć");
    c.lookup_result(0, token, ResultView::Thread(id, vec![root]));
    take(&mut c);
    assert!(c.taping_thread());
    assert!(matches!(
        post(&mut c),
        Some(Action::Files { reply: Some(root), .. }) if root == "m0"
    ));
    let ends = |c: &ChatScene| {
        let there = c.thread_history().unwrap().1.last().unwrap().outgoing();
        (there, last(c).outgoing())
    };
    assert_eq!(ends(&c), (true, true));
    c.finish_send(0, Some("offline"));
    assert_eq!(ends(&c), (false, false));
    assert!(c.taping_thread());
}
