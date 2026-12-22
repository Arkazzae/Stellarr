//! Players in cards through the scene's own input, with the stand-in helper
//! of `stellarr_engine::fake` for the engine.
use super::*;
use crate::accessibility::Snapshot;
use crate::chat_ops::activities::StandIn;
use stellarr_client::chat_ops::{Embed, ResultView};
use stellarr_engine::fake::Mode as Fake;

const HOME: &str = "https://chat.test";
const FILM: &str = "aqz-KE_bpKQ";
const LINK: &str = "https://www.youtube.com/watch?v=aqz-KE_bpKQ";

fn film(id: &str) -> Embed {
    Embed {
        url: format!("https://www.youtube.com/watch?v={id}"),
        kind: "video".into(),
        provider: "youtube".into(),
        provider_id: Some(id.into()),
        title: Some("Wielki królik".into()),
        description: Some("Krótki film o łące i trzech gryzoniach.".into()),
        thumbnail_url: Some("/assets/thumbnail".into()),
        ..Embed::default()
    }
}
fn said(i: usize, embeds: Vec<Embed>) -> Arc<Wire> {
    let mut m = Wire {
        id: format!("m{i}"),
        channel_id: "a".into(),
        content: "Kto obejrzy to ze mną?".into(),
        created_at: format!("2026-12-19 18:{:02}", i % 60),
        embeds,
        ..Default::default()
    };
    m.author.id = "ada".into();
    m.author.display_name = "Ada Nowak".into();
    Arc::new(m)
}
fn sync(c: &mut ChatScene, rows: &[Arc<Wire>]) {
    let rows = rows.iter().map(|m| Message {
        raw: Some(m),
        id: &m.id,
        name: &m.author.display_name,
        author_id: &m.author.id,
        created_at: &m.created_at,
        own: false,
        edited: false,
        likes: 0,
        liked: false,
        reply: None,
        content: &m.content,
    });
    c.snapshot(0, rows, false);
    c.tick(0);
}
/// A channel whose last message has `embeds`, on an instance over https.
fn scene(embeds: Vec<Embed>) -> ChatScene {
    let names = ["ogólny", "filmy"].map(String::from).to_vec();
    let mut c = ChatScene::connected(1280, 800, "Klub".into(), "Ja".into(), names);
    c.signed_in_to(HOME);
    c.steady_caret();
    sync(&mut c, &[said(0, vec![]), said(1, embeds)]);
    c
}
/// The first card of the channel's last message.
fn card(c: &ChatScene) -> (Control, Rect) {
    c.preview_rects(c.room().messages.len() - 1).next().unwrap()
}
fn press(c: &mut ChatScene, r: Rect) {
    let at = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
    c.event(Event::Move(at.0, at.1), 0);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
}
fn key(c: &mut ChatScene, key: Key) {
    c.event(Event::Key(key), 0);
}
fn ready(c: &ChatScene) -> bool {
    !c.players.list.is_empty() && c.players.list.iter().all(|p| p.body.ready())
}
/// Presses play and waits until the player has loaded.
fn play(c: &mut ChatScene, pages: &StandIn) -> Rect {
    let (_, r) = card(c);
    press(c, r);
    pages.until(c, "the player", |c| ready(c));
    card(c).1
}
fn shot(c: &ChatScene) -> Surface {
    let mut s = Surface::new(c.geometry.w, c.geometry.h);
    c.draw(&mut s);
    s
}
fn pixel(c: &ChatScene, (x, y): (i32, i32)) -> [u8; 3] {
    let s = shot(c);
    let i = 4 * (y as usize * c.geometry.w as usize + x as usize);
    [s.pixels()[i], s.pixels()[i + 1], s.pixels()[i + 2]]
}
/// One of the bands the stand-in paints its page with.
fn painted(px: [u8; 3]) -> bool {
    [[200, 0, 0], [0, 200, 0], [0, 0, 200]].contains(&px)
}

