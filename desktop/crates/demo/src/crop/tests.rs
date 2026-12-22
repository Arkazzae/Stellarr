use super::*;
use std::time::Duration;
use stellarr_client::chat_ops::admin::Account;
use stellarr_ui::motion::Reduce;

/// A file that goes away with the test.
pub(crate) struct File(pub PathBuf);
impl File {
    pub(crate) fn new(name: &str, bytes: &[u8]) -> Self {
        let id = stellarr_client::new_message_id();
        let path = std::env::temp_dir().join(format!("{id}-{name}"));
        std::fs::write(&path, bytes).unwrap();
        Self(path)
    }
    pub(crate) fn picture(width: u32, height: u32) -> Self {
        Self::new("picture.png", &crop::sample(width, height, false))
    }
}
impl Drop for File {
    fn drop(&mut self) {
        std::fs::remove_file(&self.0).unwrap();
    }
}
/// Runs `choose` with a wake and takes in what it was called for.
pub(crate) fn read(c: &mut ChatScene, choose: impl FnOnce(&mut ChatScene, Box<Wake>)) {
    let (tx, rx) = channel();
    choose(c, Box::new(move || tx.send(()).unwrap()));
    rx.recv_timeout(Duration::from_secs(20)).unwrap();
    assert!(c.receive_crop());
    assert!(!c.receive_crop(), "taken once");
}
pub(crate) type Wake = dyn FnOnce() + Send;

fn ada() -> Account {
    Account::fixture("me", "Ada Nowak", "ada", "", "")
}
/// The account's settings with `file` chosen for the avatar.
fn chosen(w: u32, h: u32, file: &File) -> ChatScene {
    let rooms = vec!["ogólny".into()];
    let mut c = ChatScene::connected(w, h, "Klub".into(), "Ada Nowak".into(), rooms);
    c.open_user_settings();
    c.take_action();
    c.chat_result(0, ResultView::Admin(Panel::Account(ada())));
    let path = file.0.clone();
    read(&mut c, |c, wake| c.frame_avatar(path, wake));
    c
}
fn card(c: &ChatScene) -> &Card {
    c.crop_card().expect("an open card")
}
fn layout(c: &ChatScene) -> Layout {
    c.crop_layout(card(c))
}
fn part(c: &ChatScene) -> (f64, f64, f64) {
    let part = card(c).framing.unwrap().part();
    let near = |v: f64| (v * 1e6).round() / 1e6;
    (near(part.x), near(part.y), near(part.side))
}
fn middle(r: Rect) -> (i32, i32) {
    (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2)
}
fn drag(c: &mut ChatScene, from: (i32, i32), to: (i32, i32)) {
    c.event(Event::Move(from.0, from.1), 0);
    c.event(Event::Down, 0);
    c.event(Event::Move(to.0, to.1), 0);
    c.event(Event::Up, 0);
}
fn click(c: &mut ChatScene, stop: Stop) {
    let at = middle(layout(c).rect(stop));
    drag(c, at, at);
}
fn key(c: &mut ChatScene, key: Key) {
    c.event(Event::Key(key), 0);
}
/// The number and the picture of a request the card just sent.
fn sent(c: &mut ChatScene) -> (u64, Place, crop::Framed) {
    match c.take_action() {
        Some(Action::Chat(0, Op::Tagged(tag, op))) => match *op {
            Op::Admin(Request::Framed(place, picture)) => (tag, place, picture),
            op => panic!("{op:?}"),
        },
        other => panic!("{other:?}"),
    }
}
fn answer(c: &mut ChatScene, tag: u64, view: ResultView) {
    c.chat_result(0, ResultView::Tagged(tag, Box::new(view)));
}

