//! What stands under a message, what the worker is asked for and in which
//! order, and what is kept of it all.
use super::*;
use crate::inline::select::Worded;
use crate::inline::stops::Stop;
use crate::select::List;
use stellarr_client::translation::Language;

const CALL: &str = "Are you joining the call tonight?";
const CALLED: &str = "Wpadasz dziś wieczorem na rozmowę?";
const KINO: &str = "Kommst du heute Abend mit uns ins Kino?";
const POLISH: Choice = Choice {
    on: true,
    into: Language::Polish,
};

fn fill(c: &mut ChatScene, messages: &[&str], edited: bool) {
    let ids: Vec<_> = (0..messages.len()).map(|i| format!("m{i}")).collect();
    let list = messages.iter().zip(&ids).map(|(content, id)| Message {
        raw: None,
        id,
        name: "Ola",
        created_at: "2026-07-14T16:30:00Z",
        content,
        edited,
        own: false,
        reply: None,
        likes: 0,
        liked: false,
        author_id: "ola",
    });
    c.snapshot(0, list, false);
}
fn empty() -> ChatScene {
    let rooms = vec!["ogólny".into()];
    ChatScene::connected(1280, 800, "Klub".into(), "Ja".into(), rooms)
}
/// A channel with these messages, the oldest first.
fn channel(messages: &[&str]) -> ChatScene {
    let mut c = empty();
    fill(&mut c, messages, false);
    c
}
/// Turns translation on, with the model here.
pub(crate) fn turn_on(c: &mut ChatScene, choice: Choice, automatic: bool) {
    let _ = turn_on_watched(c, choice, automatic);
}
/// The same, and gives what the worker is asked for.
pub(crate) fn turn_on_watched(
    c: &mut ChatScene,
    choice: Choice,
    automatic: bool,
) -> impl Fn() -> Wish + use<> {
    let (asks, wishes) = Asks::new();
    c.translation_update(Update::Asks(asks));
    c.translation_update(Update::Account(choice, automatic));
    c.translation_update(Update::Model(Model::Ready));
    move || wishes.borrow().clone()
}
fn row(c: &ChatScene, i: usize) -> &Row {
    &c.rooms[c.active].messages[i]
}
fn lines(c: &ChatScene) -> Vec<Line> {
    let rows = c.rooms[c.active].messages.iter();
    rows.map(|row| row.line).collect()
}
/// The words that a row shows.
fn shown(c: &ChatScene, i: usize) -> String {
    row(c, i).blocks().collect::<Vec<_>>().join("\n")
}
fn press(c: &mut ChatScene, i: usize) {
    c.turn_translation(List::Front, i);
    c.tick_translations();
}
/// The texts that the worker is asked for, the first one first.
fn asked(c: &ChatScene) -> Vec<&str> {
    let asked = c.translations.asked.iter();
    asked.map(|asked| asked.text.0.reveal()).collect()
}
/// The worker's answer to one of them.
fn answer(c: &mut ChatScene, words: &str, made: Option<&str>) {
    let is = |asked: &&Asked| asked.text.0.reveal() == words;
    let asked = c.translations.asked.iter().find(is);
    let id = asked.expect("a text that was asked for").ask.id;
    let made = made.map(|words| Secret::new(words.into()));
    c.translation_update(Update::Done(id, made));
    c.tick_translations();
}

