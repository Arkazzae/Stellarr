//! Posting a poll, voting in one and ending it. A refused vote or end comes
//! back in the words the web's poll card has for it, a refused poll with the
//! fields of the sheet it is about.
use super::*;

/// An answer as it was written on the sheet.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Written {
    pub text: String,
    /// The character, or `:shortcode:` for one of the server's own.
    pub emoji: Option<String>,
}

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

/// Sends a new poll: the message it became, or the fields the server will
/// not take.
pub(super) async fn post(
    request: reqwest::RequestBuilder,
) -> ResultWire<Result<Message, Vec<String>>> {
    let response = request.send().await.map_err(|_| crate::NETWORK)?;
    let code = response.status().as_u16();
    if code == 400 {
        let problem = crate::http::decode(response).await.unwrap_or_default();
        return refused_fields(&problem).map(Err).ok_or(OTHER);
    }
    crate::http::status(code)?;
    crate::http::decode(response).await.map(Ok)
}

#[test]
fn a_refused_poll_names_its_fields() {
    let problem = json!({"errors": {"poll.answers[1]": ["Too long"], "poll.question": ["No"]}});
    let mut fields = refused_fields(&problem).unwrap();
    fields.sort();
    assert_eq!(fields, ["poll.answers[1]", "poll.question"]);
    assert_eq!(refused_fields(&json!({"errors": {}})), None);
    assert_eq!(refused_fields(&json!({"code": "locked"})), None);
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
