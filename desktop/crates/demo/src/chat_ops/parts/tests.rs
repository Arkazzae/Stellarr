use super::*;
use crate::accessibility::Snapshot;
use accesskit::Role;
use clips::tests::{click, post, scene, upload};
use stellarr_client::images::{Frame, Picture, Wants, film};

fn picture(id: &str, w: i64, h: i64) -> Attachment {
    Attachment {
        width: Some(w),
        height: Some(h),
        ..upload(id, "image/png", false)
    }
}
fn style(narrow: bool) -> Type {
    Type {
        narrow,
        ..Type::default()
    }
}
fn file(w: u32, h: u32) -> Picture {
    Picture {
        frames: vec![Frame {
            width: w,
            height: h,
            rgba: vec![200; (4 * w * h) as usize],
            delay_ms: 0,
        }],
        ..Default::default()
    }
}
fn places(c: &ChatScene, i: usize) -> Vec<Rect> {
    c.placed_files(i).map(|(_, r)| r).collect()
}

#[test]
fn a_picture_on_its_own_keeps_its_shape_inside_400_by_300() {
    // The web's boxes, hairline included: wide, tall, small, in a phone's
    // column, not measured yet.
    let shape = |w, h| Shape::Known(w, h);
    let drawn = |shape, column| {
        let (w, h) = lone(shape, "", column, Type::default());
        (w, h.round() as u32)
    };
    assert_eq!(drawn(shape(1600, 900), 700), (400, 226));
    assert_eq!(drawn(shape(900, 1600), 700), (170, 300));
    assert_eq!(drawn(shape(40, 30), 700), (42, 32));
    assert_eq!(drawn(shape(1600, 900), 268), (268, 152));
    assert_eq!(drawn(Shape::Unknown, 700), (0, 0));
}

#[test]
fn pictures_in_a_row_share_a_grid_of_squares() {
    for (narrow, column, sides) in [(false, 700, [136, 142, 284]), (true, 300, [147, 153, 0])] {
        let mut c = scene(1280, 800);
        let four = (0..4).map(|n| picture(&format!("p{n}"), 640, 480));
        post(&mut c, vec![four.collect()]);
        let row = &c.room().messages[0];
        let style = style(narrow);
        let parts: Vec<_> = row.parts(column, style).collect();
        assert_eq!(parts.len(), 1);
        let tiles: Vec<_> = parts[0].tiles(style).map(|(_, r)| r).collect();
        let [side, second, third] = sides;
        assert!(tiles.iter().all(|r| (r.width, r.height) == (side, side)));
        let xs: Vec<_> = tiles.iter().map(|r| r.x as u32).collect();
        let next_row = tiles[0].y + second as i32;
        if narrow {
            assert_eq!(xs, [0, second, 0, second]);
            assert_eq!(tiles[2].y, next_row);
        } else {
            assert_eq!(xs, [0, second, third, 0]);
            assert_eq!(tiles[3].y, next_row);
        }
        let last = tiles[3].y as u32 + side;
        assert_eq!(row.files_height(column, style), last);
    }
}

#[test]
fn files_lie_in_the_order_sent_over_the_poll() {
    let mut c = scene(1280, 800);
    post(
        &mut c,
        vec![vec![
            picture("a", 640, 480),
            picture("b", 640, 480),
            upload("plan", "application/pdf", false),
            picture("c", 640, 480),
            upload("d", "audio/ogg", true),
        ]],
    );
    let (column, style) = (c.geometry.column(), c.appearance.style);
    let row = &c.room().messages[0];
    let parts: Vec<_> = row.parts(column, style).collect();
    let runs: Vec<_> = parts.iter().map(|p| (p.first, p.count)).collect();
    assert_eq!(runs, [(0, 2), (2, 1), (3, 1), (4, 1)]);
    let mut foot = 0;
    for p in &parts {
        assert_eq!(p.rect.y, foot + 6);
        foot = p.rect.y + p.rect.height as i32;
    }
    assert_eq!(row.files_height(column, style), foot as u32);
}

#[test]
fn a_picture_begins_on_the_pixel_next_to_where_it_is_laid() {
    // Chrome lays a 1600 by 900 one 225.875 px tall. One from 485.578 it
    // paints on the 226 pixels from 486 on, though it ends at 711.453.
    let part = Part {
        first: 0,
        count: 1,
        rect: Rect::new(0, 6, 400, 226),
        top: 64 * 6,
        rest: -8,
    };
    let corner = 64 * 479 + 37;
    let placed = part.placed(100, |down| crate::appearance::rows::snap(corner + down));
    assert_eq!(placed.rect, Rect::new(100, 486, 400, 226));
    // A room's first lies .1875 px past a whole one, under the day, and each
    // of the next .125 px less far than the one before it. The sixth, at
    // .5625, is the first to end a pixel past where its message does.
    let mut c = scene(1280, 800);
    let six = (0..6).map(|n| vec![picture(&format!("p{n}"), 1600, 900)]);
    post(&mut c, six.collect());
    let front = c.front();
    let past = (0..6).map(|i| {
        let r = places(&c, i)[0];
        assert_eq!(r.height, 226);
        r.y + 226 + front.style.pad as i32 - front.row_end(i)
    });
    assert_eq!(past.collect::<Vec<_>>(), [0, 0, 0, 0, 0, 1]);
}