#[test]
fn a_press_plays_a_video_in_its_card() {
    let mut c = scene(vec![film(FILM)]);
    let pages = StandIn::new(&mut c, "player-press");
    let (stop, stage) = card(&c);
    let heights = c.room().timeline.max_offset();
    let middle = (stage.x + 60, stage.y + 60);
    assert!(!painted(pixel(&c, middle)));
    assert_eq!(pages.started(), 0, "the provider hears of nobody yet");
    play(&mut c, &pages);
    assert_eq!((pages.started(), c.take_action()), (1, None));
    // The page is where the picture was, inside the card's round corners,
    // and the words under it stay.
    assert_eq!(card(&c), (stop, stage));
    assert_eq!(c.room().timeline.max_offset(), heights);
    pages.until(&mut c, "the picture", |c| painted(pixel(c, middle)));
    assert!(!painted(pixel(&c, (stage.x, stage.y))));
    // It starts by itself and is the person's own certificate's no more
    // than any other site.
    let switches = pages.switches(1);
    let has = |what: &str| switches.iter().any(|s| s.contains(what));
    assert!(has("autoplay-policy") && has("LocalNetworkAccessChecks"));
    assert!(!has("PINNED"));
    // It hears the pointer, and the wheel is the messages'.
    let rows: Vec<_> = (0..40).map(|i| said(i, vec![])).collect();
    let mut rows = rows;
    rows.push(said(40, vec![film(FILM)]));
    sync(&mut c, &rows);
    play(&mut c, &pages);
    let before = c.room().timeline.offset();
    c.event(Event::Scroll(-40), 0);
    assert_eq!(c.room().timeline.offset() + 40, before);
    assert!(!pages.lines(2).iter().any(|l| l.starts_with("wheel")));
}

#[test]
fn a_player_hears_whether_its_window_shows() {
    let mut c = scene(vec![film(FILM)]);
    let pages = StandIn::new(&mut c, "player-seen");
    let told = |n: usize| {
        let lines = pages.lines(n).into_iter();
        lines.filter(|l| l.starts_with("seen ")).collect::<Vec<_>>()
    };
    c.window_seen(true);
    play(&mut c, &pages);
    for seen in [true, false, false] {
        c.window_seen(seen);
    }
    pages.until(&mut c, "the cover", |_| !told(1).is_empty());
    c.window_seen(true);
    pages.until(&mut c, "the window back", |_| told(1).len() > 1);
    assert_eq!(told(1), ["seen false", "seen true"]);
    // One that loads out of sight hears of it once it has: a player of its
    // own, as the first one's message is gone.
    sync(&mut c, &[said(0, vec![]), said(2, vec![film(FILM)])]);
    assert!(c.players.list.is_empty());
    let (_, r) = card(&c);
    press(&mut c, r);
    assert_eq!(c.players.list.len(), 1);
    c.window_seen(false);
    pages.until(&mut c, "the player", |c| ready(c));
    assert_eq!(pages.started(), 2);
    pages.until(&mut c, "its cover", |_| !told(2).is_empty());
    assert_eq!(told(2), ["seen false"]);
}

#[test]
fn a_player_lives_as_long_as_its_card() {
    let rows = |embeds| {
        let mut rows: Vec<_> = (0..60).map(|i| said(i, vec![])).collect();
        rows.push(said(60, embeds));
        rows
    };
    type Change = fn(&mut ChatScene, Vec<Arc<Wire>>);
    let gone: [(&str, Change); 4] = [
        ("an edit", |c, mut rows| {
            rows[60] = said(60, vec![]);
            sync(c, &rows)
        }),
        ("a deletion", |c, rows| sync(c, &rows[..60])),
        ("another channel", |c, _| {
            c.active = 1;
            c.tick(0);
        }),
        ("the messages' side", |c, _| {
            c.social.open = true;
            c.tick(0);
        }),
    ];
    for (what, change) in gone {
        let mut c = scene(vec![]);
        let pages = StandIn::new(&mut c, "player-life");
        let kept = Playing::default();
        c.player_rows(kept.clone());
        let rows = rows(vec![film(FILM)]);
        sync(&mut c, &rows);
        play(&mut c, &pages);
        assert!(format!("{kept:?}").contains("m60"));
        // Scrolled far away it plays on, and the messages' news leave it be.
        c.scroll_by(i64::MIN / 2);
        c.tick(0);
        sync(&mut c, &rows);
        assert_eq!(c.players.list[0].shown, Some(false));
        c.scroll_by(i64::MAX / 2);
        c.tick(0);
        assert_eq!(c.players.list[0].shown, Some(true));
        assert_eq!((pages.started(), pages.stopped()), (1, 0));
        change(&mut c, rows);
        pages.until(&mut c, what, |_| pages.stopped() == 1);
        assert!(c.players.list.is_empty());
        assert!(!format!("{kept:?}").contains("m60"));
        c.active = 0;
        c.social.open = false;
        c.tick(0);
        assert!(c.players.list.is_empty(), "{what} ends it for good");
        assert!(!c.room().messages.iter().any(|row| row.plays(0)));
    }
    // A link that became another plays that, as the web's frame does.
    let mut c = scene(vec![film(FILM)]);
    let pages = StandIn::new(&mut c, "player-other");
    play(&mut c, &pages);
    sync(
        &mut c,
        &[said(0, vec![]), said(1, vec![film("dQw4w9WgXcQ")])],
    );
    pages.until(&mut c, "the other", |c| ready(c) && pages.stopped() == 1);
    assert_eq!(pages.started(), 2);
}

