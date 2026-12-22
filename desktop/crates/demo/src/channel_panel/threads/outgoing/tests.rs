use super::*;
use crate::outgoing::tests::{has, history, last, read, scene, send, tail};
use stellarr_client::Quote;

/// The thread under the first message of the history, which `emil` wrote.
fn root() -> Wire {
    has("m0", "emil", 0, "Cześć")
}
/// `m` as an answer in that thread.
fn answer(mut m: Wire) -> Wire {
    m.reply_to = Some(Quote {
        id: "m0".into(),
        author_name: "emil".into(),
        preview: "Cześć".into(),
    });
    m
}
/// What the server says the thread holds.
fn holds(c: &mut ChatScene, rows: &[Wire]) {
    c.thread_result(ResultView::Thread("m0".into(), rows.to_vec()))
}
fn open() -> ChatScene {
    let mut c = scene();
    read(&mut c, 0, &history());
    c.open_thread(0, "m0".into(), false);
    let Some(Action::Lookup(0, token, Some(Op::Thread(id)))) = c.take_action() else {
        panic!()
    };
    c.lookup_result(0, token, ResultView::Thread(id, vec![root()]));
    c.thread_field_focus();
    c
}
fn thread_words(c: &ChatScene) -> Vec<&str> {
    let (_, rows) = c.thread_history().unwrap();
    rows.iter().map(|row| row.body.as_str()).collect()
}

#[test]
fn an_answer_in_a_thread_stands_there_and_in_the_channel() {
    let mut c = open();
    let mut rows = history();
    let sent = send(&mut c, "Hej");
    assert_eq!(sent, Some(Action::Reply(0, "m0".into(), "Hej".into())));
    assert_eq!(thread_words(&c), ["Cześć", "Hej"]);
    assert_eq!(tail(&c, 2), ["Cześć", "Hej"]);
    let quote = last(&c).wire().unwrap().reply_to.clone().unwrap();
    assert_eq!(quote.author_name, "emil");
    // It fails: gone from both, kept in the thread's field.
    c.finish_send(0, Some("offline"));
    assert_eq!(thread_words(&c), ["Cześć"]);
    assert_eq!(c.room().messages.len(), 20);
    assert_eq!(c.thread_caption(), "Hej");

    send(&mut c, "");
    assert_eq!(thread_words(&c), ["Cześć", "Hej"]);
    let copy = answer(has("m20", "ada", 20, "Hej"));
    rows.push(Arc::new(copy.clone()));
    read(&mut c, 0, &rows);
    let there = |c: &ChatScene| c.thread_history().unwrap().1[1].has_id("m20");
    assert!(there(&c) && last(&c).has_id("m20"));
    c.finish_send(0, None);
    assert_eq!(thread_words(&c), ["Cześć", "Hej"]);
    assert_eq!(c.room().messages.len(), 21);
    assert_eq!(c.thread_caption(), "");
    // The thread is read again after the answer, with yours in it once.
    holds(&mut c, &[root(), copy]);
    assert_eq!(thread_words(&c), ["Cześć", "Hej"]);
    assert!(there(&c));
}

#[test]
fn a_thread_read_while_your_answer_waits_keeps_it_last() {
    let mut c = open();
    send(&mut c, "Hej");
    holds(&mut c, &[root(), answer(has("m20", "mira", 20, "Hej"))]);
    assert_eq!(thread_words(&c), ["Cześć", "Hej", "Hej"]);
    assert!(c.thread_history().unwrap().1[2].outgoing());
}
