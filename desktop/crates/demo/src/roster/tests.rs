use super::*;
#[test]
fn card_tracks_identity_on_reorder_and_closes_on_removal() {
    for w in [680, 1280, 1440] {
        let mut scene =
            ChatScene::connected(w, 700, "Klub".into(), "Ja".into(), vec!["ogólny".into()]);
        let a = demo_member("a".into(), "Ada".into(), true);
        let b = demo_member("b".into(), "Mira".into(), false);
        scene.roster_members(&[a.clone(), b.clone()]);
        if w < 1024 {
            scene.activate(Control::Roster);
        }
        let (_, r) = scene
            .controls()
            .into_iter()
            .find(|(c, _)| *c == Control::Person(0))
            .unwrap();
        for e in [Event::Move(r.x + 10, r.y + 15), Event::Down, Event::Up] {
            scene.event(e, 0);
        }
        assert!(scene.shell.card.is_some());
        scene.take_action();
        scene.roster_members(&[b.clone(), a.clone()]);
        scene.draw(&mut Surface::new(w, 700));
        scene.event(Event::Tab { reverse: false }, 0);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(
            matches!(scene.take_action(),Some(Action::Social(stellarr_client::social::Op::Open(id))) if id=="a")
        );
        scene.social.open = false;
        scene.show_card(1);
        scene.roster_members(&[b]);
        assert!(scene.shell.card.is_none());
    }
}

pub(crate) const NAMES: [&str; 6] = [
    "Ada Nowak",
    "Emil Polak",
    "Mira Lis",
    "Norbert Rak",
    "Stefan Król",
    "Zofia Kot",
];

/// Six identities in server order. The voice fixture seats Mira, Norbert and
/// Stefan in the first room, so their IDs are their names.
pub(crate) fn people(w: u32, h: u32) -> ChatScene {
    let mut scene = ChatScene::connected(
        w,
        h,
        "Klub Nocny".into(),
        "Ada Nowak".into(),
        ["ogólny", "nocne-wypady"].map(String::from).to_vec(),
    );
    let members: Vec<_> = NAMES
        .into_iter()
        .enumerate()
        .map(|(i, name)| Member {
            id: name.into(),
            username: name.split(' ').next().unwrap().to_lowercase(),
            display_name: name.into(),
            presence: ["online", "idle", "dnd", "online", "offline", "offline"][i].into(),
            custom_status: (i == 1).then(|| "W górach".into()),
            ..Default::default()
        })
        .collect();
    scene.me_id(members[0].id.clone());
    scene.roster_members(&members);
    scene.voice = Some(stellarr_client::voice::fixture());
    scene.status("Połączono");
    if w < 1440 {
        scene.activate(Control::Roster);
    }
    scene.relayout();
    scene
}

#[test]
#[ignore = "CPU benchmark and optional STELLARR_PEOPLE_DIR snapshots"]
fn roster_capture() {
    use std::io::Write;
    for (w, h) in [(320, 700), (680, 680), (1280, 800), (1440, 900)] {
        let scene = people(w, h);
        if let Some(dir) = std::env::var_os("STELLARR_PEOPLE_DIR") {
            let mut s = Surface::new(w, h);
            scene.draw(&mut s);
            let path = std::path::Path::new(&dir).join(format!("roster-{w}.ppm"));
            let mut f = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
            write!(f, "P6\n{w} {h}\n255\n").unwrap();
            for p in s.pixels().as_chunks::<4>().0 {
                f.write_all(&p[..3]).unwrap()
            }
        }
        let mut s = Surface::recorder(w, h);
        let mut times = vec![];
        for i in 0..110 {
            s.reset();
            let start = std::time::Instant::now();
            scene.paint_roster(&mut s);
            std::hint::black_box(s.commands());
            if i >= 10 {
                times.push(start.elapsed().as_nanos())
            }
        }
        times.sort_unstable();
        println!("roster {w} p50={} p95={} ns", times[49], times[94]);
    }
}
