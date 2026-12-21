//! Voting in a poll and ending one. A refusal comes back in the words the
//! web's poll card has for it.
use super::*;

pub const ENDED: &str = "Ta ankieta już się zakończyła.";
pub const SELECTION: &str = "Tego wyboru nie da się oddać. Wybierz jeszcze raz.";
pub const FORBIDDEN: &str = "Nie możesz tego zrobić w tej ankiecie.";
pub const OTHER: &str = agenda::events::OTHER;

/// What a refused vote or end comes to, as the web's `refused` reads it.
fn refusal(status: u16, problem: &serde_json::Value) -> &'static str {
    if problem["code"] == "poll-ended" {
        ENDED
    } else if !problem["errors"]["answers"].is_null() {
        SELECTION
    } else if matches!(status, 403 | 404) {
        FORBIDDEN
    } else {
        OTHER
    }
}

/// Sends a vote or an end and reads the poll it answers with. Only a lost
/// session keeps its own error, which signs the reader out.
pub(super) async fn send(request: reqwest::RequestBuilder) -> ResultWire<Poll> {
    let response = request.send().await.map_err(|_| OTHER)?;
    match response.status().as_u16() {
        200..=299 => crate::http::decode(response).await.map_err(|_| OTHER),
        401 => Err(crate::SESSION),
        status => {
            let problem = crate::http::decode(response).await.unwrap_or_default();
            Err(refusal(status, &problem))
        }
    }
}

#[test]
fn refusals_read_as_on_the_web() {
    let ended = json!({"code": "poll-ended"});
    let fields = json!({"code": "validation", "errors": {"answers": ["No"]}});
    assert_eq!(refusal(409, &ended), ENDED);
    assert_eq!(refusal(400, &fields), SELECTION);
    assert_eq!(refusal(403, &json!({})), FORBIDDEN);
    assert_eq!(refusal(404, &serde_json::Value::Null), FORBIDDEN);
    assert_eq!(refusal(500, &json!({"errors": {"question": []}})), OTHER);
}
