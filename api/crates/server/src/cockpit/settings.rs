//! What the operator configures in the panel: the instance's name and time
//! zone, mail, retention, the rules of the second step.
//!
//! The settings live in one row of the instance server. Until the operator
//! saves, there is none and the installation's own values stand in for it;
//! the first save writes it. Everything that reads a setting reads the row
//! again, so a change counts from the next request on (mail, the second
//! step's rules, retention and the GIF switch all do). The GIF provider
//! itself is chosen apart, in [`super::gifs`].

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use stellarr_mail::{MailSettings, MailTransport, Provider};
use stellarr_messages::MessageKey;
use stellarr_smtp::Security;

use crate::auth::{fresh, policy};
use crate::database::DbError;
use crate::http::{ApiError, ApiResult, Problem, json_response};
use crate::instance::operations::{self, Loaded, Settings as Row, Update};
use crate::panel::{self};
use crate::permissions::membership::InstanceOwner;
use crate::secrets::{self, ResolvedSecrets};
use crate::settings::Config;
use crate::state::AppState;
use crate::values::{Id, Timestamp};

/// The layered configuration the installation's defaults come from: what the
/// process was started with.
fn config(state: &AppState) -> Config {
    let variables: Vec<(String, String)> = std::env::vars().collect();
    Config::layered(state.settings().environment.name(), &variables)
}

/// The settings row of the instance server, or what stands in for it.
pub(super) fn load(db: &Connection, state: &AppState, server: Id) -> rusqlite::Result<Loaded> {
    let created: Timestamp = db.query_row(
        "SELECT \"CreatedAt\" FROM \"Servers\" WHERE \"Id\" = ?1",
        [server],
        |row| row.get(0),
    )?;
    operations::load(db, server, created, &config(state))
}