#[test]
fn the_card_stands_where_the_web_has_it() {
    let file = File::picture(900, 600);
    // Window, card, then in the card: the picture, the slider's left end and
    // width, Cancel and Save, as measured in Chrome.
    for (window, frame, picture, zoom, cancel, save) in [
        (
            (1440, 900),
            // From 204.5, and Chrome rounds a half up.
            Rect::new(500, 205, 440, 491),
            (100, 114),
            (109, 175),
            Rect::new(25, 426, 191, 40),
            Rect::new(226, 426, 189, 40),
        ),
        (
            (700, 900),
            Rect::new(90, 426, 520, 462),
            (140, 89),
            (103, 267),
            Rect::new(19, 405, 237, 40),
            Rect::new(266, 405, 235, 40),
        ),
        (
            (390, 844),
            Rect::new(12, 289, 366, 543),
            (63, 110),
            (103, 113),
            Rect::new(19, 480, 328, 46),
            Rect::new(19, 426, 328, 46),
        ),
    ] {
        let c = chosen(window.0, window.1, &file);
        let l = layout(&c);
        let inside = |r: Rect| Rect::new(r.x - frame.x, r.y - frame.y, r.width, r.height);
        assert_eq!(l.frame, frame);
        let r = inside(l.picture);
        assert_eq!(((r.x, r.y), r.width, r.height), (picture, 240, 240));
        assert_eq!(l.corners, 120);
        let r = inside(l.zoom);
        let off = (r.x.abs_diff(zoom.0), r.width.abs_diff(zoom.1));
        assert!(off.0 <= 1 && off.1 <= 2, "{r:?} {zoom:?}");
        // 8 px down the row of 32, and just under 7.5 where it begins half a
        // pixel higher.
        let half = i32::from(window.0 == 1440);
        assert_eq!(l.zoom.y - l.centre.y, 8 - half);
        assert_eq!((inside(l.cancel), inside(l.save)), (cancel, save));
        assert_eq!(l.most, 0);
    }
}

#[test]
fn the_pointer_carries_the_picture() {
    let mut c = chosen(1440, 900, &File::picture(900, 600));
    assert_eq!(part(&c), (150., 0., 600.));
    let r = layout(&c).picture;
    let (x, y) = middle(r);
    // A tenth of the window is a tenth of the square, the other way.
    drag(&mut c, (x, y), (x + 24, y));
    assert_eq!(part(&c), (90., 0., 600.));
    drag(&mut c, (x, y), (x + 900, y + 900));
    assert_eq!(part(&c), (0., 0., 600.));
    // Past the round window there is only the card.
    drag(&mut c, (r.x + 9, r.y + 9), (r.x - 90, r.y + 9));
    assert_eq!(part(&c), (0., 0., 600.));
    // It follows out of the window and is let go there.
    c.event(Event::Move(x, y), 0);
    c.event(Event::Down, 0);
    assert_eq!(c.cursor(), Cursor::Grabbing);
    c.event(Event::Leave, 0);
    c.event(Event::Move(-24 + x, y), 0);
    c.event(Event::Up, 0);
    assert_eq!(c.cursor(), Cursor::Grab);
    c.event(Event::Move(x, y), 0);
    assert_eq!(part(&c), (60., 0., 600.));
    click(&mut c, Centre);
    assert_eq!(part(&c), (150., 0., 600.));
    // The slider, held: past its ends it stays at them.
    let r = layout(&c).zoom;
    drag(&mut c, middle(r), (r.x + r.width as i32 + 50, r.y - 40));
    assert_eq!(part(&c).2, 200.);
    drag(&mut c, middle(r), middle(r));
    assert!((198..=202).contains(&card(&c).framing.unwrap().zoom));
    drag(&mut c, middle(r), (r.x - 9, r.y));
    assert_eq!(part(&c).2, 600.);
}

#[test]
fn the_keyboard_does_all_of_it() {
    let mut c = chosen(1440, 900, &File::picture(900, 600));
    // The picture has the keyboard first.
    key(&mut c, Key::Left);
    assert_eq!(part(&c).0, 180.);
    key(&mut c, Key::Right);
    c.event(Event::Extend(Key::Right), 0);
    assert_eq!(part(&c).0, 120.);
    let tab = |c: &mut ChatScene, reverse| {
        c.event(Event::Tab { reverse }, 0);
        card(c).focus
    };
    // The slider is an `input` on the web, where no single key is a shortcut.
    assert!(!c.typing());
    assert_eq!(tab(&mut c, false), Zoom);
    assert!(c.typing());
    let zoom = |c: &ChatScene| card(c).framing.unwrap().zoom;
    key(&mut c, Key::Up);
    key(&mut c, Key::PageUp);
    assert_eq!(zoom(&c), 121);
    key(&mut c, Key::End);
    assert_eq!(zoom(&c), 300);
    key(&mut c, Key::Home);
    assert_eq!((zoom(&c), part(&c).0), (100, 120.));
    assert_eq!(tab(&mut c, false), Centre);
    assert!(!c.typing());
    c.event(Event::Text(" ".into()), 0);
    assert_eq!(part(&c).0, 150.);
    assert_eq!([tab(&mut c, false), tab(&mut c, false)], [Cancel, Save]);
    assert_eq!([tab(&mut c, false), tab(&mut c, true)], [Picture, Save]);
    key(&mut c, Key::Enter);
    let (_, place, picture) = sent(&mut c);
    let opened = card(&c).opened.as_ref().unwrap();
    let whole = opened.framed(None);
    let square = opened.framed(Some(Framing::new((900, 600)).part()));
    assert_eq!((place, &picture), (Place::Avatar, &square));
    assert_ne!(picture, whole);
}

