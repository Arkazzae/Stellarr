//! Calls of two real clients through restarts of a real server, with a media
//! server of their own that goes on meanwhile. No microphone is needed: the
//! calls begin muted, as one that cannot open it is refused, and an unmuted
//! seat without one sends silence, which counts as its sound.
use super::*;
use stellarr_client::{
    social::{Op, View},
    voice::{Controller, Update},
};
use stellarr_media::{config::Config, server as media};

const SECRET: &str = "disposable-media-control";

/// A media server on this machine, and what an API needs to be set to for it.
pub(super) async fn media_server() -> (media::Server, [(&'static str, String); 3]) {
    let config = Config::from_lookup(|k| match k {
        "STELLARR_MEDIA_BIND" | "STELLARR_MEDIA_CONTROL_BIND" => Some("127.0.0.1:0".into()),
        "STELLARR_MEDIA_CONTROL_SECRET" => Some(SECRET.into()),
        _ => None,
    });
    let media = media::start(config.unwrap()).await.unwrap();
    let control = format!("http://{}", media.control_addr());
    let settings = [
        ("Rtc__MediaControlUrl", control),
        ("Rtc__MediaControlSecret", SECRET.into()),
        // Voice waits for its workers, which a test server runs by name.
        (
            "Testing__Workers",
            "voice-media-events,voice-media-closer,realtime-sessions".into(),
        ),
    ];
    (media, settings)
}
/// How long the server stays away: long enough to notice a sound that stopped.
const AWAY: Duration = Duration::from_secs(8);

struct Side {
    client: Client,
    wake: Arc<Notify>,
    voice: Controller,
    me: String,
    answer: Option<View>,
    /// How often the call's media came up, and its connection went away.
    connected: usize,
    lost: usize,
}
impl Side {
    async fn start(server: &Server, username: &str, password: &str) -> Self {
        let wake = Arc::new(Notify::new());
        let signal = wake.clone();
        let credentials = Credentials {
            origin: server.origin.clone(),
            username: username.into(),
            password: password.into(),
            server_id: None,
            cache_dir: None,
        };
        let client = Client::start(credentials, move || signal.notify_one()).unwrap();
        let begin = async {
            loop {
                while let Some(event) = client.try_recv() {
                    if let Event::Bootstrap { voice, me_id, .. } = event {
                        return (*voice, me_id);
                    }
                }
                wake.notified().await;
            }
        };
        let (voice, me) = tokio::time::timeout(Duration::from_secs(20), begin)
            .await
            .expect("signed in");
        Self {
            client,
            wake,
            voice,
            me,
            answer: None,
            connected: 0,
            lost: 0,
        }
    }
    /// Takes what the client says, as the window does. Nothing of it may end
    /// the call or the session, or say that a sound stopped arriving.
    fn listen(&mut self) {
        while let Some(event) = self.client.try_recv() {
            match event {
                Event::Voice(update) => {
                    match &update {
                        Update::Unheard(_, true) => panic!("the other side is not heard"),
                        Update::Connected(_) => self.connected += 1,
                        Update::Reconnecting(_, away) => self.lost += usize::from(*away),
                        _ => {}
                    }
                    // Of a call that was left meanwhile this says nothing.
                    if let Some(why) = self.voice.update(update) {
                        panic!("the call failed: {why}")
                    }
                }
                Event::ChannelLayout {
                    context: Some(context),
                    ..
                } => self.voice.seat_lists(context.voice),
                // News, which answer nothing and may follow an answer at once.
                Event::Social(
                    View::Changed(..)
                    | View::Toggled(..)
                    | View::Switched(..)
                    | View::Sync(_)
                    | View::Back(_)
                    | View::Newest(_)
                    | View::AccountChanged
                    | View::Verification(..),
                ) => {}
                Event::Social(view) => self.answer = Some(view),
                Event::Ended(why) => panic!("the session ended: {why}"),
                _ => {}
            }
        }
    }
    async fn ask(&mut self, op: Op) -> View {
        self.listen();
        self.answer = None;
        assert!(self.client.command(Command::Social(op)));
        let answered = async {
            loop {
                self.listen();
                if let Some(view) = self.answer.take() {
                    return view;
                }
                self.wake.notified().await;
            }
        };
        tokio::time::timeout(Duration::from_secs(60), answered)
            .await
            .expect("social operation")
    }
    fn talking(&self) -> bool {
        self.voice.connected && !self.voice.reconnecting() && self.voice.participants().len() == 2
    }
}

/// Lets both sides run until `done`, for `most` at the longest; whether it
/// came to that.
async fn both(sides: &mut [Side; 2], most: Duration, done: impl Fn(&Side) -> bool) -> bool {
    let end = Instant::now() + most;
    loop {
        sides.iter_mut().for_each(Side::listen);
        if sides.iter().all(&done) {
            return true;
        }
        if Instant::now() > end {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// A call both sides are in, their microphones on, through a restart.
async fn through_a_restart(
    server: &mut Server,
    settings: &[(&str, &str)],
    sides: &mut [Side; 2],
    kindly: bool,
) {
    let up = Duration::from_secs(20);
    assert!(both(sides, up, Side::talking).await, "no call of two");
    for side in &mut *sides {
        side.voice.mute();
        assert!(!side.voice.muted);
        (side.connected, side.lost) = (0, 0);
    }
    // Long enough to miss a sound that never came.
    assert!(!both(sides, Duration::from_secs(6), |s| s.lost > 0).await);
    let mut child = server.child.take().unwrap();
    if kindly {
        let pid = child.id().to_string();
        let asked = std::process::Command::new("kill").arg(pid).status();
        assert!(asked.unwrap().success());
    } else {
        child.kill().unwrap();
    }
    tokio::task::spawn_blocking(move || child.wait().unwrap())
        .await
        .unwrap();
    let noticed = both(sides, up, |s| s.voice.reconnecting()).await;
    assert!(noticed, "nobody noticed");
    // The media server is there, and both go on hearing each other.
    let back = both(sides, AWAY, |s| !s.voice.reconnecting()).await;
    assert!(!back, "back without a server");
    let address = server.origin.strip_prefix("http://").unwrap().to_owned();
    launch(server, settings, &address, false);
    let up = Duration::from_secs(60);
    let again = |s: &Side| s.talking() && s.connected > 0;
    assert!(both(sides, up, again).await, "not together again");
    for side in &*sides {
        assert_eq!(side.lost, 1);
        assert!(!side.voice.muted);
    }
    // And they hear each other over the new sessions as well.
    assert!(!both(sides, Duration::from_secs(6), |s| s.lost > 1).await);
}

pub(super) async fn registered(server: &Server, account: Value) -> Http {
    let url = format!("{}/api/auth/register", server.origin);
    let answer = http(&server.origin, None).post(url).json(&account);
    let answer = answer.send().await.unwrap().error_for_status().unwrap();
    let mut cookie: header::HeaderValue = (answer.headers().get_all(header::SET_COOKIE).iter())
        .filter_map(|line| line.to_str().ok()?.split(';').next())
        .find(|pair| pair.starts_with("stellarr-dev-session="))
        .unwrap()
        .parse()
        .unwrap();
    cookie.set_sensitive(true);
    http(&server.origin, Some(cookie))
}
pub(super) async fn made(client: &Http, url: String, body: Value) -> Value {
    let answer = client.post(url).json(&body).send().await.unwrap();
    answer.error_for_status().unwrap().json().await.unwrap()
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires a local STELLARR_API_BIN and loopback sockets"]
async fn a_call_of_two_goes_on_through_a_restart_of_the_server() {
    let (media, settings) = media_server().await;
    let settings = settings.each_ref().map(|(k, v)| (*k, v.as_str()));
    let (mut server, code) = server_with(&settings);
    let origin = server.origin.clone();
    let password = format!("Qa7!{}", new_message_id());
    let owner = registered(&server, json!({"username":"owner","displayName":"Owner","email":"owner@example.test","password":password,"setupCode":code})).await;
    let channel = json!({"name":"rozmowa","kind":"voice"});
    made(&owner, format!("{origin}/api/admin/channels"), channel).await;
    let invite = made(&owner, format!("{origin}/api/admin/invites"), json!({})).await;
    let code = invite["url"].as_str().unwrap().rsplit('/').next().unwrap();
    registered(&server, json!({"username":"guestuser","displayName":"Guest","email":"guest@example.test","password":password,"inviteCode":code})).await;
    let mut sides = [
        Side::start(&server, "owner", &password).await,
        Side::start(&server, "guestuser", &password).await,
    ];
    let peers = [sides[1].me.clone(), sides[0].me.clone()];

    // A room of the server, which is asked to stop.
    for side in &mut sides {
        side.voice.select(Some(0));
        side.voice.mute();
    }
    through_a_restart(&mut server, &settings, &mut sides, true).await;
    for side in &mut sides {
        side.voice.select(None);
    }

    // A private call, and a server that is killed. Whoever is back first
    // waits for the other.
    let list = match sides[1].ask(Op::Invite("owner".into())).await {
        View::Invited(_, _, list) => list,
        other => panic!("invite: {other:?}"),
    };
    let request = list.requests[0].id.clone();
    let accepted = sides[0].ask(Op::Accept(request)).await;
    assert!(matches!(accepted, View::List(_)), "{accepted:?}");
    let mut conversation = String::new();
    for (side, peer) in sides.iter_mut().zip(&peers) {
        conversation = match side.ask(Op::Open(peer.clone())).await {
            View::Conversation(_, id, _) => id,
            other => panic!("open: {other:?}"),
        };
    }
    for (side, peer) in sides.iter_mut().zip(&peers) {
        side.voice.call(&conversation, "Rozmowa", peer, false);
        side.voice.mute();
    }
    through_a_restart(&mut server, &settings, &mut sides, false).await;
    for side in &mut sides {
        side.voice.select(None);
    }

    // The same with encryption, under keys this device keeps meanwhile.
    let mut codes = vec![];
    for side in &mut sides {
        let code = match side.ask(Op::Prepare).await {
            View::Prepared(Some(code)) => code,
            other => panic!("prepare: {other:?}"),
        };
        let set = side.ask(Op::Setup(code.clone())).await;
        assert!(matches!(set, View::Prepared(None)), "{set:?}");
        codes.push(code);
    }
    for (side, confirm) in sides.iter_mut().zip([false, true]) {
        let on = side.ask(Op::Enable(conversation.clone(), confirm)).await;
        assert!(matches!(on, View::Conversation(..)), "{on:?}");
    }
    for ((side, peer), code) in sides.iter_mut().zip(&peers).zip(codes) {
        let open = Op::Unlock(conversation.clone(), peer.clone(), code);
        let open = side.ask(open).await;
        assert!(matches!(open, View::Unlocked(..)), "{open:?}");
    }
    for (side, peer) in sides.iter_mut().zip(&peers) {
        side.voice.call(&conversation, "Rozmowa", peer, true);
        side.voice.mute();
    }
    through_a_restart(&mut server, &settings, &mut sides, true).await;
    assert!(sides.iter().all(|side| side.voice.encrypted()));

    // What the server decides still ends it: the call is declined.
    let decline = Command::Social(Op::Decline(conversation));
    assert!(sides[1].client.command(decline));
    let end = Instant::now() + Duration::from_secs(20);
    let ended = |event| matches!(event, Event::Voice(Update::Failed(..)));
    while !sides[0].client.try_recv().is_some_and(ended) {
        if Instant::now() > end {
            let said = std::iter::from_fn(|| sides[1].client.try_recv());
            let said: Vec<_> = said.filter(|e| matches!(e, Event::Social(_))).collect();
            panic!("the call was not declined: {said:?}");
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    drop(sides);
    media.shutdown().await.unwrap();
}