/// The transport this row and the secrets make.
pub(super) fn transport(row: &Row, secrets: &ResolvedSecrets) -> MailTransport {
    MailTransport::resolve(
        Some(&MailSettings {
            smtp_host: row.smtp_host.clone(),
            smtp_port: u16::try_from(row.smtp_port).unwrap_or(stellarr_mail::DEFAULT_SMTP_PORT),
            smtp_security: row.smtp_security.clone(),
            smtp_username: row.smtp_username.clone(),
            resend_enabled: row.resend_enabled,
        }),
        secrets.resend_api_key().expose(),
        secrets.smtp_password().expose(),
    )
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SettingsDto {
    instance_name: String,
    public_url: String,
    time_zone: String,
    upload_user_limit_bytes: i64,
    mailing_enabled: bool,
    mail_provider: &'static str,
    mail_from_address: String,
    resend_api_key_configured: bool,
    invite_mail_enabled: bool,
    recovery_mail_enabled: bool,
    alert_mail_enabled: bool,
    backup_retention_days: i64,
    log_retention_days: i64,
    orphan_object_retention_days: i64,
    automatic_cleanup_enabled: bool,
    updated_at: String,
    resend_enabled: bool,
    smtp_host: String,
    smtp_port: i64,
    smtp_security: &'static str,
    smtp_username: String,
    smtp_password_configured: bool,
    mail_ready: bool,
    push_ready: bool,
    #[serde(flatten)]
    gifs: super::gifs::GifFields,
    mfa_requirement: &'static str,
    trusted_device_days: i64,
    auth_challenge_minutes: i64,
    email_code_minutes: i64,
    email_code_cooldown_seconds: i64,
    email_code_max_attempts: i64,
    email_code_sends_per_hour: i64,
    cli_recovery_minutes: i64,
    android_minimum_version: Option<String>,
    incoming_webhooks_enabled: bool,
    bot_revision_grace_days: i64,
}

fn dto(
    db: &Connection,
    state: &AppState,
    name: String,
    row: &Row,
    secrets: &ResolvedSecrets,
) -> rusqlite::Result<SettingsDto> {
    let transport = transport(row, secrets);
    Ok(SettingsDto {
        instance_name: name,
        public_url: state.settings().operations.public_url.clone(),
        time_zone: row.time_zone.clone(),
        upload_user_limit_bytes: crate::admission::user_limit(
            db,
            state.settings().uploads.max_stored_bytes_per_user,
        )?,
        mailing_enabled: row.mailing_enabled,
        mail_provider: transport.provider.name(),
        mail_from_address: row.mail_from_address.clone(),
        resend_api_key_configured: secrets.resend_api_key().is_set(),
        invite_mail_enabled: row.invite_mail_enabled,
        recovery_mail_enabled: row.recovery_mail_enabled,
        alert_mail_enabled: row.alert_mail_enabled,
        backup_retention_days: row.backup_retention_days,
        log_retention_days: row.log_retention_days,
        orphan_object_retention_days: row.orphan_object_retention_days,
        automatic_cleanup_enabled: row.automatic_cleanup_enabled,
        updated_at: row.updated_at.to_wire_text(),
        resend_enabled: transport.provider == Provider::Resend,
        smtp_host: row.smtp_host.clone(),
        smtp_port: row.smtp_port,
        smtp_security: match Security::parse(Some(&row.smtp_security)) {
            Security::Tls => "tls",
            Security::None => "none",
            Security::StartTls => "starttls",
        },
        smtp_username: row.smtp_username.clone(),
        smtp_password_configured: secrets.smtp_password().is_set(),
        mail_ready: transport.ready,
        push_ready: crate::delivery::vapid_keys(&state.settings().push).is_some(),
        gifs: super::gifs::fields(
            row.giphy_enabled,
            crate::gifs::provider::load(db, row.server)?.as_ref(),
            secrets,
        ),
        mfa_requirement: policy::normalize_requirement(Some(&row.mfa_requirement)),
        trusted_device_days: row.trusted_device_days,
        auth_challenge_minutes: row.auth_challenge_minutes,
        email_code_minutes: row.email_code_minutes,
        email_code_cooldown_seconds: row.email_code_cooldown_seconds,
        email_code_max_attempts: row.email_code_max_attempts,
        email_code_sends_per_hour: row.email_code_sends_per_hour,
        cli_recovery_minutes: row.cli_recovery_minutes,
        android_minimum_version: row.android_minimum_version.clone(),
        incoming_webhooks_enabled: row.incoming_webhooks_enabled,
        bot_revision_grace_days: row.bot_revision_grace_days,
    })
}

fn instance_name(db: &Connection, server: Id) -> rusqlite::Result<String> {
    db.query_row(
        "SELECT \"Name\" FROM \"Servers\" WHERE \"Id\" = ?1",
        [server],
        |row| row.get(0),
    )
}

pub(super) async fn read(
    State(state): State<AppState>,
    InstanceOwner(server): InstanceOwner,
) -> ApiResult<Response> {
    let reading = state.clone();
    let answer = state
        .database()
        .read(move |db| -> Result<SettingsDto, DbError> {
            let row = load(db, &reading, server)?.settings;
            let secrets = secrets::read(db, &reading.settings().secrets, reading.sealer())?;
            Ok(dto(
                db,
                &reading,
                instance_name(db, server)?,
                &row,
                &secrets,
            )?)
        })
        .await?;
    Ok(json_response(StatusCode::OK, &answer))
}

/// What a request to change the settings may say. A flag or a number it
/// leaves out reads as off or zero, which the rules below then refuse; the
/// members that are optional are left as they are when left out.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Change {
    instance_name: Option<String>,
    time_zone: Option<String>,
    upload_user_limit_bytes: Option<i64>,
    #[serde(default)]
    mailing_enabled: bool,
    mail_from_address: Option<String>,
    #[serde(default)]
    invite_mail_enabled: bool,
    #[serde(default)]
    recovery_mail_enabled: bool,
    #[serde(default)]
    alert_mail_enabled: bool,
    #[serde(default)]
    backup_retention_days: i32,
    #[serde(default)]
    log_retention_days: i32,
    #[serde(default)]
    orphan_object_retention_days: i32,
    #[serde(default)]
    automatic_cleanup_enabled: bool,
    smtp_host: Option<String>,
    #[serde(default)]
    smtp_port: Option<i32>,
    smtp_security: Option<String>,
    smtp_username: Option<String>,
    resend_enabled: Option<bool>,
    /// The GIF switch; `giphyEnabled` is its older name. Left out or `null`:
    /// as it is.
    #[serde(alias = "giphyEnabled")]
    gifs_enabled: Option<bool>,
    mfa_requirement: Option<String>,
    #[serde(default)]
    trusted_device_days: Option<i32>,
    #[serde(default)]
    auth_challenge_minutes: Option<i32>,
    #[serde(default)]
    email_code_minutes: Option<i32>,
    #[serde(default)]
    email_code_cooldown_seconds: Option<i32>,
    #[serde(default)]
    email_code_max_attempts: Option<i32>,
    #[serde(default)]
    email_code_sends_per_hour: Option<i32>,
    #[serde(default)]
    cli_recovery_minutes: Option<i32>,
    /// Left out or `null`: as it is. Empty text removes the floor.
    android_minimum_version: Option<String>,
    /// Left out or `null`: as it is.
    incoming_webhooks_enabled: Option<bool>,
    /// Whole days from 1 to 365. Left out or `null`: as it is.
    bot_revision_grace_days: Option<i32>,
}

