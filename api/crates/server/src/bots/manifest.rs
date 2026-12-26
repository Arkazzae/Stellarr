//! `stellarr.bot.json`, read as section 2 of `sdk/BOT-CONTRACT.md` says.
//!
//! Stricter than the activity manifest (`activities/mod.rs`), which accepts
//! fields it does not know: every object here refuses an unknown field and a
//! duplicate key (Serde reports both when a struct is read), every field is
//! required, and every bound is checked before the manifest is admitted.
//! `sdk/dev/bot-manifest.js` holds the same rules for `stellarr bot validate`,
//! and `sdk/test/fixtures/bot-manifest-parity.json` holds the two to each
//! other. This side stops at the first fault; the SDK lists them all.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::fmt;

use aws_lc_rs::digest::{SHA256, digest as sha256};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::activities::author_url;
use crate::encoding::hex_upper;

/// The file limit: 64 KiB.
pub const MAX_BYTES: usize = 64 * 1024;
/// The one protocol version this instance speaks.
pub const PROTOCOL: u64 = 1;
/// The permission that delivers commands; a manifest that declares any asks
/// for it, and one that asks for it declares some.
pub const RESPOND: &str = "commands.respond";
/// The permission to be called by a mention or a reply (`calls`).
pub const MENTIONS: &str = "mentions.respond";
/// The permission to read the channel's recent messages while answering
/// (`reading`). It says something only of a bot that can be called.
pub const HISTORY: &str = "history.read";
/// The permission to answer members who write to the bot in private
/// (`private`). It needs no channel.
pub const DIRECT: &str = "direct.respond";
/// What a manifest may ask for; `permissionNames` in `sdk/dev/bot-manifest.js`
/// accepts the same. The second is for messages the bot sends on its own, the
/// last for playing in the voice channel of a member who called it (`playing`).
pub const PERMISSIONS: [&str; 6] =
    [RESPOND, super::sends::PERMISSION, MENTIONS, HISTORY, DIRECT, super::playing::PERMISSION];
/// At most this many commands.
pub const MAX_COMMANDS: usize = 32;
/// At most this many options to a command.
pub const MAX_OPTIONS: usize = 8;
/// A bot's or an author's name, in UTF-8 bytes.
pub const NAME_BYTES: usize = 64;
/// A description, in UTF-8 bytes.
pub const DESCRIPTION_BYTES: usize = 240;

/// What is wrong with a manifest: names the field and the rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestError(String);

impl ManifestError {
    fn at(path: &str, rule: impl fmt::Display) -> Self {
        Self(format!("{path}: {rule}"))
    }
    pub fn message(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ManifestError {}

/// A manifest that passed every rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BotManifest {
    pub protocol: u64,
    pub id: String,
    pub version: String,
    pub name: String,
    pub description: String,
    pub author: BotAuthor,
    pub permissions: Vec<String>,
    pub commands: Vec<BotCommand>,
}

impl BotManifest {
    /// Whether the manifest asks for the permission.
    pub fn may(&self, permission: &str) -> bool {
        self.permissions.iter().any(|asked| asked == permission)
    }

