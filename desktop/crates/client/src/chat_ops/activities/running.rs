//! What runs on the voice channels of the open server, which the rail shows
//! to people outside those calls too. As on the web it is read once for each
//! connection, and the hub tells every change after that.
use super::*;
use std::collections::HashMap;

/// By the voice channel's id.
pub type Running = HashMap<String, Live>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    channel_id: String,
    activity: Value,
}

pub(crate) async fn running(api: &Api) -> ResultWire<Running> {
    let request = api
        .client
        .get(format!("{}/api/activities/live", api.origin))
        .query(&[("server", &api.server)]);
    let rows: Vec<Row> = crate::http::read(api.session(request)).await?;
    // One that can't be read is left out, and the rest shows.
    let live = |r: Row| Some((r.channel_id, Live::deserialize(r.activity).ok()?));
    Ok(rows.into_iter().filter_map(live).collect())
}

/// The channel of a `VoiceActivityChanged` and what runs there now, if
/// anything. None when the frame says neither.
pub(crate) fn told(data: &Value) -> Option<(String, Option<Live>)> {
    let channel = data["channelId"].as_str().filter(|id| !id.is_empty())?;
    let live = match data.get("activity")? {
        Value::Null => None,
        live => Some(Live::deserialize(live).ok()?),
    };
    Some((channel.into(), live))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_channel_is_told_what_runs_or_that_nothing_does() {
        let live = json!({"install": "a", "name": "Quiz", "host": "u", "participants": ["u"]});
        let (channel, now) = told(&json!({"channelId": "v", "activity": live})).unwrap();
        let now = now.unwrap();
        assert_eq!(
            (&*channel, &*now.name, now.participants.len()),
            ("v", "Quiz", 1)
        );
        let ended = told(&json!({"channelId": "v", "activity": null}));
        assert_eq!(ended, Some(("v".into(), None)));
        for broken in [
            json!({"channelId": "v"}),
            json!({"channelId": "", "activity": null}),
            json!({"channelId": "v", "activity": {"name": "Quiz"}}),
        ] {
            assert_eq!(told(&broken), None, "{broken}");
        }
    }
}