impl Change {
    /// Who may skip a second step needs a fresh one to be changed.
    fn changes_account_security(&self) -> bool {
        self.mfa_requirement.is_some()
            || self.trusted_device_days.is_some()
            || self.auth_challenge_minutes.is_some()
            || self.email_code_minutes.is_some()
            || self.email_code_cooldown_seconds.is_some()
            || self.email_code_max_attempts.is_some()
            || self.email_code_sends_per_hour.is_some()
            || self.cli_recovery_minutes.is_some()
    }

    /// A change of anything about mail: the server that sends every account
    /// mail (which a stolen session could point elsewhere), the sender, whether
    /// mail is sent at all and which kinds of it are. Every mail setting change
    /// requires a fresh second step.
    fn changes_mail(&self, row: &Row) -> bool {
        self.mailing_enabled != row.mailing_enabled
            || self.mail_from_address.as_deref().unwrap_or("").trim() != row.mail_from_address
            || self.invite_mail_enabled != row.invite_mail_enabled
            || self.recovery_mail_enabled != row.recovery_mail_enabled
            || self.alert_mail_enabled != row.alert_mail_enabled
            || self.smtp_host.as_deref().is_some_and(|host| host.trim() != row.smtp_host)
            || self.smtp_port.is_some_and(|port| i64::from(port) != row.smtp_port)
            || self.smtp_security.as_deref().is_some_and(|security| {
                !security.trim().eq_ignore_ascii_case(&row.smtp_security)
            })
            || self
                .smtp_username
                .as_deref()
                .is_some_and(|name| name.trim() != row.smtp_username)
            || self.resend_enabled.is_some_and(|resend| Some(resend) != row.resend_enabled)
    }

    /// A new floor for the Android client turns away every older build, as the
    /// desktop's does, so it takes a fresh second step.
    fn changes_android_floor(&self, row: &Row) -> bool {
        self.android_minimum_version.as_deref().is_some_and(|version| {
            let version = version.trim();
            version != row.android_minimum_version.as_deref().unwrap_or("")
        })
    }

    /// Whether the request turns webhooks on. Turning them on lets a secret URL
    /// put messages into channels, so it takes a fresh second step; turning
    /// them off, or sending the value they have, does not.
    fn turns_webhooks_on(&self, row: &Row) -> bool {
        self.incoming_webhooks_enabled == Some(true) && !row.incoming_webhooks_enabled
    }

    /// Whether the request turns GIFs on. With GIFs on, members' browsers
    /// contact GIPHY or this server contacts the custom provider for them, so
    /// it takes a fresh second step, as turning webhooks on does; turning
    /// them off does not. Never chosen counts as on.
    fn turns_gifs_on(&self, row: &Row) -> bool {
        self.gifs_enabled == Some(true) && !row.giphy_enabled.unwrap_or(true)
    }

    /// Which way the switch went, when this request moves it.
    fn webhooks_switched(&self, row: &Row) -> Option<bool> {
        self.incoming_webhooks_enabled
            .filter(|&on| on != row.incoming_webhooks_enabled)
    }

