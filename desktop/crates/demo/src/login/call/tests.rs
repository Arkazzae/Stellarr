use super::super::tests::{click, ids};
use super::*;
use crate::accessibility::live::Kind;
use stellarr_client::voice::{
    Source, Update, fixture,
    keys::{Chord, TALK},
};

/// The app with nobody in a call yet.
fn app() -> ChatScene {
    let mut chat = ChatScene::new(1280, 800, 12);
    chat.voice = Some(fixture());
    chat
}
/// The same in the first channel's call.
fn in_call() -> ChatScene {
    let mut chat = app();
    call(&mut chat).select(Some(0));
    chat.voice_update(Update::Connected(1));
    chat
}
fn call(chat: &mut ChatScene) -> &mut Controller {
    chat.voice.as_mut().unwrap()
}
/// The page of an invite pressed in that app.
fn over(chat: &ChatScene, w: u32) -> Login {
    let invite = Invite {
        origin: "https://inny.example".into(),
        code: "Ab_9".into(),
        url: "https://inny.example/invite/Ab_9".into(),
    };
    let mut login = Login::invited(w, 800, invite, "https://czat.example".into());
    login.call_behind_is(chat.invite_call());
    login
}
/// What a reader has of the call: its line alone changes by itself.
fn line_of(login: &Login) -> Option<String> {
    let (_, said) = login.reading();
    let mut lines = said.into_iter().filter(|w| w.kind == Kind::Status);
    let line = lines.next().map(|w| w.words);
    assert!(lines.next().is_none());
    line
}
/// Presses a button, as the session carries its action out.
fn press(login: &mut Login, chat: &mut ChatScene, id: Id) {
    let Some(LoginAction::Call(ask)) = click(login, id) else {
        panic!("{id:?} asks the call for nothing")
    };
    chat.invite_call_asked(ask);
    login.call_behind_is(chat.invite_call());
}

#[test]
fn an_invites_page_says_how_the_call_behind_it_stands() {
    let mut chat = in_call();
    let said = |chat: &ChatScene| {
        let line = line_of(&over(chat, 1280)).unwrap();
        let rest = line.strip_prefix("Nadal jesteś w rozmowie na kanale Przy ognisku. ");
        let rest = rest.unwrap().strip_suffix(" „Dalej” ją kończy.");
        rest.unwrap().to_owned()
    };
    assert_eq!(said(&chat), "Mikrofon jest włączony.");
    call(&mut chat).capture(Some(Source::Camera));
    assert_eq!(said(&chat), "Mikrofon jest włączony. Kamera jest włączona.");
    call(&mut chat).capture(Some(Source::Screen));
    assert_eq!(
        said(&chat),
        "Mikrofon jest włączony. Kamera jest włączona i udostępniasz ekran."
    );
    call(&mut chat).stop(Source::Camera);
    assert_eq!(said(&chat), "Mikrofon jest włączony. Udostępniasz ekran.");
    call(&mut chat).stop(Source::Screen);
    // Push to talk is told by its key, and a mute goes before it.
    call(&mut chat).toggle_talk_mode();
    assert_eq!(
        said(&chat),
        "Brak klawisza mówienia, więc nic nie jest wysyłane."
    );
    call(&mut chat).keys.0[TALK] = Some(Chord {
        code: "KeyV".into(),
        ctrl: true,
        alt: false,
        shift: false,
        meta: false,
    });
    let held = "Mikrofon działa tylko, gdy trzymasz Ctrl+V.";
    assert_eq!(said(&chat), held);
    // Holding it changes no word, so a reader is not told at every press.
    chat.invite_call_key(&Event::Key(Key::Talk(true)));
    assert!(call(&mut chat).held);
    assert_eq!(said(&chat), held);
    call(&mut chat).mute();
    assert_eq!(said(&chat), "Mikrofon jest wyciszony.");
    // Another person's call, and one in another channel.
    call(&mut chat).call("dm", "Mira Lis", "mira", false);
    let line = line_of(&over(&chat, 1280)).unwrap();
    assert!(
        line.starts_with("Rozmowa z Mira Lis nadal trwa. "),
        "{line}"
    );
    call(&mut chat).select(Some(1));
    let line = line_of(&over(&chat, 1280)).unwrap();
    assert!(line.contains("na kanale Planowanie."), "{line}");
}

#[test]
fn the_page_says_so_when_no_microphone_opens() {
    use stellarr_client::voice::{DeviceKind, Fallback};
    let mut chat = in_call();
    let denied = Update::Device(1, DeviceKind::Microphone, Fallback::Denied);
    chat.voice_update(denied);
    let line = line_of(&over(&chat, 1280)).unwrap();
    assert!(line.contains(" Mikrofon nie działa. "), "{line}");
}

