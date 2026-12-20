use crate::*;
use stellarr_client::{
    chat_ops::{Op, ResultView},
    social::{Conversation, Encryption, Message as Private, Page, State, User, View},
};

fn channel(w: u32, h: u32) -> ChatScene {
    let mut c = ChatScene::connected(
        w,
        h,
        "Klub Nocny".into(),
        "Ada Nowak".into(),
        ["ogólny", "nocne-wypady"].map(String::from).to_vec(),
    );
    c.composer_permissions(
        ["sendMessages", "attachFiles", "mentionEveryone"]
            .map(String::from)
            .to_vec(),
    );
    c.status("Połączono");
    c.voice = Some(stellarr_client::voice::fixture());
    c.gif_update(stellarr_client::gifs::offline_ready());
    let rows = [
        ("0", "Emil Polak", "emil", "Kto idzie dziś na nocny spacer?"),
        ("1", "Mira Lis", "mira", "Ja! Spotkajmy się o 20:30."),
        ("2", "Ada Nowak", "ada", "Do zobaczenia przy bramie!"),
    ];
    c.snapshot(
        0,
        rows.iter().map(|(id, name, author, content)| Message {
            raw: None,
            id,
            name,
            author_id: author,
            created_at: "2026-12-19 17:40",
            own: *author == "ada",
            edited: false,
            likes: 0,
            liked: false,
            reply: None,
            content,
        }),
        false,
    );
    c
}

fn thread_rows() -> Vec<stellarr_client::Message> {
    (0..3)
        .map(|i| {
            let mut m = stellarr_client::Message {
                id: i.to_string(),
                content: ["Kto idzie dziś na nocny spacer?", "Ja!", "Do zobaczenia!"][i].into(),
                created_at: format!("2026-12-19T17:4{i}:00Z"),
                ..Default::default()
            };
            m.author.display_name = ["Emil Polak", "Mira Lis", "Ada Nowak"][i].into();
            m.author.id = format!("00000000-0000-4000-8000-{:012}", i + 1);
            m
        })
        .collect()
}

fn thread(w: u32, h: u32) -> ChatScene {
    let mut c = channel(w, h);
    c.open_thread(0, "0".into(), w < 1280);
    let Some(Action::Lookup(0, token, Some(Op::Thread(id)))) = c.take_action() else {
        panic!("thread lookup")
    };
    c.lookup_result(0, token, ResultView::Thread(id, thread_rows()));
    c
}

fn person(id: &str, name: &str) -> User {
    User {
        id: id.into(),
        username: id.into(),
        display_name: name.into(),
        ..Default::default()
    }
}

fn direct(w: u32, h: u32) -> ChatScene {
    let mut c = channel(w, h);
    c.open_social();
    c.take_action();
    let list = State {
        conversations: vec![Conversation {
            id: "dm".into(),
            peer: person("maja", "Maja Nowak"),
            unread: 0,
            encryption: Some(Encryption {
                state: "off".into(),
                requested_by_id: None,
                enabled_at: None,
                current_epoch_id: None,
            }),
        }],
        ..Default::default()
    };
    let messages = ["Masz jeszcze zdjęcia z wyprawy?", "Tak, zaraz wyślę."]
        .iter()
        .enumerate()
        .map(|(i, text)| Private {
            id: i.to_string(),
            channel_id: "dm".into(),
            author: if i == 0 {
                person("maja", "Maja Nowak")
            } else {
                person("ada", "Ada Nowak")
            },
            created_at: format!("2026-12-19T18:0{i}:00Z"),
            content: text.to_string(),
            encrypted: None,
            decrypted: false,
            system: None,
            attachments: vec![],
        })
        .collect();
    c.social_result(View::Conversation(
        list,
        "dm".into(),
        Page {
            messages,
            next_cursor: None,
        },
    ));
    c
}

#[test]
#[ignore = "writes channel, thread and direct composer previews to STELLARR_PREVIEW_DIR"]
fn preview_composer() {
    use std::io::Write;
    let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
    let typed =
        "Spotkajmy się o 20:30 przy bramie. Kto bierze statyw i zapasowe baterie do aparatu?";
    let long = (1..=12)
        .map(|n| format!("Wiersz {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    for (w, h) in [(320, 700), (680, 700), (1280, 800)] {
        for name in [
            "channel-empty",
            "channel-idle",
            "channel-typed",
            "channel-edit",
            "channel-long",
            "channel-coarse",
            "thread-empty",
            "thread-typed",
            "thread-long",
            "direct-empty",
            "direct-typed",
            "direct-long",
        ] {
            let mut c = match name.split('-').next() {
                Some("thread") => thread(w, h),
                Some("direct") => direct(w, h),
                _ => channel(w, h),
            };
            match name {
                "channel-idle" => {
                    c.event(Event::Blur, 0);
                }
                "channel-typed" => c.activate(Control::Reply(1)),
                "channel-edit" => c.activate(Control::Edit(2)),
                "channel-coarse" => c.pointer_coarse(true),
                _ => {}
            };
            if name.ends_with("typed") {
                c.event(Event::Text(typed.into()), 0);
                c.event(Event::Text("\nDrugi wiersz.".into()), 0);
            } else if name.ends_with("long") {
                c.event(Event::Text(long.clone()), 0);
            }
            let mut surface = Surface::new(w, h);
            c.draw(&mut surface);
            let mut out = std::io::BufWriter::new(
                std::fs::File::create(dir.join(format!("{name}-{w}.ppm"))).unwrap(),
            );
            write!(out, "P6\n{w} {h}\n255\n").unwrap();
            for p in surface.pixels().as_chunks::<4>().0 {
                out.write_all(&p[..3]).unwrap()
            }
        }
    }
}

#[test]
#[ignore = "times typing and frame recording in each composer"]
fn composer_cost() {
    use std::time::Instant;
    for (w, h) in [(1280, 800), (320, 700)] {
        for name in ["channel", "thread", "direct"] {
            let mut samples = Vec::with_capacity(100);
            for sample in 0..110 {
                let mut c = match name {
                    "thread" => thread(w, h),
                    "direct" => direct(w, h),
                    _ => channel(w, h),
                };
                c.event(
                    Event::Text("Spotkajmy się o 20:30 przy zachodniej bramie, potem ".into()),
                    0,
                );
                let mut recorder = Surface::recorder(w, h);
                let start = Instant::now();
                for i in 0..32 {
                    c.event(Event::Text(if i % 6 == 5 { " " } else { "a" }.into()), 0);
                    recorder.reset();
                    c.draw(&mut recorder);
                    std::hint::black_box(recorder.commands());
                }
                if sample >= 10 {
                    samples.push(start.elapsed().as_nanos() as f64 / 32_000.);
                }
            }
            samples.sort_unstable_by(f64::total_cmp);
            println!(
                "composer {name} {w}x{h}: p50 {:.1} µs, p95 {:.1} µs",
                samples[49], samples[94]
            );
        }
    }
}
