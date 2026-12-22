//! The encryption settings pane: the account, the key kept on this device,
//! every device holding keys, recovery code changes and resets.
use super::*;
use crate::encryption::{Backup, Device, Keeping, Report, Status, Task};
use locker::{Fault, Storage};

const MAX_DEVICES: usize = 100;

fn clean(text: String, limit: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(limit)
        .collect()
}

// A list that cannot be read is shown as such. Only an ended session stops.
/// Whether the account confirms changes with a password, as the web asks
/// before showing the field. An answer that cannot be read counts as yes.
async fn has_password(api: &Api) -> ResultWire<bool> {
    let url = format!("{}/api/me/security", api.origin);
    match http::read::<Value>(api.session(api.client.get(url))).await {
        Ok(security) => Ok(security["hasPassword"] != false),
        Err(crate::SESSION) => Err(crate::SESSION),
        Err(_) => Ok(true),
    }
}

async fn devices(api: &Api) -> ResultWire<Option<Vec<Device>>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Own {
        id: String,
        #[serde(default)]
        label: String,
        #[serde(default)]
        created_at: String,
        #[serde(default)]
        last_seen_at: Option<String>,
        #[serde(default)]
        current: bool,
    }
    #[derive(Deserialize)]
    struct List {
        devices: Vec<Own>,
    }
    let url = format!("{}/api/me/encryption/devices", api.origin);
    match http::read::<List>(api.session(api.client.get(url))).await {
        Ok(list) => Ok(Some(
            list.devices
                .into_iter()
                .filter(|d| http::valid_id(&d.id))
                .take(MAX_DEVICES)
                .map(|d| Device {
                    id: d.id,
                    label: clean(d.label, 100),
                    created_at: clean(d.created_at, 40),
                    last_seen_at: clean(d.last_seen_at.unwrap_or_default(), 40),
                    current: d.current,
                })
                .collect(),
        )),
        Err(crate::SESSION) => Err(crate::SESSION),
        Err(_) => Ok(None),
    }
}

impl Vault {
    pub(crate) async fn settings(&mut self, api: &Api, task: Task) -> ResultWire<Report> {
        match self.settle(api, task).await {
            // A wrong code costs one of the few attempts, so the pane says
            // how many are left.
            Err(WRONG_CODE) => match Self::backup_state(api).await {
                Ok(Backup {
                    remaining: Some(left),
                    ..
                }) => Ok(Report::WrongCode(left)),
                _ => Err(WRONG_CODE),
            },
            settled => settled,
        }
    }

    async fn settle(&mut self, api: &Api, task: Task) -> ResultWire<Report> {
        let notice = match task {
            Task::Status => None,
            Task::Unlock(code) => {
                if code.reveal().is_empty() {
                    return Err(CODE);
                }
                let account = Self::account(api).await?;
                if account["recoveryVersion"] == 1 {
                    return Err(BACKUP);
                }
                self.account_key(api, code.reveal(), &account["accountKey"])
                    .await?;
                Some("Odblokowano klucz konta na tym urządzeniu.")
            }
            Task::Prepare => {
                if let Some(code) = setup::prepare(self, api).await? {
                    return Ok(Report::Code {
                        code,
                        ticket: None,
                        legacy: false,
                        reset: false,
                        password: false,
                    });
                }
                None
            }
            Task::Setup(code) => {
                setup::setup(self, api, code.reveal()).await?;
                Some("Zapisano kopię klucza konta.")
            }
            Task::Change(current) => {
                let (code, ticket, legacy) =
                    self.prepare_replacement(api, current.reveal()).await?;
                return Ok(Report::Code {
                    code,
                    ticket: Some(ticket),
                    legacy,
                    reset: false,
                    password: has_password(api).await?,
                });
            }
            Task::PrepareReset => {
                let (code, ticket) = self.prepare_reset(api).await?;
                return Ok(Report::Code {
                    code,
                    ticket: Some(ticket),
                    legacy: false,
                    reset: true,
                    password: has_password(api).await?,
                });
            }
            Task::Replace(ticket, password) | Task::Reset(ticket, password) => {
                self.replace_backup(api, &ticket, password.reveal()).await?;
                // The write succeeded. A later account notification checks
                // the new state, even if this read fails.
                if let Err(crate::SESSION) = self.sync_account(api).await {
                    return Err(crate::SESSION);
                }
                Some("Zapisano nową kopię klucza konta.")
            }
            Task::RemoveDevice(id) => {
                if !http::valid_id(&id) {
                    return Err(INVALID);
                }
                let url = format!("{}/api/me/encryption/devices/{id}", api.origin);
                http::checked(api.session(api.client.delete(url))).await?;
                Some("Usunięto klucze z urządzenia.")
            }
        };
        Ok(Report::Status(Box::new(self.status(api, notice).await?)))
    }

    async fn status(&mut self, api: &Api, notice: Option<&'static str>) -> ResultWire<Status> {
        let account = Self::account(api).await?;
        let own = &account["accountKey"];
        let has_key = !own.is_null();
        let unlocked = has_key && matches!(self.locker.account(own).await, Ok(Some(_)));
        let devices = if has_key {
            devices(api).await?
        } else {
            Some(Vec::new())
        };
        Ok(Status {
            has_key,
            unlocked,
            backup: !account["backup"].is_null(),
            migration: account["recoveryVersion"] == 1,
            keeping: match self.locker.storage() {
                Storage::System => Keeping::Device,
                Storage::Session(Fault::Off) => Keeping::Session,
                Storage::Session(Fault::Missing) => Keeping::Missing,
                #[cfg(any(target_os = "linux", target_os = "macos", test))]
                Storage::Session(Fault::Locked) => Keeping::Locked,
                #[cfg(any(target_os = "macos", test))]
                Storage::Session(Fault::Refused) => Keeping::Refused,
                Storage::Session(Fault::Failed) => Keeping::Failed,
            },
            devices,
            notice,
        })
    }
}

#[cfg(test)]
mod tests;
