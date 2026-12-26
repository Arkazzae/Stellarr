//! What becomes of a bot's command once it is given, read as the web reads
//! it: whether the server took it, how it ended and why it was refused.
use super::*;

/// How a command stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Pending,
    /// The reply comes as an ordinary message.
    Answered,
    /// With the bot's own words for it, which nothing translates.
    Declined(Option<String>),
    /// The bot said nothing in time.
    Timeout,
    /// The command or the reader's right to it went while it ran.
    Invalid,
}
/// One command that was given, by the server's id for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Interaction {
    pub id: String,
    pub outcome: Outcome,
}
impl Interaction {
    /// What an answer says under `key`: `state` as the server takes the
    /// command, `outcome` when it is asked about it and in `CommandFinished`.
    pub(crate) fn read(value: &Value, key: &str) -> Option<Self> {
        let id = value["interactionId"].as_str().filter(|id| valid_id(id))?;
        let outcome = match value[key].as_str()? {
            "pending" => Outcome::Pending,
            "answered" => Outcome::Answered,
            "declined" => {
                let reason = value["reason"].as_str().map(str::trim);
                Outcome::Declined(reason.filter(|r| !r.is_empty()).map(str::to_owned))
            }
            "timeout" => Outcome::Timeout,
            "invalid" => Outcome::Invalid,
            _ => return None,
        };
        let id = id.to_owned();
        Some(Self { id, outcome })
    }
}

/// Why a bot that was called gave no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// With the bot's own words for it, which nothing translates.
    Declined(Option<String>),
    Timeout,
    /// The message or the reader's right to call went meanwhile.
    Invalid,
    /// It is not connected, or was called too often.
    Unavailable,
}
/// A message of the reader's called a bot, by its name, as a reply to it or
/// in private, and no answer comes. An answer comes as an ordinary message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unanswered {
    pub id: String,
    /// The message that called it.
    pub message: String,
    /// It answered one of the bot's, else it names the bot.
    pub reply: bool,
    /// The private conversation with the bot it was written in, where every
    /// message calls the bot.
    pub conversation: Option<String>,
    /// Which bot it was, where the server says so.
    pub bot: Option<Called>,
    pub why: Why,
}
/// The bot of a call, as the server names it with the call's end.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Called {
    pub name: String,
    /// Whose messages the bot's are.
    pub author_id: String,
}
impl Unanswered {
    /// What `CommandFinished` says of such a call.
    pub(crate) fn read(value: &Value) -> Option<Self> {
        let id = |key: &str| {
            let id = value[key].as_str().filter(|id| valid_id(id))?;
            Some(id.to_owned())
        };
        let why = if value["outcome"] == "unavailable" {
            Why::Unavailable
        } else {
            match Interaction::read(value, "outcome")?.outcome {
                Outcome::Declined(reason) => Why::Declined(reason),
                Outcome::Timeout => Why::Timeout,
                Outcome::Invalid => Why::Invalid,
                Outcome::Pending | Outcome::Answered => return None,
            }
        };
        Some(Self {
            id: id("interactionId")?,
            message: id("sourceMessageId")?,
            reply: value["kind"] == "reply",
            conversation: match value["kind"] == "direct" {
                true => Some(id("conversationId")?),
                false => None,
            },
            bot: Called::deserialize(&value["bot"]).ok(),
            why,
        })
    }
}

/// Which limit a command ran into, when the server names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    SlowMode,
    /// Too many of the reader's commands at once.
    Rate,
    /// The bot has as many as it may have waiting here.
    Pending,
    /// The bot is busy with other servers.
    Saturated,
}
/// Why the server did not take a command, the web's `BotRefusal`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The bot is not connected.
    Unavailable,
    /// The limit, and the seconds to wait when the server gave them.
    Wait(Option<Limit>, Option<u32>),
    /// The fields it named, as it spells them.
    Values(Vec<String>),
    /// The number of the request belongs to another command.
    Reused,
    /// The channel, the bot or the command is not there for the reader.
    Gone,
    /// Anything else, a lost connection included.
    Failed,
}
impl Refusal {
    fn of(code: u16, wait: Option<&str>, body: &Value) -> Self {
        let named = body["code"].as_str();
        match code {
            503 if named == Some("bot_unavailable") => Self::Unavailable,
            429 => {
                let limit = named.and_then(|name| match name {
                    "slow_mode" => Some(Limit::SlowMode),
                    "rate_limited" => Some(Limit::Rate),
                    "pending_limit" => Some(Limit::Pending),
                    "bot_saturated" => Some(Limit::Saturated),
                    _ => None,
                });
                let wait = wait.and_then(|text| text.trim().parse().ok());
                Self::Wait(limit, wait.filter(|&seconds| seconds > 0))
            }
            400 => match body["errors"].as_object().filter(|e| !e.is_empty()) {
                Some(errors) => Self::Values(errors.keys().cloned().collect()),
                None => Self::Failed,
            },
            409 => Self::Reused,
            404 => Self::Gone,
            _ => Self::Failed,
        }
    }
    /// Which of the options the server's fields are about. It spells one
    /// `args.name`.
    pub fn option(&self, options: &[Field]) -> Option<usize> {
        let Self::Values(fields) = self else {
            return None;
        };
        fields.iter().find_map(|field| {
            let mut parts = field.split(['.', '[', ']', '/']);
            parts.find_map(|part| {
                (options.iter()).position(|option| part.to_lowercase() == option.name)
            })
        })
    }
}

