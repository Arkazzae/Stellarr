use super::*;
use crate::accessibility::Item;
use commands::Base;
use registry::{Entry, What};
use stellarr_client::chat_ops::{
    ResultView,
    admin::{
        Bot, Field, Panel, Request,
        commands::{Interaction, Limit, Outcome, Refusal},
    },
    moderation::Task,
};
use stellarr_client::live::Heard;

impl ChatScene {
    /// Runs one of the client's own commands over the open field's draft.
    pub(crate) fn run_named(&mut self, alias: &str) {
        self.enter_keys();
        self.enter_field();
        let base = Base::of(self.listed().expect("a field"));
        let mut own = What::OWN.into_iter();
        let what = own.find(|what| Entry::of(what).alias == alias);
        self.run_command(&what.expect("a command"), &[], base);
    }
}
/// Measured in Chrome from where the words start. An argument's field is as
/// wide as its words, and its caret keeps to the last whole pixel of them.
#[test]
fn carets_stand_on_the_browsers_pixels() {
    let command = Face::new(15, 550);
    for (face, text, x) in [
        (command, "/", 5),
        (command, "/pogoda", 57),
        (Face::new(15, 400), "@ma", 32),
    ] {
        assert_eq!(face.caret_left(text, text.len()), x);
    }
    let mut draft = Draft::new();
    draft.insert("Łódź");
    let typed = Typed {
        draft: &draft,
        ime: "",
        face: Face::new(13, 400),
    };
    assert_eq!(typed.stands(Rect::new(0, 0, 29, 26)), 27);
    assert_eq!(typed.stands(Rect::new(0, 0, 60, 26)), 28);
}
fn scene(w: u32) -> ChatScene {
    let mut scene = ChatScene::writing(w, 620, "Serwer".into(), "Ja".into(), vec!["ogólny".into()]);
    let users = [
        "everyone", "here", "wszyscy", "obecni", "marta", "ada", "żaba",
    ]
    .map(|name| stellarr_client::Member {
        id: name.into(),
        username: name.into(),
        display_name: if name == "ada" {
            "Marta A.".into()
        } else {
            name.into()
        },
        presence: "online".into(),
        ..Default::default()
    });
    scene.roster_members(&users);
    scene.mention_members(&users);
    scene
}
fn write(c: &mut ChatScene, text: &str) {
    c.event(Event::Text(text.into()), 0);
}
fn key(c: &mut ChatScene, key: Key) {
    c.event(Event::Key(key), 0);
}
fn press(c: &mut ChatScene, r: Rect) {
    let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
    c.event(Event::Move(x, y), 0);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
}
/// The names the list offers, in its order.
fn offered(c: &ChatScene) -> Vec<&str> {
    let items = &c.suggestions.list.items;
    items.iter().map(|item| item.entry.name.as_ref()).collect()
}
#[test]
fn matches_at_caret_without_overwriting_suffix_or_sending() {
    let mut c = scene(320);
    c.event(Event::Text("hej @MA dalej".into()), 0);
    for _ in 0..6 {
        c.event(Event::Key(Key::Left), 0);
    }
    assert_eq!(c.suggestions.people.found[0].word, "marta");
    c.event(Event::Key(Key::Down), 0);
    c.event(Event::Tab { reverse: false }, 0);
    assert_eq!(c.room().draft.body, "hej @ada dalej");
    assert_eq!(c.room().draft.caret, 8);
    // The caret stands at the end of a name again, and it is written.
    assert!(!c.suggesting());
    assert!(c.action.is_none());
    // The narrow editor wraps the suffix. End stops at a visual line break.
    for _ in 0..6 {
        c.event(Event::Key(Key::Right), 0);
    }
    assert_eq!(c.room().draft.caret, c.room().draft.body.len());
    c.event(Event::Text(" @Ż".into()), 0);
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(c.room().draft.body, "hej @ada dalej @żaba ");
    assert!(c.action.is_none());
}
/// The field stays where it was with what is typed, and the list over
/// it reads as the web's, led to from the field.
#[test]
fn a_reader_keeps_the_field_and_hears_the_picked_row() {
    let mut c = scene(1280);
    c.event(Event::Text("hej @ma".into()), 0);
    let row = |c: &ChatScene| {
        let tree = Snapshot::new(1., None, Some(c));
        let field = tree.items.iter().find(|i| i.focused).unwrap();
        assert_eq!(field.node.value(), Some("hej @ma"));
        assert_eq!(field.node.is_expanded(), Some(true));
        let row = &tree.items[field.leads.unwrap()].node;
        assert_eq!(row.is_selected(), Some(true));
        row.label().unwrap().to_owned()
    };
    assert_eq!(row(&c), "marta @marta");
    c.event(Event::Key(Key::Down), 0);
    assert_eq!(row(&c), "Marta A. @ada");
    // A click from the reader moves to a row, and its Enter takes it.
    let tree = Snapshot::new(1., None, Some(&c));
    let named = |i: &&Item| i.node.label() == Some("marta @marta");
    let marta = tree.items.iter().find(named).unwrap();
    assert!(marta.focus(None, Some(&mut c)));
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(c.room().draft.body, "hej @marta ");
    let tree = Snapshot::new(1., None, Some(&c));
    let field = tree.items.iter().find(|i| i.focused).unwrap();
    assert_eq!(field.node.is_expanded(), Some(false));
}
/// A click from a reader: it moves to what has the name, and Enter follows.
fn click(c: &mut ChatScene, name: &str) {
    let tree = Snapshot::new(1., None, Some(&*c));
    let named = |i: &&Item| i.node.label() == Some(name);
    let item = tree.items.iter().find(named).expect(name);
    assert!(item.focus(None, Some(&mut *c)), "{name}");
    key(c, Key::Enter);
}
#[test]
fn a_reader_fills_a_command_in_and_reaches_the_phones_sheet() {
    let mut c = scene(1280);
    c.composer_permissions(vec!["moderateMembers".into()]);
    write(&mut c, "/ankieta");
    // The field is typed in, and leads to the chosen row and its hint.
    let tree = Snapshot::new(1., None, Some(&c));
    let field = tree.items.iter().find(|i| i.focused).unwrap();
    let row = &tree.items[field.leads.unwrap()].node;
    assert!(row.label().unwrap().starts_with("/ankieta "));
    assert!(row.description().unwrap().contains("Kiedy gramy"));
    key(&mut c, Key::Enter);
    // Its fields stand in place of the draft.
    write(&mut c, "Obiad?");
    let tree = Snapshot::new(1., None, Some(&c));
    let field = tree.items.iter().find(|i| i.focused).unwrap();
    assert_eq!(field.node.label(), Some("pytanie"));
    assert_eq!(field.node.value(), Some("Obiad?"));
    click(&mut c, "Anuluj komendę");
    assert!(!c.commanding() && c.room().draft.body.is_empty());

    let mut c = scene(360);
    c.composer_permissions(vec!["moderateMembers".into()]);
    c.activate(Control::Attach);
    let tree = Snapshot::new(1., None, Some(&c));
    // What the sheet covers is not read, and what it scrolls is.
    let field = |i: &Item| i.node.role() == Role::MultilineTextInput;
    assert!(!tree.items.iter().any(field));
    click(&mut c, "Wyrzuć /wyrzuć");
    assert!(c.commanding() && !c.plus_open());
}
#[test]
fn groups_require_permission_and_aliases_do_not_impersonate_members() {
    let mut c = scene(1280);
    c.event(Event::Text("a@b".into()), 0);
    assert!(!c.suggesting());
    c.event(Event::Text(" @".into()), 0);
    assert_eq!(c.suggestions.people.found.len(), 3);
    c.composer_permissions(vec!["mentionEveryone".into()]);
    assert_eq!(c.suggestions.people.found.len(), 5);
    c.event(Event::Text("EV".into()), 0);
    assert_eq!(c.suggestions.people.found[0].word, "wszyscy");
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.suggesting());
    // Put away for this word, whoever comes meanwhile.
    c.composer_permissions(vec!["mentionEveryone".into()]);
    assert!(!c.suggesting());
    c.event(Event::Key(Key::Backspace), 0);
    c.event(Event::Key(Key::Backspace), 0);
    let r = c.suggestion_rect();
    c.event(Event::Move(r.x + 18, r.y + 54), 0);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
    assert_eq!(c.room().draft.body, "a@b @obecni ");
}

