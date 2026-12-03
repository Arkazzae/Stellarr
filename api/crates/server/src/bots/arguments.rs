//! The arguments of an invocation, checked against the command of the revision
//! the installation is pinned to (`sdk/BOT-CONTRACT.md`, section 2, *String
//! values*, and section 5).
//!
//! - a `string` is trimmed of Unicode white space at both ends; what is left is
//!   1 to 512 UTF-8 bytes without a control character (U+0000 to U+001F and
//!   U+007F to U+009F); a value that is empty after trimming counts as omitted,
//!   which a required option refuses and an optional one leaves out;
//! - an `integer` is a JSON number that is a whole number within the safe
//!   range, plus or minus 2^53 - 1 (so `2.0` and `1e2` are not integers here);
//! - a `boolean` is a JSON `true` or `false`;
//! - a member that is `null` is of the wrong type, not omitted;
//! - a missing required value, an argument no option names and a wrong type
//!   are each a 400 whose `errors` name `args.<option>`. Every fault is named,
//!   not only the first.

use serde_json::{Map, Value};
use stellarr_messages::{MessageKey, Messages};

use super::digest;
use super::manifest::{BotCommand, OptionKind};
use crate::http::{ApiError, Problem};
use crate::messages::{field_problem, trimmed};
use crate::seal::Sealer;

/// The most bytes a string argument holds.
pub const MAX_STRING_BYTES: usize = 512;
/// The largest integer an argument may be: JavaScript's `Number.MAX_SAFE_INTEGER`.
pub const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

/// Arguments that passed.
#[derive(Debug, Clone)]
pub struct Checked {
    /// What the worker is sent: each value in its normal form (strings
    /// trimmed), omitted optional values absent.
    pub args: Map<String, Value>,
    /// The keyed digest (`digest`) of `args` in a fixed order, which is what a repeat of a
    /// request id is compared by: the same arguments written differently
    /// (spaces round a string, an optional value left empty) are the same.
    pub digest: String,
}