#[test]
fn a_card_is_one_stop_and_gives_its_page_the_keys() {
    let mut c = scene(vec![film(FILM), film("dQw4w9WgXcQ")]);
    let pages = StandIn::new(&mut c, "player-keys");
    let (stop, _) = card(&c);
    let role = |c: &ChatScene| {
        let tree = Snapshot::new(1., None, Some(c));
        let mut items = tree.items.iter();
        let film = items.find(|i| i.node.label().is_some_and(|l| l.contains("Wielki królik")));
        let node = &film.unwrap().node;
        (node.role(), node.label().unwrap().to_owned())
    };
    let button = accesskit::Role::Button;
    let play = "Odtwórz: Wielki królik (YouTube)";
    assert_eq!(role(&c), (button, play.to_owned()));
    // Space plays it, as it presses any button, and the page has no keys yet.
    c.focus.focused = Some(stop);
    c.event(Event::Text(" ".into()), 0);
    pages.until(&mut c, "the player", |c| ready(c));
    assert_eq!(c.focus.focused, Some(stop));
    assert_eq!(role(&c), (button, "Wielki królik".to_owned()));
    assert!(!c.wants_raw_keys());
    // Enter gives it the keys, and Escape takes them back.
    key(&mut c, Key::Enter);
    assert!(c.wants_raw_keys());
    c.event(Event::Text("k".into()), 0);
    pages.until(&mut c, "the key", |_| pages.heard(1, "key Char 107 107 0"));
    key(&mut c, Key::Escape);
    pages.until(&mut c, "the blur", |_| pages.heard(1, "focus false"));
    assert!(!c.wants_raw_keys());
    assert_eq!(c.focus.focused, Some(stop));
    c.event(Event::Text("k".into()), 0);
    // Tab goes from the card to the next one, past the page's own stops.
    c.event(Event::Tab { reverse: false }, 0);
    let next = c.focus.focused;
    assert!(matches!(next, Some(Control::Preview(1, k)) if next != Some(stop) && k > 0));
    // A press gives the page the keys at once; one beside it takes them.
    let (_, stage) = card(&c);
    press(&mut c, stage);
    assert_eq!(c.focus.focused, Some(stop));
    assert!(c.wants_raw_keys());
    let field = c.geometry.field;
    press(&mut c, field);
    assert!(!c.wants_raw_keys());
    c.event(Event::Text("hej".into()), 0);
    assert_eq!(c.room().draft.body, "hej");
    c.receive_activity(0);
    let lines = pages.lines(1);
    let typed = lines.iter().filter(|l| l.starts_with("key Char"));
    assert_eq!(typed.count(), 1, "{lines:?}");
}

#[test]
fn a_player_fills_the_window_when_it_asks() {
    let mut c = scene(vec![film(FILM)]);
    let pages = StandIn::new(&mut c, "player-full");
    let stage = play(&mut c, &pages);
    press(&mut c, stage);
    pages.does(1, "full");
    pages.until(&mut c, "full screen", |c| c.clip_fullscreen());
    pages.until(&mut c, "the whole window", |c| {
        painted(pixel(c, (640, 780)))
    });
    let tree = Snapshot::new(1., None, Some(&c));
    let mut dialogs = tree.items.iter();
    assert!(dialogs.any(|i| i.node.role() == accesskit::Role::Dialog));
    // All of the input is the page's, the wheel too.
    c.event(Event::Move(300, 200), 0);
    c.event(Event::Scroll(42), 0);
    pages.until(&mut c, "the wheel", |_| {
        pages.heard(1, "wheel 300 200 0 -42")
    });
    // Escape leaves, and the page with it.
    key(&mut c, Key::Escape);
    assert!(!c.clip_fullscreen());
    pages.until(&mut c, "the page told", |_| {
        pages.heard(1, "leave-fullscreen")
    });
    assert_eq!(card(&c).1, stage);
    // The page's own way out, and the system's.
    pages.does(1, "full");
    pages.until(&mut c, "full screen", |c| c.clip_fullscreen());
    pages.does(1, "windowed");
    pages.until(&mut c, "back", |c| !c.clip_fullscreen());
    pages.does(1, "full");
    pages.until(&mut c, "full screen", |c| c.clip_fullscreen());
    c.leave_fullscreen();
    assert!(!c.clip_fullscreen());
    // Under the app's own dialog it gets no screen.
    let left = |p: &StandIn| {
        let lines = p.lines(1).into_iter();
        lines.filter(|l| l == "leave-fullscreen").count()
    };
    pages.until(&mut c, "the page told", |_| left(&pages) == 2);
    c.appearance.open = true;
    c.tick(0);
    pages.does(1, "full");
    pages.until(&mut c, "the refusal", |_| left(&pages) == 3);
    assert!(!c.clip_fullscreen());
}