/// Sends a command, or asks how one stands. What the server refuses is an
/// answer, not an error, so the field can say why and keep the command.
pub(super) async fn ask(request: reqwest::RequestBuilder, key: &str) -> ResultWire<Panel> {
    let Ok(response) = request.send().await else {
        return Ok(Panel::Refused(Refusal::Failed));
    };
    let code = response.status().as_u16();
    if code == 401 {
        return Err(crate::SESSION);
    }
    if !response.status().is_success() {
        let wait = response.headers().get(reqwest::header::RETRY_AFTER);
        let wait = wait.and_then(|v| v.to_str().ok()).map(str::to_owned);
        let body = crate::http::decode(response).await.unwrap_or(Value::Null);
        return Ok(Panel::Refused(Refusal::of(code, wait.as_deref(), &body)));
    }
    let value: Value = crate::http::decode(response).await?;
    let interaction = Interaction::read(&value, key).ok_or(INVALID)?;
    Ok(Panel::Interaction(interaction))
}

#[test]
fn an_answer_says_how_a_command_stands() {
    let read = |key: &str, value: Value| Interaction::read(&value, key).map(|i| i.outcome);
    let taken = json!({"interactionId":"a","state":"pending","expiresAt":"2026-01-01T10:00:00Z"});
    assert_eq!(read("state", taken.clone()), Some(Outcome::Pending));
    assert_eq!(read("outcome", taken), None);
    let ended = |outcome: &str, reason: Value| json!({"interactionId":"a","channelId":"c","outcome":outcome,"reason":reason});
    let words = Outcome::Declined(Some("Za duża liczba".into()));
    assert_eq!(
        read("outcome", ended("declined", json!("Za duża liczba"))),
        Some(words)
    );
    assert_eq!(
        read("outcome", ended("declined", Value::Null)),
        Some(Outcome::Declined(None))
    );
    assert_eq!(
        read("outcome", ended("timeout", Value::Null)),
        Some(Outcome::Timeout)
    );
    assert_eq!(read("outcome", ended("elsewhere", Value::Null)), None);
    assert_eq!(
        read("outcome", json!({"interactionId":"","outcome":"answered"})),
        None
    );
}
#[test]
fn a_call_without_an_answer_says_why_and_at_which_message() {
    let ended = |outcome: &str, more: Value| {
        let mut data = json!({"interactionId":"i","channelId":"c","messageId":null,"reason":null,
            "kind":"mention","sourceMessageId":"m","outcome":outcome});
        let all = data.as_object_mut().unwrap();
        all.extend(more.as_object().unwrap().clone());
        Unanswered::read(&data)
    };
    let call = |why| {
        Some(Unanswered {
            id: "i".into(),
            message: "m".into(),
            reply: false,
            conversation: None,
            bot: None,
            why,
        })
    };
    assert_eq!(ended("unavailable", json!({})), call(Why::Unavailable));
    assert_eq!(ended("timeout", json!({})), call(Why::Timeout));
    assert_eq!(ended("invalid", json!({})), call(Why::Invalid));
    assert_eq!(
        ended("declined", json!({"reason":" Nie teraz "})),
        call(Why::Declined(Some("Nie teraz".into())))
    );
    let bot = json!({"name":"Helium","slug":"helium","authorId":"w"});
    let named = ended("timeout", json!({"bot":bot,"kind":"reply"})).unwrap();
    let called = Called {
        name: "Helium".into(),
        author_id: "w".into(),
    };
    assert_eq!((named.bot, named.reply), (Some(called), true));
    // In private the conversation is its place, and there is no channel.
    let private = json!({"kind":"direct","channelId":null,"conversationId":"dm"});
    let private = ended("timeout", private).unwrap();
    assert_eq!(private.conversation.as_deref(), Some("dm"));
    assert_eq!(ended("timeout", json!({"kind":"direct"})), None);
    // The answer is a message, and one without its message has no place.
    assert_eq!(ended("answered", json!({"messageId":"a"})), None);
    assert_eq!(ended("timeout", json!({"sourceMessageId":null})), None);
}
#[test]
fn a_refusal_says_which_limit_or_which_option_it_was() {
    let code = |name: &str| json!({"code": name});
    assert_eq!(
        Refusal::of(503, None, &code("bot_unavailable")),
        Refusal::Unavailable
    );
    assert_eq!(Refusal::of(503, None, &Value::Null), Refusal::Failed);
    assert_eq!(
        Refusal::of(429, Some("12"), &code("slow_mode")),
        Refusal::Wait(Some(Limit::SlowMode), Some(12))
    );
    // A date, or no wait at all, leaves only that there is one.
    assert_eq!(
        Refusal::of(
            429,
            Some("Wed, 21 Oct 2026 07:28:00 GMT"),
            &code("bot_saturated")
        ),
        Refusal::Wait(Some(Limit::Saturated), None)
    );
    assert_eq!(
        Refusal::of(429, Some("0"), &Value::Null),
        Refusal::Wait(None, None)
    );
    assert_eq!(Refusal::of(409, None, &Value::Null), Refusal::Reused);
    assert_eq!(Refusal::of(404, None, &Value::Null), Refusal::Gone);
    assert_eq!(Refusal::of(400, None, &Value::Null), Refusal::Failed);

    let field = |name: &str| Field {
        name: name.into(),
        description: String::new(),
        kind: "string".into(),
        required: true,
    };
    let options = [field("colour"), field("count")];
    let refused = Refusal::of(
        400,
        None,
        &json!({"errors":{"args.count":["Out of range"]}}),
    );
    assert_eq!(refused.option(&options), Some(1));
    assert_eq!(refused.option(&options[..1]), None);
    assert_eq!(Refusal::Gone.option(&options), None);
}