/// The person whose row is there.
fn row(c: &ChatScene, at: (i32, i32)) -> Option<usize> {
    c.suggestions.people.at(c.people_card(), at)
}
fn crowd(c: &mut ChatScene) {
    let users: Vec<_> = (0..12)
        .map(|i| stellarr_client::Member {
            id: format!("id{i}"),
            username: format!("osoba{i:02}"),
            display_name: format!("Osoba {i}"),
            ..Default::default()
        })
        .collect();
    c.mention_members(&users);
}
#[test]
fn a_long_list_scrolls_and_the_pointer_chooses_nothing_by_itself() {
    let mut c = scene(1280);
    crowd(&mut c);
    c.event(Event::Text("@".into()), 0);
    let card = c.suggestion_rect();
    let field = c.geometry.field;
    assert_eq!((card.x, card.width, card.height), (field.x + 1, 390, 300));
    assert_eq!(card.y + 300, field.y - 7);
    // The pointer only marks a row: Enter still takes the first one.
    let (x, y) = (card.x + 30, card.y + 150);
    c.event(Event::Move(x, y), 0);
    assert_eq!(row(&c, (x, y)), Some(3));
    // What it stands on does not answer meanwhile.
    assert!(!c.over_transcript(x, y));
    assert_eq!(c.suggestions.people.selected, 0);
    let transcript = c.room().timeline.offset();
    c.event(Event::Scroll(44), 0);
    assert_eq!(row(&c, (x, y)), Some(4));
    assert_eq!(c.room().timeline.offset(), transcript);
    // The keys bring their row into sight, round the end too.
    c.event(Event::Key(Key::Up), 0);
    assert_eq!(c.suggestions.people.selected, 7);
    assert_eq!(row(&c, (x, card.y + card.height as i32 - 12)), Some(7));
    c.event(Event::Key(Key::Down), 0);
    assert_eq!(row(&c, (x, card.y + 12)), Some(0));
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(c.room().draft.body, "@osoba00 ");
    assert!(c.over_transcript(x, y));
}
/// The button goes down on the lowest row, and comes up there once `update`
/// arrived.
fn press_lowest_through(c: &mut ChatScene, update: impl FnOnce(&mut ChatScene)) {
    let card = c.suggestion_rect();
    let on = |y: &i32| {
        let at = (card.x + 30, *y);
        c.row_at(at).or(row(c, at)).is_some()
    };
    let low = (card.y..card.y + card.height as i32).rfind(on).unwrap();
    for e in [Event::Move(card.x + 30, low), Event::Down] {
        c.event(e, 0);
    }
    update(c);
    c.event(Event::Up, 0);
}
#[test]
fn a_person_held_while_the_members_change_is_the_one_chosen() {
    let people = |names: &[&str]| -> Vec<_> {
        let member = |name: &&str| stellarr_client::Member {
            id: name.to_string(),
            username: name.to_string(),
            display_name: name.to_string(),
            ..Default::default()
        };
        names.iter().map(member).collect()
    };
    for (names, written) in [(["maja", "marta"], "@marta "), (["maja", "marek"], "@ma")] {
        let mut c = scene(1280);
        c.mention_members(&people(&["marta"]));
        write(&mut c, "@ma");
        press_lowest_through(&mut c, |c| c.mention_members(&people(&names)));
        assert_eq!(c.room().draft.body, written);
    }
}

