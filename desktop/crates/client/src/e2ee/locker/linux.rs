//! The Secret Service of the desktop session (GNOME Keyring, KWallet and
//! others) over the session bus. The secret crosses the local bus with the
//! plain algorithm. A locked collection is reported, never prompted for, so
//! sign-in cannot wait on a dialog.
use super::{Bytes, Fault, Keystore, Pending};
use ashpd::zbus::{
    self, Connection, Proxy,
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};
use std::collections::HashMap;
use zeroize::Zeroizing;

const BUS: &str = "org.freedesktop.secrets";
const ROOT: &str = "/org/freedesktop/secrets";
const LABEL: &str = "Stellarr Desktop E2EE";

pub(super) struct SecretService;

struct Session {
    bus: Connection,
    service: Proxy<'static>,
    path: OwnedObjectPath,
}

fn fault(error: zbus::Error) -> Fault {
    match error {
        zbus::Error::MethodError(name, ..) if name.as_str().ends_with(".IsLocked") => Fault::Locked,
        _ => Fault::Failed,
    }
}

async fn session() -> Result<Session, Fault> {
    let bus = Connection::session().await.map_err(|_| Fault::Missing)?;
    let service = Proxy::new(&bus, BUS, ROOT, "org.freedesktop.Secret.Service")
        .await
        .map_err(|_| Fault::Missing)?;
    let (_, path): (OwnedValue, OwnedObjectPath) = service
        .call("OpenSession", &("plain", Value::from("")))
        .await
        .map_err(|_| Fault::Missing)?;
    Ok(Session { bus, service, path })
}

fn attributes(item: &str) -> HashMap<&str, &str> {
    HashMap::from([("application", "stellarr-desktop"), ("stellarr-e2ee", item)])
}

impl Session {
    async fn find(
        &self,
        item: &str,
    ) -> Result<(Vec<OwnedObjectPath>, Vec<OwnedObjectPath>), Fault> {
        self.service
            .call("SearchItems", &attributes(item))
            .await
            .map_err(fault)
    }
    async fn item(&self, path: OwnedObjectPath) -> Result<Proxy<'static>, Fault> {
        Proxy::new(&self.bus, BUS, path, "org.freedesktop.Secret.Item")
            .await
            .map_err(fault)
    }
}

impl Keystore for SecretService {
    fn load<'a>(&'a self, item: &'a str) -> Pending<'a, Option<Bytes>> {
        Box::pin(async move {
            let session = session().await?;
            let (unlocked, locked) = session.find(item).await?;
            let Some(path) = unlocked.into_iter().next() else {
                return if locked.is_empty() {
                    Ok(None)
                } else {
                    Err(Fault::Locked)
                };
            };
            type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);
            let (secret,): (Secret,) = session
                .item(path)
                .await?
                .call("GetSecret", &(&session.path,))
                .await
                .map_err(fault)?;
            Ok(Some(Zeroizing::new(secret.2)))
        })
    }

    fn save<'a>(&'a self, item: &'a str, secret: &'a [u8]) -> Pending<'a, ()> {
        Box::pin(async move {
            let session = session().await?;
            let collection: OwnedObjectPath = session
                .service
                .call("ReadAlias", &("default",))
                .await
                .map_err(fault)?;
            if collection.as_str() == "/" {
                return Err(Fault::Missing);
            }
            let properties = HashMap::from([
                ("org.freedesktop.Secret.Item.Label", Value::from(LABEL)),
                (
                    "org.freedesktop.Secret.Item.Attributes",
                    Value::from(attributes(item)),
                ),
            ]);
            let parameters: &[u8] = &[];
            let (_, prompt): (OwnedObjectPath, OwnedObjectPath) = Proxy::new(
                &session.bus,
                BUS,
                collection,
                "org.freedesktop.Secret.Collection",
            )
            .await
            .map_err(fault)?
            .call(
                "CreateItem",
                &(
                    properties,
                    (
                        &session.path,
                        parameters,
                        secret,
                        "application/octet-stream",
                    ),
                    true,
                ),
            )
            .await
            .map_err(fault)?;
            if prompt.as_str() == "/" {
                Ok(())
            } else {
                Err(Fault::Locked)
            }
        })
    }

    fn delete<'a>(&'a self, item: &'a str) -> Pending<'a, ()> {
        Box::pin(async move {
            let session = session().await?;
            let (unlocked, locked) = session.find(item).await?;
            for path in unlocked {
                let prompt: OwnedObjectPath = session
                    .item(path)
                    .await?
                    .call("Delete", &())
                    .await
                    .map_err(fault)?;
                if prompt.as_str() != "/" {
                    return Err(Fault::Locked);
                }
            }
            if locked.is_empty() {
                Ok(())
            } else {
                Err(Fault::Locked)
            }
        })
    }
}
