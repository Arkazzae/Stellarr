//! The provider the operator chose, as it is stored, and which provider is in
//! effect: the one rule (contract B2) that every route asks.
//!
//! 1. The GIF switch (`OperationsSettings.GiphyEnabled`) is off: none. Never
//!    chosen counts as on.
//! 2. A custom provider is chosen and its manifest is stored: that provider,
//!    with or without a key.
//! 3. Otherwise (GIPHY chosen, or nothing chosen): GIPHY while its key is
//!    set, else none. An installation from before the choice existed, with a
//!    key and nothing chosen, keeps GIPHY.

use rusqlite::{Connection, OptionalExtension, params};

use super::protocol::{LinkTemplate, Manifest, Origin};
use crate::secrets::{self, ResolvedSecrets};
use crate::values::{Id, Timestamp};

/// The two types of provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Giphy,
    Custom,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Giphy => "giphy",
            Kind::Custom => "custom",
        }
    }

    fn parse(text: &str) -> Option<Kind> {
        match text {
            "giphy" => Some(Kind::Giphy),
            "custom" => Some(Kind::Custom),
            _ => None,
        }
    }
}

/// The stored choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen {
    pub kind: Kind,
    /// `giphy`, or the base of a custom provider.
    pub address: String,
    /// The manifest of a custom provider; none for GIPHY, or for a stored one
    /// this server cannot read any more.
    pub manifest: Option<Manifest>,
    pub updated_at: Timestamp,
}

impl Chosen {
    /// What changes whenever the provider or its manifest does: what the
    /// caches of its answers are kept under.
    pub fn generation(&self) -> String {
        format!("{}\n{}", self.address, self.updated_at.to_db_text())
    }
}

