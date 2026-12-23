//! One connection to the room an activity has on the media server for its
//! cameras, as the web's `ActivityCameraTransport`. This side sends one
//! camera or none and takes those the page has a place for.
use super::*;

/// How long a session has to come up, as the call's own.
const CONNECTING: Duration = Duration::from_secs(18);
/// A page can move its tiles in every frame. The list of the cameras it
/// shows goes out at most this often, so the call keeps its signalling.
const LIST_GAP: Duration = Duration::from_millis(250);
/// Connections tried again after a lost one, and the first pause, which
/// doubles.
const TRIES: u32 = 3;
#[cfg(not(test))]
const PAUSE: Duration = Duration::from_secs(2);
#[cfg(test)]
const PAUSE: Duration = Duration::from_millis(100);

/// What the page needs of the room.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Want {
    /// The people it has a place for, without you.
    pub watching: Vec<String>,
    /// Your camera goes out, by its run.
    pub run: Option<u64>,
}
/// What the room hears.
pub(super) enum Word {
    Want(Want),
    /// The server gave the session that was asked for.
    Opened,
    /// It refused the session or something said to it, or closed it.
    Failed,
    /// The call has another connection to the server, and this room's
    /// session went with the last one.
    Moved(Site),
    Signal(String, Value),
    /// The next picture of your camera.
    Picture(video::Encoded),
}
/// What the room asks the call to tell the server.
#[derive(Debug)]
pub(super) enum Ask {
    Open,
    Signal(&'static str, Value),
    Close,
}

/// When a room that lost its connection tries again.
#[derive(Debug, PartialEq)]
enum Next {
    Now,
    At(Instant),
    /// The tries are over: only someone new to show starts another.
    Never,
}

pub(super) async fn run(
    site: Site,
    showcase: Arc<Showcase>,
    key: Arc<AtomicBool>,
    words: UnboundedReceiver<Word>,
    asks: UnboundedSender<Ask>,
) {
    let mut room = Room {
        site,
        showcase,
        key,
        words,
        asks,
        want: Want::default(),
        lost: None,
    };
    let (mut next, mut tries) = (Next::Now, 0);
    while room.wanted(&mut next).await {
        let Some(connected) = room.session().await else {
            return;
        };
        let _ = room.asks.send(Ask::Close);
        room.showcase.keep(|_| false);
        // Your camera is not sent again by itself: the page hears that it
        // went, as on the web.
        if let Some(run) = room.want.run.take() {
            room.lost = Some(run);
            room.showcase.lose(run);
        }
        if connected {
            tries = 0
        }
        next = if room.want.watching.is_empty() {
            Next::Now
        } else if tries < TRIES {
            tries += 1;
            Next::At(Instant::now() + PAUSE * (1 << (tries - 1)))
        } else {
            Next::Never
        };
    }
}

struct Room {
    site: Site,
    showcase: Arc<Showcase>,
    key: Arc<AtomicBool>,
    words: UnboundedReceiver<Word>,
    asks: UnboundedSender<Ask>,
    want: Want,
    /// The run whose camera went with a connection; it does not come back.
    lost: Option<u64>,
}
impl Room {
    fn take(&mut self, want: Want) {
        self.want = want;
        if self.want.run == self.lost {
            self.want.run = None
        }
    }
    fn signal(&self, kind: &'static str, payload: Value) {
        let _ = self.asks.send(Ask::Signal(kind, payload));
    }
    /// Waits until the page needs a connection and one may be tried. False
    /// once the call has let the room go.
    async fn wanted(&mut self, next: &mut Next) -> bool {
        loop {
            let watching = !self.want.watching.is_empty();
            let due = match *next {
                Next::Now => true,
                Next::At(at) => Instant::now() >= at,
                Next::Never => false,
            };
            if self.want.run.is_some() || watching && due {
                return true;
            }
            let at = match *next {
                Next::At(at) if watching => Some(at),
                _ => None,
            };
            tokio::select! {
                word = self.words.recv() => match word {
                    None => return false,
                    Some(Word::Want(want)) => {
                        let known = &self.want.watching;
                        let new = want.watching.iter().any(|user| !known.contains(user));
                        if new && *next == Next::Never {
                            *next = Next::Now
                        }
                        self.take(want)
                    }
                    Some(Word::Moved(site)) => {
                        self.site = site;
                        *next = Next::Now
                    }
                    Some(_) => {}
                },
                _ = sleep_until(at.unwrap_or_else(Instant::now).into()), if at.is_some() => {}
            }
        }
    }
    /// One session from its opening to its end: whether it ever connected,
    /// or none once the call has let the room go.
    async fn session(&mut self) -> Option<bool> {
        let _ = self.asks.send(Ask::Open);
        let late = Instant::now() + CONNECTING;
        loop {
            tokio::select! {
                word = self.words.recv() => match word? {
                    Word::Want(want) => self.take(want),
                    Word::Opened => break,
                    Word::Failed => return Some(false),
                    Word::Moved(site) => {
                        self.site = site;
                        return Some(false);
                    }
                    Word::Signal(..) | Word::Picture(_) => {}
                },
                _ = sleep_until(late.into()) => return Some(false),
            }
        }
        let mut connected = false;
        let done = self.connection(&mut connected).await;
        done.map(|()| connected)
    }
    /// The connection until it is lost; none once the room was let go.
    async fn connection(&mut self, connected: &mut bool) -> Option<()> {
        let Site { api, ip, hub, .. } = self.site.clone();
        let socket = match UdpSocket::bind((ip, 0)).await {
            Ok(socket) => Some(socket),
            Err(_) if ip.is_ipv4() => None,
            Err(_) => return Some(()),
        };
        let local = match socket.as_ref().map(UdpSocket::local_addr) {
            Some(Ok(addr)) => addr,
            Some(Err(_)) => return Some(()),
            None => SocketAddr::new(ip, 0),
        };
        let start = Instant::now();
        let Ok(mut link) = Link::new(local, start) else {
            return Some(());
        };
        let (mut tcp, mut relay) = (tcp::Fallback::new(ip, hub), turn::Relay::new());
        let mut answered = false;
        let mut ice_lost: Option<Instant> = None;
        // Until then the list of cameras stays as it was last sent.
        let mut quiet: Option<Instant> = None;
        let mut udp_retry = Instant::now();
        let mut tick = interval(Duration::from_millis(20));
        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let mut buf = [0; 4096];
        link.offer(self);
        loop {
            let deadline = loop {
                let Ok(output) = link.rtc.poll_output() else {
                    return Some(());
                };
                match output {
                    RtcOutput::Timeout(t) => break t,
                    RtcOutput::Transmit(t) if t.proto == Protocol::Tcp => tcp.send(t, *connected),
                    RtcOutput::Transmit(t) if t.source != local => relay.send(t),
                    RtcOutput::Transmit(t) => {
                        if t.destination.is_ipv4() == ip.is_ipv4()
                            && let Some(socket) = &socket
                        {
                            let _ = socket.send_to(&t.contents, t.destination).await;
                        }
                    }
                    RtcOutput::Event(RtcEvent::Connected) => {
                        *connected = true;
                        relay.connected();
                        self.key.store(true, Ordering::Relaxed);
                    }
                    RtcOutput::Event(RtcEvent::PeerStats(stats)) if *connected => {
                        if let Some(pair) = stats.selected_candidate_pair {
                            relay.selected(pair.local.addr)
                        }
                    }
                    RtcOutput::Event(RtcEvent::IceConnectionStateChange(state)) => match state {
                        IceConnectionState::Disconnected => {
                            ice_lost.get_or_insert_with(Instant::now);
                        }
                        IceConnectionState::Connected | IceConnectionState::Completed => {
                            ice_lost = None
                        }
                        _ => {}
                    },
                    RtcOutput::Event(RtcEvent::KeyframeRequest(asked)) => {
                        if Some(asked.mid) == link.publisher {
                            self.key.store(true, Ordering::Relaxed)
                        }
                    }
                    RtcOutput::Event(RtcEvent::MediaData(data)) => link.picture(&data),
                    _ => {}
                }
            };
            tokio::select! {
                word = self.words.recv() => match word? {
                    Word::Want(want) => {
                        self.take(want);
                        link.offer(self);
                        link.list(self, &mut quiet);
                    }
                    Word::Picture(packet) => {
                        if *connected && !link.send(packet, self.site.clock) {
                            return Some(());
                        }
                    }
                    Word::Signal(kind, payload) => {
                        if link.signal(self, &kind, &payload, &mut quiet).is_err() {
                            return Some(());
                        }
                        if kind == "answer" && !std::mem::replace(&mut answered, true) {
                            let hosts = tcp.authorize(payload["sdp"].as_str().unwrap_or_default());
                            relay.start(ip, turn::config::refresh(api.clone(), None, hosts));
                        }
                    }
                    Word::Failed => return Some(()),
                    Word::Moved(site) => {
                        self.site = site;
                        return Some(());
                    }
                    Word::Opened => {}
                },
                packet = relay.receive() => if relay.input(&mut link.rtc, packet).is_err() {
                    return Some(());
                },
                packet = tcp.receive() => if tcp.input(&mut link.rtc, packet).is_err() {
                    return Some(());
                },
                packet = async { socket.as_ref().unwrap().recv_from(&mut buf).await },
                    if socket.is_some() && Instant::now() >= udp_retry =>
                {
                    // As in the call: a rejected port does not end the TCP path.
                    let Ok((n, source)) = packet else {
                        udp_retry = Instant::now() + Duration::from_millis(100);
                        continue;
                    };
                    if let Ok(contents) = buf[..n].try_into() {
                        let receive = Receive { proto: Protocol::Udp, source, destination: local, contents };
                        let input = Input::Receive(Instant::now(), receive);
                        if link.rtc.accepts(&input) && link.rtc.handle_input(input).is_err() {
                            return Some(());
                        }
                    }
                }
                _ = sleep_until(deadline.into()) => {
                    if link.rtc.handle_input(Input::Timeout(Instant::now())).is_err() {
                        return Some(());
                    }
                }
                _ = link.news.notified() => link.show(&self.showcase),
                _ = tick.tick() => {
                    if !*connected && start.elapsed() > CONNECTING
                        || ice_lost.is_some_and(|at| at.elapsed() >= ICE_GRACE)
                    {
                        return Some(());
                    }
                    if quiet.is_some_and(|at| Instant::now() >= at) {
                        quiet = None;
                        link.list(self, &mut quiet);
                    }
                    link.show(&self.showcase);
                }
            }
        }
    }
}

/// A camera the server lists in the room.
#[derive(Clone, Debug, PartialEq)]
struct Camera {
    mid: String,
    user: String,
    /// Asked for, and the downlink has no room for it now.
    held: bool,
}
/// The room's directory, taken whole or not at all, as the web's
/// `decodeMediaTracks`.
fn directory(payload: &Value) -> Option<Vec<Camera>> {
    let mut cameras: Vec<Camera> = vec![];
    let mut mids: Vec<&str> = vec![];
    for track in payload["tracks"].as_array()? {
        let text = |key: &str| track[key].as_str().filter(|text| !text.is_empty());
        let (mid, user) = (text("mid")?, text("userId")?);
        let held = track["heldBack"].as_bool()?;
        if mids.contains(&mid) {
            return None;
        }
        mids.push(mid);
        match track["kind"].as_str()? {
            "video" => cameras.push(Camera {
                mid: mid.into(),
                user: user.into(),
                held,
            }),
            "audio" => {}
            _ => return None,
        }
    }
    Some(cameras)
}

struct Link {
    rtc: Rtc,
    /// The section your camera goes in, from the first offer on.
    publisher: Option<Mid>,
    pending: Option<SdpPendingOffer>,
    /// The run the last answered offer was sent for.
    sending: Option<u64>,
    offered: Option<u64>,
    cameras: Vec<Camera>,
    /// The list sent last; none when the server may have forgotten it.
    listed: Option<Vec<String>>,
    /// The cameras shown, in the order of the directory.
    watched: Vec<(Camera, video::Viewer)>,
    /// Told when one of them has a picture.
    news: Arc<Notify>,
}
impl Link {
    fn new(local: SocketAddr, now: Instant) -> ResultWire<Self> {
        let mut rtc = Rtc::builder()
            .set_stats_interval(Some(Duration::from_secs(2)))
            .clear_codecs()
            .enable_vp8(true)
            .enable_vp9(true)
            .build(now);
        candidates(&mut rtc, local)?;
        Ok(Self {
            rtc,
            publisher: None,
            pending: None,
            sending: None,
            offered: None,
            cameras: vec![],
            listed: Some(vec![]),
            watched: vec![],
            news: Default::default(),
        })
    }
    /// Offers what this side sends now, once the last offer is answered.
    fn offer(&mut self, room: &Room) {
        if self.pending.is_some() {
            return;
        }
        let direction = if room.want.run.is_some() {
            Direction::SendOnly
        } else {
            Direction::Inactive
        };
        let mut changes = self.rtc.sdp_api();
        match self.publisher {
            Some(mid) => changes.set_direction(mid, direction),
            None => {
                self.publisher =
                    Some(changes.add_media(MediaKind::Video, direction, None, None, None))
            }
        }
        if let Some((offer, pending)) = changes.apply() {
            self.pending = Some(pending);
            room.signal("offer", json!({"type":"offer","sdp":offer.to_sdp_string()}));
        }
        self.offered = room.want.run;
        if self.pending.is_none() {
            self.settle(room)
        }
        if let Some(run) = room.want.run {
            room.showcase.offered(run)
        }
    }
    /// The offer stands: your camera's pictures may go, from a whole one on.
    fn settle(&mut self, room: &Room) {
        if self.sending != self.offered {
            self.sending = self.offered;
            room.key.store(true, Ordering::Relaxed);
        }
    }
    fn signal(
        &mut self,
        room: &Room,
        kind: &str,
        payload: &Value,
        quiet: &mut Option<Instant>,
    ) -> ResultWire<()> {
        let sdp = unnamed(&self.rtc, payload["sdp"].as_str().unwrap_or_default());
        match kind {
            "answer" => {
                let Some(pending) = self.pending.take() else {
                    return Ok(());
                };
                let answer = SdpAnswer::from_sdp_string(&sdp).map_err(|_| INVALID)?;
                let api = self.rtc.sdp_api();
                api.accept_answer(pending, answer).map_err(|_| CONNECT)?;
                self.settle(room);
            }
            "offer" => {
                let number = payload["negotiationId"].as_u64();
                // While an offer of this side waits the server takes that
                // one, and makes its own again.
                let (Some(number), Some(cameras), None) =
                    (number, directory(payload), &self.pending)
                else {
                    return Ok(());
                };
                self.cameras = cameras;
                // The server forgets what was asked for on a section it hands
                // to another person's camera, so the list goes out again with
                // every offer. An empty one has nothing to forget.
                if self.listed.as_ref().is_none_or(|mids| !mids.is_empty()) {
                    self.listed = None
                }
                self.list(room, quiet);
                let offer = SdpOffer::from_sdp_string(&sdp).map_err(|_| INVALID)?;
                let answer = self.rtc.sdp_api().accept_offer(offer);
                let sdp = answer.map_err(|_| CONNECT)?.to_sdp_string();
                room.signal(
                    "answer",
                    json!({"type":"answer","negotiationId":number,"sdp":sdp}),
                );
            }
            "tracks" => {
                if let Some(cameras) = directory(payload) {
                    self.cameras = cameras;
                    self.list(room, quiet);
                }
            }
            _ => return Ok(()),
        }
        self.offer(room);
        Ok(())
    }
    /// Asks for the cameras the page has a place for, and shows no others.
    fn list(&mut self, room: &Room, quiet: &mut Option<Instant>) {
        let watching = &room.want.watching;
        let mut watched = std::mem::take(&mut self.watched);
        for camera in self.cameras.iter().filter(|c| watching.contains(&c.user)) {
            let same = |(c, _): &(Camera, _)| c.mid == camera.mid && c.user == camera.user;
            // A section that carries someone else now starts afresh.
            let viewer = match watched.iter().position(same) {
                Some(at) => watched.swap_remove(at).1,
                None => video::Viewer::new(self.news.clone()),
            };
            self.watched.push((camera.clone(), viewer));
        }
        let shown = &self.watched;
        room.showcase
            .keep(|user| shown.iter().any(|(c, _)| c.user == user && !c.held));
        let mids: Vec<String> = shown.iter().map(|(c, _)| c.mid.clone()).collect();
        if quiet.is_none() && self.listed.as_ref() != Some(&mids) {
            room.signal("subscriptions", json!({"mids":mids}));
            self.listed = Some(mids);
            *quiet = Some(Instant::now() + LIST_GAP);
        }
    }
    /// A received picture of someone's camera.
    fn picture(&mut self, data: &str0m::media::MediaData) {
        let mid = data.mid;
        let Some((_, viewer)) = self.watched.iter_mut().find(|(c, _)| c.mid == *mid) else {
            return;
        };
        if viewer.push(data.params.spec().codec, &data.data, data.time.as_micros())
            && let Some(mut writer) = self.rtc.writer(mid)
        {
            let _ = writer.request_keyframe(data.rid, KeyframeRequestKind::Pli);
        }
    }
    /// The newest pictures go where the window draws them, one camera a
    /// person.
    fn show(&mut self, showcase: &Showcase) {
        let mut shown: Vec<String> = vec![];
        for (camera, viewer) in &mut self.watched {
            let picture = viewer.picture();
            if camera.held || shown.contains(&camera.user) {
                continue;
            }
            shown.push(camera.user.clone());
            if let Some(picture) = picture {
                showcase.show(&camera.user, picture)
            }
        }
    }
    /// Sends a picture of your camera. False when the connection does not
    /// take it.
    fn send(&mut self, packet: video::Encoded, clock: Instant) -> bool {
        // Not while an offer that starts or stops it waits for its answer.
        let stands = self.sending.is_some() && self.sending == self.offered;
        let Some(mid) = self.publisher.filter(|_| stands) else {
            return true;
        };
        let Some(writer) = self.rtc.writer(mid) else {
            return false;
        };
        let codec = |p: &&str0m::format::PayloadParams| p.spec().codec == packet.codec;
        let Some(pt) = writer.payload_params().find(codec).map(|p| p.pt()) else {
            return false;
        };
        let at = MediaTime::from_micros(packet.at_us);
        let captured = clock + Duration::from_micros(packet.at_us);
        writer.write(pt, captured, at, packet.data).is_ok()
    }
}

#[cfg(test)]
mod tests;
