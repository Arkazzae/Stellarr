use super::*;
#[test]
fn a_command_takes_what_was_typed() {
    let cmd:BotCommand=serde_json::from_value(json!({"installationId":"abc","name":"choose","bot":{"name":"Sample"},"description":"choose","options":[{"name":"n","type":"integer","description":"value","required":true},{"name":"ok","type":"boolean","description":"enabled","required":false}]})).unwrap();
    assert!(cmd.invoke(&["".into(), "tak".into()], "x".into()).is_err());
    let Request::Invoke { args, .. } = cmd
        .invoke(&["42".into(), "tak".into()], "x".into())
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(json!(args), json!({"n":42,"ok":true}));
    for (input, value) in [("ja", true), ("yes", true), ("nein", false), ("no", false)] {
        let Request::Invoke { args, .. } = cmd
            .invoke(&["42".into(), input.into()], "x".into())
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(json!(args), json!({"n":42,"ok":value}));
    }
}
#[test]
fn a_channel_lists_who_can_be_called_and_an_older_server_nobody() {
    let read = |value| {
        let offer: Offer = serde_json::from_value(value).unwrap();
        offer.usable()
    };
    assert!(read(json!({"commands":[]})).bots.is_empty());
    let bot = json!({"installationId":"n4","name":"Lampka","slug":"lampka","authorId":"w6",
        "mentions":true,"readsHistory":true,"online":false});
    let lost = json!({"installationId":"n5","name":"Lost","slug":"lost","authorId":"../w"});
    let offer = read(json!({"commands":[],"bots":[bot, lost]}));
    let [bot] = &offer.bots[..] else { panic!() };
    assert_eq!((&*bot.slug, &*bot.author_id), ("lampka", "w6"));
    assert!(bot.mentions && bot.reads_history && !bot.online);
}
#[test]
fn profile_saves_leave_an_unshown_status_alone() {
    let body = |status: Option<&str>| {
        keep_status(json!({"displayName":"Ada","customStatus":status,"bio":"","pronouns":""}))
    };
    assert_eq!(
        body(None),
        json!({"displayName":"Ada","bio":"","pronouns":""})
    );
    assert_eq!(body(Some("Away"))["customStatus"], "Away");
}
