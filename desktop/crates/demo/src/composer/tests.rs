use super::{
    Fit,
    voice::tests::{take, tape},
};
use crate::*;
use stellarr_client::{
    chat_ops::{Op, ResultView},
    social::{Conversation, Encryption, Message as Private, Page, State, User, View},
};

pub(super) fn channel(w: u32, h: u32) -> ChatScene {
    let mut c = ChatScene::writing(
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

pub(super) fn thread(w: u32, h: u32) -> ChatScene {
    let mut c = channel(w, h);
    read_thread(&mut c);
    c.thread_field_focus();
    c
}
fn read_thread(c: &mut ChatScene) {
    c.open_thread(0, "0".into(), c.geometry.w < 1280);
    let Some(Action::Lookup(0, token, Some(Op::Thread(id)))) = c.take_action() else {
        panic!("thread lookup")
    };
    c.lookup_result(0, token, ResultView::Thread(id, thread_rows()));
}
/// Ada rewrites what she wrote last, in the channel or in the thread.
fn rewriting(w: u32, h: u32) -> ChatScene {
    let mut c = channel(w, h);
    c.open_inline_edit(2);
    c
}
fn rewriting_a_reply(w: u32, h: u32) -> ChatScene {
    let mut c = channel(w, h);
    c.me_id(thread_rows()[2].author.id.clone());
    read_thread(&mut c);
    c.open_thread_edit("2");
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
            last_message: None,
            held: false,
            program: None,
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
    c.give_field_keys(true);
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
            "channel-format",
            "channel-tape",
            "channel-take",
            "channel-fault",
            "thread-empty",
            "thread-take",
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
                "channel-idle" => c.focus.focused = None,
                "channel-typed" => c.activate(Control::Reply(1)),
                "channel-edit" => c.activate(Control::Edit(2)),
                "channel-coarse" => {
                    c.pointer_coarse(true);
                }
                "channel-format" => {
                    c.event(Event::Text("Pogrubię to".into()), 0);
                    c.activate(Control::Format)
                }
                "channel-tape" => tape(&mut c, None),
                "channel-take" | "thread-take" => take(&mut c),
                "channel-fault" => c.activate(Control::Record),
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

pub(super) fn press(c: &mut ChatScene, r: Rect) {
    c.event(
        Event::Move(r.x + r.width as i32 / 2, r.y + r.height as i32 / 2),
        0,
    );
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
}

pub(super) fn tap(c: &mut ChatScene, key: Control) {
    let r = rect(c, key).unwrap_or_else(|| panic!("{key:?} is not shown"));
    press(c, r)
}

pub(super) fn rect(c: &ChatScene, key: Control) -> Option<Rect> {
    c.controls().into_iter().find(|p| p.0 == key).map(|p| p.1)
}

fn slots(c: &ChatScene) -> Vec<Control> {
    c.geometry.slots.iter().map(|p| p.0).collect()
}

#[test]
fn channel_row_keeps_web_order_sizes_and_send_rule() {
    use Control::*;
    for (w, coarse) in [(320, false), (680, false), (1280, false), (1280, true)] {
        let mut c = channel(w, 700);
        c.pointer_coarse(coarse);
        let touch = w < 768 || coarse;
        let (size, plus) = if touch { (44, 44) } else { (34, 30) };
        // Send grows for a finger, not for a narrow window.
        let go = if coarse { 44 } else { 34 };
        let check = |c: &ChatScene| {
            let g = &c.geometry;
            let centre = g.field.y + g.field.height as i32 / 2;
            let mut row = vec![(Attach, g.lead)];
            row.extend(g.slots.iter().copied());
            if let Some(r) = rect(c, Send) {
                row.push((Send, r));
            }
            for (i, &(key, r)) in row.iter().enumerate() {
                let side = match key {
                    Attach => plus,
                    Send => go,
                    _ => size,
                };
                assert_eq!((r.width, r.height), (side, side), "{key:?} at {w}");
                assert_eq!(r.intersection(g.field), Some(r), "{key:?} at {w}");
                assert!(r.intersection(g.text).is_none(), "{key:?} at {w}");
                assert!((r.y + r.height as i32 / 2 - centre).abs() <= 1, "{key:?}");
                if let Some(&(_, before)) = i.checked_sub(1).map(|j| &row[j]) {
                    assert!(before.x + before.width as i32 <= r.x, "{key:?} at {w}");
                }
            }
        };
        assert!(rect(&c, Send).is_none(), "{w}: nothing to send");
        if touch {
            assert_eq!(slots(&c), [Emoji, Record]);
            assert_eq!(c.geometry.field.height, if coarse { 60 } else { 62 });
        } else {
            assert_eq!(slots(&c), [Format, CodeMode, Gif, Emoji, Record]);
            assert_eq!(c.geometry.field.height, 54);
        }
        check(&c);
        let empty = c.geometry.text.width;
        c.event(Event::Text("Wychodzę o ósmej".into()), 0);
        assert!(rect(&c, Send).is_some());
        if touch {
            assert_eq!(slots(&c), [Emoji], "the microphone gives way to send");
            assert!(
                c.geometry.text.width >= 120,
                "{w}: {}",
                c.geometry.text.width
            );
        } else {
            assert_eq!(slots(&c), [Format, CodeMode, Gif, Emoji, Record]);
            assert!(c.geometry.text.width < empty);
        }
        check(&c);
        // A message is edited where it is; the composer keeps its buttons.
        let before = slots(&c);
        c.activate(Edit(2));
        assert!(c.room().messages[2].edit.is_some());
        assert_eq!(slots(&c), before);
    }
}

#[test]
fn composer_grows_to_eight_rows_or_a_third_of_the_window() {
    let lines = (1..=12)
        .map(|n| format!("Wiersz {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    for (h, most) in [(800, 192), (400, 132)] {
        let mut c = channel(1280, h);
        let bottom = c.geometry.field.y + c.geometry.field.height as i32;
        let viewport = c.geometry.viewport.height;
        c.event(Event::Text("Jeden\nDwa".into()), 0);
        assert_eq!(
            c.geometry.field.height,
            composer::box_height(60, Fit::default())
        );
        assert_eq!(c.geometry.text.height, 60);
        c.event(Event::Text(lines.clone()), 0);
        let g = &c.geometry;
        assert_eq!(
            g.field.height,
            composer::box_height(most, Fit::default()),
            "{h}"
        );
        assert_eq!(g.text.height, most);
        assert_eq!(
            g.field.y + g.field.height as i32,
            bottom,
            "the box grows upwards"
        );
        assert_eq!(viewport - g.viewport.height, g.field.height - 54);
        assert!(g.text.y >= g.field.y && g.text.y + g.text.height as i32 <= bottom);
    }
}

#[test]
fn format_popover_applies_one_style_and_closes_like_web() {
    use Control::*;
    let mut c = channel(1280, 800);
    c.event(Event::Text("ważne".into()), 0);
    c.event(Event::Key(Key::SelectAll), 0);
    let field = c.geometry.field;
    tap(&mut c, Format);
    assert!(c.shell.format);
    assert_eq!(c.focus.focused, Some(Format));
    assert_eq!(c.geometry.field, field, "the popover floats above the box");
    let rects = c.format_rects();
    let keys: Vec<_> = rects.iter().map(|p| p.0).collect();
    assert_eq!(
        keys,
        [
            Style(Key::Bold),
            Style(Key::Italic),
            Style(Key::Strike),
            Spoiler,
            Style(Key::Code)
        ]
    );
    let pop = c.format_pop().unwrap();
    assert_eq!((pop.width, pop.height), (183, 42));
    assert_eq!(pop.y + pop.height as i32, field.y);
    assert_eq!(pop.x + pop.width as i32, field.x + field.width as i32);
    assert!(pop.intersection(c.geometry.viewport).is_some());
    press(&mut c, rects[0].1);
    assert!(!c.shell.format, "applying a style closes the popover");
    assert_eq!(c.focus.focused, Some(Input));
    assert_eq!(c.room().draft.body, "**ważne**");
    tap(&mut c, Format);
    let v = c.geometry.viewport;
    press(&mut c, Rect::new(v.x + 40, v.y + 40, 2, 2));
    assert!(!c.shell.format, "a press elsewhere closes it");
    tap(&mut c, Format);
    tap(&mut c, Format);
    assert!(!c.shell.format, "the button toggles it");
    c.activate(Format);
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.shell.format);
    assert_eq!(
        c.room().draft.body,
        "**ważne**",
        "Escape closes before it clears"
    );
}

#[test]
fn reply_bar_names_the_author_and_cancels() {
    use Control::*;
    for w in [320, 1280] {
        let mut c = channel(w, 700);
        c.activate(Reply(1));
        let g = &c.geometry;
        let (side, high) = if w < 768 { (44, 60) } else { (24, 40) };
        let bar = Rect::new(g.field.x, g.field.y - 6 - high, g.field.width, high as u32);
        assert_eq!(c.over_bar(), bar.y);
        // The messages end over the bar, as they did over the field.
        let plain = channel(w, 700);
        let v = g.viewport.height + high as u32 + 6;
        assert_eq!(plain.geometry.viewport.height, v);
        let cancel = rect(&c, Cancel).unwrap();
        assert_eq!((cancel.width, cancel.height), (side, side));
        assert_eq!(cancel.y - bar.y, 8);
        assert_eq!(cancel.x + side as i32 + 11, bar.x + bar.width as i32);
        let mut s = Surface::recorder(w, 700);
        c.draw(&mut s);
        press(&mut c, cancel);
        assert!(c.room().mode.is_none());
    }
}

#[test]
fn touch_plus_sheet_offers_formatting_code_and_gifs() {
    let mut c = channel(320, 700);
    let find = |c: &mut ChatScene, name: &str| {
        c.activate(Control::Attach);
        assert!(c.plus_open());
        c.event(Event::Text(name.into()), 0);
        assert!(c.focus_command_sheet(crate::suggestions::Stop::Entry(0)));
        c.event(Event::Key(Key::Enter), 0);
        assert!(!c.plus_open());
    };
    find(&mut c, "code");
    assert!(c.room().draft.is_code());
    // Code has a file and a GIF in its row, as a slash writes one there.
    use Control::*;
    assert_eq!(slots(&c), [CodeMode, Attach, Gif, Record]);
    c.activate(Control::CodeMode);
    find(&mut c, web!("composer.format"));
    assert!(c.shell.format);
    let r = c.format_rects()[0].1;
    assert_eq!((r.width, r.height), (44, 44));
}

#[test]
fn prose_wraps_between_words_and_long_words_still_fit() {
    let mut c = channel(320, 700);
    let text = "Spotkajmy się o 20:30 przy bramie. Kto bierze statyw?";
    c.event(Event::Text(text.into()), 0);
    let r = c.geometry.text;
    let hand = c.channel_hand(320);
    let lines = c.room().draft.lines(r.width, hand);
    assert!(lines.len() > 2, "{lines:?}");
    for pair in lines.windows(2) {
        assert!(
            text[..pair[0].end].ends_with(' '),
            "{:?}",
            &text[pair[0].clone()]
        );
        assert!(hand.measure(text[pair[0].clone()].trim_end()) <= r.width);
    }
    let long = "a".repeat(80);
    let mut d = Draft::default();
    d.insert(&long);
    let lines = d.lines(r.width, hand);
    assert!(lines.len() > 1);
    assert!(
        lines
            .iter()
            .all(|l| hand.measure(&long[l.clone()]) <= r.width)
    );
    assert_eq!(lines.iter().map(|l| l.len()).sum::<usize>(), long.len());
}

fn thread_slots(c: &ChatScene) -> Vec<Control> {
    let r = c.thread_rect();
    c.thread_box(r).slots.iter().map(|p| p.0).collect()
}

#[test]
fn thread_composer_shares_the_channel_row_and_grows_over_the_transcript() {
    use Control::*;
    for w in [320, 680, 1280] {
        let mut c = thread(w, 700);
        let r = c.thread_rect();
        let touch = w < 768;
        let hand = c.message_hand(w);
        let high = |rows| composer::box_height(hand.tall(rows), c.fit());
        let (one, three) = (high(1), high(3));
        let laid = c.thread_box(r);
        assert_eq!(laid.frame.x, r.x + 16);
        assert_eq!(
            laid.frame.y + laid.frame.height as i32,
            r.y + r.height as i32 - 16
        );
        assert_eq!(laid.frame.height, one);
        assert!(laid.send.is_none());
        if touch {
            assert_eq!(thread_slots(&c), [Emoji, Record]);
        } else {
            assert_eq!(thread_slots(&c), [Format, CodeMode, Gif, Emoji, Record]);
        }
        let body = c.thread_body();
        assert_eq!(body.y + body.height as i32, laid.frame.y - 8);
        c.event(Event::Text("Jeden\nDwa\nTrzy".into()), 0);
        let grown = c.thread_box(r);
        assert_eq!(grown.frame.height, three);
        assert_eq!(c.thread_body().height, body.height - (three - one));
        assert!(grown.send.is_some());
        if touch {
            assert_eq!(thread_slots(&c), [Emoji], "{w}");
        }
        let centre = grown.frame.y + grown.frame.height as i32 / 2;
        let side = if touch { 44 } else { 34 };
        let mut row: Vec<_> = grown.slots.iter().map(|p| (p.1, side)).collect();
        row.push((grown.send.unwrap(), 34));
        for (b, side) in row {
            assert_eq!((b.width, b.height), (side, side));
            assert!((b.y + b.height as i32 / 2 - centre).abs() <= 1);
            assert_eq!(b.intersection(grown.frame), Some(b));
            assert!(b.intersection(grown.text).is_none());
        }
        assert_eq!(c.thread_editor().unwrap().0, grown.text);
    }
}

#[test]
fn thread_actions_turn_code_on_open_gifs_and_wrap_spoilers() {
    use Control::*;
    let mut c = thread(1280, 800);
    let r = c.thread_rect();
    let at = |c: &ChatScene, key| {
        let b = c.thread_box(r);
        b.slots.iter().find(|p| p.0 == key).unwrap().1
    };
    let code = at(&c, CodeMode);
    press(&mut c, code);
    assert!(c.thread_draft().unwrap().is_code() && !c.tools.is_open());
    assert_eq!(thread_slots(&c), [CodeMode, Attach, Gif, Record]);
    let code = at(&c, CodeMode);
    press(&mut c, code);
    assert!(!c.thread_draft().unwrap().is_code());
    let gif = at(&c, Gif);
    press(&mut c, gif);
    assert!(c.gifs.open());
    c.event(Event::Key(Key::Escape), 0);
    c.event(Event::Text("sekret".into()), 0);
    c.event(Event::Key(Key::SelectAll), 0);
    let format = at(&c, Format);
    press(&mut c, format);
    let bar = c.thread_format(&c.thread_box(r));
    assert!(
        composer::bar_area(&bar).y + composer::bar_area(&bar).height as i32
            <= c.thread_box(r).frame.y
    );
    press(&mut c, bar[3].1);
    assert_eq!(c.thread_draft().unwrap().body, "||sekret||");
}

#[test]
fn direct_row_keeps_lines_and_shows_send_only_with_something_to_send() {
    for w in [320, 680, 1280] {
        let mut c = direct(w, 700);
        let touch = w < 768;
        let (frame, send, slots, _, bottom) = c.dm_probe();
        let (x, width) = c.dm_area();
        assert_eq!((frame.x, frame.width), (x, width), "the row spans the area");
        let two = composer::box_height(c.dm_hand().tall(2), c.fit());
        assert!(frame.height <= two, "{w}");
        assert_eq!(frame.y + frame.height as i32, 700 - 12);
        assert!(send.is_none());
        if touch {
            assert_eq!(slots, ["emoji", "mic"], "the rest is in the sheet");
        } else {
            assert_eq!(slots, ["format", "code", "emoji", "mic"]);
        }
        c.event(Event::Text("Hej".into()), 0);
        c.event(Event::Text("\n".into()), 0);
        c.event(Event::Text("druga".into()), 0);
        let (grown, send, _, body, lifted) = c.dm_probe();
        assert_eq!(body, "Hej\ndruga", "Shift+Enter keeps the line");
        assert_eq!(grown.height, two);
        assert_eq!(
            bottom - lifted,
            (grown.height - frame.height) as i32,
            "the transcript moves with the row"
        );
        let send = send.expect("send appears with text");
        assert_eq!(send.intersection(grown), Some(send));
        c.event(Event::Key(Key::Enter), 0);
        assert!(matches!(c.take_action(), Some(Action::Social(_))), "{w}");
    }
}

#[test]
fn plus_field_actions_and_send_are_read_in_web_order() {
    use Control::*;
    let mut c = channel(1280, 800);
    c.event(Event::Text("Dobranoc".into()), 0);
    let from = |c: &ChatScene, on: Control| {
        let order = crate::accessibility::reading_order(c);
        let at = order.iter().position(|&c| c == on).unwrap();
        order[at..].to_vec()
    };
    let web = [Attach, Input, Format, CodeMode, Gif, Emoji, Record, Send];
    assert_eq!(from(&c, Attach)[..8], web);
    c.activate(Format);
    assert_eq!(from(&c, Send)[1], Style(Key::Bold));
}

#[test]
fn up_in_an_empty_draft_edits_the_latest_own_message() {
    let mut c = channel(1280, 800);
    c.event(Event::Text("szkic".into()), 0);
    c.event(Event::Key(Key::Up), 0);
    assert!(c.room().mode.is_none(), "a draft keeps Up for the caret");
    c.event(Event::Key(Key::SelectAll), 0);
    c.event(Event::Key(Key::Backspace), 0);
    c.event(Event::Key(Key::Up), 0);
    // The message opens in place; the composer's draft stays as it was.
    let edit = c.room().messages[2].edit.as_ref().expect("editor");
    assert_eq!(edit.draft.body, "Do zobaczenia przy bramie!");
    assert_eq!(c.focus.focused, Some(Control::EditField(2)));
    assert_eq!(c.room().draft.body, "");
    c.event(Event::Key(Key::Escape), 0);
    assert!(c.room().messages[2].edit.is_none());
    assert_eq!(c.focus.focused, Some(Control::Input));
}

#[test]
fn escape_closes_the_formatting_bar_and_leaves_the_reply() {
    let mut c = channel(1280, 800);
    c.activate(Control::Reply(1));
    c.activate(Control::Format);
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.shell.format);
    assert_eq!(c.focus.focused, Some(Control::Format), "back on its button");
    assert!(matches!(c.room().mode, Some(Mode::Reply(..))));
    // The web's composer keeps a reply and the keyboard on Escape; its own
    // button gives the reply up.
    c.focus.focused = Some(Control::Input);
    c.event(Event::Key(Key::Escape), 0);
    assert!(matches!(c.room().mode, Some(Mode::Reply(..))));
    assert_eq!(c.focus.focused, Some(Control::Input));
}

#[test]
fn direct_row_moves_the_caret_by_line() {
    let mut c = direct(1280, 700);
    c.event(Event::Text("Hej\ndruga".into()), 0);
    c.event(Event::Key(Key::Up), 0);
    c.event(Event::Key(Key::Home), 0);
    c.event(Event::Text(">".into()), 0);
    assert_eq!(c.dm_probe().3, ">Hej\ndruga");
    c.event(Event::Key(Key::Down), 0);
    c.event(Event::Key(Key::End), 0);
    c.event(Event::Text("!".into()), 0);
    assert_eq!(c.dm_probe().3, ">Hej\ndruga!");
}

#[test]
fn line_memo_follows_text_hand_and_width() {
    let memo = super::LineMemo::default();
    let mut d = Draft::default();
    let hand = Hand::PLAIN;
    let (wide, narrow) = (400, 60);
    assert_eq!(memo.count(&d, wide, hand), 1);
    d.insert("jeden dwa trzy cztery");
    assert_eq!(memo.count(&d, wide, hand), 1);
    let prose = memo.count(&d, narrow, hand);
    assert!(prose > 1);
    assert_eq!(prose, d.lines(narrow, hand).len());
    d.code.on = true;
    let source = hand.source(&d, false);
    assert_eq!(
        memo.count(&d, narrow, source),
        d.lines(narrow, source).len()
    );
    d.code.on = false;
    d.insert("\npięć");
    assert_eq!(memo.count(&d, narrow, hand), prose + 1);
}

#[test]
fn composer_buttons_carry_the_web_labels() {
    use Control::*;
    let labels = |c: &ChatScene| -> Vec<String> {
        crate::accessibility::Snapshot::new(1., None, Some(c))
            .items
            .iter()
            .filter_map(|i| i.node.label().map(str::to_owned))
            .collect()
    };
    let mut c = channel(1280, 800);
    c.event(Event::Text("a".into()), 0);
    tap(&mut c, Format);
    assert!(slots(&c).contains(&Record));
    let shown = labels(&c);
    for key in [
        web!("composer.send"),
        web!("composer.commands.open"),
        web!("composer.recordVoice"),
        web!("emoji.open"),
        web!("composer.format"),
        web!("composer.sendAsCode"),
        web!("composer.formatBold"),
        web!("composer.formatItalic"),
        web!("composer.formatStrike"),
        web!("composer.formatSpoiler"),
        web!("composer.formatCode"),
    ] {
        assert!(shown.iter().any(|l| l == key), "{key}");
    }
    c.event(Event::Key(Key::Escape), 0);
    c.activate(Reply(1));
    assert!(labels(&c).iter().any(|l| l == web!("composer.cancelReply")));
    c.activate(Delete(2));
    assert!(labels(&c).iter().any(|l| l == web!("common.remove")));
}

#[test]
fn a_refused_message_says_why_under_the_box_until_one_writes_on() {
    use crate::accessibility::Snapshot;
    crate::language::sign_in(crate::language::Locale::Pl);
    let mut c = channel(1280, 800);
    let (field, viewport) = (c.geometry.field, c.geometry.viewport);
    c.event(Event::Text("Hej".into()), 0);
    c.event(Event::Key(Key::Enter), 0);
    assert!(matches!(c.take_action(), Some(Action::Send(..))));
    // Nothing is said while it is on its way.
    assert_eq!(c.geometry.viewport, viewport);
    c.finish_send(0, Some("offline"));
    // One line of 18 px and the 6 px over it lift the box.
    assert_eq!(c.geometry.field.y, field.y - 24);
    assert_eq!(c.geometry.viewport.height, viewport.height - 24);
    assert!(c.live.as_ref().unwrap().notice.is_empty());
    let read = |c: &ChatScene| {
        let tree = Snapshot::new(1., None, Some(c));
        let why = Some(web!("composer.sendFailed"));
        tree.items.iter().any(|i| i.node.label() == why)
    };
    assert!(read(&c));
    c.event(Event::Text("!".into()), 0);
    assert_eq!(c.geometry.field, field);
    assert!(!read(&c));
    assert_eq!(c.room().draft.body, "Hej!");
}

#[test]
fn a_refused_reply_says_why_under_the_threads_box() {
    let mut c = thread(1280, 800);
    let frame = |c: &ChatScene| c.thread_box(c.thread_rect()).frame;
    let before = frame(&c);
    c.event(Event::Text("Hej".into()), 0);
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.take_action().is_some());
    c.finish_send(0, Some("offline"));
    // The panel is narrow: two lines.
    let lifted = before.y - frame(&c).y;
    assert_eq!((lifted - 6) % 18, 0);
    assert!(lifted >= 24);
    c.event(Event::Text("!".into()), 0);
    assert_eq!(frame(&c), before);
}

#[test]
fn words_not_kept_here_say_so_while_there_are_any() {
    use crate::drafts::Spot;
    let mut c = channel(1280, 800);
    let field = c.geometry.field;
    c.event(Event::Text("Hej".into()), 0);
    c.draft_saved(Spot::Room(0), false);
    assert_eq!(c.field_told(), web!("pwa.draftFailed"));
    let lifted = c.geometry.field;
    assert!(lifted.y < field.y);
    // Writing on moves nothing; what a send was refused for says more.
    c.event(Event::Text("!".into()), 0);
    assert_eq!(c.geometry.field, lifted);
    c.refuse(0, web!("composer.sendFailed"));
    assert_eq!(c.field_told(), web!("composer.sendFailed"));
    c.event(Event::Key(Key::SelectAll), 0);
    c.event(Event::Key(Key::Backspace), 0);
    assert_eq!((c.field_told(), c.geometry.field), ("", field));
    // Files alone are a draft too.
    c.event(Event::Drop("a.png".into()), 0);
    c.draft_saved(Spot::Room(0), false);
    assert_eq!(c.field_told(), web!("pwa.draftFailed"));
    // Kept after all, it goes.
    c.draft_saved(Spot::Room(0), true);
    assert_eq!(c.field_told(), "");

    let mut c = thread(1280, 800);
    let frame = |c: &ChatScene| c.thread_box(c.thread_rect()).frame;
    let before = frame(&c);
    c.event(Event::Text("Hej".into()), 0);
    let root = c.panel.thread_place().unwrap().1.to_owned();
    c.draft_saved(Spot::Thread(0, &root), false);
    let lifted = frame(&c);
    assert!(lifted.y < before.y);
    c.event(Event::Text("!".into()), 0);
    assert_eq!(frame(&c), lifted);
    c.draft_saved(Spot::Thread(0, &root), true);
    assert_eq!(frame(&c), before);
}

/// The message field on screen: the box of its words, how they are set and
/// the draft.
fn message_field(c: &ChatScene) -> (Rect, Hand, &Draft) {
    let w = c.geometry.w;
    let rewritten = c.thread_edit_open().or_else(|| c.inline_edit_open());
    if let Some((r, edit)) = rewritten {
        (r, edit.hand(), &edit.draft)
    } else if c.social.open {
        let (r, hand) = c.dm_words().unwrap();
        (r, hand, c.talk_draft())
    } else if let Some(draft) = c.thread_draft() {
        let r = c.thread_box(c.thread_rect()).text;
        (r, c.draft_hand(draft, w), draft)
    } else {
        (c.geometry.text, c.channel_hand(w), &c.room().draft)
    }
}

#[test]
fn presses_in_a_row_take_words_and_lines_in_every_message_field() {
    for open in [channel, thread, direct] {
        let mut c = open(1280, 800);
        c.event(Event::Text("Ada pisze do Emila\ni do mnie".into()), 0);
        let picked = |c: &ChatScene| {
            let draft = message_field(c).2;
            draft.body[draft.selection()].to_owned()
        };
        // The pointer goes onto the letter after `before` in the `i`th line.
        let over = |c: &mut ChatScene, i: usize, before: &str| {
            let (r, hand, draft) = message_field(c);
            let (_, x, y) = draft.drawn(r, hand)[i].clone();
            let x = x + hand.measure(before) as i32 + 2;
            c.event(Event::Move(x, y + 6), 0);
        };
        let press = |c: &mut ChatScene, now| {
            c.event(Event::Up, now);
            c.event(Event::Down, now);
        };
        over(&mut c, 0, "Ada pi");
        press(&mut c, 1000);
        assert_eq!(picked(&c), "");
        press(&mut c, 1200);
        assert_eq!(picked(&c), "pisze");
        // Held on, it takes whole words and never lets go of the first.
        over(&mut c, 1, "i ");
        assert_eq!(picked(&c), "pisze do Emila\ni do");
        over(&mut c, 0, "A");
        assert_eq!(picked(&c), "Ada pisze");
        c.event(Event::Up, 1300);
        // Shift goes on from there, as the selection was made.
        c.hold_shift(true);
        over(&mut c, 0, "Ada pisze do E");
        press(&mut c, 3000);
        assert_eq!(picked(&c), "pisze do Emila");
        c.hold_shift(false);
        over(&mut c, 0, "Ada pi");
        for now in [5000, 5100, 5200] {
            press(&mut c, now)
        }
        assert_eq!(picked(&c), "Ada pisze do Emila\n");
        c.event(Event::Up, 5300);
    }
}

#[test]
fn the_bar_of_a_long_draft_is_dragged_in_every_message_field() {
    for open in [channel, thread, direct, rewriting, rewriting_a_reply] {
        let mut c = open(1280, 800);
        c.event(Event::Text("wiersz\n".repeat(30)), 0);
        // The box of the words and where the first of them stands.
        let words = |c: &ChatScene| {
            let (r, hand, draft) = message_field(c);
            (r, draft.drawn(r, hand)[0].2)
        };
        let (r, end) = words(&c);
        // The caret is after the last line, so the thumb is near the foot.
        let (x, y) = (r.x + r.width as i32 - 4, r.y + r.height as i32 - 8);
        c.event(Event::Move(x - 60, y), 0);
        assert_eq!(c.cursor(), Cursor::Text);
        assert!(c.event(Event::Move(x, y), 0), "its mark lights up");
        assert_eq!(c.cursor(), Cursor::Default);
        c.event(Event::Down, 0);
        c.event(Event::Move(x - 300, y - 40), 0);
        let (_, up) = words(&c);
        assert!(up > end);
        assert_eq!(c.cursor(), Cursor::Default);
        c.event(Event::Up, 0);
        c.event(Event::Move(x - 60, y), 0);
        assert_eq!((words(&c).1, c.cursor()), (up, Cursor::Text));
        // The keys are still the field's, after its last line.
        c.event(Event::Text("x".into()), 0);
        assert_eq!(words(&c).1, end);
    }
}

#[test]
fn a_press_held_beside_the_thumb_goes_on_turning_pages_in_every_message_field() {
    for open in [channel, thread, direct, rewriting, rewriting_a_reply] {
        let mut c = open(1280, 800);
        c.event(Event::Text("wiersz\n".repeat(30)), 0);
        let first = |c: &ChatScene| {
            let (r, hand, draft) = message_field(c);
            draft.drawn(r, hand)[0].2
        };
        let (r, end) = (message_field(&c).0, first(&c));
        // Below what the message's toolbar covers of a field over it, and
        // above the thumb still after two pages.
        c.event(Event::Move(r.x + r.width as i32 - 4, r.y + 40), 1000);
        c.event(Event::Down, 1000);
        for (now, pages) in [(1000, 1), (1249, 1), (1250, 2), (1299, 2), (1300, 3)] {
            c.tick(now);
            assert_eq!(first(&c) - end, pages * (r.height as i32 * 7 / 8), "{now}");
        }
        let turned = first(&c);
        c.event(Event::Up, 1310);
        assert_eq!(c.shell.turning.due(), None);
        c.tick(1400);
        assert_eq!(first(&c), turned);
    }
}

#[test]
fn the_send_button_grows_in_and_pushes_the_actions_aside() {
    use stellarr_ui::motion::Reduce;
    let mut c = channel(1280, 800);
    let mut s = Surface::new(1280, 800);
    let slide = |c: &ChatScene, s: &mut Surface, now, shown| {
        s.frame(now, Reduce::Off);
        c.draw(s);
        c.send_slide(s, super::Site::Channel, shown)
    };
    assert_eq!(slide(&c, &mut s, 0, false), 0);
    let before = rect(&c, Control::Emoji).unwrap().x;
    c.event(Event::Text("H".into()), 0);
    // The action's place is 36 px to the left at once; it is drawn on its
    // way there, 2 px off the moment the button's margin counts.
    assert_eq!(before - rect(&c, Control::Emoji).unwrap().x, 36);
    assert_eq!(slide(&c, &mut s, 100, true), 34);
    let half = slide(&c, &mut s, 140, true);
    assert!((1..34).contains(&half), "{half}");
    assert_eq!(slide(&c, &mut s, 240, true), 0);
    c.event(Event::Key(Key::Backspace), 0);
    assert_eq!(slide(&c, &mut s, 300, false), -34);
    assert_eq!(slide(&c, &mut s, 440, false), 0);
}

#[test]
fn a_box_that_grows_moves_only_a_list_at_its_end() {
    for up in [0, 300] {
        let mut c = ChatScene::new(420, 720, 1000);
        c.focus.focused = Some(Control::Input);
        c.scroll_by(-up);
        let place = |c: &ChatScene| {
            let t = &c.room().timeline;
            (t.offset(), t.max_offset())
        };
        let (was, end) = place(&c);
        for word in "dłuższy wiersz, który zawija się na wąskim ekranie ".split_inclusive(' ')
        {
            c.event(Event::Text(word.into()), 0);
        }
        let (now, last) = place(&c);
        assert!(last > end, "the box took room from the list");
        assert_eq!(now, if up == 0 { last } else { was });
    }
}

#[test]
fn a_wheel_over_a_long_draft_turns_the_draft_and_not_the_transcript() {
    crate::smooth::smooth_scrolling(true);
    let mut c = ChatScene::new(1280, 800, 1000);
    c.focus.focused = Some(Control::Input);
    c.event(Event::Text("a".into()), 0);
    // A notch over the field, played to its end: how far the draft's first
    // line and the transcript went.
    let notch = |c: &mut ChatScene, delta, now| {
        let text = c.geometry.text;
        c.event(Event::Move(text.x + 4, text.y + 4), now);
        let hand = c.channel_hand(c.geometry.w);
        let place = |c: &ChatScene| {
            let first = c.room().draft.drawn(text, hand)[0].2;
            (first, c.room().timeline.offset())
        };
        let before = place(c);
        c.event(Event::Wheel(delta), now);
        for t in (0..=400).step_by(16) {
            c.smooth_tick(now + t);
        }
        let after = place(c);
        (after.0 - before.0, before.1 - after.1)
    };
    // One that shows whole leaves the wheel to the transcript.
    assert_eq!(notch(&mut c, -60, 0), (0, 60));
    c.event(Event::Text("\n".repeat(20)), 1000);
    assert_eq!(c.room().draft.body.len(), 21);
    assert_eq!(notch(&mut c, -60, 1000), (60, 0));
    assert_eq!(notch(&mut c, 40, 2000), (-40, 0));
    // The caret at the end left the padding under it out of sight, as in a
    // browser; the wheel reaches it, and there the draft holds it still.
    let (rest, moved) = notch(&mut c, 400, 3000);
    assert!(rest < -20 && moved == 0, "{rest}");
    assert_eq!(notch(&mut c, 400, 4000), (0, 0));
}

/// Tab moves lines in a field of code, so a reader is told what sends it.
#[test]
fn a_field_of_code_says_how_to_send_and_what_tab_does() {
    let mut c = channel(1280, 800);
    c.activate(Control::CodeMode);
    let tree = crate::accessibility::Snapshot::new(1., None, Some(&c));
    let input = crate::accessibility::Target::Shell(Control::Input);
    let field = tree.items.iter().find(|i| *i.target() == input).unwrap();
    let told = field.node.description().unwrap();
    assert!(told.contains("+Enter wysyła") && told.contains("Tab wcina"));
}
