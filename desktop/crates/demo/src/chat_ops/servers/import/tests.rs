use super::*;
use stellarr_client::{Channel, chat_ops::servers::import::Report};

fn preview(n: usize) -> Preview {
    Preview {
        name: "Klub Nocny".into(),
        restricted_channels: 1,
        message_content: true,
        sections: vec![Channel {
            id: "9".into(),
            name: "Spotkania".into(),
        }],
        channels: (0..n)
            .map(|i| Entry {
                id: (10 + i).to_string(),
                name: ["ogólny", "pomoc", "Przy ognisku"]
                    .get(i)
                    .map_or_else(|| format!("kanał-{i}"), |s| s.to_string()),
                kind: if i == 2 { Kind::Voice } else { Kind::Text },
                section_id: Some("9".into()),
                has_own_messages: true,
                can_copy_history: i != 2,
            })
            .collect(),
    }
}
fn button(c: &ChatScene, step: Step) -> Option<usize> {
    c.tools
        .choices
        .iter()
        .position(|(_, p)| matches!(p,Pick::Import(s) if step==*s))
}
fn pick(c: &mut ChatScene, step: Step) {
    c.tools.selected = button(c, step).unwrap();
    c.event(Event::Key(Key::Enter), 0);
}
fn send(c: &mut ChatScene, step: Step) {
    pick(c, step);
    let action = c.take_action();
    assert!(matches!(
        action,
        Some(Action::Chat(0, Op::Servers(Request::Import(_))))
    ));
    assert!(!format!("{action:?}").contains("dummy"));
}
fn reply(c: &mut ChatScene, result: Result<View, String>) {
    let v = servers::View::Import(Box::new(Reply {
        nonce: c.tools.nonce.clone(),
        result,
    }));
    assert!(c.accepts_server_reply(0, &v, 100));
    c.chat_result(0, ResultView::Servers(v));
}
pub(super) fn scene(width: u32, height: u32) -> ChatScene {
    let mut c = ChatScene::connected(
        width,
        height,
        "Stellarr".into(),
        "Ada".into(),
        vec!["ogólny".into()],
    );
    let entry = super::super::import_entry();
    c.tools.show("", "", vec![entry]);
    send(&mut c, Latest);
    reply(&mut c, Ok(View::Job(None)));
    c
}
fn sources(c: &mut ChatScene) {
    c.event(Event::Text("dummy.secret".into()), 0);
    assert_eq!(c.tools.edit.body, "•".repeat(12));
    assert!(c.rooms[0].draft.body.is_empty());
    send(c, Fetch);
    reply(
        c,
        Ok(View::Sources(Catalog {
            servers: vec![Channel {
                id: "5".into(),
                name: "Klub Nocny".into(),
            }],
            install_url: "https://discord.com/oauth2/authorize?client_id=5".into(),
        })),
    );
}
pub(super) fn connect(c: &mut ChatScene, n: usize) {
    sources(c);
    pick(c, Source(0));
    send(c, Load);
    reply(c, Ok(View::Preview(preview(n))));
}
fn job(state: State) -> Status {
    Status {
        id: new_message_id(),
        state,
        name: "Klub Nocny".into(),
        server_id: None,
        total_sources: Some(2),
        completed_sources: 1,
        channels_imported: 2,
        sections_imported: 1,
        history_requested: true,
        pending_attachments: 0,
        report: None,
        error: None,
    }
}
#[test]
fn permissions_selection_confirmation_and_polling() {
    let mut c = scene(320, 700);
    connect(&mut c, 3);
    pick(&mut c, Section(0));

    pick(&mut c, History);
    pick(&mut c, Review);
    assert_eq!(c.tools.error, problem("discord-history-restricted"));

    pick(&mut c, Toggle(2));
    send(&mut c, Refresh);
    let mut p = preview(1);
    p.message_content = false;
    reply(&mut c, Ok(View::Preview(p)));
    assert_eq!(c.tools.import.as_ref().unwrap().selected.len(), 1);

    assert!(button(&c, History).is_none());
    pick(&mut c, Structure);
    pick(&mut c, Review);
    assert_eq!(button(&c, Channels), Some(0));
    assert!(c.take_action().is_none());
    send(&mut c, Start);
    reply(&mut c, Err(String::new()));
    assert!(button(&c, Start).is_none());
    assert!(c.tools.import.as_ref().unwrap().secret.is_empty());
    assert!(c.poll_import(4099).is_none());
    assert!(c.poll_import(4100).is_some());
    reply(&mut c, Ok(View::Job(Some(job(State::Running)))));
    assert!(c.poll_import(1600).is_some());
    reply(&mut c, Ok(View::Job(Some(job(State::Failed)))));
    pick(&mut c, Discard);
    assert_eq!(button(&c, Progress), Some(0));
    assert!(c.take_action().is_none());
    send(&mut c, Delete);
    reply(&mut c, Ok(View::Discarded));
    assert!(button(&c, Fetch).is_some());
}
#[test]
fn close_reopen_ignores_late_result_and_repair_never_discards() {
    let mut c = scene(1280, 800);
    c.event(Event::Text("dummy".into()), 0);
    send(&mut c, Fetch);
    let stale = servers::View::Import(Box::new(Reply {
        nonce: c.tools.nonce.clone(),
        result: Err("access".into()),
    }));
    c.event(Event::Key(Key::Escape), 0);
    assert!(c.tools.import.is_none());
    let entry = super::super::import_entry();
    c.tools.show("", "", vec![entry]);
    send(&mut c, Latest);
    c.chat_result(0, ResultView::Servers(stale));
    assert!(c.tools.busy);
    let mut j = job(State::Completed);
    j.report = Some(Report {
        messages: 23,
        skipped_messages: 2,
        messages_missing_attachments: 1,
    });
    j.pending_attachments = 1;
    reply(&mut c, Ok(View::Job(Some(j))));
    assert!(button(&c, Discard).is_none());
    pick(&mut c, Resume);
    c.event(Event::Text("dummy".into()), 0);
    send(&mut c, Retry);
    reply(&mut c, Err("access".into()));
    assert!(c.tools.import.as_ref().unwrap().secret.is_empty());
    assert!(button(&c, Latest).is_some());
}
#[test]
fn filter_date_and_threads() {
    let mut c = scene(320, 700);
    connect(&mut c, 3);
    pick(&mut c, Search);
    c.event(Event::Text("POM".into()), 0);

    pick(&mut c, All);
    pick(&mut c, Since);
    c.event(Event::Text("2024-02-29".into()), 0);
    pick(&mut c, Date);
    pick(&mut c, Threads);
    let plan = c.tools.import.as_ref().unwrap().options().unwrap();
    assert!(!plan.include_threads);
    assert_eq!(plan.channel_ids, ["11"]);
    assert!(matches!(plan.history, Mode::Since { .. }));
}
#[test]
#[ignore = "local CPU timing and optional synthetic PPM captures"]
fn preview_cost() {
    use std::io::Write;
    use std::time::Instant;
    crate::language::sign_in(crate::language::Locale::Pl);
    if let Some(dir) = std::env::var_os("STELLARR_IMPORT_PPM") {
        for (width, height) in [(320, 700), (1280, 800)] {
            let mut c = scene(width, height);
            for stage in [
                "connect",
                "sources",
                "channels",
                "history",
                "review",
                "running",
                "failed",
                "resume",
                "completed",
            ] {
                if stage == "sources" {
                    sources(&mut c)
                }
                if stage == "history" {
                    pick(&mut c, All);
                    pick(&mut c, Toggle(2));
                    pick(&mut c, History);
                    c.event(Event::Key(Key::PageDown), 0);
                }
                if stage == "running" {
                    send(&mut c, Start);
                    reply(&mut c, Ok(View::Job(Some(job(State::Running)))))
                }
                if stage == "failed" {
                    send(&mut c, Poll);
                    let mut j = job(State::Failed);
                    j.error = Some("discord-interrupted".into());
                    reply(&mut c, Ok(View::Job(Some(j))))
                }
                if stage == "resume" {
                    pick(&mut c, Resume)
                }
                if stage == "completed" {
                    c.event(Event::Text("dummy".into()), 0);
                    send(&mut c, Retry);
                    let mut j = job(State::Completed);
                    j.completed_sources = 2;
                    j.report = Some(Report {
                        messages: 25,
                        skipped_messages: 2,
                        messages_missing_attachments: 1,
                    });
                    j.pending_attachments = 1;
                    reply(&mut c, Ok(View::Job(Some(j))))
                }

                if stage == "channels" {
                    send(&mut c, Load);
                    reply(&mut c, Ok(View::Preview(preview(3))))
                }
                if stage == "review" {
                    pick(&mut c, Review)
                }
                let mut surface = crate::Surface::new(width, height);
                c.draw(&mut surface);
                let path = std::path::Path::new(&dir).join(format!("native-{stage}-{width}.ppm"));
                let mut out = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
                writeln!(out, "P6\n{width} {height}\n255").unwrap();
                for pixel in surface.pixels().as_chunks::<4>().0 {
                    out.write_all(&pixel[..3]).unwrap()
                }
            }
        }
    }
    let mut c = scene(1280, 800);
    connect(&mut c, 500);
    let mut samples = vec![];
    for i in 0..110 {
        let t = Instant::now();
        pick(&mut c, All);
        if i >= 10 {
            samples.push(t.elapsed().as_micros())
        }
    }
    samples.sort_unstable();
    println!(
        "500 channels toggle visible + rebuild rows, microseconds, n=100 after 10 warmups: p50 {} p95 {} max {}",
        samples[49], samples[94], samples[99]
    )
}
