//! What `--pacing` shows: three rooms as full as the client keeps them, with
//! pictures, moving ones, cards, code and emoji, all made up. They come the
//! way a server's do. A room opens empty and its messages follow, and each
//! picture is made on a thread of its own once the scene asks for it.
use super::Step;
use crate::{Wake, session};
use std::{
    collections::HashSet,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use stellarr_client::{
    Message,
    chat_ops::{Attachment, Embed},
    images::{Frame, Picture, Wants},
};
use stellarr_demo::ChatScene;
use winit::event_loop::EventLoopProxy;

const NAMES: [&str; 3] = ["zdjęcia", "linki", "rozmowy"];
/// Messages in a room, as many as the client keeps of one.
const MESSAGES: usize = 1000;
/// How long a server takes with a room or a picture.
pub const ANSWER: Duration = Duration::from_millis(30);

const PEOPLE: [&str; 5] = ["Mira", "Norbert", "Ada", "Emil", "Stefan"];
const TEXTS: [&str; 6] = [
    "Na polanie sucho, widoczność bardzo dobra.",
    "Na ścieżce za mostem leży przewrócone drzewo. Łatwiej przejść drugą stroną strumienia, bo most jest śliski, a poręcz się rusza.",
    "Przy schronisku **mgła**, ale wyżej czysto 🌙",
    "Z grani widać dziś nawet światła wsi po drugiej stronie jeziora ✨ Warto zabrać lornetkę.",
    "Kto wraca *żółtym* szlakiem?",
    "W dolinie zrobiło się chłodno, a na szczycie mocno wieje. Schodzimy w stronę parkingu, będziemy za godzinę 🥶",
];
const CODE: &str = "Tak liczę czas naświetlania:\n```rust\nlet czas = 500. / (ogniskowa * 1.6);\nprintln!(\"{czas:.1} s\");\n```";

pub struct Rooms {
    messages: [Vec<Arc<Message>>; 3],
    wants: Wants,
    /// A room a person opened, whose messages are still to come.
    opened: Arc<Mutex<Option<usize>>>,
}

impl Rooms {
    pub fn new() -> Self {
        Self {
            messages: [0, 1, 2].map(|room| (0..MESSAGES).map(|n| message(room, n)).collect()),
            wants: Wants::new().0,
            opened: Default::default(),
        }
    }

    /// Answers what a scene of them asks for, for as long as the app runs.
    pub fn answer(&self, wake: EventLoopProxy<Wake>) {
        let (asked, opened) = (self.wants.clone(), self.opened.clone());
        std::thread::spawn(move || {
            let mut sent = HashSet::new();
            loop {
                std::thread::sleep(ANSWER);
                let room = opened.lock().unwrap_or_else(PoisonError::into_inner).take();
                if room.is_some_and(|room| wake.send_event(Wake::Pace(Step::Room(room))).is_err()) {
                    return;
                }
                let list = asked.list();
                sent.retain(|path| list.contains(path));
                for path in list {
                    if sent.insert(path.clone()) {
                        let picture = picture(&path);
                        if wake
                            .send_event(Wake::Pace(Step::Picture(path, picture)))
                            .is_err()
                        {
                            return;
                        }
                    }
                }
            }
        });
    }

    /// The scene with the first of them open, still empty.
    pub fn scene(&self, width: u32, height: u32) -> ChatScene {
        let names = NAMES.map(String::from).to_vec();
        let mut scene = ChatScene::connected(width, height, "Klub".into(), "Ja".into(), names);
        scene.picture_wants(self.wants.clone());
        scene
    }

    /// A person opened a room, which is empty until [Rooms::answer] sends its
    /// messages.
    pub fn opened(&self, room: usize) {
        *self.opened.lock().unwrap_or_else(PoisonError::into_inner) = Some(room);
    }

    /// The messages of a room have come.
    pub fn fill(&self, room: usize, scene: &mut ChatScene) {
        let rows = self.messages[room].iter();
        scene.snapshot(room, rows.map(|m| session::row(m, "me")), true);
    }
}

fn message(room: usize, n: usize) -> Arc<Message> {
    let mut message = Message {
        id: format!("{room}-{n:04}"),
        channel_id: NAMES[room].into(),
        content: TEXTS[n * 7 % TEXTS.len()].into(),
        created_at: format!("2026-12-{:02}T{:02}:{:02}:00Z", 1 + n / 60, n % 24, n % 60),
        ..Default::default()
    };
    let who = n / 3 % PEOPLE.len();
    message.author.id = format!("person-{who}");
    message.author.display_name = PEOPLE[who].into();
    match (room, n % 6) {
        (0, 1 | 4) => {
            let moves = n % 12 == 4;
            let (width, height) = if moves { (480, 270) } else { (800, 600) };
            message.attachments = vec![Attachment {
                id: format!("{}-{n}", if moves { "moving" } else { "still" }),
                name: "niebo.webp".into(),
                size: 180_000,
                content_type: if moves { "image/gif" } else { "image/webp" }.into(),
                width: Some(width),
                height: Some(height),
                ..Default::default()
            }];
        }
        (1, 1) => message.content = CODE.into(),
        (1, 3 | 5) => {
            message.content = format!("https://mapy.example/noc/{n}");
            message.embeds = vec![Embed {
                url: message.content.clone(),
                domain: "mapy.example".into(),
                title: Some("Nocna wyprawa do obserwatorium".into()),
                description: Some("Spokojna trasa przez las. Długość 12 km.".into()),
                thumbnail_url: Some(format!("/assets/still-card-{n}")),
                ..Default::default()
            }];
        }
        _ => {}
    }
    Arc::new(message)
}

/// The picture at `path`, as the client hands one over: read, and no larger
/// than a message shows it.
fn picture(path: &str) -> Option<Picture> {
    let moves = path.contains("moving");
    let (width, height, count) = if moves { (480, 270, 12) } else { (800, 600, 1) };
    let seed = path
        .bytes()
        .fold(7_u32, |sum, b| sum.wrapping_mul(31) + u32::from(b));
    let frame = |n: u32| {
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let star = (x * 31 + y * 17 + seed) % 211 == 3;
                let sky = [30 + y / 5, 24 + (x + n * 20) % width / 6, 90 + seed % 90];
                let sky = sky.map(|c| if star { 240 } else { c as u8 });
                rgba.extend([sky[0], sky[1], sky[2], 255]);
            }
        }
        Frame {
            width,
            height,
            rgba,
            delay_ms: 80,
        }
    };
    Some(Picture {
        frames: (0..count).map(frame).collect(),
        whole: (width, height),
        ..Default::default()
    })
}
