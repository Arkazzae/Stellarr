use super::super::tests::scene;
use super::*;
use crate::accessibility::Snapshot;
use accesskit::Role;
use stellarr_client::chat_ops::admin::{Panel, Request, assets::Picture};
use stellarr_client::chat_ops::appearance::Backdrop;
use stellarr_client::chat_ops::{Op, ResultView};

const TAB: Event = Event::Tab { reverse: false };

/// A palette of the person's own, made from Harbor.
fn mine() -> Custom {
    let mut mine = Custom::fork(3);
    mine.rename("Laguna");
    mine
}
/// The pane with the palette open, over the person's own or over Amethyst
/// beside it.
fn board(in_use: bool) -> ChatScene {
    let mut c = scene(1280, 800);
    c.receive_theme(Some(Theme {
        own: in_use,
        preset: if in_use { 0 } else { 4 },
        custom: Some(mine().into()),
        ..Default::default()
    }));
    c.looks_action(Knob::Board);
    c
}
/// The account has a picture and the theme shows it.
fn with_picture(c: &mut ChatScene) {
    let account = c.appearance.profile.account.clone().unwrap();
    let account = account.with_picture(Picture::Wallpaper, Some("/assets/1"));
    c.appearance.profile.account = Some(account);
    c.receive_theme(Some(Theme {
        wallpaper: Some(Backdrop::default()),
        ..c.appearance.current.clone()
    }));
}
fn focus(c: &mut ChatScene, knob: Knob) {
    let items = c.settings_layout().items;
    let at = |i: &Item| i.target == Target::Looks(knob);
    assert!(c.settings_focus(items.iter().position(at).unwrap()));
}
fn focused(c: &ChatScene) -> Option<Knob> {
    match c.appearance.focus {
        Some(Target::Looks(knob)) => Some(knob),
        _ => None,
    }
}
fn key(c: &mut ChatScene, key: Key) {
    c.event(Event::Key(key), 0);
}
fn text(c: &mut ChatScene, text: &str) {
    c.event(Event::Text(text.into()), 0);
}
fn press(c: &mut ChatScene, (x, y): (i32, i32)) {
    c.event(Event::Move(x, y), 0);
    c.event(Event::Down, 0);
}
fn room(c: &ChatScene) -> String {
    in_use(&c.appearance.current).hex(2)
}

