use super::*;
use stellarr_media::{config::Config, server};

const SECRET: &str = "disposable-media-control";
const ROOM: &str = "00000000-0000-4000-8000-000000000001";
const IDS: [&str; 2] = [
    "00000000-0000-4000-8000-000000000002",
    "00000000-0000-4000-8000-000000000003",
];

/// One person's room, with what the call would do for it: its words go to
/// a media server on this computer, and that server's come back.
struct Side {
    user: &'static str,
    showcase: Arc<Showcase>,
    key: Arc<AtomicBool>,
    words: UnboundedSender<Word>,
    asks: UnboundedReceiver<Ask>,
    session: Option<String>,
    /// Everything it asked, by its kind.
    said: Vec<&'static str>,
    task: tokio::task::JoinHandle<()>,
}
impl Side {
    fn new(user: &'static str, clock: Instant) -> Self {
        let ((words, inbox), (outbox, asks)) = (unbounded_channel(), unbounded_channel());
        let (showcase, key) = (Showcase::new(|| {}), Arc::<AtomicBool>::default());
        let ip = "127.0.0.1".parse().unwrap();
        let api = Api {
            origin: "http://127.0.0.1:9".into(),
            cookie: "mock=only".parse().unwrap(),
            server: "srv".into(),
            client: Default::default(),
        };
        let site = Site {
            api,
            ip,
            hub: ip,
            clock,
        };
        let task = tokio::spawn(run(site, showcase.clone(), key.clone(), inbox, outbox));
        Self {
            user,
            showcase,
            key,
            words,
            asks,
            session: None,
            said: vec![],
            task,
        }
    }
    fn want(&self, watching: &[&str], run: Option<u64>) {
        let watching = watching.iter().map(|user| (*user).to_owned()).collect();
        let _ = self.words.send(Word::Want(Want { watching, run }));
    }
}
struct Plane {
    server: server::Server,
    client: reqwest::Client,
    base: String,
    seq: u64,
}
impl Plane {
    async fn start() -> Self {
        let config = Config::from_lookup(|k| match k {
            "STELLARR_MEDIA_BIND" | "STELLARR_MEDIA_CONTROL_BIND" => Some("127.0.0.1:0".into()),
            "STELLARR_MEDIA_CONTROL_SECRET" => Some(SECRET.into()),
            _ => None,
        });
        let server = server::start(config.unwrap()).await.unwrap();
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        Self {
            base: format!("http://{}/v1", server.control_addr()),
            server,
            client,
            seq: 0,
        }
    }
    async fn post(&self, path: &str, body: Value) -> Value {
        let request = self.client.post(format!("{}{path}", self.base));
        let reply = request.bearer_auth(SECRET).json(&body).send().await;
        let reply = reply.unwrap().error_for_status().unwrap();
        reply.json().await.unwrap_or_default()
    }
    /// One round: what the rooms ask goes to the server, and what the
    /// server says goes to the room whose session it is.
    async fn turn(&mut self, sides: &mut [Side]) {
        for side in &mut *sides {
            while let Ok(ask) = side.asks.try_recv() {
                match ask {
                    Ask::Open => {
                        side.said.push("open");
                        let body = json!({"roomId":ROOM,"userId":side.user});
                        let session = self.post("/activity-sessions", body).await;
                        side.session = Some(session["sessionId"].as_str().unwrap().into());
                        let _ = side.words.send(Word::Opened);
                    }
                    Ask::Close => {
                        side.said.push("close");
                        let id = side.session.take().unwrap();
                        let gone = self.client.delete(format!("{}/sessions/{id}", self.base));
                        let _ = gone.bearer_auth(SECRET).send().await;
                    }
                    Ask::Signal(kind, body) => {
                        side.said.push(kind);
                        let id = side.session.clone().unwrap();
                        self.post(&format!("/sessions/{id}/{kind}"), body).await;
                    }
                }
            }
        }
        let query = format!("epoch={}&after={}", self.server.epoch(), self.seq);
        let events = self.client.get(format!("{}/events?{query}", self.base));
        let events = events.bearer_auth(SECRET).send().await.unwrap();
        let events: Value = events.json().await.unwrap();
        for event in events["events"].as_array().unwrap() {
            self.seq = event["seq"].as_u64().unwrap();
            let owner = |s: &&Side| s.session.as_deref() == event["sessionId"].as_str();
            if let Some(side) = sides.iter().find(owner) {
                let (kind, payload) = (event["kind"].as_str().unwrap(), &event["payload"]);
                let word = Word::Signal(kind.into(), payload.clone());
                let _ = side.words.send(word);
            }
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    async fn until(&mut self, sides: &mut [Side], what: &str, done: impl Fn(&[Side]) -> bool) {
        let end = Instant::now() + Duration::from_secs(15);
        while !done(sides) {
            let said: Vec<_> = sides.iter().map(|s| s.said.clone()).collect();
            assert!(Instant::now() < end, "waited for {what}: {said:?}");
            self.turn(sides).await;
        }
    }
}
fn count(side: &Side, kind: &str) -> usize {
    side.said.iter().filter(|said| **said == kind).count()
}

// The page needs a room only for others' cameras or its own person's: then
// one session opens, and it goes on when neither is needed any more. A
// camera given and taken back changes what is offered and no more.
#[tokio::test]
async fn a_room_connects_once_it_is_needed_and_offers_a_camera_given_later() {
    let mut plane = Plane::start().await;
    let mut sides = [Side::new(IDS[0], Instant::now())];
    sides[0].want(&[], None);
    for _ in 0..5 {
        plane.turn(&mut sides).await;
    }
    assert_eq!(sides[0].said, [""; 0]);
    sides[0].want(&[IDS[1]], None);
    let up = |s: &[Side]| s[0].key.load(Ordering::Relaxed);
    plane.until(&mut sides, "the connection", up).await;
    assert_eq!(sides[0].said, ["open", "offer"]);
    let run = sides[0].showcase.start(false);
    sides[0].want(&[IDS[1]], Some(run));
    let offers = |n: usize| move |s: &[Side]| count(&s[0], "offer") == n;
    plane
        .until(&mut sides, "the camera's offer", offers(2))
        .await;
    sides[0].want(&[], None);
    plane.until(&mut sides, "its end", offers(3)).await;
    for _ in 0..5 {
        plane.turn(&mut sides).await;
    }
    assert_eq!(sides[0].said, ["open", "offer", "offer", "offer"]);
}

// Each asks for the other's camera once it is there, and for nobody's once
// the page has no place for them.
#[tokio::test]
async fn a_room_asks_only_for_the_cameras_the_page_has_a_place_for() {
    let mut plane = Plane::start().await;
    let clock = Instant::now();
    let mut sides = IDS.map(|user| Side::new(user, clock));
    let runs = [0, 1].map(|i| {
        let run = sides[i].showcase.start(false);
        sides[i].want(&[IDS[1 - i]], Some(run));
        run
    });
    let asked = |s: &[Side]| s.iter().all(|s| count(s, "subscriptions") > 0);
    plane.until(&mut sides, "both lists", asked).await;
    // Let the last offers settle, so that the next list is the page's doing.
    for _ in 0..25 {
        plane.turn(&mut sides).await;
    }
    let before = count(&sides[0], "subscriptions");
    sides[0].want(&[], Some(runs[0]));
    let again = move |s: &[Side]| count(&s[0], "subscriptions") > before;
    plane.until(&mut sides, "the shorter list", again).await;
}

// A session that fails takes your camera with it, and the page hears that
// it went. The others' come back by themselves, up to three times; a camera
// given again connects at once.
#[tokio::test]
async fn a_lost_session_loses_your_camera_and_comes_back_for_the_others() {
    let mut plane = Plane::start().await;
    let mut sides = [Side::new(IDS[0], Instant::now())];
    let run = sides[0].showcase.start(false);
    sides[0].want(&[IDS[1]], Some(run));
    let opened = |n: usize| move |s: &[Side]| count(&s[0], "open") == n;
    let fail = |sides: &[Side]| {
        let _ = sides[0].words.send(Word::Failed);
    };
    plane.until(&mut sides, "the session", opened(1)).await;
    fail(&sides);
    let lost = |s: &[Side]| s[0].showcase.shot() == Shot::Lost;
    plane.until(&mut sides, "the end of the camera", lost).await;
    // The page has not taken it in: the same run stays lost.
    sides[0].want(&[IDS[1]], Some(run));
    for n in 2..=4 {
        plane.until(&mut sides, "another session", opened(n)).await;
        // Failed before it connects, it counts as another try.
        fail(&sides);
    }
    for _ in 0..50 {
        plane.turn(&mut sides).await;
    }
    assert_eq!(count(&sides[0], "open"), 4);
    assert_eq!(count(&sides[0], "close"), 4);
    let run = sides[0].showcase.start(false);
    sides[0].want(&[IDS[1]], Some(run));
    plane.until(&mut sides, "a new session", opened(5)).await;
    // The room goes with the call that carries it.
    let [side] = sides;
    drop((side.words, side.asks));
    timeout(Duration::from_secs(2), side.task)
        .await
        .expect("the room ends")
        .unwrap();
}

// Real pictures both ways, and gone once their sender takes them back.
#[tokio::test]
#[ignore = "optional system FFmpeg; synthetic frames only"]
async fn synthetic_video_in_an_activitys_room() {
    let mut plane = Plane::start().await;
    let clock = Instant::now();
    let mut sides = IDS.map(|user| Side::new(user, clock));
    let frames = ["red", "blue"].map(|color| {
        let source = format!("color={color}:s=320x240:r=12");
        video::encoded(Codec::Vp8, &source, 60)
    });
    for (i, side) in sides.iter().enumerate() {
        let run = side.showcase.start(false);
        side.want(&[IDS[1 - i]], Some(run));
    }
    let end = clock + Duration::from_secs(20);
    let mut at = [0; 2];
    loop {
        for (i, side) in sides.iter().enumerate() {
            // Asked for a whole picture, the camera starts again with one.
            if side.key.swap(false, Ordering::Relaxed) {
                at[i] = 0;
            }
            let data = frames[i][at[i] % frames[i].len()].clone();
            at[i] += 1;
            let ms = clock.elapsed().as_millis() as u64;
            let picture = video::Encoded::main(Codec::Vp8, data, ms);
            let _ = side.words.send(Word::Picture(picture));
        }
        plane.turn(&mut sides).await;
        let seen = |i: usize| sides[i].showcase.picture(IDS[1 - i]);
        if let (Some(blue), Some(red)) = (seen(0), seen(1)) {
            let chroma = |p: &Picture| {
                let [_, u, v] = p.planes();
                (u[u.len() / 2], v[v.len() / 2])
            };
            let ((u, _), (_, v)) = (chroma(&blue), chroma(&red));
            assert!(u > 200 && v > 200, "{u} {v}");
            break;
        }
        assert!(Instant::now() < end, "no pictures");
    }
    // One takes the camera back: the other's tile empties.
    sides[1].want(&[IDS[0]], None);
    let empty = |s: &[Side]| s[0].showcase.picture(IDS[1]).is_none();
    plane.until(&mut sides, "the empty tile", empty).await;
}