#[test]
fn a_players_window_opens_in_the_browser_after_a_press_alone() {
    let mut c = scene(vec![film(FILM)]);
    let pages = StandIn::new(&mut c, "player-window");
    let stage = play(&mut c, &pages);
    let asks = |c: &mut ChatScene| {
        pages.does(1, &format!("open {LINK}"));
        pages.does(1, "copy klatka");
        let copied = |c: &mut ChatScene| c.take_action();
        let start = std::time::Instant::now();
        let mut got = vec![];
        while start.elapsed() < Duration::from_millis(400) {
            c.receive_activity(0);
            got.extend(copied(c));
            std::thread::sleep(Duration::from_millis(5));
        }
        got
    };
    assert_eq!(asks(&mut c), [], "nobody touched the page");
    press(&mut c, stage);
    let opened = Action::OpenWeb(LINK.into());
    assert_eq!(asks(&mut c), [opened]);
    assert_eq!(asks(&mut c), [], "one press is one window");
}

#[test]
fn a_video_without_a_player_here_opens_in_the_browser() {
    let opens = |c: &mut ChatScene, url: &str| {
        let (_, r) = card(c);
        press(c, r);
        assert!(c.players.list.is_empty());
        assert_eq!(c.take_action(), Some(Action::OpenWeb(url.into())));
    };
    // No engine beside the app.
    let mut c = scene(vec![film(FILM)]);
    opens(&mut c, LINK);
    // An instance without https has no origin a page could stand at.
    let pages = StandIn::new(&mut c, "player-none");
    c.signed_in_to("http://192.168.1.4:3000");
    opens(&mut c, LINK);
    // Vimeo keeps its films in H.264, which the engine does not play.
    let vimeo = Embed {
        url: "https://vimeo.com/76979871".into(),
        provider: "vimeo".into(),
        ..film("76979871")
    };
    let mut c = scene(vec![vimeo]);
    let more = StandIn::new(&mut c, "player-vimeo");
    opens(&mut c, "https://vimeo.com/76979871");
    assert_eq!((pages.started(), more.started()), (0, 0));
    // An engine that does not start.
    let mut c = scene(vec![film(FILM)]);
    let pages = StandIn::silent(&mut c, "player-silent");
    let (_, r) = card(&c);
    press(&mut c, r);
    assert_eq!(c.players.list.len(), 1);
    pages.until(&mut c, "the browser", |c| c.players.list.is_empty());
    assert_eq!(c.take_action(), Some(Action::OpenWeb(LINK.into())));
    assert!(!c.room().messages[1].plays(0));
}

#[test]
fn an_appimages_player_runs_in_the_engines_sandbox_or_not_at_all() {
    let mut c = scene(vec![film(FILM)]);
    let pages = StandIn::appimage(&mut c, "player-box", Fake::Normal);
    play(&mut c, &pages);
    assert_eq!((pages.started(), c.take_action()), (1, None));
    // The system refuses it, or the helper came up without it.
    for mode in [Fake::Refused, Fake::Bare] {
        let mut c = scene(vec![film(FILM)]);
        let pages = StandIn::appimage(&mut c, "player-no-box", mode);
        let (_, r) = card(&c);
        press(&mut c, r);
        pages.until(&mut c, "the browser", |c| c.players.list.is_empty());
        assert_eq!(c.take_action(), Some(Action::OpenWeb(LINK.into())));
        assert!(!c.room().messages[1].plays(0));
        assert_eq!(pages.started(), 0, "{mode:?} was given the player's page");
    }
}

