use super::*;

const ADA: &str = "/assets/ada";

fn plain(side: u32, colour: [u8; 4]) -> Vec<u8> {
    colour.repeat((side * side) as usize)
}
/// Somebody with a picture, all red at the lists' size.
fn scene() -> ChatScene {
    let mut c = ChatScene::connected(400, 300, "Klub".into(), "Ja".into(), vec!["a".into()]);
    c.avatar_url("ada".into(), ADA.into());
    c.image(ADA.into(), 64, 64, plain(64, [255, 0, 0, 255]));
    c
}
/// Ada's face at `side` on a display of `scale`: the colour in its middle.
fn drawn(c: &ChatScene, side: u32, scale: f32) -> [u8; 3] {
    let mut s = Surface::scaled(side, side, scale);
    c.paint_face(&mut s, "ada", Rect::new(0, 0, side, side));
    let (w, h) = (s.device_width() as usize, s.device_height() as usize);
    let i = 4 * (h / 2 * w + w / 2);
    s.pixels()[i..i + 3].try_into().unwrap()
}

const RED: [u8; 3] = [255, 0, 0];
const GREEN: [u8; 3] = [0, 255, 0];
const BLUE: [u8; 3] = [0, 0, 255];

#[test]
fn a_face_is_asked_for_at_the_size_this_display_needs() {
    let mut c = scene();
    let (asks, mut asked) = Asks::new();
    c.face_asks(asks);
    // The lists' file covers these.
    assert_eq!((drawn(&c, 40, 1.), drawn(&c, 32, 2.)), (RED, RED));
    assert!(asked.try_recv().is_err());
    // Not these: the small one stands in, and each size is asked for once.
    for _ in 0..3 {
        assert_eq!(drawn(&c, 40, 2.), RED);
    }
    assert_eq!(asked.try_recv().unwrap(), (ADA.into(), 128));
    assert!(asked.try_recv().is_err());
    c.face_came(ADA.into(), 128, plain(128, [0, 255, 0, 255]));
    assert_eq!((drawn(&c, 40, 2.), drawn(&c, 40, 1.)), (GREEN, RED));
    // A call's face is larger still.
    assert_eq!(drawn(&c, 128, 2.), GREEN);
    assert_eq!(asked.try_recv().unwrap(), (ADA.into(), 256));
    c.face_came(ADA.into(), 256, plain(256, [0, 0, 255, 255]));
    assert_eq!((drawn(&c, 128, 2.), drawn(&c, 40, 2.)), (BLUE, BLUE));
    // A late smaller one does not take its place, nor does a broken one.
    c.face_came(ADA.into(), 128, plain(128, [0, 255, 0, 255]));
    c.face_came(ADA.into(), 256, vec![0; 7]);
    assert_eq!(drawn(&c, 128, 2.), BLUE);
    assert!(asked.try_recv().is_err());
}

#[test]
fn a_new_connection_asks_again_for_what_never_came() {
    let mut c = scene();
    let (asks, mut asked) = Asks::new();
    c.face_asks(asks);
    drawn(&c, 80, 1.);
    assert!(asked.try_recv().is_ok());
    let (asks, mut asked) = Asks::new();
    c.face_asks(asks);
    drawn(&c, 80, 1.);
    assert!(asked.try_recv().is_ok());
    // What came stays, and is not asked for again.
    c.face_came(ADA.into(), 128, plain(128, [0, 255, 0, 255]));
    let (asks, mut asked) = Asks::new();
    c.face_asks(asks);
    assert_eq!(drawn(&c, 80, 1.), GREEN);
    assert!(asked.try_recv().is_err());
}

