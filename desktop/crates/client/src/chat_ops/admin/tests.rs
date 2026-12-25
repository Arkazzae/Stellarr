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