#[test]
fn a_press_opens_the_pictures_of_its_own_gallery_alone() {
    let mut c = scene(1280, 800);
    post(
        &mut c,
        vec![vec![
            picture("a", 640, 480),
            picture("b", 640, 480),
            upload("plan", "application/pdf", false),
            picture("c", 640, 480),
        ]],
    );
    let r = places(&c, 0);
    click(&mut c, r[1]);
    assert!(
        matches!(c.take_action(), Some(Action::Photo(p)) if p.source == "/assets/b" && p.want == Default::default())
    );
    let open = c.images.gallery.as_ref().unwrap();
    assert!(open.shows("/assets/a") && !open.shows("/assets/c"));
}

#[test]
fn a_file_is_saved_from_its_button_without_a_dialog() {
    let mut c = scene(1280, 800);
    post(&mut c, vec![vec![upload("plan", "application/pdf", false)]]);
    let card = places(&c, 0)[0];
    // The card beside the button takes no press.
    click(&mut c, Rect::new(card.x, card.y, 60, card.height));
    assert!(c.take_action().is_none() && !c.tools.is_open());
    let button = c.file_buttons(0)[0];
    let read = |c: &ChatScene, name: String| {
        let tree = Snapshot::new(1., None, Some(c));
        tree.items.iter().any(|i| i.node.label() == Some(&*name))
    };
    assert!(read(&c, clips::download_label("plan.bin")));
    click(&mut c, button.1);
    assert!(
        matches!(c.take_action(), Some(Action::Chat(0, Op::Download(m, f))) if m == "m0" && f == "plan")
    );
    assert!(!c.tools.is_open());
    // The keyboard reaches it, and a reader hears what it does.
    let mut at = None;
    let reached = (0..40).any(|_| {
        at = c.next(at, true);
        at == Some(button.0)
    });
    assert!(reached);
    let stops = crate::chat_ops::saves::stop_words();
    assert!(read(&c, format!("{stops}: plan.bin")));
}

#[test]
fn a_picture_nobody_measured_gets_its_room_and_the_view_stays() {
    let mut c = scene(1280, 700);
    let bare = |n: usize| vec![upload(&format!("p{n}"), "image/png", false)];
    let mut files = vec![vec![]; 100];
    files[30] = bare(30);
    files[99] = bare(99);
    post(&mut c, files);
    let (wants, _kept) = Wants::new();
    c.picture_wants(wants.clone());
    c.tick(1);
    assert_eq!(wants.list(), ["/assets/p99"]);
    // Up to where row 30 lies just over the view.
    while c.room().timeline.visible().start > 31 {
        c.scroll_by(-40);
    }
    c.tick(2);
    assert_eq!(wants.list(), ["/assets/p30"]);
    let first = c.room().timeline.visible().start;
    let (y, height) = (c.row_y(first), c.room().timeline.height(30));
    c.still("/assets/p30".into(), Some(file(320, 200)));
    c.tick(3);
    assert_eq!(c.room().timeline.height(30), height + 202);
    assert_eq!(c.row_y(first), y);
    assert!(wants.list().is_empty());
    // One that cannot be read shows its name instead, on one line.
    c.scroll_by(i64::MAX);
    let height = c.room().timeline.height(99);
    c.still("/assets/p99".into(), None);
    c.tick(4);
    assert_eq!(c.room().timeline.height(99), height + 26);
}

#[test]
fn films_run_only_where_somebody_looks_and_twelve_at_most() {
    let mut c = scene(1280, 1600);
    let ten = |m: usize| (0..10).map(move |n| picture(&format!("p{m}{n}"), 136, 136));
    let mut files = vec![vec![]; 300];
    files[0] = ten(0).collect();
    files[1] = ten(1).collect();
    post(&mut c, files);
    for f in ten(0).chain(ten(1)) {
        let film = Some(film::fixture());
        let moving = Picture {
            film,
            ..file(136, 136)
        };
        c.still(format!("/assets/{}", f.id), Some(moving));
    }
    let running = |c: &mut ChatScene, now: u64| {
        c.tick(now);
        c.images.stills.films_running()
    };
    assert_eq!(running(&mut c, 1), 0);
    c.scroll_by(-1_000_000);
    assert!(c.room().timeline.visible().contains(&1));
    assert_eq!(running(&mut c, 2), 12);
    // Away from the window at once: it may not draw again before it is back.
    c.gif_visibility(false);
    assert_eq!(c.images.stills.films_running(), 0);
    assert_eq!(running(&mut c, 3), 0);
    c.gif_visibility(true);
    assert_eq!(running(&mut c, 4), 12);
    c.set_system_motion(true);
    assert_eq!(running(&mut c, 5), 0);
    c.set_system_motion(false);
    assert_eq!(running(&mut c, 6), 12);
    // Just over the view, where a picture is kept but not seen.
    while c.room().timeline.visible().start < 2 {
        c.scroll_by(40);
    }
    assert_eq!(running(&mut c, 7), 0);
    c.scroll_by(-1_000_000);
    assert_eq!(running(&mut c, 8), 12);
    c.open_appearance();
    assert_eq!(running(&mut c, 9), 0);
}

#[test]
fn a_reader_hears_a_picture_by_its_name() {
    let mut c = scene(1280, 800);
    post(&mut c, vec![vec![picture("a", 640, 480)]]);
    let tree = Snapshot::new(1., None, Some(&c));
    assert!(
        tree.items
            .iter()
            .any(|i| i.node.role() == Role::Image && i.node.label() == Some("a.bin"))
    );
}