#[test]
fn a_large_mascot_is_drawn_from_its_own_file() {
    let c = ChatScene::connected(400, 300, "Klub".into(), "Ja".into(), vec!["a".into()]);
    let index = stellarr_ui::icons::avatar_index("ada");
    let ground = Color::rgb(120, 80, 200);
    let mut s = Surface::new(128, 128);
    s.clear(ground);
    c.paint_face(&mut s, "ada", Rect::new(0, 0, 128, 128));
    let mut baked = Surface::new(128, 128);
    baked.clear(ground);
    stellarr_ui::icons::avatar(&mut baked, index, 0, 0, 128);
    // The same mascot in the same place, with three times the steepness
    // from pixel to pixel that the baked one has when drawn as large.
    let steep = |s: &Surface| {
        let p = s.pixels();
        let step = |i: usize| u64::from(p[i].abs_diff(p[i + 4])).pow(2);
        (0..128 * 127 * 4).map(step).sum::<u64>()
    };
    assert!(steep(&s) > 2 * steep(&baked));
    let pairs = s.pixels().iter().zip(baked.pixels());
    let apart: u64 = pairs.map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
    let apart = apart / (128 * 128 * 4);
    assert!(
        apart < 7,
        "another mascot is 7 to 25 away, this one {apart}"
    );
    // One at the lists' size keeps no file.
    let held = |c: &ChatScene| c.images.faces.0.borrow().large.len();
    assert_eq!(held(&c), 1);
    c.paint_face(&mut s, "bo", Rect::new(0, 0, 40, 40));
    assert_eq!(held(&c), 1);
}

#[test]
fn large_faces_stay_within_the_budget_and_go_the_longest_unseen_first() {
    let mut c = scene();
    let (asks, mut asked) = Asks::new();
    c.face_asks(asks);
    let large = |c: &ChatScene| c.images.faces.0.borrow().large.len();
    let fits = (BUDGET - 64 * 64 * 4) / (256 * 256 * 4);
    let paint = |c: &ChatScene, i: usize| {
        let mut s = Surface::new(200, 200);
        assert!(c.paint_square(
            &mut s,
            &format!("/assets/p{i}"),
            Rect::new(0, 0, 200, 200),
            0
        ));
    };
    // One a frame, more than fit.
    for i in 0..fits + 10 {
        c.face_came(format!("/assets/p{i}"), 256, plain(256, [9, 9, 9, 255]));
        paint(&c, i);
        c.tick_faces();
        assert!(large(&c) <= fits.min(i + 1));
    }
    assert_eq!(large(&c), fits);
    paint(&c, 10);
    c.tick_faces();
    // The first ones went; one is asked for once it is drawn again.
    assert!(asked.try_recv().is_err());
    let mut s = Surface::new(200, 200);
    assert!(!c.paint_square(&mut s, "/assets/p3", Rect::new(0, 0, 200, 200), 0));
    assert_eq!(asked.try_recv().unwrap(), ("/assets/p3".into(), 256));
    // Pictures of messages fill the cache: the faces in view stay, also
    // over looks that draw nothing, and the others make room.
    for i in 0..40 {
        c.image(
            format!("/assets/m{i}"),
            512,
            512,
            plain(512, [1, 1, 1, 255]),
        );
    }
    paint(&c, 11);
    paint(&c, 12);
    for _ in 0..3 {
        c.tick_faces();
    }
    let mut left: Vec<_> = c.images.faces.0.borrow().large.keys().cloned().collect();
    left.sort();
    assert_eq!(left, ["/assets/p11", "/assets/p12"]);
}

#[test]
fn a_wide_picture_is_cut_to_its_middle() {
    let mut c = scene();
    // Three stripes; a square from the middle shows the second alone.
    let row: Vec<u8> = (0..384)
        .flat_map(|x| match x {
            0..64 => [255, 0, 0, 255],
            64..320 => [0, 255, 0, 255],
            _ => [0, 0, 255, 255],
        })
        .collect();
    c.image("/assets/wide".into(), 384, 256, row.repeat(256));
    let mut s = Surface::new(46, 46);
    assert!(c.draw_server_icon(&mut s, "/assets/wide", Rect::new(0, 0, 46, 46)));
    let corner = &s.pixels()[..4];
    assert_eq!(corner[3], 0, "cut round");
    for p in s.pixels().chunks(4).filter(|p| p[3] == 255) {
        assert_eq!(p[..3], GREEN);
    }
}