#[test]
fn the_page_mutes_the_call_behind_it() {
    let mut chat = in_call();
    let mut login = over(&chat, 420);
    let label = |login: &Login| login.hits().into_iter().find(|h| h.id == Id::Mute);
    let label = |login: &Login| label(login).unwrap().label;
    assert_eq!(label(&login), "Wycisz");
    press(&mut login, &mut chat, Id::Mute);
    assert!(call(&mut chat).muted);
    assert_eq!(label(&login), "Wyłącz wyciszenie");
    press(&mut login, &mut chat, Id::Mute);
    assert!(!call(&mut chat).muted);
    // By the keyboard: the first stop of the page, before the address.
    login.focus.focused = None;
    login.event(Event::Tab { reverse: false });
    assert_eq!(login.focus.focused, Some(Id::Mute));
    let Some(LoginAction::Call(ask)) = login.event(Event::Text(" ".into())) else {
        panic!("Space presses it")
    };
    // A shortcut was faster: the press does what the button said.
    assert!(chat.invite_call_key(&Event::Key(Key::VoiceCommand(0))));
    chat.invite_call_asked(ask);
    assert!(call(&mut chat).muted);
    login.call_behind_is(chat.invite_call());
    assert!(line_of(&login).unwrap().contains("wyciszony"));
    // The sound is the call's as well, and the camera's key is not.
    assert!(chat.invite_call_key(&Event::Key(Key::VoiceCommand(1))));
    assert!(call(&mut chat).deaf);
    for key in [Key::VoiceCommand(2), Key::VoiceLeave, Key::Enter] {
        assert!(!chat.invite_call_key(&Event::Key(key)));
    }
    let v = call(&mut chat);
    assert!(v.current.is_some() && !v.seen());
}

#[test]
fn the_page_ends_what_the_others_see() {
    let mut chat = in_call();
    assert!(!ids(&over(&chat, 420)).contains(&Id::StopVideo));
    for (camera, screen, said) in [
        (true, false, "Wyłącz kamerę"),
        (false, true, "Zakończ udostępnianie"),
        (true, true, "Wyłącz kamerę i ekran"),
    ] {
        let v = call(&mut chat);
        for (on, source) in [(camera, Source::Camera), (screen, Source::Screen)] {
            if on {
                v.capture(Some(source))
            }
        }
        let mut login = over(&chat, 420);
        let mute = login.rect(Id::Mute);
        let stop = login.hits().into_iter().find(|h| h.id == Id::StopVideo);
        assert_eq!(stop.unwrap().label, said);
        press(&mut login, &mut chat, Id::StopVideo);
        let v = call(&mut chat);
        assert!(!v.seen() && !v.sharing() && !v.muted && v.current.is_some());
        // The button is gone and the next Enter goes back to the app, not on
        // to the other instance. What stood beside it has not moved across.
        assert!(!ids(&login).contains(&Id::StopVideo));
        assert_eq!(login.focus.focused, Some(Id::Cancel));
        let [was, is] = [mute, login.rect(Id::Mute)].map(Option::unwrap);
        assert_eq!((was.x, was.width), (is.x, is.width));
    }
}

#[test]
fn the_calls_line_goes_with_the_call() {
    let mut chat = in_call();
    let mut login = over(&chat, 420);
    login.focus.focused = Some(Id::Mute);
    call(&mut chat).select(None);
    login.call_behind_is(chat.invite_call());
    assert_eq!(line_of(&login), None);
    assert!(
        !ids(&login)
            .iter()
            .any(|id| matches!(id, Id::Mute | Id::StopVideo))
    );
    assert!(matches!(
        login.event(Event::Key(Key::Enter)),
        Some(LoginAction::Back(_))
    ));
    // Nor is there anything of it once the person has gone on.
    let mut login = over(&in_call(), 420);
    assert!(line_of(&login).is_some());
    login.leave_app();
    assert_eq!(line_of(&login), None);
}

#[test]
fn a_page_without_a_call_behind_it_says_nothing_of_one() {
    let plain = ids(&over(&app(), 420));
    assert_eq!(line_of(&over(&app(), 420)), None);
    assert!(!plain.contains(&Id::Mute));
    // Neither do the first page and the sign-in, whatever they are told.
    for origin in ["", "https://czat.example"] {
        let mut login = Login::new(420, 800, origin.into());
        let before = ids(&login);
        login.call_behind_is(in_call().invite_call());
        assert_eq!(line_of(&login), None);
        assert_eq!(ids(&login), before);
    }
}

#[test]
fn a_calls_name_is_only_words_and_a_line_long() {
    let mut chat = in_call();
    // Written as it is, on one line, and nothing in it turns the rest round.
    call(&mut chat).rooms[0].name = "**a**\n{} \u{202e}<b>".into();
    let line = line_of(&over(&chat, 420)).unwrap();
    assert!(line.contains("na kanale **a** {} <b>. Mikrofon"), "{line}");
    call(&mut chat).rooms[0].name = "bardzo długa nazwa ".repeat(8);
    for w in [320, 420, 1280] {
        let login = over(&chat, w);
        let line = line_of(&login).unwrap();
        let (_, name) = line.split_once("na kanale ").unwrap();
        let (name, _) = name
            .split_once("… Mikrofon")
            .or(name.split_once("…."))
            .unwrap();
        let wide = Face::new(14, 400).width(name);
        assert!(
            name.starts_with("bardzo") && wide < login.column(),
            "{name}"
        );
    }
}
