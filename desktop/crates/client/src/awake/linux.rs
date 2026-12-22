//! The desktop portal's word on staying awake, or the desktop's own where
//! there is no portal, as Chrome asks (power_save_blocker_linux.cc). Without
//! either the system does as it is set.
use super::What;
use ashpd::zbus::{
    self, Connection, Proxy,
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};
use futures_util::StreamExt;
use std::{collections::HashMap, time::Duration};
use tokio::{sync::oneshot, time::timeout};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
/// How long a portal has to say no. One that says nothing agreed.
const ANSWER: Duration = Duration::from_secs(2);

/// Held by a thread of its own, which sleeps until this is dropped.
pub(super) struct Guard {
    _until: oneshot::Sender<()>,
}
impl Guard {
    pub fn hold(what: What) -> Option<Self> {
        let (_until, dropped) = oneshot::channel();
        // Said in the language of the thread that asks.
        let reason = what.reason();
        std::thread::Builder::new()
            .name("awake".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_time()
                    .build();
                if let Ok(runtime) = runtime {
                    let _ = runtime.block_on(keep(what, reason, dropped));
                }
            })
            .ok()?;
        Some(Self { _until })
    }
}

/// Both desktops and portals forget what was asked over a connection that is
/// gone, so nothing is left behind by an app that ends.
async fn keep(what: What, reason: &str, dropped: oneshot::Receiver<()>) -> zbus::Result<()> {
    let bus = Connection::session().await?;
    if let Ok(Some(request)) = portal(&bus, what, reason).await {
        let _ = dropped.await;
        return request.call("Close", &()).await;
    }
    let service = desktop(&bus, what).await?;
    let cookie: u32 = service.call("Inhibit", &("Stellarr", reason)).await?;
    let _ = dropped.await;
    service.call("UnInhibit", &(cookie,)).await
}

/// The portal's request, which lasts until it is closed. None when it said no.
async fn portal(
    bus: &Connection,
    what: What,
    reason: &str,
) -> zbus::Result<Option<Proxy<'static>>> {
    const TOKEN: &str = "stellarr";
    let name = bus.unique_name().map_or("", |name| name.as_str());
    let name = name.trim_start_matches(':').replace('.', "_");
    // Known beforehand, so that no answer is missed.
    let path = format!("/org/freedesktop/portal/desktop/request/{name}/{TOKEN}");
    let request = Proxy::new(bus, PORTAL, path, "org.freedesktop.portal.Request").await?;
    let mut answers = request.receive_signal("Response").await?;
    let portal = Proxy::new(
        bus,
        PORTAL,
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Inhibit",
    )
    .await?;
    let flags: u32 = match what {
        What::Computer => 4,
        What::Display => 8,
    };
    let options = HashMap::from([
        ("handle_token", Value::from(TOKEN)),
        ("reason", Value::from(reason)),
    ]);
    let _: OwnedObjectPath = portal.call("Inhibit", &("", flags, options)).await?;
    let refused = match timeout(ANSWER, answers.next()).await {
        Ok(Some(answer)) => {
            let body = answer.body();
            let (code, _): (u32, HashMap<String, OwnedValue>) = body.deserialize()?;
            code != 0
        }
        _ => false,
    };
    Ok((!refused).then_some(request))
}

