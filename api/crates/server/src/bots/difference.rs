//! What changed between two revisions of a bot's manifest, and what an
//! approval of the newer one does to an installation (`sdk/BOT-CONTRACT.md`,
//! section 3, *Approve an update*).
//!
//! A command or an option is known by its name, so a renamed one is a removal
//! and an addition. The order of commands and options is only how they are
//! listed and is not compared. The kind of the whole is what decides the
//! outcome:
//!
//! - `display`: names, descriptions, the author's details and the version
//!   only. Every installation moves to the new revision.
//! - `removal`: no change that needs consent, and at least one command gone.
//!   Every installation moves as well: a removed command stops being callable
//!   at once. Display changes that come with it move with it, since they apply
//!   at once anyway.
//! - `consent`: anything else (an added command, an added or removed option, a
//!   changed type or requiredness, a permission). An installation stays on
//!   the revision its owner accepted.

use serde::Serialize;

use super::manifest::{BotCommand, BotManifest, BotOption};

/// What kind of update the differences make.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Display,
    Removal,
    Consent,
}

/// What differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum What {
    /// The bot's name.
    #[serde(rename = "name")]
    Name,
    /// The description of the bot, of a command (`command` set) or of an
    /// option (`command` and `option` set).
    #[serde(rename = "description")]
    Description,
    /// The author's name or address.
    #[serde(rename = "author")]
    Author,
    #[serde(rename = "command.added")]
    CommandAdded,
    #[serde(rename = "command.removed")]
    CommandRemoved,
    #[serde(rename = "option.added")]
    OptionAdded,
    #[serde(rename = "option.removed")]
    OptionRemoved,
    #[serde(rename = "option.type")]
    OptionType,
    #[serde(rename = "option.required")]
    OptionRequired,
    #[serde(rename = "permission.added")]
    PermissionAdded,
    #[serde(rename = "permission.removed")]
    PermissionRemoved,
}