    /// The whole of the request as the shared rules read it.
    fn update(&self) -> Update {
        let wide = |value: Option<i32>| value.map(i64::from);
        Update {
            instance_name: self.instance_name.clone().unwrap_or_default(),
            time_zone: self.time_zone.clone().unwrap_or_default(),
            mailing_enabled: self.mailing_enabled,
            mail_from_address: self.mail_from_address.clone().unwrap_or_default(),
            invite_mail_enabled: self.invite_mail_enabled,
            recovery_mail_enabled: self.recovery_mail_enabled,
            alert_mail_enabled: self.alert_mail_enabled,
            backup_retention_days: i64::from(self.backup_retention_days),
            log_retention_days: i64::from(self.log_retention_days),
            orphan_object_retention_days: i64::from(self.orphan_object_retention_days),
            automatic_cleanup_enabled: self.automatic_cleanup_enabled,
            smtp_host: self.smtp_host.clone(),
            smtp_port: wide(self.smtp_port),
            smtp_security: self.smtp_security.clone(),
            smtp_username: self.smtp_username.clone(),
            resend_enabled: self.resend_enabled,
            giphy_enabled: self.gifs_enabled,
            mfa_requirement: self.mfa_requirement.clone(),
            trusted_device_days: wide(self.trusted_device_days),
            auth_challenge_minutes: wide(self.auth_challenge_minutes),
            email_code_minutes: wide(self.email_code_minutes),
            email_code_cooldown_seconds: wide(self.email_code_cooldown_seconds),
            email_code_max_attempts: wide(self.email_code_max_attempts),
            email_code_sends_per_hour: wide(self.email_code_sends_per_hour),
            cli_recovery_minutes: wide(self.cli_recovery_minutes),
            android_minimum_version: self.android_minimum_version.clone(),
            incoming_webhooks_enabled: self.incoming_webhooks_enabled,
            bot_revision_grace_days: wide(self.bot_revision_grace_days),
        }
    }
}

pub(super) async fn update(State(state): State<AppState>, request: Request) -> ApiResult<Response> {
    let panel::Bound {
        caller,
        server,
        body,
    } = panel::bind_then_gate::<Change>(&state, request, false).await?;
    let Some(change) = body else {
        return Err(ApiError::bad_request());
    };
    let messages = *state.messages();
    let update = change.update();
    let grace_changed = change.bot_revision_grace_days.is_some();
    let writing = state.clone();
    let answer = state
        .database()
        .write(move |tx| -> Result<SettingsDto, ApiError> {
            let Loaded { mut settings, stored } = load(tx, &writing, server)?;
            let mut problems = operations::validate_change(&update, &messages, Some(&settings))?;
            if change
                .upload_user_limit_bytes
                .is_some_and(|bytes| !(0..=9_007_199_254_740_991).contains(&bytes))
            {
                problems.push((
                    "uploadUserLimitBytes",
                    vec![messages.get(MessageKey::CockpitUploadQuotaRange, &[])?],
                ));
            }
            if !problems.is_empty() {
                return Err(Problem::validation(
                    problems
                        .into_iter()
                        .map(|(field, texts)| (field.to_string(), texts))
                        .collect(),
                )
                .into());
            }
            // Who may skip a second step, and where the mail with codes and
            // reset links goes, need a fresh one; the rest of the page does not.
            if (change.changes_account_security()
                || change.changes_mail(&settings)
                || change.changes_android_floor(&settings)
                || change.turns_webhooks_on(&settings)
                || change.turns_gifs_on(&settings))
                && !fresh::has_fresh_second_step(tx, caller.user, Some(caller.session), Timestamp::now())?
            {
                return Err(fresh::refusal(&messages)?.into());
            }
            let switched = change.webhooks_switched(&settings);
            let name = operations::apply(&mut settings, &update, Timestamp::now());
            operations::save(tx, &settings, stored, &name)?;
            if let Some(bytes) = change.upload_user_limit_bytes {
                crate::admission::set_user_limit(tx, bytes)?;
            }
            panel::record(tx, server, caller.user, panel::settings_updated(&writing)?)?;
            if let Some(on) = switched {
                panel::record(tx, server, caller.user, panel::webhooks_switched(&writing, on)?)?;
            }
            let secrets = secrets::read(tx, &writing.settings().secrets, writing.sealer())?;
            Ok(dto(tx, &writing, name, &settings, &secrets)?)
        })
        .await?;
    if grace_changed {
        state.bot_revisions_alarm().ring();
    }
    Ok(json_response(StatusCode::OK, &answer))
}