/// What keeps a desktop without a portal awake.
async fn desktop(bus: &Connection, what: What) -> zbus::Result<Proxy<'static>> {
    let (name, path, interface) = match what {
        What::Computer => (
            "org.freedesktop.PowerManagement",
            "/org/freedesktop/PowerManagement/Inhibit",
            "org.freedesktop.PowerManagement.Inhibit",
        ),
        What::Display => (
            "org.freedesktop.ScreenSaver",
            "/org/freedesktop/ScreenSaver",
            "org.freedesktop.ScreenSaver",
        ),
    };
    Proxy::new(bus, name, path, interface).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use ashpd::zbus::{MessageStream, message::Type};
    use std::sync::mpsc::{Receiver, channel};

    /// A desktop that has `name` on this test's own bus. It gives what is
    /// asked for, unless its answer is a portal's `refusal`, and says what it
    /// heard.
    fn desktop(name: &'static str, refusal: u32) -> Receiver<String> {
        let (said, heard) = channel();
        let (ready, serves) = channel();
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap();
            runtime.block_on(async {
                let bus = Connection::session().await.unwrap();
                let mut calls = MessageStream::from(&bus);
                bus.request_name(name).await.unwrap();
                ready.send(()).unwrap();
                while let Some(Ok(call)) = calls.next().await {
                    let (header, body) = (call.header(), call.body());
                    if header.message_type() != Type::MethodCall {
                        continue;
                    }
                    let member = header.member().map_or("", |m| m.as_str());
                    let takes = body.signature().to_string_no_parens();
                    let words = match (member, takes.as_str()) {
                        ("Inhibit", "sua{sv}") => {
                            type Asked = (String, u32, HashMap<String, OwnedValue>);
                            let (_, flags, options): Asked = body.deserialize().unwrap();
                            let token = options["handle_token"].downcast_ref::<&str>().unwrap();
                            let sender = header.sender().unwrap().as_str();
                            let sender = sender[1..].replace('.', "_");
                            let path =
                                format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
                            let path = OwnedObjectPath::try_from(path).unwrap();
                            bus.reply(&header, &path).await.unwrap();
                            let answer = (refusal, HashMap::<&str, Value>::new());
                            bus.emit_signal(
                                None::<&str>,
                                path,
                                "org.freedesktop.portal.Request",
                                "Response",
                                &answer,
                            )
                            .await
                            .unwrap();
                            format!("asked for {flags}")
                        }
                        ("Inhibit", "ss") => {
                            let (app, _): (String, String) = body.deserialize().unwrap();
                            bus.reply(&header, &7u32).await.unwrap();
                            format!("asked by {app}")
                        }
                        ("UnInhibit", "u") => {
                            let cookie: u32 = body.deserialize().unwrap();
                            bus.reply(&header, &()).await.unwrap();
                            format!("let go of {cookie}")
                        }
                        ("Close", _) => {
                            bus.reply(&header, &()).await.unwrap();
                            "closed".into()
                        }
                        _ => continue,
                    };
                    let _ = said.send(words);
                }
            })
        });
        serves.recv_timeout(Duration::from_secs(5)).unwrap();
        heard
    }
    fn next(heard: &Receiver<String>) -> String {
        heard.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    /// Runs the ignored tests here, each on a session bus made for it, so
    /// never on the bus of the person running the tests.
    #[test]
    fn a_desktop_is_asked_and_told_when_it_is_over() {
        for test in [
            "a_portal_holds_a_request_until_it_is_closed",
            "a_portal_that_refuses_leaves_it_to_the_desktop",
            "a_system_without_a_desktop_hears_nothing",
        ] {
            let ran = std::process::Command::new("dbus-run-session")
                .arg("--")
                .arg(std::env::current_exe().unwrap())
                .arg(format!("awake::system::tests::{test}"))
                .args(["--exact", "--ignored"])
                .output();
            match ran {
                Ok(out) => {
                    let said = String::from_utf8_lossy(&out.stdout);
                    assert!(out.status.success(), "{said}");
                    assert!(said.contains("1 passed"), "{said}");
                }
                Err(e) if std::env::var_os("CI").is_none() => eprintln!("skipped: {e}"),
                Err(e) => panic!("dbus-run-session: {e}"),
            }
        }
    }

    #[test]
    #[ignore = "needs a session bus of its own, see above"]
    fn a_portal_holds_a_request_until_it_is_closed() {
        let heard = desktop(PORTAL, 0);
        for (what, asked) in [
            (What::Display, "asked for 8"),
            (What::Computer, "asked for 4"),
        ] {
            let guard = Guard::hold(what);
            assert_eq!(next(&heard), asked);
            let quiet = heard.recv_timeout(Duration::from_millis(300));
            assert!(quiet.is_err(), "{quiet:?}");
            drop(guard);
            assert_eq!(next(&heard), "closed");
        }
        // One let go of before the desktop has answered is not left behind.
        drop(Guard::hold(What::Display));
        assert_eq!(next(&heard), "asked for 8");
        assert_eq!(next(&heard), "closed");
    }

    #[test]
    #[ignore = "needs a session bus of its own, see above"]
    fn a_portal_that_refuses_leaves_it_to_the_desktop() {
        let portal = desktop(PORTAL, 2);
        for (name, what, flags) in [
            ("org.freedesktop.ScreenSaver", What::Display, "asked for 8"),
            (
                "org.freedesktop.PowerManagement",
                What::Computer,
                "asked for 4",
            ),
        ] {
            let heard = desktop(name, 0);
            let guard = Guard::hold(what);
            assert_eq!(next(&portal), flags);
            assert_eq!(next(&heard), "asked by Stellarr");
            drop(guard);
            assert_eq!(next(&heard), "let go of 7");
        }
    }

    #[test]
    #[ignore = "needs a session bus of its own, see above"]
    fn a_system_without_a_desktop_hears_nothing() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let (_held, dropped) = oneshot::channel();
        let asked = runtime.block_on(async {
            timeout(Duration::from_secs(5), keep(What::Display, "", dropped)).await
        });
        assert!(asked.unwrap().is_err());
    }
}