#[test]
fn a_low_window_keeps_the_whole_list_in_reach() {
    let mut c = scene(1280);
    c.resize(1280, 300);
    crowd(&mut c);
    c.event(Event::Text("@".into()), 0);
    let card = c.suggestion_rect();
    assert!(card.y >= 0 && card.y + (card.height as i32) < c.geometry.field.y);
    c.event(Event::Key(Key::Up), 0);
    let (x, low) = (card.x + 30, card.y + card.height as i32 - 12);
    assert_eq!(row(&c, (x, low)), Some(7));
}
#[test]
fn words_kept_from_before_open_no_list_by_themselves() {
    let mut c = scene(1280);
    c.rooms[0].draft = Draft::kept("hej @ma");
    c.event(Event::Move(5, 5), 0);
    assert!(!c.suggesting());
    c.event(Event::Text("r".into()), 0);
    assert!(c.suggesting());
}

#[test]
fn a_command_needs_its_right_and_a_removal_is_confirmed() {
    use stellarr_client::chat_ops::{ResultView, moderation::View};
    for (permission, typed, task) in [
        ("moderateMembers", "/kick", Task::Kick("żaba".into())),
        (
            "manageBans",
            "/ban",
            Task::Ban("żaba".into(), "spam".into()),
        ),
    ] {
        let mut c = scene(1280);
        write(&mut c, typed);
        c.take_action();
        assert!(!c.suggesting(), "{typed}: not allowed");
        c.composer_permissions(vec![permission.into()]);
        assert!(c.suggesting());
        key(&mut c, Key::Enter);
        assert!(c.commanding() && c.room().draft.body.is_empty());
        // It asks for a person, and one has to be picked from the list.
        write(&mut c, "ż");
        assert_eq!(c.suggestions.people.found.len(), 1);
        key(&mut c, Key::Enter);
        if typed == "/ban" {
            write(&mut c, "spam");
        }
        key(&mut c, Key::Enter);
        assert!(!c.commanding() && c.tools.is_open(), "{typed}: asks first");
        assert!(c.take_action().is_none());
        // A ban begins in its reason, where Enter answers.
        if typed == "/kick" {
            crate::accessibility::read_to_end(&mut c);
        }
        key(&mut c, Key::Enter);
        assert_eq!(c.take_action(), Some(Action::Chat(0, Op::Moderate(task))));
        // As on the web, the card closes and nothing opens after it.
        c.chat_result(0, ResultView::Moderated(View::Done));
        assert!(!c.tools.is_open(), "{typed}: closed");
        assert!(c.take_action().is_none(), "{typed}: nothing sent");
    }
}
#[test]
fn a_picked_person_goes_as_a_whole_and_typing_lets_go_of_them() {
    let mut c = scene(1280);
    c.composer_permissions(vec!["moderateMembers".into()]);
    write(&mut c, "/kick");
    write(&mut c, " ");
    assert!(c.commanding(), "a space after the whole name takes it up");
    write(&mut c, "@mar");
    key(&mut c, Key::Down);
    key(&mut c, Key::Enter);
    let asked = |c: &ChatScene| c.suggestions.active.as_ref().unwrap().asked();
    assert_eq!(asked(&c), None, "picked, so nobody is looked for");
    assert!(!c.suggesting());
    write(&mut c, "x");
    key(&mut c, Key::Enter);
    assert!(c.commanding(), "words that name nobody do not run");
    assert_eq!(asked(&c).as_deref(), Some("marta a.x"));
    key(&mut c, Key::SelectAll);
    write(&mut c, "mar");
    key(&mut c, Key::Enter);
    key(&mut c, Key::Backspace);
    assert_eq!(asked(&c).as_deref(), Some(""));
}
#[test]
fn leaving_a_command_gives_the_draft_back() {
    // Typed after a slash: the name stays to be edited, before the words it
    // was put in front of.
    let mut c = scene(1280);
    write(&mut c, " obiad");
    key(&mut c, Key::Home);
    write(&mut c, "/ankieta");
    assert!(c.suggesting());
    key(&mut c, Key::Enter);
    assert!(c.commanding() && c.room().draft.body == "obiad");
    key(&mut c, Key::Backspace);
    assert!(!c.commanding());
    assert_eq!(c.room().draft.body, "/ankieta obiad");
    assert_eq!(c.room().draft.caret, 8);

    // Escape on the list says that the word is text, so the space after it
    // is only a space.
    let mut c = scene(1280);
    write(&mut c, "/ankieta");
    key(&mut c, Key::Escape);
    assert!(!c.suggesting());
    write(&mut c, " ");
    assert!(!c.commanding() && c.room().draft.body == "/ankieta ");

    // From the plus: the draft is as it was.
    let mut c = scene(1280);
    write(&mut c, "obiad");
    c.activate(Control::Attach);
    assert!(c.plus_open());
    key(&mut c, Key::Enter);
    assert!(c.commanding() && c.room().draft.body == "obiad");
    key(&mut c, Key::Escape);
    assert!(!c.commanding() && !c.suggesting());
    assert_eq!(c.room().draft.body, "obiad");
}
#[test]
fn a_command_stays_in_the_channel_it_was_given_in() {
    let names = ["a", "b"].map(String::from).to_vec();
    let mut c = ChatScene::writing(1280, 620, "S".into(), "Ja".into(), names);
    write(&mut c, "/ankieta");
    write(&mut c, " ");
    write(&mut c, "Kto?");
    assert!(c.commanding());
    for i in [1, 0] {
        c.focus.focused = Some(Control::Channel(i));
        c.activate_live();
        c.focus.focused = Some(Control::Input);
        write(&mut c, "x");
        assert!(!c.commanding() && c.room().draft.body == "x");
    }
}
#[test]
fn the_plus_opens_and_closes_the_list_and_writing_closes_it() {
    let mut c = scene(1280);
    write(&mut c, "hej");
    let plus = c.geometry.lead;
    press(&mut c, plus);
    assert!(c.plus_open());
    assert_eq!(offered(&c)[0], "ankieta", "no right to attach files");
    press(&mut c, plus);
    assert!(!c.plus_open());
    press(&mut c, plus);
    write(&mut c, "!");
    assert!(!c.plus_open());
    assert_eq!(c.room().draft.body, "hej!");
}
/// Walks to the command in the open list and chooses it.
fn choose(c: &mut ChatScene, name: &str) {
    let i = offered(c).iter().position(|one| *one == name);
    assert!(i.is_some(), "{name}: not listed");
    while c.suggestions.list.selected != i {
        key(c, Key::Down);
    }
    key(c, Key::Enter);
}
#[test]
fn a_command_that_cannot_run_now_stays_listed_and_does_nothing() {
    let voice = || {
        let mut voice = stellarr_client::voice::fixture();
        voice.current = None;
        Some(voice)
    };
    let mut c = scene(1280);
    c.voice = voice();
    write(&mut c, "hej");
    c.activate(Control::Attach);
    choose(&mut c, "głosówka");
    assert!(c.plus_open() && !c.tools.is_open());
    // The typed word is not a message that would have to go first.
    let mut c = scene(1280);
    c.voice = voice();
    write(&mut c, "/voice");
    choose(&mut c, "głosówka");
    assert!(c.taping() && c.room().draft.body.is_empty());
}
/// The command /pogoda of a bot.
fn weather(installation: &str, name: &str) -> BotCommand {
    BotCommand {
        installation_id: installation.into(),
        name: "pogoda".into(),
        description: "Weather".into(),
        bot: Bot {
            name: name.into(),
            slug: String::new(),
            author_id: installation.into(),
        },
        options: vec![Field {
            name: "days".into(),
            kind: "integer".into(),
            required: true,
            description: "How many?".into(),
        }],
    }
}
#[test]
fn a_command_held_while_others_arrive_is_the_one_used() {
    let [one, two] = [("one", "Chmurka"), ("two", "Wicher")].map(|(id, name)| weather(id, name));
    let (alone, second) = (vec![one.clone()], vec![two.clone(), one.clone()]);
    // The other one comes in above it, or takes its place.
    for (before, after, used) in [
        (alone, second.clone(), true),
        (vec![one, two], second, false),
    ] {
        let mut c = scene(1280);
        write(&mut c, "/pogoda");
        let Some(Action::Chat(0, Op::SuggestCommands(token))) = c.take_action() else {
            panic!()
        };
        c.receive_commands(token, before);
        press_lowest_through(&mut c, |c| c.receive_commands(token, after));
        assert_eq!(c.commanding(), used);
    }
}
#[test]
fn a_name_two_commands_share_waits_for_a_choice() {
    let mut c = scene(1280);
    write(&mut c, "/pogoda");
    let Some(Action::Chat(0, Op::SuggestCommands(token))) = c.take_action() else {
        panic!()
    };
    let both = vec![weather("one", "Chmurka"), weather("two", "Wicher")];
    c.receive_commands(token + 1, both.clone());
    assert!(!c.suggesting(), "another request's answer");
    c.receive_commands(token, both);
    assert_eq!(c.suggestions.list.items.len(), 2);
    key(&mut c, Key::Enter);
    write(&mut c, " ");
    assert!(!c.commanding() && c.take_action().is_none());
    key(&mut c, Key::Backspace);
    c.take_action();
    key(&mut c, Key::Up);
    key(&mut c, Key::Enter);
    assert!(c.commanding());
    // A bot gets nothing it would refuse.
    write(&mut c, "dwa");
    key(&mut c, Key::Enter);
    assert!(c.commanding() && c.take_action().is_none());
    key(&mut c, Key::SelectAll);
    write(&mut c, "2");
    key(&mut c, Key::Enter);
    let Some(Action::Chat(0, Op::Tagged(tag, op))) = c.take_action() else {
        panic!()
    };
    assert!(
        matches!(*op, Op::Admin(Request::Invoke { installation, .. }) if installation == "two")
    );
    // Until the server has it the command stays, and goes out once.
    let answer = |c: &mut ChatScene, tag, panel| {
        c.chat_result(
            0,
            ResultView::Tagged(tag, Box::new(ResultView::Admin(panel))),
        )
    };
    write(&mut c, "5");
    key(&mut c, Key::Enter);
    assert!(c.commanding() && c.take_action().is_none());
    let refused = Refusal::Wait(Some(Limit::SlowMode), Some(12));
    answer(&mut c, tag, Panel::Refused(refused));
    assert!(c.commanding());
    let why = "Na tym kanale działa tryb powolny. Spróbuj za 12 s.";
    assert_eq!(c.field_told(), why);
    key(&mut c, Key::Enter);
    let Some(Action::Chat(0, Op::Tagged(tag, _))) = c.take_action() else {
        panic!("it can be sent again")
    };
    assert!(c.field_told().is_empty(), "it is given again");
    let says = |outcome| Interaction {
        id: "i".into(),
        outcome,
    };
    answer(&mut c, tag, Panel::Interaction(says(Outcome::Pending)));
    assert!(!c.commanding() && c.room().draft.body.is_empty());
    let typed = |c: &ChatScene| {
        c.given
            .lines(0)
            .map(|l| l.order.typed())
            .collect::<Vec<_>>()
    };
    assert_eq!(typed(&c), ["/pogoda 2"]);
    // Without an answer it comes back as it was typed, beside the draft.
    write(&mut c, "Hej");
    c.hear(Heard::Command(says(Outcome::Timeout)));
    assert!(c.commanding());
    assert_eq!(c.room().draft.body, "Hej");
    key(&mut c, Key::Enter);
    let Some(Action::Chat(0, Op::Tagged(tag, _))) = c.take_action() else {
        panic!("it was not put back whole")
    };
    answer(&mut c, tag, Panel::Refused(Refusal::Gone));
    // Once: leaving it leaves it.
    key(&mut c, Key::Escape);
    assert!(!c.commanding());
    assert_eq!(c.room().draft.body, "/pogoda Hej");
    c.take_action();
    assert!(!c.commanding());
}
/// The bot whose card was asked for last, and is open.
fn asked_about(c: &mut ChatScene) -> Option<String> {
    let action = c.take_action();
    c.shell.card.as_ref()?;
    match action {
        Some(Action::Chat(_, Op::BotCard(author))) => Some(author),
        _ => None,
    }
}
#[test]
fn a_bots_name_beside_its_command_opens_its_card() {
    let mut c = scene(1600);
    c.resize(1600, 700);
    c.suggestions.request = Some((0, 1));
    let option = |name: &str| Field {
        name: name.into(),
        kind: "string".into(),
        required: true,
        description: "Gdzie?".into(),
    };
    let bot = BotCommand {
        installation_id: "one".into(),
        name: "pogoda".into(),
        description: "Prognoza".into(),
        bot: Bot {
            name: "Chmurka".into(),
            slug: "chmurka".into(),
            author_id: "a-chmurka".into(),
        },
        options: vec![option("miasto"), option("dni")],
    };
    c.receive_commands(1, vec![bot]);
    write(&mut c, "/pogoda");
    c.take_action();
    // In the hint beside the list, which stays as it was.
    let (_, name) = c.hinted_bot().expect("the hint has room");
    press(&mut c, name);
    assert_eq!(asked_about(&mut c).as_deref(), Some("a-chmurka"));
    // Its word keeps the accent while the card has the keys.
    let mut s = Surface::recorder(1600, 700);
    c.paint_composer(&mut s, &c.controls());
    let field = c.geometry.text;
    let inks = |ink| {
        let mut all = s.commands().iter();
        all.any(|d| d.color == ink && field.contains(d.rect.x, d.rect.y))
    };
    assert!(c.keys_over_field() && inks(LILAC) && !inks(INK));
    // The name it hangs off closes it, and asks for nothing.
    press(&mut c, name);
    assert!(c.shell.card.is_none() && c.take_action().is_none());
    assert!(c.choosing());
    click(&mut c, "Otwórz kartę bota Chmurka");
    assert_eq!(asked_about(&mut c).as_deref(), Some("a-chmurka"));
    key(&mut c, Key::Escape);
    // In the field, before the first thing the command is told.
    key(&mut c, Key::Enter);
    assert!(c.commanding());
    let (_, name) = c.argument_bot().expect("its name");
    press(&mut c, name);
    assert_eq!(asked_about(&mut c).as_deref(), Some("a-chmurka"));
    key(&mut c, Key::Escape);
    // A reader goes back to it, and Tab leads from it to the first field.
    crate::accessibility::read_to(&mut c, "Otwórz kartę bota Chmurka");
    write(&mut c, "x");
    key(&mut c, Key::Enter);
    assert_eq!(asked_about(&mut c).as_deref(), Some("a-chmurka"));
    key(&mut c, Key::Escape);
    c.event(Event::Tab { reverse: false }, 0);
    write(&mut c, "Gdynia");
    c.event(Event::Tab { reverse: false }, 0);
    write(&mut c, "2");
    let tree = Snapshot::new(1., None, Some(&c));
    let value = |label: &str| {
        let item = tree.items.iter().find(|i| i.node.label() == Some(label));
        item.and_then(|i| i.node.value()).map(str::to_owned)
    };
    assert_eq!(value("miasto").as_deref(), Some("Gdynia"));
    assert_eq!(value("dni").as_deref(), Some("2"));
}
#[test]
fn a_true_or_false_argument_offers_its_two_words() {
    let mut c = scene(1280);
    c.suggestions.request = Some((0, 1));
    let option = |name: &str, kind: &str| Field {
        name: name.into(),
        kind: kind.into(),
        required: true,
        description: "Co?".into(),
    };
    c.receive_commands(
        1,
        vec![BotCommand {
            installation_id: "one".into(),
            name: "pogoda".into(),
            description: "Prognoza".into(),
            bot: Bot {
                name: "Chmurka".into(),
                slug: String::new(),
                author_id: "chmurka".into(),
            },
            options: vec![option("jutro", "boolean"), option("miasto", "string")],
        }],
    );
    let bot = c.suggestions.bots[0].clone();
    let entry = registry::Entry::of(&registry::What::Bot(bot));
    c.begin(entry, Default::default(), false);
    let told = |c: &ChatScene, i: usize| {
        let active = c.suggestions.active.as_ref().unwrap();
        (active.current, active.values()[i].clone())
    };
    let chip = |c: &ChatScene| {
        let active = c.suggestions.active.as_ref().unwrap();
        c.argument_field(active).unwrap()
    };
    // The keys' coming opens nothing, an arrow does, and the next one picks.
    assert!(!c.suggesting());
    key(&mut c, Key::Down);
    assert!(c.offering() && c.focus_suggestion(1));
    key(&mut c, Key::Down);
    let tree = Snapshot::new(1., None, Some(&c));
    let rows = tree
        .items
        .iter()
        .filter(|i| i.node.role() == Role::ListBoxOption);
    let rows: Vec<_> = rows
        .map(|i| (i.node.label().unwrap().to_owned(), i.node.is_selected()))
        .collect();
    let row = |word: &str, lit| (word.to_owned(), Some(lit));
    assert_eq!(rows, [row("true", true), row("false", false)]);
    key(&mut c, Key::Enter);
    assert!(!c.offering() && c.commanding());
    assert_eq!(told(&c, 0), (0, "true".into()));
    // The browser's arrow has 1.34 em after the word.
    let word = Face::new(13, 400).width("true");
    let wide = chip(&c).width;
    assert!((word + 33..=word + 36).contains(&wide), "{wide} for {word}");
    // Typing narrows it, whatever the case, and Escape closes it alone.
    key(&mut c, Key::SelectAll);
    write(&mut c, "AL");
    assert_eq!(c.spoken_offer().unwrap().3.len(), 1);
    key(&mut c, Key::Escape);
    assert!(!c.offering() && c.commanding());
    write(&mut c, "x");
    assert!(!c.offering(), "neither has it");
    // Tab takes the lit word and goes on.
    key(&mut c, Key::SelectAll);
    write(&mut c, "f");
    key(&mut c, Key::Up);
    c.event(Event::Tab { reverse: false }, 0);
    assert_eq!(told(&c, 0), (1, "false".into()));
    key(&mut c, Key::Down);
    assert!(!c.offering(), "a town is any word");
    // A press in the field opens it, and one on a word takes the word.
    c.event(Event::Tab { reverse: true }, 0);
    let field = chip(&c);
    press(&mut c, field);
    key(&mut c, Key::SelectAll);
    key(&mut c, Key::Delete);
    assert!(!c.offering());
    let field = chip(&c);
    press(&mut c, field);
    let first = c.spoken_offer().unwrap().3[0].0.unwrap();
    press(&mut c, first);
    assert_eq!(told(&c, 0), (0, "true".into()));
    assert!(!c.offering() && c.field_keys());
}
#[test]
fn a_drag_selects_in_an_argument() {
    let mut c = scene(1280);
    write(&mut c, "/zaplanuj");
    write(&mut c, " ");
    write(&mut c, "jutro rano");
    let active = c.suggestions.active.as_ref().unwrap();
    let r = c.argument_field(active).unwrap();
    let marked = |c: &mut ChatScene| {
        c.take_action();
        key(c, Key::Copy);
        match c.take_action() {
            Some(Action::Copy(words)) => words,
            _ => String::new(),
        }
    };
    let (left, y) = (r.x + 7, r.y + r.height as i32 / 2);
    let word = Face::new(13, 400).width("jutro") as i32;
    // On to the end though the pointer is off the box by then.
    c.event(Event::Move(left + word, y), 0);
    c.event(Event::Down, 0);
    c.event(Event::Move(left + 300, y - 200), 0);
    assert_eq!(marked(&mut c), " rano");
    c.event(Event::Up, 0);
    c.event(Event::Move(left, y), 0);
    assert_eq!(marked(&mut c), " rano", "it was let go");
    // Two presses take a word.
    for _ in 0..2 {
        c.event(Event::Down, 2000);
        c.event(Event::Up, 2000);
    }
    assert_eq!(marked(&mut c), "jutro");
    write(&mut c, "dziś");
    let told = c.suggestions.active.as_ref().unwrap().values();
    assert_eq!(told, ["dziś rano"]);
}
#[test]
fn a_command_without_options_stands_in_the_phones_field() {
    let mut c = scene(390);
    c.suggestions.request = Some((0, 1));
    c.receive_commands(
        1,
        vec![BotCommand {
            installation_id: "one".into(),
            name: "losuj".into(),
            description: "Losuje".into(),
            bot: Bot {
                name: "Kostka".into(),
                slug: String::new(),
                author_id: "kostka".into(),
            },
            options: vec![],
        }],
    );
    let bot = c.suggestions.bots[0].clone();
    let entry = registry::Entry::of(&registry::What::Bot(bot));
    c.begin(entry, Default::default(), false);
    assert!(c.commanding());
    write(&mut c, "a");
    for reverse in [false, true] {
        c.event(Event::Tab { reverse }, 0);
    }
    c.draw(&mut Surface::new(390, 800));
    key(&mut c, Key::Enter);
    assert!(matches!(
        c.take_action(),
        Some(Action::Chat(0, Op::Tagged(..)))
    ));
}
#[test]
fn a_commands_cross_is_small_for_a_mouse_in_a_narrow_window() {
    for (finger, size) in [(false, 34), (true, 44)] {
        let mut c = scene(360);
        c.shell.coarse = finger;
        write(&mut c, "/zaplanuj");
        write(&mut c, " ");
        let titles = c.argument_titles();
        let (cross, run) = (titles[0].0, titles[1].0);
        assert_eq!((cross.width, cross.height), (size, size));
        assert_eq!(cross.x + size as i32 + 4, run.x);
        assert_eq!(cross.y, run.y);
    }
}
#[test]
fn what_a_command_is_told_reaches_what_it_opens() {
    let given = |typed: [&str; 2]| {
        let mut c = scene(1280);
        write(&mut c, typed[0]);
        write(&mut c, " ");
        write(&mut c, typed[1]);
        key(&mut c, Key::Enter);
        c
    };
    let mut c = given(["/zaplanuj", "kiedyś"]);
    assert!(c.commanding(), "no time came of it");
    key(&mut c, Key::SelectAll);
    write(&mut c, "za 2 h");
    key(&mut c, Key::Enter);
    assert!(!c.commanding() && c.room().send_at.is_some());

    let c = given(["/poll", "Kto\nidzie?"]);
    assert_eq!(c.poll_question(), "Ktoidzie?");

    let mut c = scene(1280);
    write(&mut c, "mord");
    c.activate(Control::Attach);
    choose(&mut c, "spoiler");
    write(&mut c, "ogrodnik");
    key(&mut c, Key::Enter);
    assert_eq!(c.room().draft.body, "mord ||ogrodnik|| ");
}
#[test]
fn the_hint_stands_beside_the_list_only_where_there_is_room() {
    for (w, beside) in [(1600, true), (800, false)] {
        let mut c = scene(w);
        c.resize(w, 700);
        let rights = [
            "attachFiles",
            "createEvents",
            "moderateMembers",
            "manageBans",
        ];
        c.composer_permissions(rights.map(String::from).to_vec());
        write(&mut c, "/");
        let card = c.suggestion_rect();
        assert_eq!(card.width > 440, beside, "{w}");
        assert!(card.x + card.width as i32 <= w as i32);
        // The wheel over it brings the last command into sight.
        let lowest = |c: &ChatScene| {
            let mut up = (card.y..card.y + card.height as i32).rev();
            up.find_map(|y| c.row_at((card.x + 60, y)))
        };
        let last = offered(&c).len() - 1;
        assert!(lowest(&c) < Some(last));
        c.event(Event::Move(card.x + 60, card.y + 100), 0);
        c.event(Event::Scroll(1000), 0);
        assert_eq!(lowest(&c), Some(last));
    }
}
#[test]
fn the_phone_reaches_the_commands_through_a_sheet() {
    let mut c = scene(360);
    c.composer_permissions(vec!["moderateMembers".into()]);
    write(&mut c, "hej");
    let open = |c: &mut ChatScene, name: &str| {
        c.activate(Control::Attach);
        assert!(c.plus_open());
        write(c, name);
        // The one entry found is the lowest thing a press can reach.
        let mut up = (0..c.geometry.h as i32).rev().map(|y| (180, y));
        let entry = |at: &(i32, i32)| matches!(c.sheet_stop_at(*at), Some(sheet::Stop::Entry(_)));
        let (x, y) = up.find(entry).expect("an entry");
        press(c, Rect::new(x, y, 1, 1));
        assert!(!c.plus_open());
    };
    // What can be left out is not asked for.
    open(&mut c, "ankieta");
    assert!(!c.commanding() && c.tools.is_open());
    c.tools = Default::default();
    // Found without its diacritics, and it needs to be told whom.
    open(&mut c, "wyrzuc");
    assert!(c.commanding());
    key(&mut c, Key::Escape);
    assert!(!c.commanding());
    assert_eq!(c.room().draft.body, "hej");
    // A press beside it closes it, and reaches nothing under it.
    c.activate(Control::Attach);
    press(&mut c, Rect::new(180, 10, 1, 1));
    assert!(!c.plus_open() && c.room().draft.body == "hej");
}