impl What {
    /// Whether a server owner has to accept this before it applies to their
    /// installation.
    fn needs_consent(self) -> bool {
        !matches!(
            self,
            What::Name | What::Description | What::Author | What::CommandRemoved
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Change {
    pub what: What,
    pub command: Option<String>,
    pub option: Option<String>,
    /// The permission that was added or removed; left out of any other change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Difference {
    pub kind: Kind,
    pub changes: Vec<Change>,
}

impl Difference {
    /// Whether an installation pinned to the older revision moves to the newer
    /// one the moment it is approved.
    pub fn moves_at_once(&self) -> bool {
        self.kind != Kind::Consent
    }
}

fn change(what: What, command: Option<&str>, option: Option<&str>) -> Change {
    Change {
        what,
        command: command.map(str::to_string),
        option: option.map(str::to_string),
        permission: None,
    }
}

fn permission(what: What, name: &str) -> Change {
    Change {
        permission: Some(name.to_string()),
        ..change(what, None, None)
    }
}

/// The differences between `old` and `new`, and their kind.
pub fn compare(old: &BotManifest, new: &BotManifest) -> Difference {
    let mut changes = Vec::new();
    if old.name != new.name {
        changes.push(change(What::Name, None, None));
    }
    if old.description != new.description {
        changes.push(change(What::Description, None, None));
    }
    if old.author != new.author {
        changes.push(change(What::Author, None, None));
    }
    for name in &new.permissions {
        if !old.permissions.contains(name) {
            changes.push(permission(What::PermissionAdded, name));
        }
    }
    for name in &old.permissions {
        if !new.permissions.contains(name) {
            changes.push(permission(What::PermissionRemoved, name));
        }
    }
    for command in &old.commands {
        if !new.commands.iter().any(|other| other.name == command.name) {
            changes.push(change(What::CommandRemoved, Some(&command.name), None));
        }
    }
    for command in &new.commands {
        match old.commands.iter().find(|other| other.name == command.name) {
            None => changes.push(change(What::CommandAdded, Some(&command.name), None)),
            Some(before) => compare_command(before, command, &mut changes),
        }
    }
    let kind = if changes.iter().any(|c| c.what.needs_consent()) {
        Kind::Consent
    } else if changes.iter().any(|c| c.what == What::CommandRemoved) {
        Kind::Removal
    } else {
        Kind::Display
    };
    Difference { kind, changes }
}

fn compare_command(old: &BotCommand, new: &BotCommand, changes: &mut Vec<Change>) {
    let command = Some(old.name.as_str());
    if old.description != new.description {
        changes.push(change(What::Description, command, None));
    }
    for option in &old.options {
        if !new.options.iter().any(|other| other.name == option.name) {
            changes.push(change(What::OptionRemoved, command, Some(&option.name)));
        }
    }
    for option in &new.options {
        match old.options.iter().find(|other| other.name == option.name) {
            None => changes.push(change(What::OptionAdded, command, Some(&option.name))),
            Some(before) => compare_option(command, before, option, changes),
        }
    }
}

fn compare_option(command: Option<&str>, old: &BotOption, new: &BotOption, changes: &mut Vec<Change>) {
    let option = Some(old.name.as_str());
    if old.description != new.description {
        changes.push(change(What::Description, command, option));
    }
    if old.kind != new.kind {
        changes.push(change(What::OptionType, command, option));
    }
    if old.required != new.required {
        changes.push(change(What::OptionRequired, command, option));
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::bots::manifest::parse;

    fn base() -> Value {
        json!({
            "protocol": 1, "id": "dice", "version": "1.0.0", "name": "Dice",
            "description": "Roll dice in a selected channel.",
            "author": { "name": "Dice Club", "url": "https://dice.example" },
            "permissions": ["commands.respond"],
            "commands": [
                { "name": "rzut", "description": "Roll dice.", "options": [
                    { "name": "dice", "description": "Expression", "type": "string", "required": true } ] },
                { "name": "status", "description": "Say hello.", "options": [] }
            ]
        })
    }

    fn manifest(value: &Value) -> BotManifest {
        parse(value.to_string().as_bytes()).unwrap()
    }

    fn between(patch: impl Fn(&mut Value)) -> Difference {
        let mut next = base();
        patch(&mut next);
        compare(&manifest(&base()), &manifest(&next))
    }

    #[test]
    fn a_new_version_alone_is_a_display_change_with_nothing_to_list() {
        let difference = between(|v| v["version"] = "1.0.1".into());
        assert_eq!(difference, Difference { kind: Kind::Display, changes: vec![] });
    }

    #[test]
    fn names_descriptions_and_the_authors_details_are_display_changes() {
        let difference = between(|v| {
            v["name"] = "Dice II".into();
            v["description"] = "Other.".into();
            v["author"]["url"] = "https://dice.example/about".into();
            v["commands"][0]["description"] = "Roll.".into();
            v["commands"][0]["options"][0]["description"] = "What to roll".into();
        });
        assert_eq!(difference.kind, Kind::Display);
        let whats: Vec<_> = difference.changes.iter().map(|c| c.what).collect();
        assert_eq!(
            whats,
            [What::Name, What::Description, What::Author, What::Description, What::Description]
        );
        assert_eq!(difference.changes[3].command.as_deref(), Some("rzut"));
        assert_eq!(difference.changes[4].option.as_deref(), Some("dice"));
        assert!(difference.moves_at_once());
    }

    #[test]
    fn removing_commands_alone_is_a_removal_and_so_is_removal_with_display_changes() {
        let difference = between(|v| {
            v["commands"].as_array_mut().unwrap().pop();
        });
        assert_eq!(difference.kind, Kind::Removal);
        assert_eq!(difference.changes[0].what, What::CommandRemoved);
        assert_eq!(difference.changes[0].command.as_deref(), Some("status"));
        assert!(difference.moves_at_once());

        let with_text = between(|v| {
            v["commands"].as_array_mut().unwrap().pop();
            v["name"] = "Dice II".into();
        });
        assert_eq!(with_text.kind, Kind::Removal);
    }

    #[test]
    fn removing_a_command_does_not_count_its_options_as_removed() {
        let difference = between(|v| {
            v["commands"].as_array_mut().unwrap().remove(0);
        });
        assert_eq!(difference.kind, Kind::Removal);
        assert_eq!(difference.changes.len(), 1);
    }

    #[test]
    fn every_other_change_needs_consent() {
        type Patch = Box<dyn Fn(&mut Value)>;
        let cases: [(&str, Patch, What); 5] = [
            (
                "a command",
                Box::new(|v| {
                    v["commands"].as_array_mut().unwrap().push(
                        json!({ "name": "new", "description": "New.", "options": [] }),
                    )
                }),
                What::CommandAdded,
            ),
            (
                "an option",
                Box::new(|v| {
                    v["commands"][1]["options"] = json!([
                        { "name": "x", "description": "X", "type": "integer", "required": false }
                    ])
                }),
                What::OptionAdded,
            ),
            (
                "an option removed",
                Box::new(|v| v["commands"][0]["options"] = json!([])),
                What::OptionRemoved,
            ),
            (
                "a type",
                Box::new(|v| v["commands"][0]["options"][0]["type"] = "integer".into()),
                What::OptionType,
            ),
            (
                "requiredness",
                Box::new(|v| v["commands"][0]["options"][0]["required"] = false.into()),
                What::OptionRequired,
            ),
        ];
        for (label, patch, what) in cases {
            let difference = between(|v| patch(v));
            assert_eq!(difference.kind, Kind::Consent, "{label}");
            assert!(difference.changes.iter().any(|c| c.what == what), "{label}");
            assert!(!difference.moves_at_once(), "{label}");
        }
    }

    #[test]
    fn a_permission_that_comes_or_goes_needs_consent_and_is_named() {
        let mut posting = base();
        posting["permissions"] = json!(["commands.respond", "messages.send"]);
        let (without, with) = (manifest(&base()), manifest(&posting));
        for (difference, what) in [
            (compare(&without, &with), "permission.added"),
            (compare(&with, &without), "permission.removed"),
        ] {
            assert_eq!(
                serde_json::to_value(&difference).unwrap(),
                json!({ "kind": "consent", "changes": [
                    { "what": what, "command": null, "option": null, "permission": "messages.send" } ] })
            );
        }
        posting["permissions"] = json!(["messages.send", "commands.respond"]);
        assert_eq!(compare(&with, &manifest(&posting)).changes, [], "the order is not a change");
    }

    #[test]
    fn a_consent_change_with_a_removal_beside_it_is_consent() {
        let difference = between(|v| {
            v["commands"].as_array_mut().unwrap().pop();
            v["commands"][0]["options"][0]["required"] = false.into();
        });
        assert_eq!(difference.kind, Kind::Consent);
    }

    #[test]
    fn the_order_of_commands_and_options_is_not_a_change() {
        let difference = between(|v| v["commands"].as_array_mut().unwrap().reverse());
        assert_eq!(difference, Difference { kind: Kind::Display, changes: vec![] });
    }

    #[test]
    fn a_change_is_written_with_the_names_of_the_contract() {
        let difference = between(|v| {
            v["commands"][0]["options"][0]["type"] = "integer".into();
        });
        let written = serde_json::to_value(&difference).unwrap();
        assert_eq!(
            written,
            json!({ "kind": "consent", "changes": [
                { "what": "option.type", "command": "rzut", "option": "dice" } ] })
        );
    }
}
