use super::super::super::tests::scene;
use super::*;
use stellarr_client::chat_ops::admin::{Panel, Request, assets::Picture};
use stellarr_client::chat_ops::appearance::better_discord::{
    Backgrounds, Choice, Meta, Provider, SearchProblem,
};
use stellarr_client::chat_ops::{Op, ResultView};

fn opened(w: u32, h: u32) -> ChatScene {
    let mut c = scene(w, h);
    c.looks_action(Knob::Bring);
    c
}
fn dialog(c: &mut ChatScene) -> &mut Dialog {
    c.appearance.looks.bring.as_mut().unwrap()
}
/// Harbor's colours under another name, with a picture and no accent.
fn theme() -> Conversion {
    let mut palette = Custom::fork(3);
    palette.rename("Zatoka");
    Conversion {
        meta: Meta {
            name: Some("Zatoka".into()),
            author: Some("Nils".into()),
            version: Some("1.2".into()),
            source: None,
        },
        palette: Some(palette),
        accent: None,
        backgrounds: Backgrounds::Shaded,
        filled: true,
        wallpaper: Some(Wallpaper {
            url: "https://example.test/a.png".into(),
            host: Some("example.test".into()),
            shade: Some(35),
        }),
        skipped_font: Some("Whitney".into()),
        skipped: 2,
    }
}
fn ready(c: &mut ChatScene) {
    dialog(c).step = Step::Ready(Box::new(theme()));
}
fn results(count: usize) -> Step {
    let choice = |i| Choice {
        label: format!("motyw-{i}"),
        detail: Some("Opis, który zajmuje więcej niż jeden wiersz na telefonie".into()),
        url: format!("https://example.test/{i}.theme.css"),
    };
    Step::Results(vec![
        Group {
            provider: Provider::BetterDiscord,
            choices: vec![],
            problem: Some(SearchProblem::Unavailable),
        },
        Group {
            provider: Provider::Github,
            choices: (0..count).map(choice).collect(),
            problem: None,
        },
    ])
}
fn place(c: &ChatScene, spot: Spot) -> Rect {
    let laid = c.bring_laid(c.appearance.looks.bring.as_ref().unwrap());
    let (_, r) = laid.spots.iter().find(|(s, _)| *s == spot).unwrap();
    laid.moved(*r)
}
fn click(c: &mut ChatScene, spot: Spot) {
    let r = place(c, spot);
    let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
    for e in [Event::Move(x, y), Event::Down, Event::Up] {
        c.event(e, 0);
    }
}
fn asked(c: &mut ChatScene) -> Option<Ask> {
    match c.take_action() {
        Some(Action::ReadTheme(ask)) => Some(ask),
        _ => None,
    }
}

