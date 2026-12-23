use super::*;
use stellarr_client::images::{Frame, Wall, Wallpaper};
use stellarr_ui::motion::{Pose, Reduce};
fn frame(phase: u32) -> Frame {
    let width = 640;
    let height = 360;
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let dx = x as i32 - 447 - (phase * 3) as i32;
            let dy = y as i32 - 144;
            let ridge = |offset: f32| {
                (20. * (x as f32 / 64. + offset).sin() + 15. * (x as f32 / 38. - offset).cos())
                    as i32
            };
            let color = if y as i32 > 250 + ridge(0.7) {
                [28, 32, 63]
            } else if y as i32 > 213 + ridge(2.4) {
                [72, 61, 104]
            } else if y as i32 > 169 + ridge(3.2) {
                [146, 92, 139]
            } else if dx * dx + dy * dy < 2401 {
                [255, 234, 184]
            } else {
                [
                    (79 + y * 3 / 4).min(255) as u8,
                    (58 + y / 3) as u8,
                    (168 - y / 9) as u8,
                ]
            };
            rgba.extend(color);
            rgba.push(255);
        }
    }
    Frame {
        width,
        height,
        rgba,
        delay_ms: 100,
    }
}
fn viewer(w: u32, h: u32) -> ChatScene {
    let mut scene = ChatScene::new(w, h, 12);
    scene.gallery(
        vec![
            ("/assets/a".into(), "Wieczór w górach.gif".into()),
            ("/assets/b".into(), "Dolina.png".into()),
        ],
        "/assets/a",
    );
    assert!(matches!(scene.take_action(),Some(Action::Photo(photo)) if photo.want == Want::Show));
    scene.photo_result(
        "/assets/a",
        PhotoResult::Loaded(
            Picture {
                frames: vec![frame(0), frame(1)],
                whole: (640, 360),
                ..Default::default()
            },
            [1; 32],
        ),
    );
    scene
}
fn wall() -> Wall {
    let picture = frame(0);
    Wall::Here(Wallpaper::new(picture.width, picture.height, picture.rgba).unwrap())
}
#[test]
fn wallpaper_stays_fixed_while_scrolling_and_can_be_removed() {
    let mut scene = ChatScene::new(440, 360, 100);
    let mut out = Surface::new(440, 360);
    scene.set_wallpaper(wall());
    scene.wallpaper_shaded(80);
    scene.draw(&mut out);
    scene.scroll_and_draw(&mut out, -50);
    let mut reference = Surface::new(440, 360);
    scene.draw(&mut reference);
    assert!(reference.pixels() == out.pixels());
    scene.set_wallpaper(Wall::None);
    scene.draw(&mut reference);
    assert!(reference.pixels() != out.pixels());
}
#[test]
fn removed_attachment_revokes_the_preview() {
    let mut scene = viewer(390, 640);
    scene.images.gallery.as_mut().unwrap().channel = true;
    scene.retain_gallery();
    assert!(!scene.gallery_open());
}
/// Which picture is on show, its present frame included.
fn shown(scene: &ChatScene) -> Option<u64> {
    scene.viewed().map(|(picture, _)| picture.id)
}
fn press(scene: &mut ChatScene, from: (i32, i32), to: (i32, i32)) {
    scene.event(Event::Move(from.0, from.1), 0);
    scene.event(Event::Down, 0);
    scene.event(Event::Move(to.0, to.1), 0);
    scene.event(Event::Up, 0);
}
#[test]
fn viewer_plays_pauses_moves_and_steps() {
    let mut scene = viewer(320, 300);
    // It plays at once, also behind another window, until it is paused.
    let first = shown(&scene);
    scene.tick(50);
    scene.event(Event::Blur, 60);
    assert_eq!(scene.next_frame(), Some(150));
    scene.tick(149);
    assert_eq!(shown(&scene), first);
    scene.tick(150);
    assert_ne!(shown(&scene), first);
    scene.event(Event::Key(Key::Enter), 160);
    scene.tick(400);
    assert!(scene.next_frame().is_none() && shown(&scene) != first);
    scene.event(Event::Text(" ".into()), 400);
    scene.tick(400);
    assert_eq!(scene.next_frame(), Some(500));
    scene.set_reduced_motion(true);
    scene.tick(600);
    assert!(scene.next_frame().is_none() && shown(&scene) == first);
    let pan = |scene: &ChatScene| scene.images.gallery.as_ref().unwrap().pan;
    press(&mut scene, (150, 160), (176, 157));
    assert_eq!(pan(&scene), (0, 0), "nothing to move to at rest");
    scene.event(Event::Key(Key::Up), 200);
    press(&mut scene, (150, 160), (176, 157));
    assert_eq!(pan(&scene), (26, 0));
    scene.event(Event::Key(Key::Home), 201);
    assert_eq!(pan(&scene), (0, 0));
    scene.event(Event::Key(Key::Right), 202);
    assert!(matches!(scene.take_action(),Some(Action::Photo(photo)) if photo.source=="/assets/b"));
    let late = Picture {
        frames: vec![frame(0)],
        ..Default::default()
    };
    scene.photo_result("/assets/a", PhotoResult::Loaded(late, [1; 32]));
    assert!(shown(&scene).is_none());
    scene.event(Event::Key(Key::Escape), 203);
    assert!(!scene.gallery_open());
}
#[test]
fn a_picture_keeps_its_own_size_and_fits_whole() {
    let g = Gallery::open(vec![("/assets/a".into(), "a".into())], 0);
    let screen = crate::controls::Screen::of(768, 700);
    let wide = places(screen, true);
    let narrow = places(crate::controls::Screen::of(767, 700), true);
    assert_eq!(wide.room, Rect::new(16, 56, 736, 620));
    assert_eq!(narrow.room, Rect::new(8, 56, 751, 628));
    assert_eq!(wide.around.unwrap().1, Rect::new(708, 356, 44, 44));
    assert_eq!(narrow.around.unwrap().1, Rect::new(719, 356, 44, 44));
    // The bar's two stay 12 px apart and 16 from the side.
    let touch = places(
        crate::controls::Screen {
            touch: true,
            ..screen
        },
        true,
    );
    for (at, save, close) in [
        (
            &wide,
            Rect::new(676, 12, 32, 32),
            Rect::new(720, 12, 32, 32),
        ),
        (&touch, Rect::new(652, 6, 44, 44), Rect::new(708, 6, 44, 44)),
    ] {
        assert_eq!((at.save, at.close), (save, close));
    }
    // A small one is not made larger; a large one is shown whole.
    assert_eq!(g.place(wide.room, (40, 20)), Rect::new(364, 356, 40, 20));
    assert_eq!(g.place(wide.room, (4000, 3001)).width, 736);
    for whole in [(4000, 3001), (301, 2999), (1919, 1081)] {
        let r = g.place(wide.room, whole);
        assert_eq!(r.intersection(wide.room), Some(r), "{whole:?}");
        // No row of it is cut to fill the rounded box.
        assert!(
            u64::from(r.height) * u64::from(whole.0) >= u64::from(r.width) * u64::from(whole.1)
        );
    }
}
#[test]
fn a_press_on_the_empty_page_closes_the_viewer() {
    let open = || viewer(1280, 800);
    let mut scene = open();
    // On the picture, from it to the page, on the bar, onto an arrow.
    for (from, to) in [
        ((640, 400), (640, 400)),
        ((640, 400), (100, 700)),
        ((300, 20), (300, 20)),
        ((100, 700), (40, 416)),
    ] {
        press(&mut scene, from, to);
        assert!(scene.gallery_open(), "{from:?} {to:?}");
    }
    press(&mut scene, (100, 700), (110, 705));
    assert!(!scene.gallery_open());
    let mut scene = open();
    press(&mut scene, (1248, 28), (1248, 28));
    assert!(!scene.gallery_open());
}
#[test]
fn a_finger_swipes_to_the_next_picture() {
    let stepped = |from: (i32, i32), to, finger| {
        let mut scene = viewer(390, 640);
        scene.pointed_by_finger(finger);
        // The picture goes along with it, the page around it does not.
        assert!(scene.grip_under(from.0, from.1) && !scene.grip_under(200, 100));
        press(&mut scene, from, to);
        match scene.take_action() {
            Some(Action::Photo(photo)) => Some(photo.source),
            _ => None,
        }
    };
    let b = Some("/assets/b".to_owned());
    assert_eq!(stepped((200, 340), (152, 330), true), b);
    // Too short, along the other axis, or with the mouse.
    assert_eq!(stepped((200, 340), (153, 330), true), None);
    assert_eq!(stepped((200, 340), (140, 280), true), None);
    assert_eq!(stepped((200, 340), (100, 340), false), None);
}
#[test]
fn a_smaller_copy_stands_in_until_the_original_is_there() {
    let picture = |whole| Picture {
        frames: vec![frame(0)],
        whole,
        ..Default::default()
    };
    let mut scene = ChatScene::new(1280, 800, 12);
    scene.still("/assets/a/preview".into(), Some(picture((800, 450))));
    let items = vec![("/assets/a".into(), "a.jpg".into())];
    scene.gallery(items, "/assets/a");
    scene.take_action();
    let size = |scene: &ChatScene| scene.viewed().map(|(_, whole)| whole);
    assert_eq!(size(&scene), Some((800, 450)));
    // It stays when the original cannot be had.
    scene.photo_result("/assets/a", PhotoResult::Failed(Want::Show));
    assert_eq!(size(&scene), Some((800, 450)));
    let original = PhotoResult::Loaded(picture((4000, 2250)), [1; 32]);
    scene.photo_result("/assets/a", original);
    assert_eq!(size(&scene), Some((4000, 2250)));
}
#[test]
fn the_menu_offers_what_the_picture_allows() {
    use menu::Item;
    let entries = |scene: &ChatScene| scene.images.gallery.as_ref().unwrap().entries();
    let mut scene = viewer(1280, 800);
    assert_eq!(
        entries(&scene),
        [Item::Copy, Item::Link, Item::Save, Item::Open]
    );
    // Raised on the page beside the picture, its second entry pressed.
    scene.event(Event::Move(100, 700), 0);
    scene.event(Event::Secondary, 0);
    press(&mut scene, (120, 610), (120, 610));
    assert_eq!(
        scene.take_action(),
        Some(Action::CopyAddress("/assets/a".into()))
    );
    // Escape closes the menu alone.
    scene.event(Event::Secondary, 0);
    scene.event(Event::Key(Key::Escape), 0);
    assert!(scene.gallery_open());
    scene.event(Event::Key(Key::Menu), 0);
    scene.event(Event::Key(Key::Up), 0);
    scene.event(Event::Key(Key::Enter), 0);
    assert_eq!(
        scene.take_action(),
        Some(Action::OpenWeb("/assets/a".into()))
    );
    // A deciphered picture has no address to give away.
    let picture = Picture {
        frames: vec![frame(0)],
        ..Default::default()
    };
    scene.private_gallery("a.png".into(), picture, None);
    assert_eq!(entries(&scene), [Item::Copy]);
    scene.event(Event::Key(Key::Menu), 0);
    scene.event(Event::Key(Key::Enter), 0);
    assert_eq!(scene.take_action(), Some(Action::CopyPicture(frame(0))));
}
#[test]
fn the_viewer_comes_in_and_then_rests() {
    let scene = viewer(390, 640);
    let mut s = Surface::recorder(390, 640);
    let mut at = |now| {
        s.reset();
        s.frame(now, Reduce::Off);
        scene.draw(&mut s);
        (scene.gallery_pose(&mut s), s.next_frame())
    };
    let (pose, next) = at(1000);
    assert!(pose.unwrap().opacity == 0. && next.is_some());
    assert_eq!(at(1140).0, Some(Pose::REST));
    // The page behind it comes in for a little longer.
    assert_eq!(at(1500).1, None);
}
#[test]
fn a_reader_steps_through_the_pictures_and_their_menu() {
    use crate::accessibility::Snapshot;
    use accesskit::Role;
    let mut scene = viewer(1280, 800);
    let press = |scene: &mut ChatScene, name: &str| {
        let tree = Snapshot::new(1., None, Some(scene));
        let item = tree.items.iter().find(|i| i.node.label() == Some(name));
        let item = item.unwrap_or_else(|| panic!("no {name}"));
        assert!(item.node.supports_action(accesskit::Action::Click));
        assert!(item.focus(None, Some(scene)));
        scene.event(Event::Key(Key::Enter), 0);
    };
    let read = |scene: &ChatScene, role: Role| -> Vec<String> {
        let tree = Snapshot::new(1., None, Some(scene));
        let items = tree.items.iter().filter(|i| i.node.role() == role);
        items
            .filter_map(|i| Some(i.node.label()?.to_owned()))
            .collect()
    };
    assert_eq!(read(&scene, Role::Dialog), ["Wieczór w górach.gif"]);
    press(&mut scene, web!("media.next"));
    assert_eq!(read(&scene, Role::Dialog), ["Dolina.png"]);
    assert_eq!(read(&scene, Role::Status), ["2 / 2"]);
    scene.take_action();
    scene.event(Event::Key(Key::Menu), 0);
    press(&mut scene, web!("media.copyImageLink"));
    let copied = Some(Action::CopyAddress("/assets/b".into()));
    assert_eq!(scene.take_action(), copied);
}
#[test]
#[ignore = "synthetic previews and recording cost, requires STELLARR_PREVIEW_DIR"]
fn preview_gallery() {
    use std::{io::Write, time::Instant};
    let root = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
    for (w, h) in [(1280, 720), (390, 844), (320, 300)] {
        let mut scene = viewer(w, h);
        for name in ["gallery", "wallpaper", "shade"] {
            if name == "wallpaper" {
                scene.event(Event::Key(Key::Escape), 0);
                scene.set_wallpaper(wall());
                scene.wallpaper_shaded(80);
            }
            if name == "shade" {
                scene.open_appearance();
                scene.wallpaper_controls_preview();
            }
            let mut s = Surface::new(w, h);
            scene.draw(&mut s);
            let mut out = std::io::BufWriter::new(
                std::fs::File::create(root.join(format!("dev-{name}-{w}.ppm"))).unwrap(),
            );
            write!(out, "P6\n{w} {h}\n255\n").unwrap();
            for px in s.pixels().as_chunks::<4>().0 {
                out.write_all(&px[..3]).unwrap()
            }
            if w == 1280 {
                let mut rec = Surface::recorder(w, h);
                let mut times = vec![];
                for i in 1..=201 {
                    let start = Instant::now();
                    rec.reset();
                    scene.tick(i * 100);
                    scene.draw(&mut rec);
                    std::hint::black_box(rec.sprites().len());
                    times.push(start.elapsed().as_micros())
                }
                times.sort_unstable();
                println!(
                    "{name}: CPU scene and texture recording median {} us, p95 {} us; {} bytes per frame",
                    times[100],
                    times[190],
                    rec.sprites().len()
                );
            }
        }
    }
}
