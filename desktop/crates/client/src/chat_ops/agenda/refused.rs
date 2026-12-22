//! Why the server would not take a message for later, or a change to one,
//! told apart as the web does (`scheduleRefusalReason`). What is none of
//! these stays a failure like any other.
use super::account::CHANGED;
use super::*;

/// The time is too near, too far or no time at all.
pub const TIME: &str = "Ten termin nie pasuje.";
pub const CONTENT: &str = "Wiadomość jest pusta albo za długa.";
pub const ATTACHMENTS: &str = "Tych załączników nie można tu wysłać.";
/// The author has as many waiting as an account may.
pub const LIMIT: &str = "Masz już tyle zaplanowanych wiadomości, ile można.";
pub const ENCRYPTED: &str = "Nie można wysłać zaplanowanej wiadomości do zabezpieczonej rozmowy.";
/// It did not go out at its time, so only its words are left of it.
pub const FAILED: &str = "Ta wiadomość nie wyszła i nie da się jej zmienić.";
pub const FORBIDDEN: &str = "Nie możesz tu teraz pisać.";
pub const SLOW: &str = "Na tym kanale działa tryb powolny.";

/// The reason in an answer of `status`, with the `problem` in its body if it
/// had one.
fn reason(status: u16, problem: Option<&Value>) -> Option<&'static str> {
    let code = problem.and_then(|p| p["code"].as_str());
    match code.unwrap_or_default() {
        "scheduled-limit" => return Some(LIMIT),
        "scheduled-encrypted" | "encryption-required" => return Some(ENCRYPTED),
        "scheduled-failed" => return Some(FAILED),
        "attachment-kind-mismatch" => return Some(ATTACHMENTS),
        _ => {}
    }
    let fields = problem.and_then(refused_fields).unwrap_or_default();
    let named = fields
        .iter()
        .find_map(|field| match &*field.to_lowercase() {
            "sendat" => Some(TIME),
            "content" => Some(CONTENT),
            "attachmentids" => Some(ATTACHMENTS),
            _ => None,
        });
    named.or(match status {
        429 => Some(SLOW),
        403 | 404 => Some(FORBIDDEN),
        // Sending it now met a change to it, which has no words of its own.
        409 if problem.is_none() => Some(CHANGED),
        _ => None,
    })
}

/// Sends a request about a message for later.
pub(crate) async fn send(request: reqwest::RequestBuilder) -> ResultWire<reqwest::Response> {
    answer(request.send().await.map_err(|_| crate::NETWORK)?).await
}
pub(super) async fn answer(response: reqwest::Response) -> ResultWire<reqwest::Response> {
    let status = response.status().as_u16();
    if matches!(status, 200..=299 | 401) {
        crate::http::status(status)?;
        return Ok(response);
    }
    let body = crate::http::body(response).await.unwrap_or_default();
    let read = || serde_json::from_slice::<Value>(&body).unwrap_or_default();
    let problem = (!body.is_empty()).then(read);
    match reason(status, problem.as_ref()) {
        Some(why) => Err(why),
        None => crate::http::status(status).and(Err(crate::REFUSED)),
    }
}

#[test]
fn refusals_are_told_apart_as_on_the_web() {
    let code = |code: &str| json!({"title": "Conflict", "code": code});
    let field = |name: &str| json!({"errors": {name: ["Nie."]}});
    for (status, problem, why) in [
        (409, Some(code("scheduled-limit")), Some(LIMIT)),
        (409, Some(code("scheduled-encrypted")), Some(ENCRYPTED)),
        (409, Some(code("encryption-required")), Some(ENCRYPTED)),
        (409, Some(code("scheduled-failed")), Some(FAILED)),
        (
            400,
            Some(code("attachment-kind-mismatch")),
            Some(ATTACHMENTS),
        ),
        (400, Some(field("sendAt")), Some(TIME)),
        (400, Some(field("Content")), Some(CONTENT)),
        (400, Some(field("attachmentIds")), Some(ATTACHMENTS)),
        (400, Some(field("replyToMessageId")), None),
        (429, None, Some(SLOW)),
        (403, None, Some(FORBIDDEN)),
        (404, Some(code("not-found")), Some(FORBIDDEN)),
        // Only an empty one means that the message has changed.
        (409, None, Some(CHANGED)),
        (409, Some(code("other")), None),
        (500, None, None),
    ] {
        assert_eq!(
            reason(status, problem.as_ref()),
            why,
            "{status} {problem:?}"
        );
    }
}