#[test]
fn escape_cancel_and_a_press_beside_close_it() {
    let file = File::picture(90, 60);
    for way in 0..3 {
        let mut c = chosen(1440, 900, &file);
        match way {
            0 => key(&mut c, Key::Escape),
            1 => click(&mut c, Cancel),
            _ => {
                // Begun on the card, it is no press beside it.
                let (x, y) = middle(layout(&c).frame);
                drag(&mut c, (x, y - 200), (5, 5));
                assert!(c.crop_card().is_some());
                drag(&mut c, (5, 5), (5, 5));
            }
        }
        assert!(c.crop_card().is_none(), "{way}");
        assert!(c.appearance.open && c.take_action().is_none());
        // The settings have the keyboard back.
        key(&mut c, Key::Escape);
        assert!(!c.appearance.open);
    }
}

#[test]
fn nothing_closes_it_while_it_is_sent() {
    let mut c = chosen(1440, 900, &File::picture(900, 600));
    click(&mut c, Save);
    let (tag, ..) = sent(&mut c);
    for stop in [Cancel, Save, Centre, Zoom] {
        assert!(!card(&c).can(stop));
        click(&mut c, stop);
    }
    key(&mut c, Key::Escape);
    drag(&mut c, (5, 5), (5, 5));
    let r = layout(&c).picture;
    drag(&mut c, middle(r), (r.x, r.y));
    assert_eq!(part(&c), (150., 0., 600.));
    assert!(c.crop_card().is_some() && c.take_action().is_none());
    // Someone else's answer is not this one.
    answer(&mut c, tag + 1, ResultView::Error("x"));
    c.chat_result(0, ResultView::Error("x"));
    assert!(card(&c).error().is_none());
    // Refused, it stays as it was set, and can be sent again.
    answer(&mut c, tag, ResultView::Error("x"));
    assert_eq!(card(&c).error(), Some(web!("avatar.saveFailed")));
    let (before, l) = (Rect::new(500, 204, 440, 491), layout(&c));
    assert_eq!(l.error.len(), 1);
    assert_eq!(l.frame.height, before.height + 16 + 19);
    click(&mut c, Save);
    let (again, ..) = sent(&mut c);
    assert!(again != tag && card(&c).error().is_none());
    answer(&mut c, again, ResultView::Admin(Panel::Account(ada())));
    assert!(c.crop_card().is_none() && c.appearance.open);
}

#[test]
fn a_moving_picture_can_go_as_it_is() {
    let file = File::new("dance.gif", &crop::sample(48, 40, true));
    for (w, h) in [(1440, 900), (390, 844)] {
        let mut c = chosen(w, h, &file);
        let l = layout(&c);
        assert!(!l.hint.is_empty());
        assert!(l.original.y >= l.centre.y + 32 + 12);
        assert!(l.original.y + 32 <= l.body.y + l.body.height as i32);
        click(&mut c, Original);
        let (tag, _, picture) = sent(&mut c);
        let opened = card(&c).opened.as_ref().unwrap();
        assert_eq!(picture, opened.framed(None));
        answer(&mut c, tag, ResultView::Admin(Panel::Account(ada())));
        assert!(c.crop_card().is_none());
    }
    // One that stands still has nothing to keep.
    let mut c = chosen(1440, 900, &File::picture(48, 40));
    assert!(layout(&c).hint.is_empty());
    assert!(!card(&c).stops().any(|s| s == Original));
    for _ in 0..5 {
        c.event(Event::Tab { reverse: false }, 0);
    }
    assert_eq!(card(&c).focus, Picture);
}

#[test]
fn a_file_that_cannot_be_shown_says_so_in_the_card() {
    let mut c = chosen(1440, 900, &File::new("broken.png", b"not a picture"));
    assert_eq!(card(&c).error(), Some(web!("avatar.decodeFailed")));
    for stop in [Zoom, Centre, Save] {
        assert!(!card(&c).can(stop));
        click(&mut c, stop);
    }
    c.event(Event::Tab { reverse: false }, 0);
    assert_eq!(card(&c).focus, Cancel);
    assert!(c.take_action().is_none());
    key(&mut c, Key::Enter);
    assert!(c.crop_card().is_none());
}

