use super::*;

fn scope() -> Scope {
    Scope {
        origin: "https://example.test".into(),
        user_id: "alice".into(),
        server_id: "server".into(),
        channel_id: "general".into(),
    }
}

fn message(id: &str) -> Message {
    Message {
        id: id.into(),
        channel_id: scope().channel_id,
        author: Author {
            id: "a".into(),
            display_name: "Alice".into(),
        },
        created_at: "2026-04-04T00:00:00Z".into(),
        content: "hello".into(),
        edited_at: None,
        ..Default::default()
    }
}

fn history(ids: &[&str]) -> HistoryPage {
    HistoryPage {
        messages: ids.iter().map(|id| message(id)).collect(),
        sync_cursor: "12".into(),
        next_cursor: Some("older".into()),
    }
}

#[test]
fn post_echo_edit_delete_and_late_arrival() {
    let mut c = Cache::new(scope(), 10);
    assert!(c.upsert(message("a")));
    assert!(!c.upsert(message("a")));
    let mut edit = message("a");
    edit.edited_at = Some("2026-04-04T00:01:00Z".into());
    edit.content = "edited".into();
    assert!(c.upsert(edit.clone()));
    assert!(!c.upsert(message("a")));
    edit.edited_at = Some("2026-04-04T00:01:00.1Z".into());
    assert!(c.upsert(edit.clone()));
    assert!(c.delete("a"));
    assert!(!c.delete("a"));
    assert!(!c.upsert(edit));
    assert!(!c.delete("b"));
    assert!(!c.upsert(message("b")));
    assert_eq!(c.sync_cursor(), None);
    assert_eq!(c.content_bytes, 0);
}

#[test]
fn stable_order_and_history_boundaries() {
    let mut c = Cache::new(scope(), 4);
    let mut first = history(&["c", "b", "b", "a"]);
    first.messages[3].created_at = "2026-04-04T00:00:00.12Z".into();
    assert!(c.replace(first));
    let mut older = history(&["0", "1", "b"]);
    older.next_cursor = Some("further".into());
    older.sync_cursor = "90".into();
    assert!(!c.prepend("wrong", older.clone()));
    assert!(c.prepend("older", older));
    assert_eq!(
        c.snapshot().iter().map(|m| &*m.id).collect::<Vec<_>>(),
        ["1", "b", "c", "a"]
    );
    assert_eq!(c.sync_cursor(), Some("12"));
    c.delete("a");
    assert_eq!(c.older_cursor(), None);
}

#[test]
fn journal_gaps_invalid_pages_and_reset() {
    let mut c = Cache::new(scope(), 4);
    assert!(c.replace(history(&["a"])));
    let mut page: SyncPage = serde_json::from_str(r#"{
        "changes":[{"cursor":"20","kind":"delete","messageId":"a","message":null},
        {"cursor":"32","kind":"upsert","messageId":"b","message":{"id":"b","channelId":"general","author":{"id":"a","displayName":"Alice","presence":"online"},"content":"hello","createdAt":"2026-04-04T00:00:00Z","attachments":[]}}],
        "nextCursor":"33","hasMore":true,"resetRequired":false
    }"#).unwrap();
    assert!(!c.sync("12", page.clone()));
    assert!(c.get("a").is_some());
    page.next_cursor = "32".into();
    assert!(!c.sync("13", page.clone()));
    assert!(c.sync("12", page.clone()));
    assert_eq!(c.sync_cursor(), Some("32"));
    assert!(c.get("a").is_none());
    assert_eq!(c.get("b"), Some(&message("b")));
    page.reset_required = true;
    assert!(!c.sync("12", page.clone()));
    assert_eq!(c.len(), 1);
    assert!(!c.sync("32", page));
    assert!(c.is_empty());
    assert_eq!(c.sync_cursor(), None);
}

#[test]
fn rejects_mixed_channels_and_bounds_large_code_messages() {
    let mut c = Cache::new(scope(), 1000);
    let mut page = history(&["a", "b"]);
    page.messages[1].channel_id = "elsewhere".into();
    assert!(!c.replace(page));
    assert!(c.is_empty());
    for i in 0..120 {
        let mut m = message(&format!("{i:03}"));
        m.content = "文".repeat(100_000);
        assert!(c.upsert(m));
    }
    assert!(c.content_bytes <= MAX_CONTENT_BYTES);
    assert!(c.get("000").is_none());
    assert!(c.get("119").is_some());
}

