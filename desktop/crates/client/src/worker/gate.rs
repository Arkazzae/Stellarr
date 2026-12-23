//! Opens the app for a session and, when it cannot be shown, waits for what
//! the person does about it, as the web's gate does (pages/HomePage.tsx): a
//! start that failed is tried again, by itself once this computer has a
//! network again, and an account shut out of the server can sign out. Only a
//! session the server no longer takes leads back to the sign-in form.
use super::*;
use crate::{
    BROKEN, LIMITED, MISSING, REJECTED, SIGN_OUT_FAILED, SIGNED_OUT, SIGNED_OUT_HERE,
    SIGNED_OUT_KEPT, Shut, Stop,
};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};

/// How often a computer without a network is looked at for one. The look
/// asks the system's routes and sends nothing.
const LOOK: Duration = Duration::from_secs(1);
/// An app that loses a room or its server sooner than this after it opened
/// is not opened again by itself.
const SETTLED: Duration = Duration::from_secs(10);

pub(super) async fn run(
    mut api: Api,
    restoring: bool,
    keep: bool,
    dir: Option<PathBuf>,
    mut rx: mpsc::Receiver<Command>,
    out: &Output,
) -> ResultWire<()> {
    let dir = dir.as_deref();
    let mut user = None;
    let mut kept = None;
    // The availability is the account's, whichever server is open.
    let mut own = presence::Own::default();
    // An app opened anew by itself still has its fields on screen.
    let mut asked = true;
    loop {
        let origin = api.origin.clone();
        let there = || routed(&origin);
        // Without a network the page that says so stays, as the web's does.
        if there() {
            out.emit(Event::Status("Opening")).await;
        }
        let stop = match api.bootstrap().await {
            Ok(data) => {
                // A restored session is kept already; a sign-in keeps or
                // forgets its own, and so does a session a security change
                // began before the app stopped.
                match &kept {
                    None if restoring => crate::kept::opened(&origin),
                    Some(cookie) if !keep || *cookie == api.cookie => {}
                    _ => crate::kept::signed_in(&api, keep).await,
                }
                kept = Some(api.cookie.clone());
                if std::mem::take(&mut asked) {
                    crate::drafts::open(&origin, &data.user.id, keep);
                }
                user = Some(data.user.id.clone());
                let opened = Instant::now();
                match session(&mut api, data, &mut own, keep, dir, &mut rx, out).await {
                    Ok(()) => return Ok(()),
                    // What the reader may see changed, or could not be told:
                    // the app is read anew before any of it shows again.
                    Err(ACCESS) if opened.elapsed() > SETTLED => {
                        if signing_out(&mut rx) {
                            return Err(leave(&api, user, dir).await);
                        }
                        continue;
                    }
                    // Told no again right away: the server's own trouble.
                    Err(ACCESS) => Stop::Broken,
                    Err(error) if over(error) => return Err(error),
                    Err(error) => why(error, there()),
                }
            }
            // The server no longer takes the session: what was kept with it
            // goes, and the form is shown with every way in.
            Err(SESSION) => {
                forget(&api, user.as_deref()).await;
                if let Some(user) = user {
                    let _ = retain(dir, &scope(&api, user), &[]);
                }
                let facts = crate::entry::facts(&api.client, &origin).await?;
                out.emit(Event::Recovery(crate::Recovery::Instance(facts)))
                    .await;
                return Ok(());
            }
            // Ends on the card that names the certificate.
            Err(NETWORK) if crate::trust::refused(&origin) => return Err(NETWORK),
            Err(error) => why(error, there()),
        };
        if matches!(stop, Stop::Shut(_)) {
            // What was being written goes with the access to it.
            crate::drafts::forget(&origin).await;
        }
        if !wait(stop, there, &mut rx, out).await {
            return Err(leave(&api, user, dir).await);
        }
        asked = true;
    }
}

/// Whether `error` ends the session, rather than stopping the app.
fn over(error: &str) -> bool {
    matches!(
        error,
        SESSION | HISTORY_LEFT | SIGNED_OUT | SIGNED_OUT_KEPT | SIGNED_OUT_HERE | SIGN_OUT_FAILED
    )
}

/// What the web's gate would say about `error`.
fn why(error: &'static str, there: bool) -> Stop {
    match error {
        NETWORK if !there => Stop::Offline,
        NETWORK => Stop::Unreachable,
        BROKEN => Stop::Broken,
        MISSING => Stop::Missing,
        REJECTED => Stop::Rejected,
        LIMITED => Stop::Limited,
        INVALID => Stop::Unreadable,
        ACCESS => Stop::Shut(Shut::Access),
        KICKED => Stop::Shut(Shut::Kicked),
        BANNED => Stop::Shut(Shut::Banned),
        error => Stop::Failed(error),
    }
}

/// Says why the app stopped and waits: true to open it again, false to sign
/// out. Losing the network meanwhile is said too, and its return opens the
/// app, as the browser's `offline` and `online` do for the web.
async fn wait(
    stop: Stop,
    there: impl Fn() -> bool,
    rx: &mut mpsc::Receiver<Command>,
    out: &Output,
) -> bool {
    out.emit(Event::Stopped(stop)).await;
    let mut offline = stop == Stop::Offline;
    let mut look = interval_at(Instant::now() + LOOK, LOOK);
    loop {
        tokio::select! {
            command = rx.recv() => match command {
                Some(Command::Reload) => return true,
                Some(Command::Logout) => return false,
                // Asked of the app that is gone.
                Some(_) => {}
                // The window is closing, which ends this thread's work.
                None => std::future::pending::<()>().await,
            },
            _ = look.tick(), if !matches!(stop, Stop::Shut(_)) => match (offline, there()) {
                (true, true) => return true,
                (false, false) => {
                    offline = true;
                    out.emit(Event::Stopped(Stop::Offline)).await;
                }
                _ => {}
            },
        }
    }
}