#[test]
fn a_file_of_the_wrong_kind_opens_nothing() {
    let mut c = chosen(1440, 900, &File::picture(9, 9));
    key(&mut c, Key::Escape);
    let text = File::new("notes.txt", b"words");
    let wake = || panic!("nothing is read");
    let said = c.crop_picture(Place::Avatar, text.0.clone(), wake);
    assert_eq!(said, Err(web!("avatar.format")));
    let large = File::new("large.png", &vec![0; 4 * 1024 * 1024 + 1]);
    let said = c.crop_picture(Place::Avatar, large.0.clone(), wake);
    assert_eq!(said, Err(web!("avatar.size")));
    assert!(c.crop_card().is_none());
}

#[test]
fn a_short_window_scrolls_to_what_has_the_keyboard() {
    let mut c = chosen(500, 320, &File::picture(900, 600));
    let l = layout(&c);
    assert_eq!(l.picture.width, 128);
    assert!(l.most > 0);
    let window = Rect::new(0, 0, 500, 320);
    for r in [l.frame, l.cancel, l.save] {
        assert_eq!(r.intersection(window), Some(r));
    }
    let seen = |c: &ChatScene, stop| {
        let l = layout(c);
        let r = l.rect(stop);
        r.intersection(l.body) == Some(r)
    };
    assert!(!seen(&c, Zoom));
    c.event(Event::Tab { reverse: false }, 0);
    assert!(seen(&c, Zoom));
    c.event(Event::Scroll(-900), 0);
    assert_eq!(layout(&c).top, layout(&c).body.y);
    c.event(Event::Scroll(9000), 0);
    assert_eq!(layout(&c).body.y - layout(&c).top, l.most);
}

#[test]
fn it_draws_the_square_in_its_window() {
    let mut c = chosen(1440, 900, &File::picture(900, 600));
    let mut s = Surface::new(1440, 900);
    let mut frame = |c: &ChatScene| {
        s.frame(0, Reduce::Setting);
        c.draw(&mut s);
        let r = layout(c).picture;
        let at = |x: i32, y: i32| {
            let i = 4 * ((r.y + y) as usize * 1440 + (r.x + x) as usize);
            [0, 1, 2].map(|k| s.pixels()[i + k])
        };
        let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 8);
        let name = |(x, y)| match at(x, y) {
            c if near(c, [220, 20, 20]) => 'r',
            c if near(c, [20, 20, 220]) => 'b',
            _ => '-',
        };
        // Either side of the middle, then in a cut corner.
        [(90, 120), (150, 120), (9, 9)].map(name)
    };
    assert_eq!(frame(&c), ['r', 'b', '-']);
    let (x, y) = middle(layout(&c).picture);
    drag(&mut c, (x, y), (x - 900, y));
    assert_eq!(frame(&c), ['b', 'b', '-']);
    drag(&mut c, (x, y), (x + 900, y));
    assert_eq!(frame(&c), ['r', 'r', '-']);
    // The settings open over private messages too, and the card with them.
    c.social.open = true;
    assert_eq!(frame(&c), ['r', 'r', '-']);
}

#[test]
fn a_reader_finds_the_card_alone() {
    let mut c = chosen(1440, 900, &File::picture(900, 600));
    let read = |c: &ChatScene| Snapshot::new(1., None, Some(c)).items;
    let items = read(&c);
    let names: Vec<_> = items.iter().filter_map(|i| i.node.label()).collect();
    assert_eq!(
        names,
        [
            web!("avatar.crop"),
            web!("avatar.position"),
            web!("avatar.zoom"),
            web!("avatar.centre"),
            web!("common.cancel"),
            web!("common.save"),
        ]
    );
    assert!(items[1].focused);
    assert_eq!(items[2].node.value(), Some("100%"));
    assert!(items[2].focus(None, Some(&mut c)));
    key(&mut c, Key::End);
    assert_eq!(read(&c)[2].node.value(), Some("300%"));
    click(&mut c, Save);
    let (tag, ..) = sent(&mut c);
    let items = read(&c);
    assert!(items[4].node.is_disabled() && !items[4].focus(None, Some(&mut c)));
    answer(&mut c, tag, ResultView::Error("x"));
    let said = read(&c).pop().unwrap();
    assert_eq!(said.node.label(), Some(web!("avatar.saveFailed")));
}

#[test]
fn its_buttons_grow_for_a_finger() {
    let file = File::picture(900, 600);
    let mut c = chosen(1440, 900, &file);
    let mouse = layout(&c);
    c.pointer_coarse(true);
    let l = layout(&c);
    for r in [l.centre, l.cancel, l.save] {
        assert_eq!(r.height, 44);
    }
    // The card makes room for them, and the slider stays beside its button:
    // 14 px down the row, which begins half a pixel higher.
    assert_eq!(l.frame.height - mouse.frame.height, 12 + 4);
    assert_eq!(l.zoom.y - l.centre.y, 13);
}