/// The open channel's list comes with these `bots` and no command.
fn answering(c: &mut ChatScene, bots: serde_json::Value) {
    let token = c.next_offer();
    let offer = serde_json::json!({"commands": [], "bots": bots});
    c.receive_offer(token, Some(serde_json::from_value(offer).unwrap()));
}
fn answers(name: &str, slug: &str, online: bool) -> serde_json::Value {
    serde_json::json!({"installationId": slug, "name": name, "slug": slug, "authorId": format!("a-{slug}"),
        "mentions": true, "readsHistory": true, "online": online})
}
/// Whom the list of names offers, by what is written.
fn named(c: &ChatScene) -> Vec<&str> {
    let found = &c.suggestions.people.found;
    found.iter().map(|one| one.word.as_str()).collect()
}
#[test]
fn bots_that_answer_their_name_follow_the_people() {
    let mut c = scene(1280);
    let mut silent = answers("Mara", "mara", true);
    silent["mentions"] = false.into();
    let bots = [
        answers("Makler", "agent", false),
        answers("Helium", "ma-helium", true),
        // An account and a group's word have their names first.
        answers("Marta bot", "marta", true),
        answers("Makaron", "here", true),
        silent,
    ];
    answering(&mut c, bots.into());
    write(&mut c, "@ma");
    assert_eq!(named(&c), ["marta", "ada", "ma-helium", "agent"]);
    let tree = Snapshot::new(1., None, Some(&c));
    let said = |label: &str| tree.items.iter().any(|i| i.node.label() == Some(label));
    assert!(said(
        "Helium, Bot, @ma-helium, Czyta ostatnie wiadomości, gdy go zawołasz"
    ));
    assert!(said(
        "Makler, Bot, Niedostępny, @agent, Czyta ostatnie wiadomości, gdy go zawołasz"
    ));
    // The keys bring one into the message as they do a person.
    for _ in 0..2 {
        key(&mut c, Key::Down);
    }
    key(&mut c, Key::Enter);
    assert_eq!(c.room().draft.body, "@ma-helium ");
    // The list is read again while a name is being typed.
    write(&mut c, "@ma");
    answering(&mut c, serde_json::json!([]));
    assert_eq!(named(&c), ["marta", "ada"]);
}
#[test]
fn no_bot_is_offered_where_a_message_calls_none() {
    let mut c = scene(1280);
    answering(&mut c, [answers("Helium", "helium", true)].into());
    write(&mut c, "@hel");
    assert_eq!(named(&c), ["helium"]);
    // Neither in a thread nor in a private conversation.
    let Some(Desk::Room(place)) = c.suggestions.desk.clone() else {
        panic!("the channel's field")
    };
    let thread = Place {
        thread: Some("m".into()),
        ..place.clone()
    };
    for desk in [Desk::Room(thread), Desk::Talk("t".into())] {
        c.suggestions.desk = Some(desk);
        c.look_for_people();
        assert!(named(&c).is_empty());
    }
    c.suggestions.desk = Some(Desk::Room(place));
    c.look_for_people();
    assert_eq!(named(&c), ["helium"]);
    // Nor for a message that goes later.
    c.rooms[0].send_at = Some("2999-01-01T09:00:00Z".parse().unwrap());
    c.look_for_people();
    assert!(named(&c).is_empty());
}
#[test]
fn the_reply_bar_says_when_the_answer_calls_a_bot() {
    let mut c = scene(1280);
    let mut said = stellarr_client::Message {
        id: "m".into(),
        content: "Hej".into(),
        created_at: "2026-12-19T17:40:00Z".into(),
        ..Default::default()
    };
    said.author.id = "a-helium".into();
    said.author.display_name = "Helium".into();
    let said = Arc::new(said);
    let row = crate::Message {
        raw: Some(&said),
        id: &said.id,
        name: &said.author.display_name,
        author_id: &said.author.id,
        created_at: &said.created_at,
        own: false,
        edited: false,
        likes: 0,
        liked: false,
        reply: None,
        content: &said.content,
    };
    c.snapshot(0, [row], false);
    c.rooms[0].mode = Some(Mode::Reply("m".into(), "Helium · Hej".into()));
    assert_eq!(c.reply_calls(), None, "an older server lists no bots");
    let mut helium = answers("Helium", "helium", true);
    answering(&mut c, [helium.clone()].into());
    assert_eq!(c.reply_calls(), Some("Odpowiedź zawoła bota"));
    // The field says it to a reader.
    let tree = Snapshot::new(1., None, Some(&c));
    let field = tree.items.iter().find(|i| i.focused).unwrap();
    assert_eq!(field.node.description(), Some("Odpowiedź zawoła bota"));
    // A message for later calls nobody.
    c.rooms[0].send_at = Some("2999-01-01T09:00:00Z".parse().unwrap());
    assert_eq!(c.reply_calls(), None);
    c.rooms[0].send_at = None;
    for (key, value) in [("online", false), ("mentions", false)] {
        let was = helium[key].clone();
        helium[key] = value.into();
        answering(&mut c, [helium.clone()].into());
        assert_eq!(c.reply_calls(), None, "{key}");
        helium[key] = was;
    }
}