#[test]
fn tab_stops_once_among_choices_and_the_arrows_choose() {
    let mut c = scene(1280, 800);
    focus(&mut c, Knob::Scheme(0));
    c.event(TAB, 0);
    assert_eq!(focused(&c), Some(Knob::Accent(0)));
    c.event(Event::Tab { reverse: true }, 0);
    assert_eq!(focused(&c), Some(Knob::Scheme(0)));
    key(&mut c, Key::Right);
    assert!(c.appearance.current.light);
    assert_eq!(focused(&c), Some(Knob::Scheme(1)));
    key(&mut c, Key::Right);
    assert!(c.appearance.current.system);
    // None of the swatches is in use: the first of them can still be reached.
    c.choose_theme(Theme {
        accent: Some(0x123456),
        ..Default::default()
    });
    focus(&mut c, Knob::Scheme(0));
    c.event(TAB, 0);
    assert_eq!(focused(&c), Some(Knob::Accent(0)));
}
#[test]
fn a_typed_code_is_taken_once_it_is_a_colour() {
    let mut c = board(true);
    let first = room(&c);
    focus(&mut c, Knob::Code(2));
    // The whole code is selected, so what is typed takes its place.
    text(&mut c, "#1020");
    key(&mut c, Key::Escape);
    assert!(c.appearance.open);
    assert_eq!(
        c.look_words(Knob::Code(2)).unwrap().body,
        format!("#{first}")
    );
    key(&mut c, Key::SelectAll);
    text(&mut c, "#1020");
    c.event(TAB, 0);
    assert_eq!((room(&c), focused(&c)), (first, Some(Knob::Chip(3))));
    focus(&mut c, Knob::Code(2));
    text(&mut c, "ABCDEFff");
    c.event(TAB, 0);
    assert_eq!(room(&c), "abcdef");
    // Nothing is left to undo: Escape is the sheet's again.
    focus(&mut c, Knob::Code(2));
    key(&mut c, Key::Escape);
    assert!(!c.appearance.open);
}
#[test]
fn the_palette_is_renamed_when_its_field_is_left() {
    let mut c = board(true);
    focus(&mut c, Knob::Name);
    text(&mut c, "Zatoka");
    let typed = |c: &ChatScene| c.look_words(Knob::Name).unwrap().body;
    key(&mut c, Key::Undo);
    assert_eq!(typed(&c), "Laguna");
    key(&mut c, Key::Redo);
    assert_eq!(typed(&c), "Zatoka");
    assert_eq!(in_use(&c.appearance.current).name, "Laguna");
    c.close_settings();
    assert_eq!(in_use(&c.appearance.current).name, "Zatoka");
}
#[test]
fn a_colour_for_a_ready_palette_is_asked_about_once_the_card_closes() {
    let mut c = board(false);
    let before = c.appearance.current.clone();
    c.looks_action(Knob::Chip(2));
    for _ in 0..3 {
        key(&mut c, Key::Up);
    }
    assert!(c.appearance.looks.question.is_none());
    let picked = c.appearance.looks.picker.as_ref().unwrap().colour.hex();
    key(&mut c, Key::Escape);
    assert!(c.appearance.open && c.appearance.looks.question.is_some());
    assert_eq!(c.appearance.current, before);
    c.event(TAB, 0);
    key(&mut c, Key::Enter);
    let now = &c.appearance.current;
    assert!(now.own && now.custom.as_ref().unwrap().based_on == Some(4));
    assert_eq!(format!("#{}", room(&c)), picked);

    // The own palette changes under the card, and keeps its opacity.
    let role = (0..18).find(|i| in_use(now).hex(*i).len() == 8);
    let role = role.expect("a role that is seen through");
    let seen = in_use(now).hex(role)[6..].to_owned();
    c.looks_action(Knob::Chip(role));
    key(&mut c, Key::Down);
    let changed = in_use(&c.appearance.current).hex(role);
    assert!(changed.len() == 8 && changed.ends_with(&seen));
}
#[test]
fn without_the_own_palette_the_one_it_came_from_is_back() {
    for (in_use, preset) in [(true, 3), (false, 4)] {
        let mut c = board(in_use);
        c.looks_action(Knob::Discard);
        assert!(c.appearance.current.custom.is_some());
        c.event(TAB, 0);
        key(&mut c, Key::Enter);
        let now = &c.appearance.current;
        assert!(now.custom.is_none() && !now.own);
        assert_eq!(now.preset, preset);
    }
}
#[test]
fn a_style_sheet_is_taken_whole_or_refused_with_a_reason() {
    let mut c = board(false);
    let before = c.appearance.current.clone();
    c.looks_action(Knob::Css);
    let save = |c: &mut ChatScene| {
        for _ in 0..3 {
            c.event(TAB, 0);
        }
        key(c, Key::Enter);
    };
    let write = |c: &mut ChatScene, sheet: &str| {
        c.settings_focus(0);
        key(c, Key::SelectAll);
        text(c, sheet);
        save(c);
    };
    write(&mut c, ":root {\r\n  --nope: #fff;\r\n}");
    assert_eq!(c.appearance.current, before);
    let tree = Snapshot::new(1., None, Some(&c));
    assert_eq!(tree.items[0].node.role(), Role::Dialog);
    let said = |i: &crate::accessibility::Item| {
        let label = i.node.label().or(i.node.value());
        label.is_some_and(|text| text.contains("--nope"))
    };
    assert!(tree.items.iter().any(said));
    write(&mut c, ":root { --palette-accent: #abcdef; }");
    assert!(c.appearance.looks.css.is_none() && c.appearance.open);
    let own = c.appearance.current.selected().unwrap();
    assert_eq!((own.accent, own.name.as_str()), (0xabcdef, "Laguna"));
}
#[test]
fn a_slider_follows_the_pointer_until_it_is_let_go() {
    let mut c = scene(1280, 800);
    with_picture(&mut c);
    focus(&mut c, Knob::Shade);
    let track = c.look_item(Knob::Shade).unwrap().rect;
    let y = track.y + track.height as i32 / 2;
    press(&mut c, (track.x + 1, y));
    assert_eq!(c.look_value(Knob::Shade), 0);
    c.event(Event::Move(track.x + 900, y + 200), 0);
    assert_eq!(c.look_value(Knob::Shade), 100);
    assert!(c.recoloured() && !c.recoloured());
    c.event(Event::Up, 0);
    c.event(Event::Move(track.x, y), 0);
    assert_eq!(c.look_value(Knob::Shade), 100);
    key(&mut c, Key::Left);
    assert_eq!(c.look_value(Knob::Shade), 95);
}
#[test]
fn the_file_takes_the_picture_along_unless_it_is_left_out() {
    let mut c = scene(1280, 800);
    with_picture(&mut c);
    c.looks_action(Knob::Save);
    let name = "Midnight.stellarr-theme.json".to_owned();
    assert_eq!(c.take_action(), Some(Action::ExportTheme(name)));
    let path = std::env::temp_dir().join(stellarr_client::new_message_id());
    c.save_theme(path.clone());
    let request = c.take_action();
    assert!(
        matches!(&request, Some(Action::Chat(_, Op::Admin(Request::ThemeFile(_, from, to))))
            if from == "/assets/1" && *to == path)
    );
    // The picture could not be read, and the row says so.
    c.chat_result(0, ResultView::Admin(Panel::ThemeFile(false)));
    assert!(
        c.appearance
            .looks
            .file_note
            .is_some_and(|(_, failed)| failed)
    );
    c.looks_action(Knob::Picture);
    c.looks_action(Knob::Save);
    c.take_action();
    c.save_theme(path.clone());
    assert!(c.take_action().is_none() && c.appearance.looks.file_note.is_none());
    assert_eq!(Imported::load(&path).unwrap().custom.name, "Midnight");
    std::fs::remove_file(path).unwrap();
}
#[test]
fn a_file_read_after_the_sheet_closed_changes_nothing() {
    let mut c = scene(1280, 800);
    let (tx, rx) = mpsc::channel();
    c.load_theme("/nowhere".into(), move || _ = tx.send(()));
    c.close_settings();
    // The answer has nobody to go to, so nobody is woken either.
    _ = rx.recv_timeout(std::time::Duration::from_secs(5));
    assert!(!c.receive_theme_file());
    assert!(c.appearance.looks.file_note.is_none());
}
/// Chrome's columns, 124.33 px each, and its joined pill, which ends with the
/// row and gives each choice the width of its words.
#[test]
fn tiles_and_choices_begin_on_the_browsers_pixels() {
    let c = scene(1280, 800);
    let across = |knob| {
        let r = c.look_item(knob).unwrap().rect;
        (r.x, r.x + r.width as i32)
    };
    let first = across(Knob::Tile(0)).0;
    let tiles = [1, 2, 3, 4, 5].map(|i| across(Knob::Tile(i)).0 - first);
    assert_eq!(tiles, [124, 249, 373, 497, 622]);
    let end = across(Knob::Scheme(1)).1;
    let choices = [2, 0, 1].map(|i| end - across(Knob::Scheme(i)).0);
    assert_eq!(choices, [275, 167, 79]);
}
#[test]
fn a_finger_gets_larger_dots_pills_and_buttons() {
    let mut c = board(true);
    with_picture(&mut c);
    let tall = |c: &ChatScene, knob| c.look_item(knob).unwrap().rect.height;
    let sizes = |c: &ChatScene| {
        for knob in [Knob::Css, Knob::Load, Knob::Remove, Knob::Reset] {
            assert_eq!(tall(c, knob), tall(c, Knob::Bring));
        }
        let knobs = [Knob::Bring, Knob::Discard, Knob::Scheme(0), Knob::Shade];
        let dots = [Knob::Accent(1), Knob::Any, Knob::Name];
        (knobs.map(|k| tall(c, k)), dots.map(|k| tall(c, k)))
    };
    assert_eq!(sizes(&c), ([32, 32, 26, 20], [26, 26, 46]));
    c.pointer_coarse(true);
    assert_eq!(sizes(&c), ([44; 4], [36, 36, 50]));
}
#[test]
fn every_control_has_room_of_its_own() {
    let widths = [320, 390, 767, 768, 800, 1024, 1101, 1280];
    for (w, touch) in widths.into_iter().flat_map(|w| [(w, false), (w, true)]) {
        let mut c = board(true);
        with_picture(&mut c);
        c.pointer_coarse(touch);
        c.resize(w, 800);
        for hidden in [false, true] {
            if hidden {
                c.appearance.current.wallpaper = None;
            }
            let l = c.settings_layout();
            let looks: Vec<_> = (l.items.iter())
                .filter(|i| matches!(i.target, Target::Looks(_)))
                .collect();
            let (left, right) = (l.body.x, l.body.x + l.body.width as i32);
            for (n, a) in looks.iter().enumerate() {
                let end = a.rect.x + a.rect.width as i32;
                assert!(a.rect.width > 0, "{w}: {:?}", a.target);
                assert!(a.rect.x >= left && end <= right, "{w}: {:?}", a.target);
                for b in &looks[n + 1..] {
                    let shared = a.rect.intersection(b.rect);
                    assert_eq!(shared, None, "{w}: {:?} {:?}", a.target, b.target);
                }
            }
        }
    }
}
/// `.stageWithWallpaper`: the servers' part lets a white wallpaper through
/// whole, the list and the room 40 % of it, and none of it leaves the round
/// corners.
#[test]
fn the_miniature_shows_the_wallpaper_inside_its_corners() {
    use stellarr_client::images::{Wall, Wallpaper};
    let mut c = scene(1280, 800);
    with_picture(&mut c);
    let look = c.appearance.current.wallpaper.as_mut().unwrap();
    (look.shade, look.blur) = (0, 12);
    let white = Wallpaper::new(4, 4, vec![255; 64]);
    c.set_wallpaper(Wall::Here(white.unwrap()));
    let colors = c.appearance.colors;
    let tones = Tones::of(&c.appearance.current, false);
    let dress = Dress {
        tones: &tones,
        wall: true,
        rest: 0,
    };
    let r = Rect::new(10, 10, 640, 268);
    let mut s = Surface::new(660, 288);
    s.with_palette(colors, |s| {
        s.clear(PANEL);
        c.paint_miniature(s, r, &dress);
    });
    let at = |x: i32, y: i32| {
        let i = ((r.y + y) * 660 + r.x + x) as usize * 4;
        [0, 1, 2].map(|k| i32::from(s.pixels()[i + k]))
    };
    let of = |role: usize, share: f32| {
        let c = colors[role];
        [c.r, c.g, c.b].map(|v| (f32::from(v) * share + 255. * (1. - share)).round() as i32)
    };
    let foot = r.height as i32 - 6;
    for (x, y, want) in [
        (8, foot, of(1, 0.)),
        (70, foot, of(1, 0.6)),
        (242, foot, of(0, 0.6)),
        (1, 1, of(1, 1.)),
        (r.width as i32 - 2, r.height as i32 - 2, of(1, 1.)),
    ] {
        let is = at(x, y);
        let near = (0..3).all(|k| (is[k] - want[k]).abs() <= 2);
        assert!(near, "{x}, {y}: {is:?} is not {want:?}");
    }
}
