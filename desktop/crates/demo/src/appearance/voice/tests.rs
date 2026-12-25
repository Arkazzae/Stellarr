use super::*;
use crate::appearance::rows::Seat;
use stellarr_client::chat_ops::admin::{Account, Panel, Request as Admin};
use stellarr_client::voice::board::{Group, Library, Sound};
use stellarr_client::voice::check::{Reading, Trouble};
use stellarr_client::voice::keys::Chord;
use stellarr_client::voice::outside::{Ask, Way};
use stellarr_client::voice::{Update, fixture};

const MIC: DeviceKind = DeviceKind::Microphone;

fn sheet(page: Page, w: u32) -> ChatScene {
    let mut c = ChatScene::connected(w, 800, "Klub".into(), "Ada".into(), vec!["ogólny".into()]);
    let mut v = fixture();
    v.stage_devices(
        [
            &["Mikrofon USB", "Kamera HD"],
            &["Głośniki", "Słuchawki"],
            &["Kamera HD"],
        ],
        ["Mikrofon USB", "Głośniki"],
    );
    c.voice = Some(v);
    c.open_settings(Some(page));
    c.take_action();
    let me = Account::fixture("me", "Ada", "ada", "", "");
    c.chat_result(0, ResultView::Admin(Panel::Account(me)));
    c.event(Event::Move(1, 1), 0);
    c
}
fn call(c: &ChatScene) -> &Controller {
    c.voice.as_ref().unwrap()
}
fn has(c: &ChatScene, knob: Knob) -> bool {
    let l = c.settings_layout();
    l.items.iter().any(|i| i.target == Target::Voice(knob))
}
/// Where a control is once it is scrolled to.
fn at(c: &mut ChatScene, knob: Knob) -> Rect {
    let find = |l: &Layout| {
        let item = l.items.iter().find(|i| i.target == Target::Voice(knob));
        item.unwrap_or_else(|| panic!("missing {knob:?}")).rect
    };
    let l = c.settings_layout();
    c.appearance.scroll = l.bring(find(&l));
    find(&c.settings_layout())
}
fn press(c: &mut ChatScene, x: i32, y: i32) {
    for e in [Event::Move(x, y), Event::Down, Event::Up] {
        c.event(e, 0);
    }
}
fn click(c: &mut ChatScene, knob: Knob) {
    let r = at(c, knob);
    press(c, r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
}
fn asked(c: &mut ChatScene) -> Option<Request> {
    match c.take_action()? {
        Action::Chat(_, Op::Board(request)) => Some(*request),
        other => panic!("{other:?}"),
    }
}
fn answer(c: &mut ChatScene, view: View) {
    c.chat_result(0, ResultView::Board(Box::new(view)));
}
fn library(chosen: Option<&str>) -> Library {
    let sound = |id: &str, name: &str| Sound {
        id: id.into(),
        name: name.into(),
        glyph: "🔔".into(),
        url: "/assets/abc".into(),
        duration_seconds: 2.,
        trim_start_seconds: 0.,
        trim_end_seconds: 2.,
    };
    Library {
        servers: vec![Group {
            server_name: "Klub".into(),
            sounds: vec![sound("bell", "Dzwonek"), sound("clap", "Oklaski")],
        }],
        selected_id: chosen.map(str::to_owned),
        max_seconds: 5.,
    }
}
fn chord(code: &str, ctrl: bool) -> Chord {
    Chord {
        code: code.into(),
        ctrl,
        alt: false,
        shift: false,
        meta: false,
    }
}

/// Chrome's camera frame at 420 and at 768 px, where the sentence takes two
/// lines, both from the frame's edge, and the icon shrinks for them.
#[test]
fn what_a_dark_camera_says_stays_in_its_frame() {
    let stand = |r| {
        let (sign, lines) = paint::idle(r, "Podgląd jest wyłączony");
        let lines = lines
            .into_iter()
            .map(|(x, y, text)| (x, y.top(12, 1.), text));
        ((sign.x, sign.y, sign.width), lines.collect::<Vec<_>>())
    };
    let (sign, lines) = stand(Rect::new(33, 468, 346, 194));
    assert_eq!(sign, (194, 540, 24));
    assert_eq!(lines, [(143, 572, "Podgląd jest wyłączony")]);
    let (sign, lines) = stand(Rect::new(583, 177, 119, 67));
    assert_eq!(sign, (632, 178, 21));
    assert_eq!(lines, [(584, 207, "Podgląd jest"), (584, 226, "wyłączony")]);
}

#[test]
fn a_device_is_picked_from_the_list_by_pointer_and_by_keyboard() {
    let mut c = sheet(Page::Voice, 1280);
    let r = at(&mut c, Knob::Device(MIC));
    assert_eq!(r.height, 44);
    press(&mut c, r.x + 20, r.y + 20);
    assert!(c.appearance.voice.list.is_open());
    // The system's own, then the two microphones, under the field.
    press(
        &mut c,
        r.x + 30,
        r.y + r.height as i32 + 6 + 5 + 3 * 35 - 10,
    );
    assert!(!c.appearance.voice.list.is_open());
    assert_eq!(call(&c).chosen_device(MIC), Some("Kamera HD"));
    // The arrows open it and move; Escape leaves the choice and the sheet.
    c.event(Event::Key(Key::Down), 0);
    c.event(Event::Key(Key::Up), 0);
    c.event(Event::Key(Key::Escape), 0);
    assert!(c.appearance.open);
    assert_eq!(call(&c).chosen_device(MIC), Some("Kamera HD"));
    for key in [Key::Down, Key::Home, Key::Enter] {
        c.event(Event::Key(key), 0);
    }
    assert_eq!(call(&c).chosen_device(MIC), None);
}

#[test]
fn a_device_reads_as_its_label_and_is_kept_by_its_name() {
    const NAME: &str = "alsa_input.usb-HyperX.mono-fallback";
    let mut c = sheet(Page::Voice, 1280);
    let v = c.voice.as_mut().unwrap();
    v.stage_devices([&[NAME, "Kamera HD"], &[], &[]], [NAME, ""]);
    v.stage_labels(MIC, &[(NAME, "Słuchawki USB HyperX")]);
    let field = Knob::Device(MIC);
    let offer = c.offer(field);
    let rows: Vec<_> = offer.rows.iter().map(|r| (&*r.label, &*r.id)).collect();
    assert_eq!(
        rows[1..],
        [("Słuchawki USB HyperX", NAME), ("Kamera HD", "Kamera HD")]
    );
    let v = c.voice.as_mut().unwrap();
    assert_eq!(v.system_device(MIC), Some("Słuchawki USB HyperX"));
    v.choose_device(MIC, Some(NAME));
    let offer = c.offer(field);
    assert_eq!(
        (offer.chosen, &*offer.hint),
        (Some(1), "Słuchawki USB HyperX")
    );
}

#[test]
fn arrows_pass_what_is_off() {
    let mut c = sheet(Page::Voice, 1280);
    // The connection decides about it.
    c.voice.as_mut().unwrap().choose(3, 0);
    assert!(has(&c, Knob::Quality));
    let l = c.settings_layout();
    let mut came = vec![];
    for i in &l.items {
        // A ladder and a slider keep the arrows to themselves.
        if matches!(i.target, Target::Voice(k) if k.rung() || k.range().is_some()) {
            continue;
        }
        for key in [Key::Up, Key::Down] {
            c.appearance.focus = Some(i.target);
            c.event(Event::Key(key), 0);
            if let Some(Target::Voice(knob)) = c.appearance.focus {
                came.push(knob)
            }
        }
    }
    assert!(came.contains(&Knob::Auto), "{came:?}");
    assert!(!came.contains(&Knob::Quality), "{came:?}");
}

#[test]
fn a_slider_follows_the_hand_off_its_track_and_the_keys() {
    let mut c = sheet(Page::Voice, 1280);
    let volume = Knob::Dial(Dial::Volume);
    let r = at(&mut c, volume);
    c.event(Event::Move(r.x + r.width as i32 / 2, r.y + 10), 0);
    c.event(Event::Down, 0);
    assert_eq!(call(&c).dial(Dial::Volume), 50);
    assert!(c.holds_pointer());
    c.event(Event::Move(r.x - 300, r.y + 200), 0);
    assert_eq!(call(&c).dial(Dial::Volume), 0);
    c.event(Event::Up, 0);
    c.event(Event::Move(r.x + 200, r.y + 10), 0);
    assert_eq!(call(&c).dial(Dial::Volume), 0);
    c.event(Event::Key(Key::Right), 0);
    assert_eq!(call(&c).dial(Dial::Volume), 5);
    assert_eq!(c.appearance.focus, Some(Target::Voice(volume)));
}

#[test]
fn the_quality_rests_while_the_connection_decides_and_stays_when_taken_over() {
    let mut c = sheet(Page::Voice, 1280);
    assert_eq!(call(&c).choice(3), 0);
    let r = at(&mut c, Knob::Quality);
    press(&mut c, r.x + 9, r.y + 10);
    assert_eq!(call(&c).choice(3), 0);
    let r = at(&mut c, Knob::Auto);
    press(&mut c, r.x + r.width as i32 - 20, r.y + 20);
    assert_eq!(call(&c).choice(3), PREMIUM);
    let r = at(&mut c, Knob::Quality);
    press(&mut c, r.x + 9, r.y + 10);
    assert_eq!(call(&c).choice(3), 1);
    assert_eq!(quality_said(1), format!("{}, 32 kb/s", quality_name(1)));
}

#[test]
fn a_ladder_takes_the_arrows_round_and_shows_what_it_opens() {
    let mut c = sheet(Page::Voice, 1280);
    assert!(!has(&c, Knob::Record(TALK)) && has(&c, Knob::Switch(Switch::Gate)));
    click(&mut c, Knob::Talk(true));
    assert!(call(&c).push_to_talk());
    // The key has a row of its own, and the gate is the key's.
    assert!(has(&c, Knob::Record(TALK)) && !has(&c, Knob::Switch(Switch::Gate)));
    c.event(Event::Key(Key::Right), 0);
    assert!(!call(&c).push_to_talk());
    let custom = Knob::Dial(Dial::Warmth);
    assert!(!has(&c, custom));
    click(&mut c, Knob::Profile(0));
    c.event(Event::Key(Key::Left), 0);
    assert_eq!(call(&c).choice(9), 4);
    assert!(has(&c, custom));
}

#[test]
fn the_talk_key_is_recorded_kept_at_once_and_put_back_when_refused() {
    let mut c = sheet(Page::Voice, 1280);
    click(&mut c, Knob::Talk(true));
    let key = chord("KeyV", false);
    assert!(!c.record_key(&key));
    click(&mut c, Knob::Record(TALK));
    assert!(c.record_key(&chord("ShiftLeft", false)));
    assert_eq!(c.appearance.voice.recording, Some(TALK));
    // Refused, it goes on waiting, and says why.
    assert!(c.record_key(&chord("Enter", false)));
    assert_eq!(c.appearance.voice.recording, Some(TALK));
    assert!(c.appearance.voice.trouble.is_some());
    assert!(c.record_key(&key));
    c.event(Event::Key(Key::Talk(false)), 0);
    assert_eq!(c.appearance.voice.recording, None);
    assert_eq!(call(&c).keys.talk(), Some(&key));
    let saved = call(&c).keys.clone();
    assert_eq!(asked(&mut c), Some(Request::Bindings(saved.clone())));
    answer(&mut c, View::Keys(saved));
    // Cleared here, and refused by the server.
    click(&mut c, Knob::Unbind(TALK));
    assert_eq!(call(&c).keys.talk(), None);
    assert!(asked(&mut c).is_some());
    c.chat_result(0, ResultView::Error("Brak połączenia"));
    assert_eq!(call(&c).keys.talk(), Some(&key));
    assert!(c.appearance.voice.trouble.is_some());
    // Escape only ends the recording.
    click(&mut c, Knob::Record(TALK));
    assert!(c.record_key(&chord("Escape", false)));
    assert!(c.appearance.voice.recording.is_none() && c.appearance.open);
    assert_eq!(call(&c).keys.talk(), Some(&key));
}

/// The stage's own window does not show the row that waits: a key pressed
/// there is its own, and the row goes on waiting.
#[test]
fn a_shortcut_is_recorded_in_the_window_that_asks_for_it() {
    let mut c = sheet(Page::Shortcuts, 1280);
    c.appearance.open = false;
    let v = c.voice.as_mut().unwrap();
    v.select(Some(0));
    v.update(Update::Connected(1));
    c.media_action(crate::shell::Control::Media);
    c.media_action(crate::shell::Control::PopOut);
    assert!(c.windows().popout);
    c.open_settings(Some(Page::Shortcuts));
    click(&mut c, Knob::Record(0));
    let free = Chord {
        code: "KeyG".into(),
        ..Bindings::default().0[0].clone().unwrap()
    };
    assert_eq!(c.with_popout(|c| c.record_key(&free)), Some(false));
    assert_eq!(c.appearance.voice.recording, Some(0));
    assert!(c.record_key(&free));
    assert_eq!(call(&c).keys.0[0], Some(free));
}

#[test]
fn a_shortcut_is_recorded_in_its_row_and_all_go_back_at_the_foot() {
    let usual = Bindings::default();
    let mute = usual.0[0].clone().unwrap();
    let mut c = sheet(Page::Shortcuts, 1280);
    // No call is needed, and one at a time waits for its key.
    click(&mut c, Knob::Record(0));
    click(&mut c, Knob::Record(2));
    assert_eq!(c.appearance.voice.recording, Some(2));
    // Another action has it: the row says which, and goes on waiting.
    assert!(c.record_key(&mute));
    let why = c.appearance.voice.key_trouble(Some(2)).unwrap();
    assert!(why.contains(web!("keybinds.toggleMute")), "{why}");
    assert_eq!(call(&c).keys, usual);
    let free = Chord {
        code: "KeyG".into(),
        ..mute
    };
    assert!(c.record_key(&free));
    c.event(Event::Key(Key::Talk(false)), 0);
    assert_eq!(c.appearance.voice.key_trouble(Some(2)), None);
    assert_eq!(call(&c).keys.0[2], Some(free));
    let own = call(&c).keys.clone();
    assert_eq!(asked(&mut c), Some(Request::Bindings(own.clone())));
    answer(&mut c, View::Keys(own.clone()));
    // The server did not take the defaults: the keys are as they were.
    click(&mut c, Knob::Defaults);
    assert_eq!(asked(&mut c), Some(Request::Bindings(usual)));
    c.chat_result(0, ResultView::Error("Brak połączenia"));
    assert_eq!(call(&c).keys, own);
    assert!(c.appearance.voice.key_trouble(None).is_some());
}

#[test]
fn a_shortcuts_words_and_its_controls_never_meet() {
    let widths = [320, 390, 768, 1024, 1280];
    for (w, touch) in widths.into_iter().flat_map(|w| [(w, false), (w, true)]) {
        let mut c = sheet(Page::Shortcuts, w);
        c.pointer_coarse(touch);
        // The widest there can be.
        c.voice.as_mut().unwrap().keys.0[2] = Some(Chord {
            code: "PageDown".into(),
            ctrl: true,
            alt: true,
            shift: true,
            meta: true,
        });
        let l = c.settings_layout();
        let ours: Vec<_> = (l.items.iter())
            .filter(|i| matches!(i.target, Target::Voice(_)))
            .map(|i| i.rect)
            .collect();
        assert_eq!(ours.len(), 13);
        for (n, r) in ours.iter().enumerate() {
            let inside = r.x >= l.body.x && r.x + r.width as i32 <= l.body.x + l.body.width as i32;
            assert!(inside && (!touch || r.height >= 44), "{w}: {r:?}");
            assert!(ours[n + 1..].iter().all(|o| r.intersection(*o).is_none()));
            for d in &l.decor {
                if let Decor::Text(x, y, _, text, face, _) = d {
                    let y = y.top(face.size(), 1.);
                    let words = Rect::new(*x, y, face.width(text), face.size());
                    assert_eq!(r.intersection(words), None, "{w}: {text}");
                }
            }
        }
    }
}

/// Everything the system may say of the shortcuts outside the window.
fn ways() -> [Way; 7] {
    [
        Way::Unknown,
        Way::None,
        Way::Free,
        Way::Leave(false),
        Way::Leave(true),
        Way::Desktop(vec![]),
        Way::Desktop(vec![
            (0, "Ctrl+Shift+M".into()),
            (1, "".into()),
            (TALK, "F8".into()),
        ]),
    ]
}
fn said(c: &ChatScene) -> String {
    let words = |d: &Decor| match d {
        Decor::Text(_, _, _, text, ..) => Some(text.to_string()),
        _ => None,
    };
    let l = c.settings_layout();
    (l.decor.iter().filter_map(words))
        .collect::<Vec<_>>()
        .join(" ")
}
#[test]
fn shortcuts_outside_the_window_are_turned_on_and_say_what_the_system_does() {
    let talk = Knob::Outside(Which::Talk);
    let mutes = Knob::Outside(Which::Mutes);
    let with = |way: Way| {
        let mut c = sheet(Page::Shortcuts, 1280);
        c.voice.as_mut().unwrap().outside_allows(way);
        c
    };
    let on = |c: &ChatScene| [Which::Talk, Which::Mutes].map(|which| call(c).works_outside(which));

    let mut c = with(Way::Free);
    assert_eq!(on(&c), [true, false]);
    click(&mut c, mutes);
    click(&mut c, talk);
    assert_eq!(on(&c), [false, true]);
    // The computer's own, not the account's.
    assert_eq!(asked(&mut c), None);

    // No switch that could not do anything, and why.
    let c = with(Way::None);
    assert!(!has(&c, talk) && !has(&c, mutes));
    assert!(said(&c).contains("Ten pulpit nie daje"));

    // macOS is asked once a switch goes on, and its settings from there on.
    let mut c = with(Way::Leave(false));
    assert!(!has(&c, Knob::Permit));
    click(&mut c, talk);
    assert_eq!(on(&c), [true, false]);
    assert_eq!(
        c.voice.as_mut().unwrap().take_outside_ask(),
        Some(Ask::Leave)
    );
    click(&mut c, Knob::Permit);
    assert_eq!(
        c.voice.as_mut().unwrap().take_outside_ask(),
        Some(Ask::Settings)
    );
    c.voice.as_mut().unwrap().outside_allows(Way::Leave(true));
    assert!(!has(&c, Knob::Permit) && on(&c)[0]);

    // A desktop's keys by its own names, and its refusal.
    let mut c = with(Way::Desktop(vec![]));
    click(&mut c, talk);
    let keys = vec![(TALK, "Super+F9".into()), (0, String::new())];
    c.voice.as_mut().unwrap().outside_allows(Way::Desktop(keys));
    let words = said(&c);
    assert!(
        words.contains("Super+F9") && words.contains("bez klawisza"),
        "{words}"
    );
    c.voice.as_mut().unwrap().outside_refused();
    assert_eq!(on(&c), [false, false]);
    assert!(said(&c).contains("Pulpit nie przydzielił"));
}
/// Told where the key is chosen, in both panes, and only while it matters.
#[test]
fn a_talk_key_that_writes_is_told_apart_where_it_is_chosen() {
    for page in [Page::Voice, Page::Shortcuts] {
        let mut c = sheet(page, 1280);
        let v = c.voice.as_mut().unwrap();
        v.set_push_to_talk(true);
        v.outside_allows(Way::Free);
        v.keys.assign(TALK, Some(chord("F8", false))).unwrap();
        assert!(!said(&c).contains("też się pisze"));
        c.voice.as_mut().unwrap().keys.0[TALK] = Some(chord("KeyV", false));
        assert!(said(&c).contains("też się pisze"));
        c.voice.as_mut().unwrap().set_outside(Which::Talk, false);
        assert!(!said(&c).contains("też się pisze"));
    }
}
#[test]
fn what_a_system_says_of_the_shortcuts_fits_at_any_width() {
    use stellarr_client::language::{Locale, activate};
    let before = activate(Locale::Pl);
    for locale in Locale::ALL {
        activate(locale);
        for (w, way) in [320, 390, 768, 1280]
            .into_iter()
            .flat_map(|w| ways().map(|way| (w, way)))
        {
            let mut c = sheet(Page::Shortcuts, w);
            c.pointer_coarse(w < 768);
            let v = c.voice.as_mut().unwrap();
            v.keys.0[TALK] = Some(chord("KeyV", false));
            v.outside_allows(way.clone());
            v.set_outside(Which::Talk, true);
            let l = c.settings_layout();
            let end = l.body.x + l.body.width as i32;
            let ours = |i: &&Item| {
                matches!(
                    i.target,
                    Target::Voice(Knob::Outside(_) | Knob::Permit | Knob::Record(TALK))
                )
            };
            let words: Vec<_> = (l.decor.iter())
                .filter_map(|d| match d {
                    Decor::Text(x, y, _, text, face, _) => {
                        let text: &str = text;
                        let y = y.top(face.size(), 1.);
                        Some((text, Rect::new(*x, y, face.width(text), face.size())))
                    }
                    _ => None,
                })
                .collect();
            for a in l.items.iter().filter(ours) {
                let r = a.rect;
                assert!(
                    r.x >= l.body.x && r.x + r.width as i32 <= end,
                    "{w} {way:?}: {r:?}"
                );
                for b in l.items.iter().filter(|b| b.target != a.target) {
                    let over = b.scrolling && r.intersection(b.rect).is_some();
                    assert!(!over, "{w} {way:?}: {}", b.label);
                }
                for (text, at) in &words {
                    assert_eq!(r.intersection(*at), None, "{w} {way:?}: {text}");
                }
            }
            let after = web!("keybinds.fixedNote");
            let boxed: Vec<_> = (words.iter())
                .skip_while(|(text, _)| *text != super::outside::heading())
                .take_while(|(text, _)| !after.starts_with(*text))
                .collect();
            assert!(boxed.len() > 1, "{w} {way:?}");
            for (text, at) in boxed {
                assert!(at.x + at.width as i32 <= end + 1, "{w} {way:?}: {text}");
            }
            c.draw(&mut Surface::recorder(w, 800));
        }
    }
    activate(before);
}

/// Chrome's place of "Nieprzypisany" at 420 px, where the box begins 6/64 px
/// under its pixel and the line in it at exactly half of one.
#[test]
fn a_missing_shortcut_is_named_on_the_browsers_pixel() {
    let seat = |rest| Seat {
        at: Rect::new(33, 567, 254, 38),
        rest,
    };
    assert_eq!(
        [5, 6].map(|rest| keys::words_in(seat(rest)).top(12, 1.)),
        [578, 579]
    );
}

#[test]
fn the_defaults_come_back_only_after_the_question() {
    let mut c = sheet(Page::Voice, 1280);
    c.voice.as_mut().unwrap().set_dial(Dial::Volume, 20);
    click(&mut c, Knob::Reset);
    assert!(has(&c, Knob::Restore) && !has(&c, Knob::Reset));
    click(&mut c, Knob::Keep);
    assert_eq!(call(&c).dial(Dial::Volume), 20);
    click(&mut c, Knob::Reset);
    click(&mut c, Knob::Restore);
    assert_eq!(call(&c).dial(Dial::Volume), 100);
    assert!(has(&c, Knob::Reset));
}

#[test]
fn a_check_that_failed_says_why_and_offers_another_try() {
    let mut c = sheet(Page::Voice, 1280);
    assert!(!has(&c, Knob::Again(MIC)));
    c.voice.as_mut().unwrap().stage_checks(Shown {
        microphone: Check::Failed(Trouble::Denied),
        ..Shown::default()
    });
    assert!(has(&c, Knob::Again(MIC)));
    let said = |c: &ChatScene| {
        let tree = crate::accessibility::Snapshot::new(1., None, Some(c));
        let mut items = tree.items.iter();
        let status = items.find(|i| i.node.role() == accesskit::Role::Status);
        status.and_then(|i| i.node.label().map(str::to_owned))
    };
    let denied = checks::refusal(MIC, Trouble::Denied, false)[1];
    assert_eq!(said(&c).as_deref(), Some(denied));
    // One that was chosen by name is gone; none at all is something else.
    let [gone, none] = [true, false].map(|chosen| checks::refusal(MIC, Trouble::Missing, chosen));
    assert_ne!(gone[1], none[1]);
}

/// A running check is asked all the time, a frame goes only to what is new.
#[test]
fn a_check_with_nothing_new_asks_for_no_frame() {
    let mut c = sheet(Page::Voice, 1280);
    let hears = |c: &mut ChatScene, level: f32| {
        let reading = Reading {
            level,
            ..Reading::default()
        };
        c.voice.as_mut().unwrap().stage_checks(Shown {
            microphone: Check::On(reading),
            ..Shown::default()
        });
    };
    hears(&mut c, 0.2);
    assert!(c.advance(1000).main);
    assert_eq!(c.next_check(), Some(1050));
    assert!(c.next_frame().is_none_or(|at| at > 1050));
    assert!(!c.recheck(1049) && !c.recheck(1050));
    assert_eq!(c.next_check(), Some(1100));
    hears(&mut c, 0.4);
    assert!(c.recheck(1100) && !c.recheck(1150));
}

/// The checks belong to the pane on screen, whichever way it is left.
#[test]
fn the_pane_is_left_by_every_way_out() {
    let ways: [fn(&mut ChatScene); 3] = [
        |c| c.activate_setting(Target::Nav(Page::Language)),
        |c| {
            c.event(Event::Key(Key::Escape), 0);
        },
        |c| {
            c.composer_permissions(["manageServer".to_owned()].into());
            assert!(c.open_server_settings(crate::chat_ops::sheet::Pane::Sounds));
        },
    ];
    for (i, leave) in ways.into_iter().enumerate() {
        let mut c = sheet(Page::Voice, 1280);
        assert_eq!(c.appearance.voice.shown, Some(Page::Voice));
        click(&mut c, Knob::Reset);
        leave(&mut c);
        c.tick(1);
        assert_eq!(c.appearance.voice.shown, None, "{i}");
        assert!(!c.appearance.voice.asking);
    }
}

#[test]
fn a_join_sound_is_chosen_by_ear_and_a_refusal_puts_it_back() {
    let mut c = sheet(Page::Sounds, 1280);
    assert_eq!(asked(&mut c), Some(Request::Arrivals));
    // Nothing is claimed or offered before the list is here.
    click(&mut c, Knob::JoinSound);
    assert!(!c.appearance.voice.list.is_open());
    answer(&mut c, View::Library(library(Some("bell"))));
    click(&mut c, Knob::Audition);
    assert_eq!(asked(&mut c), Some(Request::Preview("bell".into(), true)));
    c.chat_result(0, ResultView::Error("Brak połączenia"));
    let r = at(&mut c, Knob::JoinSound);
    press(&mut c, r.x + 20, r.y + 20);
    for key in [Key::Down, Key::Enter] {
        c.event(Event::Key(key), 0);
    }
    assert_eq!(c.appearance.voice.sounds.chosen(), Some("clap"));
    assert_eq!(asked(&mut c), Some(Request::Choose("clap".into())));
    // A switch pressed meanwhile waits for its turn.
    let switch = Target::Switch("joinLeaveSound");
    c.activate_setting(switch);
    c.event(Event::Move(2, 2), 0);
    assert_eq!(c.take_action(), None);
    c.chat_result(0, ResultView::Error("Brak połączenia"));
    assert_eq!(c.appearance.voice.sounds.chosen(), Some("bell"));
    assert_eq!(
        c.take_action(),
        Some(Action::Chat(
            0,
            Op::Admin(Admin::Preference("joinLeaveSound", true))
        ))
    );
    let me = Account::fixture("me", "Ada", "ada", "", "").with_preferences(&["joinLeaveSound"]);
    c.chat_result(0, ResultView::Admin(Panel::Account(me)));
    assert!(call(&c).board_arrivals());
}

#[test]
fn the_space_bar_presses_a_switch() {
    let mut c = sheet(Page::Sounds, 1280);
    asked(&mut c);
    answer(&mut c, View::Library(library(None)));
    c.appearance.focus = Some(Target::Switch("joinLeaveSound"));
    c.event(Event::Text(" ".into()), 0);
    let on = Admin::Preference("joinLeaveSound", true);
    assert_eq!(c.take_action(), Some(Action::Chat(0, Op::Admin(on))));
}

#[test]
fn a_join_sounds_field_takes_a_narrow_windows_whole_row() {
    let mut c = sheet(Page::Sounds, 700);
    let [field, button] = [Knob::JoinSound, Knob::Audition].map(|knob| at(&mut c, knob));
    assert_eq!(field.height, 46);
    assert!(field.width > 320);
    assert_eq!(button.x, field.x + field.width as i32 + 12);
}

#[test]
fn a_sound_of_a_server_that_was_left_stays_chosen_and_a_failed_list_can_be_asked_for_again() {
    let mut c = sheet(Page::Sounds, 1280);
    asked(&mut c);
    c.chat_result(0, ResultView::Error("Brak połączenia"));
    assert_eq!(c.appearance.voice.sounds.status(), "");
    click(&mut c, Knob::Reload);
    assert_eq!(
        c.appearance.voice.sounds.status(),
        web!("voice.joinSoundLoading")
    );
    assert_eq!(asked(&mut c), Some(Request::Arrivals));
    answer(&mut c, View::Library(library(Some("gone"))));
    let offer = c.offer(Knob::JoinSound);
    let shown = &offer.rows[offer.chosen.unwrap()];
    assert_eq!(shown.label, web!("voice.joinSoundUnavailable"));
    assert!(c.knob_off(Knob::Audition) && !has(&c, Knob::Reload));
    let none = offer.rows.iter().position(|row| row.id.is_empty());
    assert_eq!(none, Some(0));
}

#[test]
fn the_panel_stays_in_view_beside_the_settings_and_stands_before_them_in_a_narrow_window() {
    let place = |c: &ChatScene, knob| {
        let l = c.settings_layout();
        l.items
            .iter()
            .find(|i| i.target == Target::Voice(knob))
            .unwrap()
            .rect
    };
    let (check, field) = (Knob::Check(MIC), Knob::Device(MIC));
    let mut c = sheet(Page::Voice, 1280);
    let before = (place(&c, check), place(&c, field));
    assert!(before.0.x > before.1.x + before.1.width as i32);
    c.appearance.scroll = 300;
    assert_eq!(place(&c, field).y, before.1.y - 300);
    assert!((before.0.y - place(&c, check).y) <= 30);
    // At the end the panel goes with the settings rather than past them.
    c.appearance.scroll = i32::MAX;
    let l = c.settings_layout();
    let foot = l.items.iter().map(|i| i.rect.y + i.rect.height as i32);
    assert!(foot.max().unwrap() <= l.body.y + l.body.height as i32);
    for w in [900, 390] {
        let c = sheet(Page::Voice, w);
        assert!(place(&c, check).y < place(&c, field).y, "{w}");
    }
}

/// Chrome begins the pane at 121.547 px and has a check's button 347.51 px
/// down, whose label then stands a pixel higher than 348 alone would put it.
#[test]
fn a_pane_and_its_buttons_stand_between_two_pixels_as_in_the_browser() {
    let l = sheet(Page::Voice, 1280).settings_layout();
    let item = |knob| {
        let wanted = Target::Voice(knob);
        l.items.iter().find(|i| i.target == wanted).unwrap()
    };
    let button = item(Knob::Check(DeviceKind::Speaker));
    assert_eq!(button.rect.y, 348);
    assert!((-32..=-28).contains(&button.rest), "{}", button.rest);
    let heading = l.decor.iter().find_map(|d| match d {
        Decor::Text(_, y, _, text, ..) if text == web!("voice.yourVoice") => Some(y.top(14, 1.)),
        _ => None,
    });
    assert_eq!(heading, Some(124));
    // 336.563 px, with all that is over it.
    assert_eq!(item(Knob::Talk(false)).rect.y, 337);
}

/// Every width the web lays the panes out for keeps its controls inside
/// their column and apart from each other, and as tall as a finger needs.
#[test]
fn nothing_overlaps_or_leaves_the_column_at_any_width() {
    use stellarr_client::language::{Locale, activate};
    let before = activate(Locale::Pl);
    for locale in Locale::ALL {
        activate(locale);
        let widths = [320, 390, 620, 700, 767, 768, 900, 1001, 1100, 1280];
        for (w, touch) in widths.into_iter().flat_map(|w| [(w, false), (w, true)]) {
            for page in [Page::Voice, Page::Sounds] {
                let mut c = sheet(page, w);
                c.pointer_coarse(touch);
                asked(&mut c);
                c.chat_result(0, ResultView::Error("Brak połączenia"));
                let v = c.voice.as_mut().unwrap();
                v.set_push_to_talk(true);
                v.choose(9, 4);
                v.stage_checks(Shown {
                    microphone: Check::Failed(Trouble::Denied),
                    speaker: Check::Failed(Trouble::Failed),
                    camera: Check::Failed(Trouble::Missing),
                });
                c.appearance.voice.asking = true;
                let l = c.settings_layout();
                let knobs: Vec<_> = l.items.iter().filter(|i| i.scrolling).collect();
                for (i, a) in knobs.iter().enumerate() {
                    let r = a.rect;
                    let inside =
                        r.x >= l.body.x && r.x + r.width as i32 <= l.body.x + l.body.width as i32;
                    let least = if touch { 44 } else { 20 };
                    let large = r.width >= 24 && r.height >= least;
                    assert!(inside && large, "{:?} at {w}: {r:?}", a.target);
                    for b in &knobs[i + 1..] {
                        let over = r.intersection(b.rect);
                        assert!(over.is_none(), "{:?} on {:?} at {w}", a.target, b.target);
                    }
                }
                c.draw(&mut Surface::recorder(w, 800));
            }
        }
    }
    activate(before);
}

#[test]
fn settings_open_over_the_stage_which_ends_with_the_call_alone() {
    let mut c = sheet(Page::Voice, 1280);
    c.close_settings();
    c.activate(Control::Voice(0));
    c.voice_update(Update::Connected(1));
    c.media_action(Control::Media);
    c.more_settings();
    assert!(c.appearance.open && c.stage_shown() && c.call_covered());
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.appearance.open && c.stage_panel());
    c.more_settings();
    c.leave_voice();
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.appearance.open && !c.shell.media_open);
}

/// Its column begins two thirds of a pixel past 736 in the browser.
#[test]
fn the_join_sound_begins_on_the_pixel_nearest_to_its_column() {
    let mut c = sheet(Page::Sounds, 1280);
    assert_eq!(at(&mut c, Knob::JoinSound).x, 737);
}