/// The choice of `server`, if one was made.
pub fn load(db: &Connection, server: Id) -> rusqlite::Result<Option<Chosen>> {
    let row: Option<(String, String, Option<String>, Timestamp)> = db
        .query_row(
            "SELECT \"Kind\", \"Address\", \"Manifest\", \"UpdatedAt\" FROM \"GifProviders\" WHERE \"ServerId\" = ?1",
            [server],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    Ok(row.and_then(|(kind, address, manifest, updated_at)| {
        Some(Chosen {
            kind: Kind::parse(&kind)?,
            address,
            manifest: manifest.and_then(|text| serde_json::from_str(&text).ok()),
            updated_at,
        })
    }))
}

/// Stores a choice in place of the one there was. The caller commits.
pub fn save(
    db: &Connection,
    server: Id,
    kind: Kind,
    address: &str,
    manifest: Option<&Manifest>,
    now: Timestamp,
) -> rusqlite::Result<()> {
    let manifest = manifest.map(|manifest| {
        serde_json::to_string(manifest).expect("a manifest is always written as JSON")
    });
    db.execute(
        "INSERT INTO \"GifProviders\" (\"ServerId\", \"Kind\", \"Address\", \"Manifest\", \"UpdatedAt\") VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (\"ServerId\") DO UPDATE SET \"Kind\" = excluded.\"Kind\", \"Address\" = excluded.\"Address\",
             \"Manifest\" = excluded.\"Manifest\", \"UpdatedAt\" = excluded.\"UpdatedAt\"",
        params![server, kind.name(), address, manifest, now],
    )?;
    Ok(())
}

/// Removes the choice: back to nothing chosen. The caller commits.
pub fn clear(db: &Connection, server: Id) -> rusqlite::Result<()> {
    db.execute("DELETE FROM \"GifProviders\" WHERE \"ServerId\" = ?1", [server])?;
    Ok(())
}

/// The GIF switch of `server`: none until the operator moves it.
pub fn switch(db: &Connection, server: Id) -> rusqlite::Result<Option<bool>> {
    Ok(db
        .query_row(
            "SELECT \"GiphyEnabled\" FROM \"OperationsSettings\" WHERE \"ServerId\" = ?1",
            [server],
            |row| row.get::<_, Option<bool>>(0),
        )
        .optional()?
        .flatten())
}

/// A custom provider in effect.
#[derive(Debug, Clone)]
pub struct Custom {
    pub address: String,
    pub manifest: Manifest,
    pub generation: String,
}

impl Custom {
    pub fn origin(&self) -> Option<Origin> {
        Origin::new(&self.address, &self.manifest)
    }
}

/// The provider in effect, by the rule at the top of this file.
#[derive(Debug, Clone)]
pub enum InEffect {
    None,
    Giphy,
    Custom(Custom),
}

impl InEffect {
    pub fn kind(&self) -> Option<Kind> {
        match self {
            InEffect::None => None,
            InEffect::Giphy => Some(Kind::Giphy),
            InEffect::Custom(_) => Some(Kind::Custom),
        }
    }
}

/// The rule itself, on what is stored.
pub fn in_effect(switch: Option<bool>, chosen: Option<&Chosen>, secrets: &ResolvedSecrets) -> InEffect {
    if !switch.unwrap_or(true) {
        return InEffect::None;
    }
    if let Some(chosen) = chosen
        && chosen.kind == Kind::Custom
        && let Some(manifest) = &chosen.manifest
    {
        return InEffect::Custom(Custom {
            address: chosen.address.clone(),
            manifest: manifest.clone(),
            generation: chosen.generation(),
        });
    }
    if secrets.get(&secrets::GIPHY_API_KEY).is_set() {
        InEffect::Giphy
    } else {
        InEffect::None
    }
}

/// The type the operator's panel names: the stored choice, or with nothing
/// chosen GIPHY while its key is set.
pub fn chosen_kind(chosen: Option<&Chosen>, secrets: &ResolvedSecrets) -> Option<Kind> {
    match chosen {
        Some(chosen) => Some(chosen.kind),
        None => secrets
            .get(&secrets::GIPHY_API_KEY)
            .is_set()
            .then_some(Kind::Giphy),
    }
}

/// Everything the instance's GIFs depend on, read in one go.
pub struct Read {
    pub switch: Option<bool>,
    pub chosen: Option<Chosen>,
    pub secrets: ResolvedSecrets,
}

impl Read {
    pub fn in_effect(&self) -> InEffect {
        in_effect(self.switch, self.chosen.as_ref(), &self.secrets)
    }
}

/// Reads the switch, the choice and the secrets of the instance server.
pub fn read(
    db: &Connection,
    environment: &crate::settings::EnvironmentSecrets,
    sealer: &crate::seal::Sealer,
) -> rusqlite::Result<Read> {
    let secrets = secrets::read(db, environment, sealer)?;
    let Some(server) = crate::permissions::membership::instance_server(db)? else {
        return Ok(Read {
            switch: None,
            chosen: None,
            secrets,
        });
    };
    Ok(Read {
        switch: switch(db, server)?,
        chosen: load(db, server)?,
        secrets,
    })
}

/// The `link` of the custom provider in effect, which needs no secret to
/// know: for the link previews, which leave its GIFs alone.
pub fn custom_link(db: &Connection) -> rusqlite::Result<Option<LinkTemplate>> {
    let Some(server) = crate::permissions::membership::instance_server(db)? else {
        return Ok(None);
    };
    if !switch(db, server)?.unwrap_or(true) {
        return Ok(None);
    }
    Ok(load(db, server)?
        .filter(|chosen| chosen.kind == Kind::Custom)
        .and_then(|chosen| chosen.manifest)
        .and_then(|manifest| LinkTemplate::parse(&manifest.link).ok()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::EnvironmentSecrets;
    use crate::testing::new_database;

    fn manifest() -> Manifest {
        Manifest {
            name: "My GIFs".into(),
            link: "https://gifs.example.com/g/{id}".into(),
            media_hosts: vec![],
            attribution: None,
        }
    }

    fn chosen(kind: Kind, manifest: Option<Manifest>) -> Chosen {
        Chosen {
            kind,
            address: "https://gifs.example.com".into(),
            manifest,
            updated_at: Timestamp::now(),
        }
    }

    async fn secrets(giphy: bool) -> ResolvedSecrets {
        let (_folder, database) = new_database();
        let sealer = crate::seal::Sealer::from_key([3u8; 32]);
        database
            .write(move |tx| {
                if giphy {
                    crate::secrets::set(tx, &sealer, &crate::secrets::GIPHY_API_KEY, "k")?;
                }
                crate::secrets::read(tx, &EnvironmentSecrets::with(&[]), &sealer)
            })
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn the_switch_then_a_stored_custom_provider_then_a_giphy_key_decide() {
        let (with_key, without_key) = (secrets(true).await, secrets(false).await);
        let custom = chosen(Kind::Custom, Some(manifest()));
        let giphy = chosen(Kind::Giphy, None);
        let unreadable = chosen(Kind::Custom, None);

        let kind = |switch, chosen: Option<&Chosen>, secrets| in_effect(switch, chosen, secrets).kind();
        // Never chosen and a key: GIPHY, as before the choice existed.
        assert_eq!(kind(None, None, &with_key), Some(Kind::Giphy));
        assert_eq!(kind(None, None, &without_key), None);
        assert_eq!(kind(Some(false), None, &with_key), None);
        assert_eq!(kind(Some(false), Some(&custom), &with_key), None);
        assert_eq!(kind(None, Some(&custom), &without_key), Some(Kind::Custom));
        assert_eq!(kind(Some(true), Some(&custom), &with_key), Some(Kind::Custom));
        assert_eq!(kind(None, Some(&giphy), &with_key), Some(Kind::Giphy));
        assert_eq!(kind(None, Some(&giphy), &without_key), None);
        assert_eq!(kind(None, Some(&unreadable), &with_key), Some(Kind::Giphy));
        assert_eq!(chosen_kind(None, &with_key), Some(Kind::Giphy));
        assert_eq!(chosen_kind(None, &without_key), None);
        assert_eq!(chosen_kind(Some(&custom), &with_key), Some(Kind::Custom));
    }
}