#[test]
fn a_long_member_list_asks_for_nothing_larger_on_a_sharp_display() {
    let mut c = ChatScene::connected(1440, 900, "Klub".into(), "Ja".into(), vec!["a".into()]);
    let members: Vec<_> = (0..400)
        .map(|i| stellarr_client::Member {
            id: format!("m{i}"),
            display_name: format!("Osoba {i:03}"),
            presence: "online".into(),
            ..Default::default()
        })
        .collect();
    for m in &members {
        let path = format!("/assets/{}", m.id);
        c.avatar_url(m.id.clone(), path.clone());
        c.image(path, 64, 64, plain(64, [0, 255, 0, 255]));
    }
    c.roster_members(&members);
    let (asks, mut asked) = Asks::new();
    c.face_asks(asks);
    for scale in [1., 1.5, 2.] {
        let mut s = Surface::scaled(1440, 900, scale);
        c.draw(&mut s);
        let faces = s.pixels().chunks(4).filter(|p| p[..3] == GREEN).count() as f32;
        assert!(faces > 10. * 700. * scale * scale, "{scale}: {faces}");
        assert!(asked.try_recv().is_err(), "{scale}");
    }
}

#[test]
#[ignore = "measures what the faces of a full member list keep"]
fn member_faces_cost() {
    const ROWS: u32 = 8192 + 2048;
    let members: Vec<_> = (0..500)
        .map(|i| stellarr_client::Member {
            id: format!("m{i}"),
            display_name: format!("Osoba {i:03}"),
            presence: "online".into(),
            ..Default::default()
        })
        .collect();
    for scale in [1., 1.5, 2.] {
        let mut c = ChatScene::connected(1280, 800, "Klub".into(), "Ja".into(), vec!["a".into()]);
        for (i, m) in members.iter().enumerate() {
            let path = format!("/assets/{}", m.id);
            c.avatar_url(m.id.clone(), path.clone());
            c.image(path, 64, 64, plain(64, [i as u8, 90, 200, 255]));
        }
        c.roster_members(&members);
        let mut s = Surface::scaled_recorder(1280, 800, scale, ROWS);
        let (mut times, mut copied, mut rows) = (vec![], 0, 0);
        let mut frame = |c: &ChatScene, s: &mut Surface| {
            s.reset();
            let t = std::time::Instant::now();
            c.draw(s);
            let took = t.elapsed();
            let bytes = s.sprites().len() + s.kept_rows().1.len() * 2048 * 4;
            rows = rows.max(s.kept().1);
            (took, bytes)
        };
        let first = frame(&c, &mut s);
        let rest = frame(&c, &mut s);
        // Down the whole list and back, three rows a frame.
        let end = c.roster_limit();
        for y in (0..end).chain((0..end).rev()).step_by(132) {
            c.shell.roster_y = y;
            let (took, bytes) = frame(&c, &mut s);
            times.push(took);
            copied += bytes;
        }
        times.sort();
        let mut cached: usize = c.images.entries.iter().map(|e| e.3.len()).sum();
        let faces = c.images.faces.0.borrow();
        cached += faces.large.values().map(|l| l.rgba.len()).sum::<usize>();
        println!(
            "{scale}x: {} KiB of pictures cached, {} KiB kept on the GPU; first frame {:?} and \
             {} KiB, at rest {:?} and {} KiB, scrolling p50 {:?} p95 {:?} and {} KiB a frame",
            cached / 1024,
            rows as usize * 2048 * 4 / 1024,
            first.0,
            first.1 / 1024,
            rest.0,
            rest.1 / 1024,
            times[times.len() / 2],
            times[times.len() * 95 / 100],
            copied / times.len() / 1024,
        );
    }
}