/// The real engine of a package, on a system that lets it have its sandbox
/// or does not, as `STELLARR_ENGINE_SANDBOX_EXPECTED` says (`on` or `off`).
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs a package's helper in STELLARR_ENGINE_HELPER"]
fn a_packages_player_asks_its_provider_from_the_sandbox_alone() {
    let provider = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    provider.set_nonblocking(true).unwrap();
    let port = provider.local_addr().unwrap().port();
    let mut c = scene(vec![film(FILM)]);
    let pages = StandIn::package(&mut c, "player-package", port);
    let (_, r) = card(&c);
    let pressed = std::time::Instant::now();
    press(&mut c, r);
    if std::env::var("STELLARR_ENGINE_SANDBOX_EXPECTED").unwrap() == "on" {
        // Its name stands plain in the greeting of a connection to it.
        let host = b"www.youtube-nocookie.com";
        pages.until(&mut c, "the provider", |_| {
            let Ok((mut asked, _)) = provider.accept() else {
                return false;
            };
            let mut greeting = [0; 4096];
            asked.set_nonblocking(false).unwrap();
            let second = Some(Duration::from_secs(1));
            asked.set_read_timeout(second).unwrap();
            let read = std::io::Read::read(&mut asked, &mut greeting).unwrap_or(0);
            greeting[..read].windows(host.len()).any(|w| w == host)
        });
        assert_eq!((pages.started(), c.take_action()), (1, None));
        return;
    }
    pages.until(&mut c, "the browser", |c| c.players.list.is_empty());
    eprintln!("REPORT the browser after {:?}", pressed.elapsed());
    assert_eq!(c.take_action(), Some(Action::OpenWeb(LINK.into())));
    // The helper is gone by now, so nothing comes later either.
    assert!(provider.accept().is_err(), "the provider was asked");
    assert_eq!(pages.started(), 0);
}

#[test]
fn a_player_that_fails_gives_its_card_the_picture_back() {
    for what in ["crash", "fail"] {
        let mut c = scene(vec![film(FILM)]);
        let pages = StandIn::new(&mut c, "player-fails");
        play(&mut c, &pages);
        pages.does(1, "full");
        press(&mut c, Rect::new(640, 300, 1, 1));
        pages.does(1, what);
        pages.until(&mut c, what, |c| c.players.list.is_empty());
        let told = c.live.as_ref().unwrap().notice.clone();
        assert_eq!(told, web!("attachment.playbackError"));
        assert!(!c.clip_fullscreen() && !c.wants_raw_keys());
        // The card plays it again.
        play(&mut c, &pages);
        assert_eq!((pages.started(), c.take_action()), (2, None));
    }
}

#[test]
fn a_card_without_a_picture_grows_for_its_player() {
    let mut c = scene(vec![Embed {
        thumbnail_url: None,
        ..film(FILM)
    }]);
    let pages = StandIn::new(&mut c, "player-bare");
    let tall = |c: &ChatScene| c.room().timeline.height(1);
    let (before, (_, button)) = (tall(&c), card(&c));
    let stage = play(&mut c, &pages);
    assert_eq!((stage.width, stage.height), (418, 235));
    assert!(tall(&c) > before + 200 && stage.width > button.width);
    pages.does(1, "crash");
    pages.until(&mut c, "the end", |c| c.players.list.is_empty());
    assert_eq!((tall(&c), card(&c).1), (before, button));
}

#[test]
fn a_thread_plays_its_own_and_ends_it_when_it_closes() {
    let mut c = scene(vec![film(FILM)]);
    let pages = StandIn::new(&mut c, "player-thread");
    play(&mut c, &pages);
    // It shows what the channel has of it, and asks for the rest.
    c.open_thread(0, "m1".into(), false);
    let Some(Action::Lookup(0, token, _)) = c.take_action() else {
        panic!("the thread is read");
    };
    let shown = |c: &ChatScene| {
        let stops = c.thread_row_stops().into_iter();
        let mut cards = stops.filter(|(c, _)| matches!(c, Control::Preview(..)));
        cards.next()
    };
    let (stop, stage) = shown(&c).unwrap();
    press(&mut c, stage);
    pages.until(&mut c, "both", |c| ready(c) && c.players.list.len() == 2);
    let middle = (stage.x + 60, stage.y + 60);
    pages.until(&mut c, "the picture", |c| painted(pixel(c, middle)));
    // The keys go to the one that was pressed.
    press(&mut c, stage);
    assert!(c.wants_raw_keys() && c.thread_keyed() == Some(stop));
    c.event(Event::Text("k".into()), 0);
    pages.until(&mut c, "the key", |_| pages.heard(2, "key Char 107 107 0"));
    // The answer keeps the player and its place.
    let rows = vec![
        (*said(1, vec![film(FILM)])).clone(),
        (*said(2, vec![])).clone(),
    ];
    c.lookup_result(0, token, ResultView::Thread("m1".into(), rows));
    c.tick(0);
    assert_eq!(pages.stopped(), 0);
    assert!(c.panel.thread_rows()[0].plays(0));
    c.close_channel_panel();
    pages.until(&mut c, "its end", |_| pages.stopped() == 1);
    // The channel's plays on.
    assert_eq!(c.players.list.len(), 1);
    assert!(!c.players.list[0].place.thread && !pages.heard(1, "focus true"));
}