#[test]
fn restore_scope_revocation_and_corruption() {
    let base = std::env::temp_dir().join(format!("stellarr-cache-test-{}", std::process::id()));
    std::fs::create_dir(&base).unwrap();
    let mut c = Cache::new(scope(), 100);
    c.replace(history(&["a", "b"]));
    c.save(&base).unwrap();
    c.delete("b");
    c.save(&base).unwrap();
    let mut restored = Cache::load(&base, scope(), 100).unwrap();
    assert_eq!(restored.snapshot(), c.snapshot());
    assert_eq!(restored.older_cursor(), Some("older"));
    assert_eq!(restored.sync_cursor(), Some("12"));
    assert!(!restored.upsert(message("b")));
    for other in [
        Scope {
            origin: "other".into(),
            ..scope()
        },
        Scope {
            user_id: "other".into(),
            ..scope()
        },
        Scope {
            server_id: "other".into(),
            ..scope()
        },
        Scope {
            channel_id: "other".into(),
            ..scope()
        },
    ] {
        assert!(Cache::load(&base, other, 100).unwrap().is_empty());
    }
    let other_server = Scope {
        server_id: "unrelated".into(),
        ..scope()
    };
    let mut unrelated = Cache::new(other_server.clone(), 100);
    assert!(unrelated.replace(history(&["untouched"])));
    unrelated.save(&base).unwrap();
    Cache::retain_channels(&base, &scope(), &[]).unwrap();
    assert_eq!(
        Cache::load(&base, other_server.clone(), 100)
            .unwrap()
            .snapshot(),
        unrelated.snapshot()
    );
    Cache::purge(&base, &other_server).unwrap();
    assert!(Cache::load(&base, scope(), 100).unwrap().is_empty());
    c.save(&base).unwrap();
    let dir = std::fs::read_dir(&base)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let file = std::fs::read_dir(dir)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o077, 0);
    }
    std::fs::write(&file, b"broken").unwrap();
    assert!(Cache::load(&base, scope(), 100).is_err());
    Cache::purge(&base, &scope()).unwrap();
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn reaction_ownership_and_deleted_quotes_survive_late_events() {
    let mut cache = Cache::new(scope(), 10);
    let mut reply = message("reply");
    reply.reply_to = Some(Quote {
        id: "parent".into(),
        author_name: "Alice".into(),
        preview: "private".into(),
    });
    assert!(cache.upsert(reply.clone()));
    assert!(cache.react("reply", "❤️", 1, Some(true)));
    assert!(cache.react("reply", "❤️", 2, None));
    assert!(cache.get("reply").unwrap().reactions[0].mine);
    assert!(!cache.react("reply", "❤️", 2, None));
    assert!(cache.react("reply", "❤️", 1, Some(false)));
    assert!(!cache.get("reply").unwrap().reactions[0].mine);
    assert!(cache.react("reply", "❤️", 0, None));
    assert!(cache.get("reply").unwrap().reactions.is_empty());
    assert!(cache.delete("parent"));
    assert!(cache.get("reply").unwrap().reply_to.is_none());
    reply.edited_at = Some("2026-04-04T00:01:00Z".into());
    assert!(cache.upsert(reply));
    assert!(cache.get("reply").unwrap().reply_to.is_none());
}

#[test]
fn preview_dto_survives_history_and_counts_towards_the_cache_budget() {
    let mut page = history(&["a"]);
    let dto = serde_json::json!({"id":"p","domain":"map.example","provider":"maps","kind":"link","url":"https://map.example/","title":"Walk","description":"12 km","thumbnailUrl":"/assets/abc","animationUrl":"/assets/def"});
    page.messages[0].embeds = serde_json::from_value(serde_json::json!([dto])).unwrap();
    let mut c = Cache::new(scope(), 10);
    assert!(c.replace(page));
    let stored = serde_json::to_value(&c.get("a").unwrap().embeds[0]).unwrap();
    for field in [
        "description",
        "thumbnailUrl",
        "animationUrl",
        "kind",
        "provider",
        "id",
    ] {
        assert_eq!(stored[field], dto[field]);
    }
    let mut bad = dto;
    bad["description"] = "x".repeat(513_000).into();
    let mut next = c.get("a").unwrap().clone();
    next.embeds = serde_json::from_value(serde_json::json!([bad])).unwrap();
    assert!(!c.metadata(next));
    assert_eq!(c.sync_cursor(), Some("12"));
}