    /// Whether members can call the bot in a channel, by a command or by a
    /// mention: what the channels chosen for its commands are of use to.
    pub fn callable(&self) -> bool {
        self.may(RESPOND) || self.may(MENTIONS)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BotAuthor {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BotCommand {
    pub name: String,
    pub description: String,
    pub options: Vec<BotOption>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BotOption {
    pub name: String,
    pub description: String,
    #[serde(rename = "type")]
    pub kind: OptionKind,
    pub required: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OptionKind {
    String,
    Integer,
    Boolean,
}

// What the file says, before the rules. Scalars stay `Value` so that a wrong
// type is reported against its field; objects and lists are typed so that
// Serde sees every key of them (unknown and duplicate keys, missing fields).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    protocol: Value,
    id: Value,
    version: Value,
    name: Value,
    description: Value,
    author: RawAuthor,
    permissions: Vec<Value>,
    commands: Vec<RawCommand>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAuthor {
    name: Value,
    url: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCommand {
    name: Value,
    description: Value,
    options: Vec<RawOption>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOption {
    name: Value,
    description: Value,
    #[serde(rename = "type")]
    kind: Value,
    required: Value,
}

/// The SHA-256 of the bytes as submitted, in capital hexadecimal as
/// `auth::tokens::hash` writes one. A version is approved against it.
pub fn digest(bytes: &[u8]) -> String {
    hex_upper(sha256(&SHA256, bytes).as_ref())
}

/// How two versions rank, build metadata ignored, as SemVer 2.0.0 says;
/// `None` when either is not SemVer.
pub fn compare_versions(left: &str, right: &str) -> Option<Ordering> {
    let left = semver::Version::parse(left).ok()?;
    let right = semver::Version::parse(right).ok()?;
    Some(left.cmp_precedence(&right))
}

/// Reads and checks a submitted manifest.
pub fn parse(bytes: &[u8]) -> Result<BotManifest, ManifestError> {
    if bytes.len() > MAX_BYTES {
        return Err(ManifestError::at(
            "file",
            format!("at most {MAX_BYTES} bytes, found {}", bytes.len()),
        ));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| ManifestError::at("file", "not valid UTF-8"))?;
    let raw: RawManifest = serde_json::from_str(text)
        .map_err(|error| ManifestError::at("file", format!("not a bot manifest: {error}")))?;

    if raw.protocol.as_u64() != Some(PROTOCOL) {
        return Err(ManifestError::at("protocol", "must be the integer 1"));
    }
    let id = slug("id", &raw.id)?;
    let version = match &raw.version {
        Value::String(text) if semver::Version::parse(text).is_ok() => text.clone(),
        _ => return Err(ManifestError::at("version", "must be a SemVer version")),
    };
    let name = text_of("name", &raw.name, NAME_BYTES)?;
    let description = text_of("description", &raw.description, DESCRIPTION_BYTES)?;
    let author = BotAuthor {
        name: text_of("author.name", &raw.author.name, NAME_BYTES)?,
        url: match &raw.author.url {
            Value::String(url) if author_url(url) => url.clone(),
            _ => {
                return Err(ManifestError::at(
                    "author.url",
                    "must be an https:// link of printable ASCII with a lowercase DNS host, at most 2048 bytes",
                ));
            }
        },
    };
    let mut permissions = Vec::with_capacity(raw.permissions.len());
    for (at, permission) in raw.permissions.iter().enumerate() {
        match permission.as_str() {
            Some(known) if PERMISSIONS.contains(&known) => permissions.push(known.to_string()),
            _ => {
                return Err(ManifestError::at(
                    &format!("permissions[{at}]"),
                    format!("unsupported permission, this version knows {}", PERMISSIONS.join(", ")),
                ));
            }
        }
    }
    if permissions.is_empty() {
        return Err(ManifestError::at(
            "permissions",
            format!("must list at least one of {}", PERMISSIONS.join(", ")),
        ));
    }
    if permissions.iter().collect::<HashSet<_>>().len() != permissions.len() {
        return Err(ManifestError::at("permissions", "must not list a permission twice"));
    }
    // This permission is what delivers commands, so neither is without the other.
    if permissions.iter().any(|p| p == RESPOND) {
        if !(1..=MAX_COMMANDS).contains(&raw.commands.len()) {
            return Err(ManifestError::at(
                "commands",
                format!("between 1 and {MAX_COMMANDS} commands, found {}", raw.commands.len()),
            ));
        }
    } else if !raw.commands.is_empty() {
        return Err(ManifestError::at(
            "permissions",
            format!("must contain {RESPOND} when there are commands"),
        ));
    }
    // What may be read is read while answering, and a voice channel is joined
    // when somebody in it calls, so a bot nobody can call has no use for
    // either.
    let asks = |name: &str| permissions.iter().any(|p| p == name);
    for name in [HISTORY, super::playing::PERMISSION] {
        if asks(name) && !asks(RESPOND) && !asks(MENTIONS) {
            return Err(ManifestError::at(
                "permissions",
                format!("must contain {RESPOND} or {MENTIONS} beside {name}"),
            ));
        }
    }
    let mut commands = Vec::with_capacity(raw.commands.len());
    let mut command_names = HashSet::new();
    for (at, command) in raw.commands.iter().enumerate() {
        let path = format!("commands[{at}]");
        let name = slug(&format!("{path}.name"), &command.name)?;
        if !command_names.insert(name.clone()) {
            return Err(ManifestError::at(
                &format!("{path}.name"),
                format!("`{name}` is already a command (command names must be unique)"),
            ));
        }
        let description = text_of(&format!("{path}.description"), &command.description, DESCRIPTION_BYTES)?;
        if command.options.len() > MAX_OPTIONS {
            return Err(ManifestError::at(
                &format!("{path}.options"),
                format!("at most {MAX_OPTIONS} options, found {}", command.options.len()),
            ));
        }
        let mut options = Vec::with_capacity(command.options.len());
        let mut option_names = HashSet::new();
        for (index, option) in command.options.iter().enumerate() {
            let path = format!("{path}.options[{index}]");
            let name = slug(&format!("{path}.name"), &option.name)?;
            if !option_names.insert(name.clone()) {
                return Err(ManifestError::at(
                    &format!("{path}.name"),
                    format!("`{name}` is already an option of this command (option names must be unique)"),
                ));
            }
            let kind = match option.kind.as_str() {
                Some("string") => OptionKind::String,
                Some("integer") => OptionKind::Integer,
                Some("boolean") => OptionKind::Boolean,
                _ => {
                    return Err(ManifestError::at(
                        &format!("{path}.type"),
                        "must be string, integer, boolean",
                    ));
                }
            };
            let Value::Bool(required) = option.required else {
                return Err(ManifestError::at(&format!("{path}.required"), "must be true or false"));
            };
            options.push(BotOption {
                name,
                description: text_of(&format!("{path}.description"), &option.description, DESCRIPTION_BYTES)?,
                kind,
                required,
            });
        }
        commands.push(BotCommand { name, description, options });
    }
    Ok(BotManifest { protocol: PROTOCOL, id, version, name, description, author, permissions, commands })
}

/// `^[a-z][a-z0-9-]{0,31}$`
fn is_slug(text: &str) -> bool {
    let bytes = text.as_bytes();
    (1..=32).contains(&bytes.len())
        && bytes[0].is_ascii_lowercase()
        && bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

fn slug(path: &str, value: &Value) -> Result<String, ManifestError> {
    match value {
        Value::String(text) if is_slug(text) => Ok(text.clone()),
        Value::String(_) => Err(ManifestError::at(
            path,
            "must be 1 to 32 characters of a-z, 0-9 and -, starting with a letter",
        )),
        _ => Err(ManifestError::at(path, "must be text")),
    }
}

/// A name or a description: not blank, within `maximum` bytes, and without a
/// control character (U+0000 to U+001F and U+007F to U+009F).
fn text_of(path: &str, value: &Value, maximum: usize) -> Result<String, ManifestError> {
    let Value::String(text) = value else {
        return Err(ManifestError::at(path, "must be text"));
    };
    if text.trim().is_empty() {
        return Err(ManifestError::at(path, "must not be blank"));
    }
    if text.len() > maximum {
        return Err(ManifestError::at(path, format!("must be at most {maximum} UTF-8 bytes")));
    }
    if text.chars().any(char::is_control) {
        return Err(ManifestError::at(path, "must not contain a control character"));
    }
    Ok(text.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../../../../sdk/test/fixtures/bot-manifest-parity.json");

    fn fixture() -> Value {
        serde_json::from_str(FIXTURE).unwrap()
    }

    fn base() -> String {
        fixture()["base"].to_string()
    }

    #[test]
    fn production_manifest_matches_sdk_cases() {
        let fixture = fixture();
        let base = fixture["base"].as_object().unwrap();
        for case in fixture["cases"].as_array().unwrap() {
            let mut fields = base.clone();
            fields.extend(case["fields"].as_object().unwrap().clone());
            let verdict = parse(Value::Object(fields).to_string().as_bytes());
            assert_eq!(
                verdict.is_ok(),
                case["valid"].as_bool().unwrap(),
                "{}: {verdict:?}",
                case["label"]
            );
        }
    }

    #[test]
    fn production_raw_manifest_matches_sdk_cases() {
        let fixture = fixture();
        for case in fixture["rawCases"].as_array().unwrap() {
            let mut fields = fixture["base"].as_object().unwrap().clone();
            for key in case["without"].as_array().unwrap() {
                fields.remove(key.as_str().unwrap());
            }
            let kept = Value::Object(fields).to_string();
            let body = &kept[1..kept.len() - 1];
            let members = case["members"].as_str().unwrap();
            let comma = if body.is_empty() || members.is_empty() { "" } else { "," };
            let verdict = parse(format!("{{{body}{comma}{members}}}").as_bytes());
            assert_eq!(
                verdict.is_ok(),
                case["valid"].as_bool().unwrap(),
                "{}: {verdict:?}",
                case["label"]
            );
        }
    }

    #[test]
    fn the_contracts_example_is_read_whole() {
        let manifest = parse(base().as_bytes()).unwrap();
        assert_eq!(manifest.id, "dice");
        assert_eq!(manifest.permissions, ["commands.respond"]);
        assert_eq!(manifest.commands[0].options[0].kind, OptionKind::String);
        assert!(manifest.commands[0].options[0].required);
        let sent = serde_json::to_value(&manifest).unwrap();
        assert_eq!(sent["commands"][0]["options"][0]["type"], "string");
        assert_eq!(sent["author"]["url"], "https://dice.example");
    }

    #[test]
    fn an_error_names_the_field_and_the_rule() {
        let named = |raw: String, expected: &str| {
            let error = parse(raw.as_bytes()).unwrap_err().to_string();
            assert!(error.contains(expected), "{error} should contain {expected}");
        };
        let with = |patch: &dyn Fn(&mut Value)| {
            let mut value = fixture()["base"].clone();
            patch(&mut value);
            value.to_string()
        };
        named(with(&|v| v["protocol"] = 2.into()), "protocol: must be the integer 1");
        named(with(&|v| v["id"] = "Dice".into()), "id: must be 1 to 32 characters");
        named(with(&|v| v["name"] = "  ".into()), "name: must not be blank");
        named(with(&|v| v["description"] = "é".repeat(121).into()), "description: must be at most 240");
        named(with(&|v| v["name"] = "a\u{7}".into()), "name: must not contain a control character");
        named(with(&|v| v["permissions"] = ["x"].into()), "permissions[0]: unsupported permission");
        named(
            with(&|v| v["permissions"] = Value::Array(vec![])),
            "permissions: must list at least one of commands.respond, messages.send, mentions.respond, history.read",
        );
        named(
            with(&|v| v["permissions"] = ["messages.send"].into()),
            "permissions: must contain commands.respond when there are commands",
        );
        named(
            with(&|v| {
                v["permissions"] = ["messages.send", "history.read"].into();
                v["commands"] = Value::Array(vec![]);
            }),
            "permissions: must contain commands.respond or mentions.respond beside history.read",
        );
        named(with(&|v| v["commands"] = Value::Array(vec![])), "commands: between 1 and 32 commands, found 0");
        named(
            with(&|v| v["permissions"] = ["commands.respond", "commands.respond"].into()),
            "permissions: must not list a permission twice",
        );
        named(with(&|v| v["author"]["url"] = "http://a.example".into()), "author.url: must be an https://");
        named(
            with(&|v| v["commands"][0]["options"][0]["type"] = "float".into()),
            "commands[0].options[0].type: must be string, integer, boolean",
        );
        named(with(&|v| v["extra"] = 1.into()), "unknown field `extra`");
        named(with(&|v| v["author"]["more"] = 1.into()), "unknown field `more`");
        named(with(&|v| v["commands"][0]["more"] = 1.into()), "unknown field `more`");
        named(with(&|v| v["commands"][0]["options"][0]["more"] = 1.into()), "unknown field `more`");
        named(base().replace("\"id\":\"dice\"", "\"id\":\"dice\",\"id\":\"dice\""), "duplicate field `id`");
        named(
            base().replace("\"required\":true", "\"required\":true,\"required\":true"),
            "duplicate field `required`",
        );
        named(with(&|v| {
            v.as_object_mut().unwrap().remove("commands");
        }), "missing field `commands`");
    }

    #[test]
    fn a_file_is_limited_to_64_kib_of_utf8() {
        let base = base();
        let padded = |size: usize| format!("{base}{}", " ".repeat(size - base.len()));
        assert!(parse(padded(MAX_BYTES).as_bytes()).is_ok());
        let error = parse(padded(MAX_BYTES + 1).as_bytes()).unwrap_err();
        assert!(error.to_string().contains("at most 65536 bytes"), "{error}");

        let mut broken = base.clone().into_bytes();
        let at = base.find("Dice Club").unwrap();
        broken[at] = 0xff;
        let error = parse(&broken).unwrap_err();
        assert!(error.to_string().contains("UTF-8"), "{error}");

        let mut bom = vec![0xef, 0xbb, 0xbf];
        bom.extend_from_slice(base.as_bytes());
        assert!(parse(&bom).is_err());
        assert!(parse(b"").is_err());
        assert!(parse(b"[]").is_err());
    }

    #[test]
    fn the_digest_is_the_sha256_of_the_submitted_bytes() {
        // SHA-256("abc"), from FIPS 180-2; the bytes come from a string here,
        // never from a checked-out file, whose line endings a checkout may change.
        assert_eq!(
            digest("abc".as_bytes()),
            "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
        );
        assert_ne!(digest(b"a\n"), digest(b"a\r\n"));
        let manifest = base();
        assert_eq!(digest(manifest.as_bytes()), digest(manifest.clone().as_bytes()));
        assert_ne!(digest(manifest.as_bytes()), digest(format!("{manifest} ").as_bytes()));
    }

    #[test]
    fn versions_compare_by_semver_precedence() {
        let order = |a, b| compare_versions(a, b);
        assert_eq!(order("1.0.0", "1.0.1"), Some(Ordering::Less));
        assert_eq!(order("1.10.0", "1.9.0"), Some(Ordering::Greater));
        assert_eq!(order("1.0.0-alpha", "1.0.0"), Some(Ordering::Less));
        assert_eq!(order("1.0.0-alpha.2", "1.0.0-alpha.10"), Some(Ordering::Less));
        assert_eq!(order("1.0.0-alpha.1", "1.0.0-alpha"), Some(Ordering::Greater));
        assert_eq!(order("1.0.0+one", "1.0.0+two"), Some(Ordering::Equal));
        assert_eq!(order("1.0", "1.0.0"), None);
        assert_eq!(order("1.0.0", "v1.0.0"), None);
    }
}
