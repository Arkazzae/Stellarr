use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::IntoResponse;
use stellarr_messages::{Language, Messages};

use super::*;

fn messages() -> Messages {
    Messages::new(Language::English)
}

fn answer(body: &str) -> Result<String, StatusCode> {
    content_of(body.as_bytes(), &messages()).map_err(|error| error.into_response().status())
}

/// The names an answer's `errors` object holds.
fn named(body: &str) -> Vec<String> {
    let Err(ApiError::Problem(problem)) = content_of(body.as_bytes(), &messages()) else {
        panic!("{body} was not refused with a problem");
    };
    let text = serde_json::to_value(&problem).unwrap();
    text["errors"].as_object().unwrap().keys().cloned().collect()
}

#[test]
fn the_fields_discord_senders_add_are_ignored_whatever_their_value() {
    for ignored in [
        r#""username":"Bot""#,
        r#""avatar_url":"https://example.com/a.png""#,
        r#""tts":true"#,
        r#""allowed_mentions":{"parse":["everyone"]}"#,
        r#""flags":4096"#,
        r#""username":null"#,
        r#""tts":"not a boolean""#,
        r#""flags":[1,2]"#,
    ] {
        assert_eq!(answer(&format!(r#"{{"content":"hi",{ignored}}}"#)).as_deref(), Ok("hi"), "{ignored}");
    }
}

#[test]
fn the_fields_that_would_show_something_are_refused_by_name_also_beside_content() {
    for field in ["embeds", "components", "poll", "attachments", "thread_name", "applied_tags"] {
        for body in [
            format!(r#"{{"content":"hi","{field}":[]}}"#),
            format!(r#"{{"{field}":null,"content":"hi"}}"#),
            format!(r#"{{"{field}":1}}"#),
        ] {
            assert_eq!(answer(&body), Err(StatusCode::BAD_REQUEST), "{body}");
            assert_eq!(named(&body), [field], "{body}");
        }
    }
}

#[test]
fn files_only_come_in_a_form_and_are_unsupported_media() {
    for body in [
        r#"{"content":"hi","payload_json":"{}"}"#,
        r#"{"content":"hi","files":[]}"#,
        r#"{"content":"hi","files[0]":"x"}"#,
    ] {
        assert_eq!(answer(body), Err(StatusCode::UNSUPPORTED_MEDIA_TYPE), "{body}");
    }
}

#[test]
fn any_other_field_or_a_repeated_one_is_refused_naming_it() {
    assert_eq!(named(r#"{"content":"hi","colour":1}"#), ["colour"]);
    assert_eq!(named(r#"{"content":"a","content":"b"}"#), ["content"]);
    // Also one the table ignores: the last one would otherwise win unseen.
    assert_eq!(named(r#"{"content":"a","username":"x","username":"y"}"#), ["username"]);
    // A name is not repeated back at any length.
    let long = "x".repeat(500);
    assert_eq!(named(&format!(r#"{{"content":"a","{long}":1}}"#))[0].len(), 64);
}

#[test]
fn a_body_that_is_not_one_object_is_refused() {
    for body in ["", "null", "[]", r#"["content"]"#, "\"hi\"", r#"{"content":"hi"} {}"#, r#"{"content":"hi""#, "{content:1}", "\u{feff}{}"] {
        assert_eq!(answer(body), Err(StatusCode::BAD_REQUEST), "{body:?}");
        assert_eq!(named(body), ["body"], "{body:?}");
    }
}

#[test]
fn content_is_required_text_that_is_not_blank() {
    for body in [
        "{}",
        r#"{"content":null}"#,
        r#"{"content":1}"#,
        r#"{"content":["a"]}"#,
        r#"{"content":""}"#,
        r#"{"content":"   "}"#,
        r#"{"content":"\t\n 　"}"#,
        r#"{"username":"x"}"#,
    ] {
        assert_eq!(answer(body), Err(StatusCode::BAD_REQUEST), "{body}");
        assert_eq!(named(body), ["content"], "{body}");
    }
    assert_eq!(answer(r#"{"content":"  padded \n"}"#).as_deref(), Ok("padded"));
}

#[test]
fn content_is_held_to_2000_utf16_units_after_trimming() {
    let body = |text: &str| format!(r#"{{"content":"{text}"}}"#);
    assert!(answer(&body(&"a".repeat(2000))).is_ok());
    assert!(answer(&body(&"a".repeat(2001))).is_err());
    // Spaces outside do not count.
    assert!(answer(&body(&format!("  {}  ", "a".repeat(2000)))).is_ok());
    // A character outside the BMP is two units.
    assert!(answer(&body(&format!("{}😀", "a".repeat(1998)))).is_ok());
    assert!(answer(&body(&format!("{}😀", "a".repeat(1999)))).is_err());
    assert!(answer(&body(&"😀".repeat(1000))).is_ok());
    assert!(answer(&body(&"😀".repeat(1001))).is_err());
}

#[test]
fn the_secret_of_the_header_form_is_a_bearer_token_alone() {
    let with = |value: &str| {
        let mut headers = HeaderMap::new();
        headers.insert(header::AUTHORIZATION, HeaderValue::from_str(value).unwrap());
        bearer(&headers)
    };
    assert_eq!(with("Bearer abc").as_deref(), Some("abc"));
    assert_eq!(with("bearer abc").as_deref(), Some("abc"));
    assert_eq!(with("BEARER   abc ").as_deref(), Some("abc"));
    assert_eq!(with("Basic abc"), None);
    assert_eq!(with("abc"), None);
    assert_eq!(bearer(&HeaderMap::new()), None);
    let mut twice = HeaderMap::new();
    twice.append(header::AUTHORIZATION, HeaderValue::from_static("Bearer a"));
    twice.append(header::AUTHORIZATION, HeaderValue::from_static("Bearer b"));
    assert_eq!(bearer(&twice), None);
}

#[test]
fn an_idempotency_key_is_one_to_64_visible_ascii_characters() {
    let key = |value: &str| {
        let mut headers = HeaderMap::new();
        // As bytes: a key beyond ASCII has to reach the check to be refused.
        headers.insert("idempotency-key", HeaderValue::from_bytes(value.as_bytes()).unwrap());
        idempotency_key(&headers, &messages()).ok()
    };
    assert_eq!(idempotency_key(&HeaderMap::new(), &messages()).unwrap(), None);
    assert_eq!(key("a").unwrap().as_deref(), Some("a"));
    assert!(key(&"k".repeat(64)).is_some());
    assert!(key(&"k".repeat(65)).is_none());
    assert!(key("").is_none());
    assert!(key("two words").is_none());
    assert!(key("tab\there").is_none());
    assert!(key("zażółć").is_none());
    assert!(key("~!@#$%^&*()_+-=").is_some());
    let mut twice = HeaderMap::new();
    twice.append("idempotency-key", HeaderValue::from_static("a"));
    twice.append("idempotency-key", HeaderValue::from_static("a"));
    assert!(idempotency_key(&twice, &messages()).is_err());
}

#[test]
fn a_refusal_to_wait_says_whole_seconds_and_never_zero() {
    let seconds = |wait: Duration| {
        let response = too_many(&messages(), wait).unwrap();
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        response.headers()[header::RETRY_AFTER].to_str().unwrap().to_string()
    };
    assert_eq!(seconds(Duration::from_millis(1)), "1");
    assert_eq!(seconds(Duration::ZERO), "1");
    assert_eq!(seconds(Duration::from_secs(40)), "40");
    assert_eq!(seconds(Duration::from_millis(40_001)), "41");
}