#[test]
fn media_measurements_arrive_whole_or_fractional_and_old_history_reads() {
    let wire: Attachment = serde_json::from_str(
        r#"{"id":"v1","name":"klip.mp4","contentType":"video/mp4","size":9,
            "width":1920,"height":1080,"durationSeconds":12,
            "posterUrl":"/assets/v1/poster","isVoiceMessage":false,"previewUrl":null}"#,
    )
    .unwrap();
    assert_eq!(wire.duration(), Some(12.));
    assert_eq!(wire.ratio(), Some(1920. / 1080.));
    assert_eq!(wire.poster().as_deref(), Some("/assets/v1/poster"));
    let fraction: Attachment = serde_json::from_str(
        r#"{"id":"a1","name":"n.ogg","contentType":"audio/ogg","size":9,"durationSeconds":3.5}"#,
    )
    .unwrap();
    assert_eq!(fraction.duration(), Some(3.5));
    assert_eq!(fraction.ratio(), None);
    // Stored before the fields existed.
    let old: Attachment = serde_json::from_str(
        r#"{"id":"a1","name":"n.ogg","contentType":"audio/ogg","size":9,"previewUrl":null}"#,
    )
    .unwrap();
    assert_eq!(old.duration(), None);
    assert_eq!(
        serde_json::from_str::<Attachment>(&serde_json::to_string(&wire).unwrap()).unwrap(),
        wire
    );
    // A poster is taken only at the path the server builds from the ID.
    let elsewhere = Attachment {
        poster_url: Some("/assets/other/poster".into()),
        ..wire.clone()
    };
    assert_eq!(elsewhere.poster(), None);
    let zero = Attachment {
        width: Some(0),
        duration_seconds: Some(Seconds(f64::NAN)),
        ..wire
    };
    assert_eq!((zero.ratio(), zero.duration()), (None, None));
}

#[test]
fn integration_marker_keeps_the_invoker_and_command() {
    let mut wire = serde_json::to_value(message("bot")).unwrap();
    wire["integration"] = serde_json::json!({
        "kind": "bot",
        "invoker": {"id": "ilya", "displayName": "Ilya"},
        "command": "rzut",
    });
    let m: Message = serde_json::from_value(wire.clone()).unwrap();
    let marker = m.integration.clone().unwrap();
    assert_eq!(marker.kind, Integration::Bot);
    assert_eq!(marker.invoker.as_ref().unwrap().display_name, "Ilya");
    assert_eq!(marker.command.as_deref(), Some("rzut"));
    // What the disk store writes reads back the same.
    let again: Message = serde_json::from_value(serde_json::to_value(&m).unwrap()).unwrap();
    assert_eq!(again.integration, m.integration);

    wire["integration"] = serde_json::json!({"kind":"webhook","invoker":null,"command":null});
    let hook: Message = serde_json::from_value(wire.clone()).unwrap();
    let marker = hook.integration.unwrap();
    assert_eq!(
        (marker.kind, marker.invoker, marker.command),
        (Integration::Webhook, None, None)
    );
    wire["integration"] = serde_json::json!({"kind":"plugin"});
    let unknown: Message = serde_json::from_value(wire).unwrap();
    assert!(unknown.integration.is_none());

    let mut c = Cache::new(scope(), 10);
    let mut long = m;
    long.integration.as_mut().unwrap().command = Some("x".repeat(65));
    assert!(!c.upsert(long));
}

// A film scrolled far away plays on, as the web never lets its row go.
#[test]
fn a_playing_message_keeps_its_row_and_what_follows() {
    let ids = |c: &Cache| {
        c.snapshot()
            .iter()
            .map(|m| m.id.clone())
            .collect::<Vec<_>>()
    };
    let playing = Playing::default();
    let mut c = Cache::new(scope(), 3).sparing(playing.clone());
    // Starting the journal anew does not forget what plays.
    assert!(c.replace(history(&["a"])));
    let reset = SyncPage {
        changes: vec![],
        next_cursor: "12".into(),
        has_more: false,
        reset_required: true,
    };
    assert!(!c.sync("12", reset));
    assert!(c.replace(history(&["a", "b", "c"])));
    playing.set(vec!["b".into()]);
    for id in ["d", "e", "f"] {
        assert!(c.upsert(message(id)));
    }
    assert_eq!(ids(&c), ["b", "c", "d", "e", "f"]);
    assert_eq!(c.older_cursor(), None);
    playing.set(vec![]);
    assert!(c.upsert(message("g")));
    assert_eq!(ids(&c), ["e", "f", "g"]);
    // The memory a transcript may take stays bounded all the same.
    playing.set(vec!["g".into()]);
    for i in 0..60 {
        assert!(c.upsert(message(&format!("h{i:02}"))));
    }
    assert!(c.get("g").is_none());
}