/// Drops what the app that is gone asked for. True when that was to sign out.
fn signing_out(rx: &mut mpsc::Receiver<Command>) -> bool {
    std::iter::from_fn(|| rx.try_recv().ok()).any(|command| matches!(command, Command::Logout))
}

/// Whether the system knows a way to the instance. A name has not been looked
/// up, so any address outside stands for it: these are kept for documentation
/// and never belong to anyone.
fn routed(origin: &str) -> bool {
    let to: &[SocketAddr] = &match url::Url::parse(origin).as_ref().map(url::Url::host) {
        Ok(Some(url::Host::Ipv4(ip))) => vec![(ip, 9).into()],
        Ok(Some(url::Host::Ipv6(ip))) => vec![(ip, 9).into()],
        Ok(Some(url::Host::Domain("localhost"))) => return true,
        _ => vec![
            (Ipv4Addr::new(192, 0, 2, 1), 9).into(),
            (Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1), 9).into(),
        ],
    };
    to.iter().any(|to| {
        let from: SocketAddr = if to.is_ipv4() {
            (Ipv4Addr::UNSPECIFIED, 0).into()
        } else {
            (Ipv6Addr::UNSPECIFIED, 0).into()
        };
        UdpSocket::bind(from).is_ok_and(|socket| socket.connect(to).is_ok())
    })
}

fn scope(api: &Api, user: String) -> Scope {
    Scope {
        origin: api.origin.clone(),
        server_id: api.server.clone(),
        user_id: user,
        channel_id: String::new(),
    }
}

/// Deletes what this device kept with the session: its encryption keys, when
/// the account is known, the session itself and the drafts.
async fn forget(api: &Api, user: Option<&str>) {
    if let Some(user) = user {
        let locker = crate::e2ee::Locker::open(&api.origin, user).await;
        crate::e2ee::Vault::new(locker).forget().await;
    }
    crate::kept::forget(&api.origin).await;
    crate::drafts::forget(&api.origin).await;
}

/// Signs out from the page that stands for the app, and says how it went.
async fn leave(api: &Api, user: Option<String>, dir: Option<&Path>) -> &'static str {
    // An app that never opened has not said whose it is, but the server may.
    let user = match user {
        Some(user) => Some(user),
        None => {
            let request = api.session(api.client.get(format!("{}/api/me", api.origin)));
            (crate::http::read::<Value>(request).await.ok())
                .and_then(|me| me["id"].as_str().map(str::to_owned))
        }
    };
    forget(api, user.as_deref()).await;
    let cleared = match user {
        Some(user) => retain(dir, &scope(api, user), &[]).is_ok(),
        None => dir.is_none(),
    };
    let signed_out = matches!(api.logout().await, Ok(()) | Err(SESSION));
    left(signed_out, cleared)
}

/// What the form says about a sign-out: whether the server confirmed it, and
/// whether the messages stored here went.
pub(super) fn left(signed_out: bool, cleared: bool) -> &'static str {
    match (signed_out, cleared) {
        (true, true) => SIGNED_OUT,
        (true, false) => SIGNED_OUT_KEPT,
        (false, true) => SIGNED_OUT_HERE,
        (false, false) => SIGN_OUT_FAILED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Waits on a page that says `stop` while `act` has the network and the
    /// person's commands; gives the choice made and the pages shown. The
    /// clock is the test's own: a computer that stalls skips no look.
    fn waited(
        stop: Stop,
        there: bool,
        act: impl AsyncFnOnce(&AtomicBool, mpsc::Sender<Command>),
    ) -> (bool, Vec<Stop>) {
        let (events, mut shown) = mpsc::channel(16);
        let out = Output {
            events,
            wake: Box::new(|| {}),
        };
        let (commands, mut rx) = mpsc::channel(16);
        let network = AtomicBool::new(there);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .start_paused(true)
            .build()
            .unwrap();
        let again = runtime.block_on(async {
            let there = || network.load(Ordering::Relaxed);
            let page = wait(stop, there, &mut rx, &out);
            tokio::join!(page, act(&network, commands.clone())).0
        });
        let pages = std::iter::from_fn(|| shown.try_recv().ok())
            .map(|event| match event {
                Event::Stopped(stop) => stop,
                event => panic!("{event:?}"),
            })
            .collect();
        (again, pages)
    }

    #[test]
    fn a_network_that_comes_back_opens_the_app_by_itself() {
        let (again, pages) = waited(Stop::Unreachable, true, async |network, _commands| {
            network.store(false, Ordering::Relaxed);
            tokio::time::sleep(LOOK * 5).await;
            network.store(true, Ordering::Relaxed);
        });
        assert!(again);
        assert_eq!(pages, [Stop::Unreachable, Stop::Offline]);
    }

    #[test]
    fn only_the_person_leaves_a_page_the_network_did_not_cause() {
        for stop in [Stop::Broken, Stop::Shut(Shut::Kicked)] {
            let (again, pages) = waited(stop, true, async |_, commands| {
                tokio::time::sleep(LOOK * 5).await;
                // Asked of the app before it went, and still in the queue.
                commands.send(Command::Read("room".into())).await.unwrap();
                commands.send(Command::Logout).await.unwrap();
            });
            assert!(!again);
            assert_eq!(pages, [stop]);
        }
    }
}