#[test]
fn a_message_is_offered_translated_and_turned() {
    let numbers = "12:30 👍";
    let mut c = channel(&[CALL, "Widzimy się jutro na rynku.", KINO, numbers]);
    assert_eq!(lines(&c), [Line::Nothing; 4]);
    let wish = turn_on_watched(&mut c, POLISH, false);
    // Not one in the reader's language, nor where there is nothing to say.
    let offered = [Line::Offered, Line::Nothing, Line::Offered, Line::Nothing];
    assert_eq!(lines(&c), offered);
    c.tick_translations();
    assert!(wish().texts.is_empty() && wish().into == Some(Language::Polish));

    press(&mut c, 0);
    assert_eq!(row(&c, 0).line, Line::Waiting);
    assert_eq!((asked(&c), wish().texts.len()), (vec![CALL], 1));
    assert!(!format!("{:?}", wish()).contains("joining"));
    answer(&mut c, CALL, Some(CALLED));
    assert_eq!(
        (row(&c, 0).line, shown(&c, 0)),
        (Line::Shown, CALLED.into())
    );
    // What is copied, quoted and rewritten stays the author's.
    assert_eq!(row(&c, 0).body, CALL);
    press(&mut c, 0);
    assert_eq!(
        (row(&c, 0).line, shown(&c, 0)),
        (Line::Original, CALL.into())
    );
    press(&mut c, 0);
    assert_eq!(
        (row(&c, 0).line, shown(&c, 0)),
        (Line::Shown, CALLED.into())
    );
    assert!(wish().texts.is_empty());

    c.translation_update(Update::Account(Choice::default(), false));
    assert_eq!(
        (row(&c, 0).line, shown(&c, 0)),
        (Line::Nothing, CALL.into())
    );
    assert_eq!(wish().into, None);
}
/// The models know no third language. The web gives them those as well.
#[test]
fn by_itself_only_what_is_in_the_other_language_is_translated() {
    let mut c = channel(&[CALL, KINO, "merci", CALLED, CALL]);
    turn_on(&mut c, POLISH, true);
    c.tick_translations();
    let waits = [
        Line::Waiting,
        Line::Offered,
        Line::Offered,
        Line::Nothing,
        Line::Waiting,
    ];
    assert_eq!(lines(&c), waits);
    // The same words are translated once.
    assert_eq!(asked(&c), [CALL]);
    answer(&mut c, CALL, Some(CALLED));
    assert_eq!((shown(&c, 0), shown(&c, 4)), (CALLED.into(), CALLED.into()));
    // The reader may still ask for the others.
    press(&mut c, 1);
    assert_eq!(asked(&c), [KINO]);
    // One that comes back as it was had nothing to translate.
    answer(&mut c, KINO, Some(KINO));
    assert_eq!(row(&c, 1).line, Line::Nothing);
}
#[test]
fn a_failure_is_told_only_where_a_translation_was_asked_for() {
    let mut c = channel(&[CALL]);
    turn_on(&mut c, POLISH, true);
    c.tick_translations();
    answer(&mut c, CALL, None);
    assert_eq!(lines(&c), [Line::Offered]);
    // It is not asked for over and over.
    c.tick_translations();
    assert!(asked(&c).is_empty());
    press(&mut c, 0);
    assert_eq!((row(&c, 0).line, asked(&c)), (Line::Waiting, vec![CALL]));
    answer(&mut c, CALL, None);
    assert_eq!((row(&c, 0).line, shown(&c, 0)), (Line::Failed, CALL.into()));
    // For want of the model, which is fetched once more with the next press.
    c.translation_update(Update::Model(Model::Failed));
    press(&mut c, 0);
    assert!(c.translations.fetching);
    answer(&mut c, CALL, None);
    assert_eq!(row(&c, 0).line, Line::Failed);
    c.translation_update(Update::Model(Model::Ready));
    assert_eq!(row(&c, 0).line, Line::Waiting);
}
#[test]
fn the_parts_round_a_block_of_code_are_translated_and_the_code_stays() {
    let (before, after) = ("Look at this function:", "Do you know why it fails?");
    let body = format!("{before}\n```rust\nlet the = 1;\n```\n{after}");
    let mut c = channel(&[&body]);
    turn_on(&mut c, POLISH, false);
    press(&mut c, 0);
    assert_eq!(asked(&c), [before, after]);
    answer(&mut c, before, Some("Spójrz na tę funkcję:"));
    // Nothing shows before all of it is here.
    assert_eq!((row(&c, 0).line, asked(&c)), (Line::Waiting, vec![after]));
    answer(&mut c, after, Some("Wiesz, czemu to nie działa?"));
    let words = "Spójrz na tę funkcję:\nlet the = 1;\nWiesz, czemu to nie działa?";
    assert_eq!((row(&c, 0).line, shown(&c, 0)), (Line::Shown, words.into()));

    let mut c = channel(&["```\nare you there\n```"]);
    turn_on(&mut c, POLISH, true);
    assert_eq!(lines(&c), [Line::Nothing]);
}
#[test]
fn a_translation_does_no_more_than_the_message() {
    let link = |c: &ChatScene| {
        let stops = c.row_words(0).into_iter();
        stops
            .filter(|(stop, _)| matches!(stop, Stop::Link(_)))
            .count()
    };
    let (own, other) = ("https://example.org/map", "https://example.org/other");
    let body = format!("The way there is on {own}, will you find it?");
    for (to, links) in [(own, 1), (other, 0)] {
        let mut c = channel(&[&body]);
        assert_eq!(link(&c), 1);
        turn_on(&mut c, POLISH, true);
        c.tick_translations();
        answer(
            &mut c,
            &body,
            Some(&format!("Droga jest na {to}, trafisz?")),
        );
        assert_eq!((row(&c, 0).line, link(&c)), (Line::Shown, links), "{to}");
    }
    // What a spoiler covers does not show because its marks were lost.
    let body = "I think that ||the butler|| did it in the library.";
    let mut c = channel(&[body]);
    turn_on(&mut c, POLISH, false);
    press(&mut c, 0);
    answer(
        &mut c,
        body,
        Some("Myślę, że kamerdyner zrobił to w bibliotece."),
    );
    assert_eq!(row(&c, 0).line, Line::Failed);
    assert!(!shown(&c, 0).contains("kamerdyner"));
    press(&mut c, 0);
    answer(&mut c, body, Some("Myślę, że ||kamerdyner|| zrobił to."));
    assert_eq!(row(&c, 0).line, Line::Shown);
    assert_eq!(row(&c, 0).revealed(), [false]);
    // An uncovered one stays so in both languages.
    c.press_words(0, Stop::Spoiler(0));
    press(&mut c, 0);
    assert_eq!(
        (row(&c, 0).line, row(&c, 0).revealed()),
        (Line::Original, &[true][..])
    );
}
#[test]
fn a_changed_message_is_translated_anew_and_keeps_its_mark() {
    let mut c = channel(&[CALL]);
    turn_on(&mut c, POLISH, true);
    c.tick_translations();
    answer(&mut c, CALL, Some(CALLED));
    let other = "Are you joining the call tomorrow?";
    fill(&mut c, &[other], true);
    c.tick_translations();
    assert_eq!((row(&c, 0).line, asked(&c)), (Line::Waiting, vec![other]));
    let made = "Wpadasz jutro na rozmowę?";
    answer(&mut c, other, Some(made));
    assert_eq!((shown(&c, 0), row(&c, 0).marked()), (made.into(), true));
}
/// What is on the view comes first, from its end up, and what the reader
/// scrolled away from is not translated any more.
#[test]
fn the_newest_in_sight_is_asked_for_first_and_what_left_is_dropped() {
    let messages: Vec<_> = (0..120)
        .map(|i| format!("Are you joining call number {i} tonight?"))
        .collect();
    let mut c = channel(&messages.iter().map(String::as_str).collect::<Vec<_>>());
    let wish = turn_on_watched(&mut c, POLISH, true);
    c.rooms[0].timeline.scroll_to_end();
    c.tick_translations();
    let view = c.rooms[0].timeline.visible();
    assert!(view.end == 120 && view.len() > 5 && view.len() < 80);
    assert_eq!(asked(&c)[0], messages[119]);
    assert_eq!(asked(&c)[view.len() - 1], messages[view.start]);
    // Then the nearest one over it.
    assert_eq!(asked(&c)[view.len()], messages[view.start - 1]);
    assert_eq!(asked(&c).len(), view.len() + AHEAD);
    let first = wish().texts[0].id;
    // The worker's answer to one of them leaves the others as they are.
    let rest = c.translations.asked[1].ask.id;
    answer(&mut c, &messages[119], Some(CALLED));
    assert_eq!(wish().texts[0].id, rest);
    assert!(wish().texts.iter().all(|ask| ask.id != first));

    c.rooms[0].timeline.scroll_to(0);
    c.tick_translations();
    let view = c.rooms[0].timeline.visible();
    assert_eq!(asked(&c)[0], messages[view.end - 1]);
    assert_eq!(asked(&c).len(), view.len() + AHEAD);
    assert!(!asked(&c).contains(&messages[118].as_str()));
    assert_eq!(wish().texts.len(), asked(&c).len());
}
#[test]
fn a_choice_that_the_account_refused_is_put_back_and_told() {
    let mut c = channel(&[CALL]);
    let wish = turn_on_watched(&mut c, Choice::default(), false);
    c.choose_translation(POLISH);
    let action = c.take_action();
    assert!(matches!(action, Some(Action::Translation(POLISH, false))));
    assert_eq!(
        (lines(&c)[0], wish().into),
        (Line::Offered, Some(Language::Polish))
    );
    // What the account had before is no news.
    c.translation_update(Update::Account(Choice::default(), false));
    assert_eq!(c.translations.choice(), POLISH);
    c.translation_update(Update::Saved(POLISH, false));
    assert_eq!(
        (c.translations.choice(), wish().into),
        (Choice::default(), None)
    );
    assert_eq!(lines(&c), [Line::Nothing]);
    c.choose_translation(POLISH);
    c.translation_update(Update::Saved(POLISH, true));
    c.translate_by_itself(true);
    assert_eq!(lines(&c), [Line::Waiting]);
    // Another language has another model, which may still have to come.
    let english = Choice {
        into: Language::English,
        ..POLISH
    };
    c.choose_translation(english);
    assert!(!c.translations.automatic() && c.translations.model() == Model::Checking);
}
/// Another server's scene begins with none of its own.
#[test]
fn the_translations_of_channels_outlive_a_change_of_server() {
    let mut old = channel(&[CALL]);
    let wish = turn_on_watched(&mut old, POLISH, true);
    old.tick_translations();
    answer(&mut old, CALL, Some(CALLED));
    let mut c = empty();
    c.adopt_translations(&mut old);
    fill(&mut c, &[CALL, "Are you there?"], false);
    c.tick_translations();
    assert_eq!(lines(&c), [Line::Shown, Line::Waiting]);
    assert_eq!((asked(&c), wish().texts.len()), (vec!["Are you there?"], 1));
}
#[test]
fn the_keyboard_presses_the_line_and_stays_on_it() {
    let mut c = channel(&[CALL]);
    turn_on(&mut c, POLISH, false);
    let stop = |c: &ChatScene| {
        let mut stops = c.row_words(0).into_iter();
        stops.any(|(stop, _)| stop == Stop::Translation)
    };
    assert!(stop(&c));
    c.focus.focused = Some(Control::Words(0, Stop::Translation));
    c.press_words(0, Stop::Translation);
    // It has nothing to press now, only what it tells.
    assert_eq!(row(&c, 0).line, Line::Waiting);
    assert!(stop(&c) && row(&c, 0).word_press(Stop::Translation).is_none());
    assert!(row(&c, 0).word_name(Stop::Translation).is_some());
    c.focus.focused = None;
    assert!(!stop(&c));
}
#[test]
fn only_so_many_translations_are_kept() {
    let mut memory = Memory::default();
    for i in 0..=KEPT {
        memory.keep(Text::new(&i.to_string()), Made::Same);
    }
    memory.keep(Text::new("1"), Made::Failed);
    assert_eq!((memory.made.len(), memory.order.len()), (KEPT, KEPT));
    assert!(!memory.made.contains_key("0") && memory.made.contains_key("1"));
    let failed = |_: &str, made: &Made| matches!(made, Made::Failed);
    assert!(memory.forget(failed) && !memory.forget(failed));
    assert_eq!(
        (memory.made.len(), memory.order.len()),
        (KEPT - 1, KEPT - 1)
    );
}
#[test]
fn numbers_links_and_emoji_alone_are_no_words() {
    for text in ["", "12:30", "👍 :)", "a b c", "https://example.org/words"] {
        assert!(!worded(text), "{text}");
    }
    for text in ["ok", "1 kg", "żółć", "mapa:https://example.org/a"] {
        assert!(worded(text), "{text}");
    }
}