/// Checks `given`, the `args` of the request, against `command`.
pub fn check(
    messages: &Messages,
    sealer: &Sealer,
    command: &BotCommand,
    given: Option<Value>,
) -> Result<Checked, ApiError> {
    let given = match given {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(map)) => map,
        Some(_) => return Err(field_problem("args", messages, MessageKey::BotArgumentsShape, &[])),
    };
    let mut faults: Vec<(String, Vec<String>)> = Vec::new();
    let mut fault = |option: &str, key: MessageKey| -> Result<(), ApiError> {
        faults.push((format!("args.{option}"), vec![messages.get(key, &[])?]));
        Ok(())
    };

    for name in given.keys() {
        if !command.options.iter().any(|option| &option.name == name) {
            fault(name, MessageKey::BotArgumentUnexpected)?;
        }
    }
    let mut args = Map::new();
    for option in &command.options {
        let value = given.get(&option.name);
        let accepted = match (option.kind, value) {
            (_, None) => None,
            (OptionKind::String, Some(Value::String(text))) => {
                let text = trimmed(text);
                if text.is_empty() {
                    None
                } else if text.len() > MAX_STRING_BYTES || text.chars().any(char::is_control) {
                    fault(&option.name, MessageKey::BotArgumentText)?;
                    continue;
                } else {
                    Some(Value::String(text.to_string()))
                }
            }
            (OptionKind::String, Some(_)) => {
                fault(&option.name, MessageKey::BotArgumentText)?;
                continue;
            }
            (OptionKind::Integer, Some(Value::Number(number)))
                if number.as_i64().is_some_and(|n| n.unsigned_abs() <= MAX_SAFE_INTEGER as u64) =>
            {
                Some(Value::Number(number.clone()))
            }
            (OptionKind::Integer, Some(_)) => {
                fault(&option.name, MessageKey::BotArgumentInteger)?;
                continue;
            }
            (OptionKind::Boolean, Some(Value::Bool(flag))) => Some(Value::Bool(*flag)),
            (OptionKind::Boolean, Some(_)) => {
                fault(&option.name, MessageKey::BotArgumentBoolean)?;
                continue;
            }
        };
        match accepted {
            Some(value) => {
                args.insert(option.name.clone(), value);
            }
            None if option.required => fault(&option.name, MessageKey::BotArgumentRequired)?,
            None => {}
        }
    }
    if !faults.is_empty() {
        return Err(Problem::validation(faults).into());
    }

    // The digest reads the arguments in the order of the command's options.
    let ordered: Vec<(&str, &Value)> = command
        .options
        .iter()
        .filter_map(|option| args.get(&option.name).map(|value| (option.name.as_str(), value)))
        .collect();
    let canonical = serde_json::to_vec(&ordered).map_err(ApiError::internal)?;
    Ok(Checked {
        digest: digest::arguments(sealer, &canonical),
        args,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bots::manifest::BotOption;
    use serde_json::json;
    use stellarr_messages::Language;

    fn option(name: &str, kind: OptionKind, required: bool) -> BotOption {
        BotOption {
            name: name.to_string(),
            description: "d".to_string(),
            kind,
            required,
        }
    }

    fn command() -> BotCommand {
        BotCommand {
            name: "rzut".to_string(),
            description: "d".to_string(),
            options: vec![
                option("dice", OptionKind::String, true),
                option("sides", OptionKind::Integer, false),
                option("secret", OptionKind::Boolean, false),
                option("note", OptionKind::String, false),
            ],
        }
    }

    fn run(value: Value) -> Result<Checked, ApiError> {
        check(&Messages::new(Language::English), &Sealer::from_key([7u8; 32]), &command(), Some(value))
    }

    /// The names the faults are filed under.
    fn named(result: Result<Checked, ApiError>) -> Vec<String> {
        let Err(ApiError::Problem(problem)) = result else {
            panic!("expected a problem: {result:?}");
        };
        let body = serde_json::to_value(&problem).unwrap();
        let mut keys: Vec<String> = body["errors"].as_object().unwrap().keys().cloned().collect();
        keys.sort();
        keys
    }

    #[test]
    fn a_string_is_trimmed_and_an_empty_one_is_omitted() {
        let checked = run(json!({ "dice": " \u{a0} 2d6\t ", "note": "  \n " })).unwrap();
        assert_eq!(Value::Object(checked.args), json!({ "dice": "2d6" }));

        assert_eq!(named(run(json!({ "dice": "   " }))), ["args.dice"]);
        assert_eq!(named(check(&Messages::new(Language::English), &Sealer::from_key([7u8; 32]), &command(), None)), ["args.dice"]);
    }

    #[test]
    fn a_string_is_bounded_in_bytes_and_holds_no_control_character() {
        assert!(run(json!({ "dice": "x".repeat(512) })).is_ok());
        assert_eq!(named(run(json!({ "dice": "x".repeat(513) }))), ["args.dice"]);
        // 256 two-byte characters are 512 bytes; one more is over.
        assert!(run(json!({ "dice": "ą".repeat(256) })).is_ok());
        assert_eq!(named(run(json!({ "dice": "ą".repeat(257) }))), ["args.dice"]);
        for bad in ["a\u{0}b", "a\nb", "a\u{7f}b", "a\u{85}b", "a\u{9f}b"] {
            assert_eq!(named(run(json!({ "dice": bad }))), ["args.dice"], "{bad:?}");
        }
        // Directional characters pass as typed.
        assert!(run(json!({ "dice": "a\u{202e}b" })).is_ok());
    }

    #[test]
    fn an_integer_is_a_safe_whole_number_and_a_boolean_a_boolean() {
        for good in [json!(0), json!(-7), json!(9_007_199_254_740_991_i64), json!(-9_007_199_254_740_991_i64)] {
            assert!(run(json!({ "dice": "d", "sides": good })).is_ok());
        }
        for bad in [json!(9_007_199_254_740_992_i64), json!(i64::MIN), json!(u64::MAX), json!(2.5), json!(2.0), json!("6"), json!(true), json!(null)] {
            assert_eq!(named(run(json!({ "dice": "d", "sides": bad }))), ["args.sides"]);
        }
        assert!(run(json!({ "dice": "d", "secret": false })).is_ok());
        assert_eq!(named(run(json!({ "dice": "d", "secret": "true" }))), ["args.secret"]);
        assert_eq!(named(run(json!({ "dice": 5 }))), ["args.dice"]);
    }

    #[test]
    fn every_fault_is_named_and_an_unexpected_argument_is_one() {
        assert_eq!(
            named(run(json!({ "sides": "x", "extra": 1, "other": 2 }))),
            ["args.dice", "args.extra", "args.other", "args.sides"]
        );
        assert!(matches!(
            run(json!("2d6")),
            Err(ApiError::Problem(_))
        ));
    }

    #[test]
    fn the_digest_ignores_how_the_same_arguments_were_written() {
        let one = run(json!({ "dice": "2d6", "sides": 6 })).unwrap();
        let two = run(json!({ "sides": 6, "note": " ", "dice": "  2d6 " })).unwrap();
        let other = run(json!({ "dice": "2d6", "sides": 7 })).unwrap();
        assert_eq!(one.digest, two.digest);
        assert_ne!(one.digest, other.digest);
    }
}