#[test]
fn its_buttons_and_switch_have_room_for_a_finger() {
    for (w, foot) in [(1280, 44), (420, 46)] {
        let mut c = opened(w, 1600);
        ready(&mut c);
        let source = [Spot::Pick, Spot::Address, Spot::Read];
        assert_eq!(place(&c, Spot::Pick).height, 32);
        c.pointer_coarse(true);
        assert_eq!(source.map(|s| place(&c, s).height), [44; 3]);
        assert_eq!(
            [Spot::No, Spot::Yes].map(|s| place(&c, s).height),
            [foot; 2]
        );
        let r = place(&c, Spot::Picture);
        let laid = c.bring_laid(c.appearance.looks.bring.as_ref().unwrap());
        assert_eq!(laid.under((r.x + 9, r.y - 9)), Some(Spot::Picture));
    }
}
#[test]
fn an_address_is_read_and_no_address_searches() {
    let mut c = opened(1280, 800);
    click(&mut c, Spot::Read);
    assert_eq!(asked(&mut c), Some(Ask::Address(THEMES.into())));
    click(&mut c, Spot::Address);
    c.event(Event::Text("https://example.test/a.css\r\n".into()), 0);
    c.event(Event::Key(Key::Enter), 0);
    let typed = Ask::Address("https://example.test/a.css".into());
    assert_eq!(asked(&mut c), Some(typed));
    // Nothing else can be read until this one is.
    dialog(&mut c).begin();
    c.event(Event::Key(Key::Enter), 0);
    click(&mut c, Spot::Pick);
    assert_eq!(c.take_action(), None);
}
#[test]
fn the_keyboard_reaches_a_found_theme_that_is_out_of_sight() {
    let mut c = opened(1280, 420);
    dialog(&mut c).step = results(20);
    dialog(&mut c).on = Spot::Read;
    for i in 0..15 {
        c.event(Event::Tab { reverse: false }, 0);
        assert_eq!(dialog(&mut c).on, Spot::Choice(1, i));
    }
    let r = place(&c, Spot::Choice(1, 14));
    let laid = c.bring_laid(c.appearance.looks.bring.as_ref().unwrap());
    let middle = (r.x + 9, r.y + r.height as i32 / 2);
    assert_eq!(laid.under(middle), Some(Spot::Choice(1, 14)));
    c.event(Event::Key(Key::Enter), 0);
    let found = Ask::Address("https://example.test/14.theme.css".into());
    assert_eq!(asked(&mut c), Some(found));
}
#[test]
fn a_theme_takes_the_place_of_ones_own_only_after_a_question() {
    let mut c = opened(1280, 800);
    let mut mine = Custom::fork(4);
    mine.rename("Laguna");
    c.choose_theme(Theme {
        custom: Some(mine.into()),
        light: true,
        compact: true,
        ..Default::default()
    });
    let before = c.appearance.current.clone();
    ready(&mut c);
    click(&mut c, Spot::Yes);
    c.event(Event::Key(Key::Escape), 0);
    assert_eq!(c.appearance.current, before);
    assert!(c.appearance.looks.bring.is_some());
    click(&mut c, Spot::Yes);
    c.event(Event::Tab { reverse: false }, 0);
    c.event(Event::Key(Key::Enter), 0);
    let now = &c.appearance.current;
    let own = now.selected().unwrap();
    assert_eq!(
        (own.name.as_str(), now.accent),
        ("Zatoka", Some(own.accent))
    );
    assert!(!now.light && now.compact && now.wallpaper.is_none());
    assert!(c.appearance.looks.bring.is_none());
}
#[test]
fn a_theme_waits_for_its_wallpaper() {
    let mut c = opened(1280, 800);
    let before = c.appearance.current.clone();
    ready(&mut c);
    click(&mut c, Spot::Picture);
    click(&mut c, Spot::Yes);
    let address = "https://example.test/a.png".to_owned();
    assert_eq!(asked(&mut c), Some(Ask::Picture(address)));
    c.event(Event::Key(Key::Escape), 0);
    assert!(c.appearance.looks.bring.is_some());
    let send = |c: &mut ChatScene| {
        let source = Source::Bytes(Arc::from(*b"png"));
        c.change_wallpaper(Task::Bring(source));
        let sent = c.take_action();
        let wallpaper = Op::Admin(Request::Wallpaper(Some(Source::Bytes(Arc::from(*b"png")))));
        assert_eq!(sent, Some(Action::Chat(c.active, wallpaper)));
    };
    send(&mut c);
    c.chat_result(0, ResultView::Error("wallpaper"));
    assert!(dialog(&mut c).problem.is_some());
    assert_eq!(c.appearance.current, before);
    // Without the picture it can still be applied; here it goes again.
    click(&mut c, Spot::Yes);
    assert!(asked(&mut c).is_some());
    send(&mut c);
    let account = c.appearance.profile.account.clone().unwrap();
    let account = account.with_picture(Picture::Wallpaper, Some("/assets/2"));
    let panel = Panel::Wallpaper(account, Some("dot".into()), true);
    c.chat_result(0, ResultView::Admin(panel));
    let now = &c.appearance.current;
    let wall = now.wallpaper.as_ref().unwrap();
    assert_eq!((wall.shade, wall.placeholder.as_deref()), (35, Some("dot")));
    assert_eq!(now.selected().unwrap().name, "Zatoka");
    assert!(c.appearance.looks.bring.is_none());
}
#[test]
fn a_closed_dialog_opens_as_it_was_left() {
    let mut c = opened(1280, 800);
    dialog(&mut c).step = results(3);
    for e in [Event::Move(2, 2), Event::Down, Event::Up] {
        c.event(e, 0);
    }
    assert!(c.appearance.open && c.appearance.looks.bring.is_none());
    c.looks_action(Knob::Bring);
    click(&mut c, Spot::Choice(1, 2));
    let found = Ask::Address("https://example.test/2.theme.css".into());
    assert_eq!(asked(&mut c), Some(found));
}
#[test]
fn every_control_has_room() {
    for (w, h) in [(320, 480), (400, 800), (768, 600), (1280, 800)] {
        let mut c = opened(w, h);
        for step in [Step::Idle, results(12), Step::Ready(Box::new(theme()))] {
            dialog(&mut c).step = step;
            let laid = c.bring_laid(c.appearance.looks.bring.as_ref().unwrap());
            let frame = laid.frame;
            assert!(frame.x > 0 && frame.y > 0, "{w}: {frame:?}");
            assert!(frame.y + (frame.height as i32) < h as i32, "{w}: {frame:?}");
            for (i, (spot, r)) in laid.spots.iter().enumerate() {
                let inside = r.x > frame.x && r.x + (r.width as i32) < frame.x + frame.width as i32;
                assert!(inside && r.width >= 40, "{w}: {spot:?} {r:?}");
                let clash = |(_, other): &&(Spot, Rect)| r.intersection(*other).is_some();
                // Found themes out of the list's sight lie under what follows.
                let still = |(s, _): &&(Spot, Rect)| !matches!(s, Spot::Choice(..));
                if !matches!(spot, Spot::Choice(..)) {
                    let other = laid.spots[..i].iter().filter(still).find(clash);
                    assert!(other.is_none(), "{w}: {spot:?} {other:?}");
                }
            }
        }
    }
}
