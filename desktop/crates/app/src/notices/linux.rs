use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
static WORKERS: AtomicUsize = AtomicUsize::new(0);
struct Permit;
impl Drop for Permit {
    fn drop(&mut self) {
        WORKERS.fetch_sub(1, Ordering::Relaxed);
    }
}
use futures_lite::{StreamExt, future};
use std::collections::HashMap;
use zbus::{Proxy, connection::Builder, zvariant::Value};

// The notification daemon chooses whether to display and whether default
// actions are supported. Never execute action labels or accept arbitrary IDs.
pub(super) struct Handle(async_channel::Sender<()>);
impl Drop for Handle {
    fn drop(&mut self) {
        self.0.close();
    }
}
pub(super) fn show(label: &'static str, reply: Reply) -> Option<Handle> {
    // A stalled daemon must not grow the number of threads/connections.
    WORKERS
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
            (n < 4).then_some(n + 1)
        })
        .ok()?;
    let permit = Permit;
    let (tx, rx) = async_channel::bounded(1);
    std::thread::Builder::new()
        .name("desktop-notice".into())
        .spawn(move || {
            let _permit = permit;
            if pollster::block_on(deliver(label, &reply, rx)).is_err() {
                reply.send(false)
            }
        })
        .ok()?;
    Some(Handle(tx))
}
/// Asks the session bus whether a notification service answers.
pub(super) fn probe(answer: Answer) {
    if WORKERS
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
            (n < 4).then_some(n + 1)
        })
        .is_err()
    {
        return;
    }
    let permit = Permit;
    let _ = std::thread::Builder::new()
        .name("desktop-notice".into())
        .spawn(move || {
            let _permit = permit;
            answer.send(if pollster::block_on(capabilities()).is_ok() {
                Popups::Ready
            } else {
                Popups::Missing
            })
        });
}
async fn capabilities() -> zbus::Result<Vec<String>> {
    let bus = Builder::session()?
        .method_timeout(std::time::Duration::from_secs(3))
        .build()
        .await?;
    let name = "org.freedesktop.Notifications";
    let p = Proxy::new(&bus, name, "/org/freedesktop/Notifications", name).await?;
    p.call("GetCapabilities", &()).await
}
async fn deliver(label: &str, reply: &Reply, rx: async_channel::Receiver<()>) -> zbus::Result<()> {
    let bus = Builder::session()?
        .method_timeout(std::time::Duration::from_secs(3))
        .build()
        .await?;
    let name = "org.freedesktop.Notifications";
    let p = Proxy::new(&bus, name, "/org/freedesktop/Notifications", name).await?;
    let mut signals = p.receive_all_signals().await?;
    let hints = HashMap::from([
        ("suppress-sound", Value::Bool(true)),
        ("transient", Value::Bool(true)),
    ]);
    if rx.is_closed() {
        return Ok(());
    }
    let id: u32 = p
        .call(
            "Notify",
            &(
                "Stellarr",
                0u32,
                "",
                "Stellarr",
                label,
                vec!["default", "Open"],
                hints,
                15_000i32,
            ),
        )
        .await?;
    let watch = async {
        while let Some(signal) = signals.next().await {
            let body = signal.body();
            match signal.header().member().map(|m| m.as_str()) {
                Some("ActionInvoked") if matches!(body.deserialize::<(u32,String)>(),Ok((n,key)) if n==id && key=="default") =>
                {
                    reply.send(true);
                    return true;
                }
                Some("NotificationClosed") if matches!(body.deserialize::<(u32,u32)>(),Ok((n,_)) if n==id) =>
                {
                    return false;
                }
                _ => {}
            }
        }
        false
    };
    if future::or(
        async {
            let _ = rx.recv().await;
            true
        },
        watch,
    )
    .await
    {
        let _: zbus::Result<()> = p.call("CloseNotification", &(id,)).await;
    }
    Ok(())
}
