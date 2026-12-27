mod cameras;
mod offers;
mod renewal;
pub(super) use renewal::random;
#[cfg(test)]
pub(super) use renewal::{GIVEN_PAUSE, TEST_PAUSE};
mod tcp;
mod turn;
use super::*;
use offers::{Offers, Runs};
use reseat::{Place, Turn};
use std::net::SocketAddr;
use str0m::{
    Candidate, Event as RtcEvent, IceConnectionState, Input, Output as RtcOutput, Reason, Rtc,
    RtcError,
    bwe::{Bitrate, BweKind},
    change::{SdpAnswer, SdpOffer, SdpPendingOffer},
    format::Codec,
    media::{
        Direction, Frequency, KeyframeRequestKind, MediaKind, MediaTime, Mid, Simulcast,
        SimulcastLayer,
    },
    net::{Protocol, Receive},
};
use tokio::{
    net::UdpSocket,
    sync::Notify,
    time::{MissedTickBehavior, interval, sleep_until},
};
use video::allocator::{Ask, Change};

/// How often str0m reports its figures. The estimate it paces by is among
/// them, and the pictures have to follow it closely.
const STATS: Duration = Duration::from_millis(250);
/// How often the call's own figures of the link follow them.
const LINK: Duration = Duration::from_secs(2);
/// The least between two looks str0m takes at its estimate alone.
const REST: Duration = Duration::from_millis(10);
/// The most looks a turn of the call takes at what is due, before it sees to
/// the rest. A turn that is late writes five voice packets at most.
const LOOKS: usize = 64;

struct Peer {
    wanted: Vec<Track>,
    large: bool,
    rtc: Rtc,
    crypto: Option<sframe::Session>,
    mic: Mid,
    sound: Mid,
    listen: bool,
    camera: Mid,
    screen: Mid,
    sources: Vec<Track>,
    watching: Option<Track>,
    focus: Option<Track>,
    offers: offers::Offers,
    tracks: HashMap<String, (String, String)>,
    entries: Vec<Value>,
    mixer: audio::Mixer,
    /// The camera and the screen go in two layers, main and thumb, and the
    /// media server gives each receiver the one that fits: only where it
    /// says it takes them and the call is not encrypted, as on the web.
    simulcast: bool,
    /// How the connection does, which the voice's rate follows.
    quality: link::Link,
    /// What of the uplink each layer may take, from str0m's estimate of it.
    uplink: video::allocator::Allocator,
    /// Whether the camera's and the screen's streams can resend.
    resends: [bool; 2],
    /// When str0m was last handed the time.
    looked: Instant,
}
impl Peer {
    fn new(local: SocketAddr, now: Instant, simulcast: bool) -> ResultWire<(Self, Value)> {
        let (rtc, [mic, sound, camera, screen], pending, offer) =
            connection(local, now, simulcast, Runs::default())?;
        Ok((
            Self {
                rtc,
                crypto: None,
                mic,
                sound,
                listen: false,
                camera,
                screen,
                sources: vec![],
                watching: None,
                focus: None,
                wanted: vec![],
                large: false,
                offers: Offers::new(pending, Runs::default()),
                tracks: HashMap::new(),
                entries: Vec::new(),
                mixer: audio::Mixer::new()?,
                simulcast,
                quality: Default::default(),
                uplink: Default::default(),
                resends: [true; 2],
                looked: now,
            },
            offer,
        ))
    }
    /// A new connection for the next media session, in place of a lost one,
    /// and its offer, which says what goes out now: whatever the lost one still
    /// waited for goes with it. What this side asks for, its keys and its
    /// mixer, with the encoder and its clock, go on; the voices start afresh,
    /// and the track list stays until the new session sends its own.
    fn renew(&mut self, local: SocketAddr, now: Instant, runs: Runs) -> ResultWire<Value> {
        let (rtc, [mic, sound, camera, screen], pending, offer) =
            connection(local, now, self.simulcast, runs)?;
        (self.rtc, self.mic, self.sound, self.camera, self.screen) =
            (rtc, mic, sound, camera, screen);
        self.offers = Offers::new(pending, runs);
        // The new connection measures its uplink afresh; the captures go on
        // as they were held.
        self.uplink.renew();
        self.resends = [true; 2];
        if let Some(session) = &mut self.crypto {
            session.unbind();
        }
        self.mixer.clear();
        Ok(offer)
    }
    /// Encrypts all that is sent from now on. The pictures go in one layer
    /// then, as the web's do, and what the voice shows from outside no longer
    /// follows the speech.
    fn encrypt(&mut self, session: sframe::Session) -> ResultWire<()> {
        (self.crypto, self.simulcast) = (Some(session), false);
        self.mixer.seal()
    }
    /// The call is in another room: nobody of the last one sends it anything.
    fn vacate(&mut self, directory: &Directory) {
        self.entries.clear();
        self.refresh(directory);
    }
    fn refresh(&mut self, directory: &Directory) -> bool {
        let sources = directory.video(&self.entries);
        let changed = sources != self.sources;
        self.sources = sources;
        // A new media session gives the same pictures new sections: what
        // this side asks for follows them.
        for t in (self.wanted.iter_mut())
            .chain(&mut self.watching)
            .chain(&mut self.focus)
        {
            if let Some(s) = self.sources.iter().find(|s| s.same(t)) {
                t.clone_from(s)
            }
        }
        self.wanted.retain(|t| self.sources.contains(t));
        if self
            .watching
            .as_ref()
            .is_some_and(|t| !self.sources.contains(t))
        {
            self.watching = None;
        }
        if self
            .focus
            .as_ref()
            .is_some_and(|t| !self.sources.contains(t))
        {
            self.focus = None;
        }
        let active = directory.playback(
            &self.entries,
            self.watching.as_ref().filter(|_| self.listen),
        );
        if self.tracks == active {
            return changed;
        }
        // A voice that still carries the same person plays on undisturbed.
        let before = std::mem::replace(&mut self.tracks, active);
        let tracks = &self.tracks;
        self.mixer
            .keep(|mid| before.get(mid).is_some_and(|t| tracks.get(mid) == Some(t)));
        true
    }
    fn subscriptions(&self) -> Value {
        if self.simulcast {
            return self.ranked_subscriptions();
        }
        let mut mids: Vec<_> = self.tracks.keys().collect();
        mids.sort();
        let mut thumbnails = vec![];
        for track in &self.wanted {
            mids.push(&track.mid);
            if track.source == Source::Camera
                && !self.large
                && Some(track) != self.watching.as_ref()
                && Some(track) != self.focus.as_ref()
            {
                thumbnails.push(&track.mid)
            }
        }
        let mut request = json!({"mids":mids});
        if !thumbnails.is_empty() {
            request["thumbnailMids"] = json!(thumbnails);
        }
        request
    }
    /// The web's list (webrtcSfuDirectory.ts, `subscriptions`), most
    /// important first: every voice, the watched screen's picture, its
    /// sound, the large cameras, then the small ones, each in the order of
    /// the directory. The media server takes the pictures in this order
    /// while they fit, and gives the small cameras their thumb layer.
    fn ranked_subscriptions(&self) -> Value {
        let mut ranked = vec![];
        let mut thumbnails = vec![];
        for mid in self
            .entries
            .iter()
            .filter_map(|entry| entry["mid"].as_str())
        {
            if let Some((user, stream)) = self.tracks.get(mid) {
                let shared = self.watching.as_ref().is_some_and(|t| {
                    t.source == Source::Screen && &t.user == user && &t.stream == stream
                });
                ranked.push((if shared { 2 } else { 0 }, mid));
            } else if let Some(track) = self.wanted.iter().find(|t| t.mid == mid) {
                let small = track.source == Source::Camera
                    && !self.large
                    && Some(track) != self.watching.as_ref()
                    && Some(track) != self.focus.as_ref();
                if small {
                    thumbnails.push(mid);
                }
                let rank = match track.source {
                    Source::Screen => 1,
                    Source::Camera if small => 4,
                    Source::Camera => 3,
                };
                ranked.push((rank, mid));
            }
        }
        // The sort is stable: within a rank the directory's order stands.
        ranked.sort_by_key(|(rank, _)| *rank);
        let mids: Vec<_> = ranked.into_iter().map(|(_, mid)| mid).collect();
        let mut request = json!({"mids":mids});
        if !thumbnails.is_empty() {
            request["thumbnailMids"] = json!(thumbnails);
        }
        request
    }
    fn signal(
        &mut self,
        directory: &Directory,
        kind: &str,
        payload: Value,
    ) -> ResultWire<Vec<(&'static str, Value)>> {
        let mut replies = Vec::new();
        if kind == "answer" {
            self.answered(payload["sdp"].as_str().ok_or(INVALID)?)?;
        } else if kind == "tracks" || kind == "offer" && !self.offering() {
            self.entries = payload["tracks"].as_array().ok_or(INVALID)?.clone();
            if let Some(session) = &mut self.crypto {
                session.bind(&self.entries)?;
            }
            self.refresh(directory);
            replies.push(("subscriptions", self.subscriptions()));
            if kind == "offer" {
                let sdp = unnamed(&self.rtc, payload["sdp"].as_str().ok_or(INVALID)?);
                let offer = SdpOffer::from_sdp_string(&sdp).map_err(|_| INVALID)?;
                let answer = self
                    .rtc
                    .sdp_api()
                    .accept_offer(offer)
                    .map_err(|_| CONNECT)?;
                replies.push(("answer",json!({"type":"answer","negotiationId":payload["negotiationId"],"sdp":answer.to_sdp_string()})));
            }
        }
        Ok(replies)
    }
    /// Sends a picture on its source's track, in its codec, at the time it
    /// was captured, named by its layer when it is one of several. False when
    /// the media server does not take that source yet.
    fn video(
        &mut self,
        source: Source,
        packet: video::Encoded,
        captured: Instant,
    ) -> ResultWire<bool> {
        let mid = if source == Source::Camera {
            self.camera
        } else {
            self.screen
        };
        // A picture encoded for the last connection's layers, before the
        // capture heard of this one's, goes nowhere.
        if packet.simulcast != self.simulcast || !self.carries(source) {
            return Ok(false);
        }
        let data = match &mut self.crypto {
            Some(session) => session.seal(
                if source == Source::Camera { 1 } else { 2 },
                packet.codec,
                packet.data,
            )?,
            None => packet.data,
        };
        if let Some(estimate) = self.uplink.sending(captured, data.len()) {
            self.measure_afresh(estimate)
        }
        let mut writer = self.rtc.writer(mid).ok_or(video::ERROR)?;
        let pt = writer
            .payload_params()
            .find(|p| p.spec().codec == packet.codec)
            .ok_or(video::ERROR)?
            .pt();
        if packet.simulcast {
            writer = writer.rid(packet.layer.rid().into());
        }
        writer
            .write(pt, captured, MediaTime::from_micros(packet.at_us), data)
            .map_err(|_| video::ERROR)?;
        Ok(true)
    }
    /// When str0m is to be handed the time, which asks for it at `t`.
    ///
    /// While it hears no feedback, as through a silence, str0m 0.25 goes
    /// back to its estimate once a round trip: without a pause when the
    /// media server is near.
    fn due(&self, t: Instant) -> Instant {
        if self.rtc.last_timeout_reason() == Reason::BweDelayControl {
            t.max(self.looked + REST)
        } else {
            t
        }
    }
    fn look(&mut self, now: Instant) -> Result<(), RtcError> {
        self.looked = now;
        self.rtc.handle_input(Input::Timeout(now))
    }
    /// What the connection has to give, or when to look at it again.
    ///
    /// str0m 0.25 lets one packet go for each time it is handed the time. If
    /// each waited for a turn of the call, they would queue up on a busy
    /// machine, and a voice would go out seconds late, also after a mute. So
    /// it is handed the time here for as long as something is due, `looks`
    /// times at most.
    fn output(&mut self, looks: &mut usize) -> Result<RtcOutput, RtcError> {
        loop {
            let output = self.rtc.poll_output()?;
            let RtcOutput::Timeout(t) = output else {
                return Ok(output);
            };
            let (t, now) = (self.due(t), Instant::now());
            if t > now || *looks == 0 {
                return Ok(RtcOutput::Timeout(t));
            }
            *looks -= 1;
            self.look(now)?;
        }
    }
    /// Gives one layer of a source a new stream, which can resend or not and
    /// has nothing queued. The media server follows the new SSRC by section
    /// and layer. False while the connection waits for its answer and has no
    /// streams.
    fn restream(&mut self, source: Source, layer: Option<video::Layer>, resends: bool) -> bool {
        let mid = [self.camera, self.screen][usize::from(source == Source::Screen)];
        let rid = layer.map(|l| l.rid().into());
        let mut direct = self.rtc.direct_api();
        let Some(old) = direct.stream_tx_by_mid(mid, rid).map(|s| s.ssrc()) else {
            return false;
        };
        // str0m 0.25 loses the feedback to a stream whose SSRC it changes,
        // so the stream is another one.
        direct.remove_stream_tx(old);
        let (ssrc, resend) = (direct.new_ssrc(), direct.new_ssrc());
        direct.declare_stream_tx(ssrc, resends.then_some(resend), mid, rid);
        true
    }
    /// Lets a source's streams resend lost packets, or not.
    ///
    /// str0m 0.25 pads a connection whose uplink it estimates to 50 kbit/s
    /// for as long as any stream can resend, sending or not, and has no
    /// switch for it. So a camera or screen that is off cannot, and a call
    /// without video costs what its voice does.
    fn resend(&mut self, source: Source, on: bool) {
        let i = usize::from(source == Source::Screen);
        if self.resends[i] == on {
            return;
        }
        let layers: &[Option<video::Layer>] = if self.simulcast {
            &[Some(video::Layer::Thumb), Some(video::Layer::Main)]
        } else {
            &[None]
        };
        if layers.iter().all(|layer| self.restream(source, *layer, on)) {
            self.resends[i] = on
        }
    }
    /// Has str0m measure the uplink from the start, taking it to carry
    /// `estimate`. It does not probe until it is asked to.
    fn measure_afresh(&mut self, estimate: u64) {
        let mut bwe = self.rtc.bwe();
        bwe.set_bitrate(Bitrate::ZERO, Bitrate::ZERO);
        bwe.reset(Bitrate::bps(estimate));
    }
    /// The link's latest round trip, and how much of what this side sends is
    /// lost on it: the voice plans for that. The round trip as told on.
    fn measured(&mut self, rtt: Option<Duration>, loss: f32) -> Option<u32> {
        let rtt = rtt.map(|d| d.as_millis().min(60_000) as u32);
        self.quality.observe(rtt, loss);
        self.mixer.link_loss(loss);
        self.mixer.link_tier(self.quality.confirmed());
        rtt
    }
    /// Shares the uplink among the camera (first) and the screen while they
    /// send; the limits that changed, for their captures.
    fn share_uplink(
        &mut self,
        now: Instant,
        sending: [Option<video::allocator::Sending>; 2],
    ) -> Vec<Change> {
        for (source, sending) in [Source::Camera, Source::Screen].into_iter().zip(&sending) {
            self.resend(source, sending.is_some());
        }
        self.uplink.voice(self.mixer.voice_rate() as u64);
        let changes = self.uplink.update(now, sending);
        for change in changes.iter().filter(|change| change.clear) {
            self.restream(change.source, self.simulcast.then_some(change.layer), true);
        }
        match self.uplink.ask(now) {
            Some(Ask::Restart(estimate)) => self.measure_afresh(estimate),
            Some(Ask::Desire(rate)) => self
                .rtc
                .bwe()
                .set_bitrate(Bitrate::ZERO, Bitrate::bps(rate)),
            None => {}
        }
        changes
    }
    fn send(&mut self, ms: u64, now: Instant, packet: Vec<u8>, sound: bool) -> ResultWire<()> {
        self.write_sound(MediaTime::from_millis(ms), now, packet, sound)
    }
    /// The microphone's 20 ms, at its own media time and recorded when it
    /// was, which is what the receivers' lip sync goes by.
    fn speak(&mut self, spoken: audio::Spoken) -> ResultWire<()> {
        let Some(packet) = spoken.packet else {
            return Ok(());
        };
        let time = MediaTime::new(spoken.time, Frequency::FORTY_EIGHT_KHZ);
        self.write_sound(time, spoken.recorded, packet, false)
    }
    /// Sends what the open microphone recorded, up to `most` samples of it.
    /// Between sessions, and with nobody to hear it, the voice goes nowhere,
    /// and its clock and chain go on. Whether a voice was in it.
    fn say(
        &mut self,
        t: &Target,
        talk: &talk::Talk,
        (frames, most): (&mut audio::Reader, usize),
        up: bool,
        now: Instant,
    ) -> ResultWire<bool> {
        let spoken = self.mixer.encode(frames, most, talk.hold(t, now), now);
        if let Some(meter) = t.meter.as_ref().filter(|_| !spoken.is_empty()) {
            meter.hear(self.mixer.level())
        }
        for spoken in spoken {
            if up {
                self.speak(spoken)?;
            }
        }
        Ok(self.mixer.speaking)
    }
    /// Keeps the sound of an unmuted seat arriving while its microphone gives
    /// nothing, so nobody's client takes the quiet for a fault.
    fn keep(&mut self, now: Instant) -> ResultWire<()> {
        match self.mixer.idle(now) {
            Some(spoken) => self.speak(spoken),
            None => Ok(()),
        }
    }
    fn write_sound(
        &mut self,
        time: MediaTime,
        now: Instant,
        packet: Vec<u8>,
        sound: bool,
    ) -> ResultWire<()> {
        if sound && !self.carries_sound() {
            return Ok(());
        }
        let packet = match &mut self.crypto {
            Some(session) => session.seal(if sound { 3 } else { 0 }, Codec::Opus, packet)?,
            None => packet,
        };
        let writer = self
            .rtc
            .writer(if sound { self.sound } else { self.mic })
            .ok_or(CONNECT)?;
        let pt = writer
            .payload_params()
            .find(|p| p.spec().codec == Codec::Opus)
            .ok_or(CONNECT)?
            .pt();
        writer.write(pt, now, time, packet).map_err(|_| LOST)
    }
}

/// The addresses a connection may be reached by from here.
fn candidates(rtc: &mut Rtc, local: SocketAddr) -> ResultWire<()> {
    if local.port() != 0 {
        rtc.add_local_candidate(Candidate::host(local, "udp").map_err(|_| CONNECT)?);
    }
    if local.is_ipv4() {
        rtc.add_local_candidate(tcp::candidate(local.ip())?);
    }
    Ok(())
}
/// An offer or an answer of the media server's, which leaves out the streams
/// it names for the sections this connection already has. One a picture left
/// goes to the next with a stream of its own, whose packets are counted from
/// anywhere. Named here, str0m 0.25 sorts them behind the last stream's and
/// drops all that count lower, which can take minutes. Each packet names its
/// section, of a voice until this side reports that it arrives and of a picture
/// always, so the new stream is known by that and begins afresh, and its
/// resends find it the same way. A new section keeps its names: padding may
/// come there before any picture.
fn unnamed(rtc: &Rtc, sdp: &str) -> String {
    let lines: Vec<_> = sdp.split_inclusive('\n').collect();
    let sections = lines.chunk_by(|_, next| !next.starts_with("m="));
    sections
        .flat_map(|section| {
            let mid = section.iter().find_map(|line| line.strip_prefix("a=mid:"));
            let known = mid.is_some_and(|mid| rtc.media(mid.trim_end().into()).is_some());
            let kept = move |line: &&&str| !(known && line.starts_with("a=ssrc"));
            section.iter().filter(kept).copied()
        })
        .collect()
}
/// A new connection to the media server: what this side sends on it, in
/// order, and the offer that describes it. What goes out besides the voice
/// is said in `runs`.
fn connection(
    local: SocketAddr,
    now: Instant,
    simulcast: bool,
    runs: Runs,
) -> ResultWire<(Rtc, [Mid; 4], SdpPendingOffer, Value)> {
    let mut rtc = Rtc::builder()
        .set_stats_interval(Some(STATS))
        // Each voice's jitter buffer puts packets in order itself, so
        // they reach it as they arrive.
        .set_reordering_size_audio(0)
        .clear_codecs()
        .enable_opus(true, false)
        .enable_vp8(true)
        .enable_vp9(true)
        .enable_bwe(Some(Bitrate::bps(video::allocator::INITIAL_ESTIMATE)))
        .build(now);
    candidates(&mut rtc, local)?;
    let [camera, screen, sound] = runs.map(offers::direction);
    let mut changes = rtc.sdp_api();
    let mic = changes.add_media(
        MediaKind::Audio,
        Direction::SendOnly,
        Some("voice".into()),
        None,
        None,
    );
    let sound = changes.add_media(
        MediaKind::Audio,
        sound,
        Some(Source::Screen.name().into()),
        None,
        None,
    );
    // The web's two encodings, thumb first (webrtcLocalVideo.ts).
    let layers = || {
        simulcast.then(|| {
            let mut layers = Simulcast::new();
            for layer in [video::Layer::Thumb, video::Layer::Main] {
                layers.add_send_layer(SimulcastLayer::new(layer.rid()));
            }
            layers
        })
    };
    let camera = changes.add_media(
        MediaKind::Video,
        camera,
        Some(Source::Camera.name().into()),
        None,
        layers(),
    );
    let screen = changes.add_media(
        MediaKind::Video,
        screen,
        Some(Source::Screen.name().into()),
        None,
        layers(),
    );
    let (offer, pending) = changes.apply().ok_or(CONNECT)?;
    let offer = offers::described(&offer, runs);
    Ok((rtc, [mic, sound, camera, screen], pending, offer))
}

// A stalled or unsupported camera must not interrupt a different publisher.
// Its decoder outlives subscription and layout changes; only a key frame at
// another size or of another codec starts a new one.
struct Remote {
    track: Track,
    viewer: video::Viewer,
}
impl Remote {
    /// `news` is told whenever [Self::picture] has something to say.
    fn new(track: Track, news: &Arc<Notify>) -> Self {
        Self {
            track,
            viewer: video::Viewer::new(news.clone()),
        }
    }
    /// True when the sender should be asked for a key frame.
    fn push(&mut self, codec: Codec, packet: &[u8], taken: u64) -> bool {
        self.viewer.push(codec, packet, taken)
    }
    /// The newest picture, once, at the stream's own size and rate.
    fn picture(&mut self) -> Option<Arc<video::Picture>> {
        self.viewer.picture()
    }
}

/// Hands the window what came out of the decoders since the last time.
async fn hand_over(decoders: &mut [Remote], generation: u64, out: &outbox::Outbox) {
    for remote in decoders {
        if let Some(picture) = remote.picture() {
            let update = Update::Picture(generation, remote.track.clone(), picture);
            out.emit(Event::Voice(update)).await;
        }
    }
}

/// Waits until the camera or the screen has a picture to send.
async fn encoded(captures: &[Option<video::Capture>; 2]) {
    let [camera, screen] = captures.each_ref().map(|capture| async move {
        match capture {
            Some(capture) => capture.encoded().await,
            None => std::future::pending().await,
        }
    });
    tokio::select! {
        _ = camera => {}
        _ = screen => {}
    }
}

/// A voice's packet for its jitter buffer: an Opus packet is one RTP packet,
/// so its first sequence number is its own.
fn arrived(data: &str0m::media::MediaData, payload: Vec<u8>) -> audio::Packet {
    audio::Packet {
        seq: **data.seq_range.start(),
        time: data.time.rebase(Frequency::FORTY_EIGHT_KHZ).numer(),
        arrival: data.network_time,
        payload,
    }
}

/// What the camera or the screen sends. A camera has nothing for the others
/// before its first picture, as the web's, which is published once it is open:
/// until then nobody is offered it and the link is not tried for it.
fn outgoing(captures: &[Option<video::Capture>; 2], i: usize) -> Option<&video::Capture> {
    captures[i]
        .as_ref()
        .filter(|capture| i == 1 || capture.opened())
}
/// What goes out besides the voice.
fn runs(target: &Target, captures: &[Option<video::Capture>; 2], starts: [u64; 2]) -> Runs {
    let permits = [&target.capture, &target.sharing];
    let [camera, screen] = [0, 1].map(|i| {
        let permit = permits[i].as_ref()?;
        outgoing(captures, i)?;
        Some((starts[i], permit.system))
    });
    let sound = screen.filter(|(_, sound)| *sound);
    [camera, screen, sound].map(|run| Some(run?.0))
}

/// Keeps the call's devices as `t` has them, and tells the controller what
/// that took. The microphone is open from before the call has its seat; the
/// speaker waits until the call is `up` and has something to play.
pub(super) async fn keep_devices(
    devices: &mut audio::Devices,
    t: &Target,
    up: bool,
    sounding: bool,
    out: &outbox::Outbox,
) {
    devices.update(t.muted, t.deaf || !up, up && sounding);
    for (kind, change) in devices.changes() {
        out.emit(Event::Voice(Update::Device(t.generation, kind, change)))
            .await;
    }
}

// How long senders wait before they move to an epoch the call was just
// given, by which the other side has it too (callCrypto.ts 49–50).
const SWITCH_GRACE: Duration = Duration::from_millis(1_500);
// How long a disconnected path has to come back, as the web's recovery
// grace (webrtcSfu.ts DEFAULT_RECOVERY_GRACE_MS).
const ICE_GRACE: Duration = Duration::from_secs(10);

// An epoch a frame names is looked for at most this often (callCrypto.ts
// 51–52).
const EPOCH_LOOKUP: Duration = Duration::from_secs(2);

// How long keys wait that the chat could not ask the server for.
#[cfg(not(test))]
const ASK_AGAIN: Duration = Duration::from_secs(5);
#[cfg(test)]
const ASK_AGAIN: Duration = Duration::from_millis(100);

/// When each epoch a frame named was last looked for.
#[derive(Default)]
pub(super) struct Lookups(HashMap<u16, Instant>);
impl Lookups {
    /// The first of `named` not looked for within the last two seconds,
    /// marked as looked for now.
    pub(super) fn next(&mut self, named: Vec<u16>, now: Instant) -> Option<u16> {
        self.0
            .retain(|_, at| now.duration_since(*at) < EPOCH_LOOKUP);
        let found = named.into_iter().find(|n| !self.0.contains_key(n))?;
        self.0.insert(found, now);
        Some(found)
    }
}
type Asked = tokio::sync::oneshot::Receiver<ResultWire<Arc<crate::e2ee::Epoch>>>;

pub(super) async fn run(
    link: &mut Link,
    target: &Target,
    settings: &mut Receiver,
    out: &outbox::Outbox,
    ready: Ready,
    requests: &KeyRequests,
    mut ends: Ends,
) -> ResultWire<()> {
    let Ready {
        mut devices,
        crypto,
        mut muted,
    } = ready;
    let Place {
        mut ip,
        mut hub,
        mut socket,
        mut local,
    } = Place::of(&link.ws).await?;
    let mut udp_retry = Instant::now();
    let mut tcp = tcp::Fallback::new(ip, hub);
    let mut relay = turn::Relay::new();
    let start = Instant::now();
    if target.encrypted != crypto.is_some() {
        return Err(INVALID);
    }
    let (mut peer, first) = Peer::new(local, start, link.simulcast && crypto.is_none())?;
    if let Some(session) = crypto {
        peer.encrypt(session)?;
    }
    link.signal("offer", first).await?;
    // The call is up once its first session was; each session's own
    // connection may be down meanwhile, while its replacement is made.
    let mut session_up = false;
    // Whether the other person of a private call was there to send to.
    let mut was_heard = false;
    let mut link_due = start;
    let mut lost = false;
    // The notice's Reconnect, for a call that stands.
    let (mut repairs, mut repair) = (target.repairs, false);
    let mut replacements = renewal::Renewal::new(renewal::PAUSE);
    // The next session's offer, until the hub opens that session.
    let mut offer: Option<Value> = None;
    // The keys a plain call follows its conversation with, for the next
    // session, and that session's first word says the call encrypts.
    let mut followed: Option<sframe::Session> = None;
    let mut restate = false;
    // What was chosen while the call was joining holds from its first packet.
    let mut current = newest(target, settings);
    devices.route(&current.routes);
    peer.mixer.configure(&current.routes)?;
    let mut tick = interval(Duration::from_millis(20));
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    // The speaker is fed more often than the media tick, so the ring it
    // plays from stays shallow.
    let mut play = interval(Duration::from_millis(10));
    play.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut ice_lost: Option<Instant> = None;
    let mut unsteady = false;
    // Moved to another room, whose first session is on its way.
    let mut entering = false;
    let mut buf = [0; 4096];
    let mut active = false;
    let mut talk = talk::Talk::default();
    let mut deaf = current.deaf;
    link.deaf = deaf;
    let mut last_message = Instant::now();
    let mut media_ms = 0;
    let mut captures: [Option<video::Capture>; 2] = [None, None];
    // Whether one gave a picture that did not go out; the tick ends it.
    let mut refused = [false; 2];
    // How often each was started, and whether its pictures are taken.
    let mut starts = [0; 2];
    let mut taken = [false; 2];
    // The start of the camera that the window was told is open.
    let mut opened = 0;
    // The call's video clock: a camera turned off and on goes on in time.
    let clock = Instant::now();
    let site = |ip, hub, link: &Link| cameras::Site {
        api: link.api.clone(),
        ip,
        hub,
        clock,
    };
    let mut shown = cameras::Cameras::new(site(ip, hub, link), link.channel.clone());
    shown.order(&current.cameras);
    // The run of the camera and of the screen that the others were told of.
    let mut published = [None; 2];
    let mut decoders: Vec<Remote> = vec![];
    let news = Arc::new(Notify::new());
    let mut sources = vec![];
    let mut streams = Streams::default();
    // One throttle per source, so the camera never starves the screen.
    let mut active_voices = HashMap::<String, Instant>::new();
    let mut last_voices = vec![];
    let mut voice_tick = Instant::now();
    let mut roster_seq = None;
    let mut activity = None;
    let mut arrivals = arrivals::Arrivals::default();
    let mut summary = told::Media::default();
    let mut sounds = fx::Player::default();
    let mut chimes = fx::Watch::new(&target.me);
    let mut sounds_seen = target.fx.iter().map(|(n, _)| *n).max().unwrap_or(0);
    let mut shared = false;
    // The epoch asked for after a key change, and when the senders move to
    // the one it brought.
    let mut asked: Option<Asked> = None;
    let mut switch: Option<(Instant, u64)> = None;
    // The epoch a frame named, and the one a plain call follows with.
    let (mut looking, mut following): (Option<Asked>, Option<Asked>) = (None, None);
    let mut lookups = Lookups::default();
    // When keys the chat could not ask for are asked for again.
    let mut again: Option<Instant> = None;
    loop {
        // Without a seat it is asked for again, on a new connection.
        if repair && link.refused() {
            link.lose();
        }
        let turn = link.turn();
        match turn {
            // The media goes on for as long as it stands.
            Some(Turn::Lost) => {
                chimes.away();
                out.emit(Event::Voice(Update::Reconnecting(target.generation, true)))
                    .await;
            }
            Some(Turn::Refused) => {
                out.emit(Event::Voice(Update::RejoinFailed(target.generation)))
                    .await
            }
            // As the web's `followMove`: the people and the media session go
            // with the old room, while the microphone, the camera and the
            // screen stay as they are.
            Some(Turn::Moved) => {
                chimes.away();
                peer.vacate(&link.directory);
                (roster_seq, activity) = (None, None);
                active_voices.clear();
                last_voices.clear();
                shown.leave(link.channel.clone());
                entering = true;
                let room = link.channel.clone();
                out.emit(Event::Voice(Update::Moved(target.generation, room)))
                    .await;
                link.confirm().await?;
            }
            // As the web's `rejoinAfterReconnect`: what the others missed is
            // said again, and the seat gets a media session of its own.
            Some(Turn::Seated | Turn::Followed) => {
                let Ok(place) = Place::of(&link.ws).await else {
                    link.lose();
                    continue;
                };
                (ip, hub, socket, local) = (place.ip, place.hub, place.socket, place.local);
                shown.moved(site(ip, hub, link));
                if active
                    && let Some(sound) = chimes.connected(Instant::now(), current.board.arrivals)
                {
                    sounds.play(sound)
                }
                roster_seq = None;
                // Nobody repeats what this side missed of the keys either.
                link.rekey = peer.crypto.is_some();
                link.follow = target.direct && peer.crypto.is_none();
                link.state(muted, published, peer.watching.as_ref()).await?;
                if turn == Some(Turn::Seated) {
                    out.emit(Event::Voice(Update::Reconnecting(target.generation, false)))
                        .await;
                }
            }
            None => {}
        }
        let seated = matches!(turn, Some(Turn::Seated | Turn::Followed));
        let follows = followed.take();
        let encrypts = follows.is_some();
        // As the web's `reconnect` (webrtc.ts): how this side stands is said
        // again too.
        let repaired = std::mem::take(&mut repair) && !link.away();
        restate |= repaired;
        let left = turn == Some(Turn::Moved);
        if std::mem::take(&mut lost) || encrypts || seated || repaired || left {
            let now = Instant::now();
            // As the web's (webrtcSfu.ts `replace`): the lost connection
            // closes at once, so nothing of it plays, and the next session
            // waits its pause. The microphone, the captures, the keys and
            // the clocks the packets are timed by go on into it. One that
            // follows into encryption opens at once and counts as no loss.
            // Without a seat nothing opens: the next seat gets its session at
            // once, with a fresh run (webrtcSfu.ts `waitingForHub`, `seated`).
            if let Some(session) = follows {
                // An encrypted call sends its pictures in one layer, as the
                // web's does.
                peer.encrypt(session)?;
                restate = true;
                replacements.fresh(now);
            } else if seated || repaired {
                replacements.fresh(now);
            } else if !link.away() && replacements.lost(now, random()) {
                out.emit(Event::Voice(Update::MediaLost(target.generation)))
                    .await;
            }
            offer = Some(peer.renew(local, now, runs(&current, &captures, starts))?);
            tcp = tcp::Fallback::new(ip, hub);
            relay = turn::Relay::new();
            decoders.clear();
            (ice_lost, session_up) = (None, false);
            arrivals.forget();
            link.forget_session();
            if encrypts {
                // Said once the plain session is gone, so that no screen
                // calls encrypted what still goes out plain.
                out.emit(Event::Voice(Update::Encrypted(target.generation)))
                    .await;
            }
        }
        let broken = active && !entering && (!session_up || ice_lost.is_some());
        if std::mem::replace(&mut unsteady, broken) != broken {
            out.emit(Event::Voice(Update::Unsteady(target.generation, broken)))
                .await;
        }
        for user in link.announced.drain(..) {
            chimes.announce(user, Instant::now(), current.board.arrivals);
        }
        // The chat task decides it as for the next message, and the media
        // goes on meanwhile.
        if link.rekey && asked.is_none() && peer.crypto.is_some() {
            let (reply, answer) = tokio::sync::oneshot::channel();
            let (id, peer_id) = (target.id.clone(), target.peer_id.clone());
            match requests.try_send(crate::e2ee::CallKeys::Epoch(id, peer_id, reply)) {
                Ok(()) => {
                    link.rekey = false;
                    asked = Some(answer);
                }
                Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => link.rekey = false,
                Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {}
            }
        }
        // A frame named an epoch this call was not given: it is looked up
        // rather than waited for (callCrypto.ts 253–265).
        if looking.is_none()
            && let Some(session) = &mut peer.crypto
            && let Some(named) = lookups.next(session.take_missing(), Instant::now())
        {
            let (reply, answer) = tokio::sync::oneshot::channel();
            let (id, peer_id) = (target.id.clone(), target.peer_id.clone());
            let ask = crate::e2ee::CallKeys::Lookup(id, peer_id, named, reply);
            if requests.try_send(ask).is_ok() {
                looking = Some(answer);
            }
        }
        // A plain call asks for an epoch to follow its conversation into
        // encryption with (webrtc.ts 1087–1115).
        if link.follow && following.is_none() && peer.crypto.is_none() {
            let (reply, answer) = tokio::sync::oneshot::channel();
            let (id, peer_id) = (target.id.clone(), target.peer_id.clone());
            match requests.try_send(crate::e2ee::CallKeys::Follow(id, peer_id, reply)) {
                Ok(()) => {
                    link.follow = false;
                    // The keys asked for are those held from here on.
                    ends.mark_unchanged();
                    following = Some(answer);
                }
                Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => link.follow = false,
                Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {}
            }
        }
        let mut looks = LOOKS;
        let deadline = loop {
            // A connection that broke is lost as one the server closed.
            let Ok(output) = peer.output(&mut looks) else {
                lost = true;
                break Instant::now();
            };
            // Counted before anything can keep it from being heard here.
            if let RtcOutput::Event(RtcEvent::MediaData(data)) = &output
                && data.params.spec().codec == Codec::Opus
            {
                arrivals.packet(&data.mid);
            }
            match output {
                RtcOutput::Timeout(t) => break t,
                RtcOutput::Transmit(t) => {
                    if t.proto == Protocol::Tcp {
                        tcp.send(t, session_up)
                    } else if t.proto == Protocol::Udp && t.source != local {
                        relay.send(t)
                    } else if t.proto == Protocol::Udp
                        && t.destination.is_ipv4() == ip.is_ipv4()
                        && let Some(socket) = &socket
                    {
                        let _ = socket.send_to(&t.contents, t.destination).await;
                    }
                }
                RtcOutput::Event(RtcEvent::PeerStats(stats)) if session_up => {
                    summary.add(&stats, local, peer.mixer.longest_delay());
                    if let Some(estimate) = stats.bwe_tx {
                        let loss = stats.egress_loss_fraction.unwrap_or(0.);
                        peer.uplink
                            .estimate(stats.timestamp, estimate.as_u64(), stats.rtt, loss)
                    }
                    if stats.timestamp >= link_due {
                        link_due = stats.timestamp + LINK;
                        if let Some(pair) = stats.selected_candidate_pair {
                            relay.selected(pair.local.addr)
                        }
                        let loss = stats.egress_loss_fraction.unwrap_or(0.);
                        let rtt = peer.measured(stats.rtt, loss);
                        out.emit(Event::Voice(Update::Link(target.generation, rtt, loss)))
                            .await;
                    }
                }
                RtcOutput::Event(RtcEvent::Connected) => {
                    if !active
                        && let Some(sound) =
                            chimes.connected(Instant::now(), current.board.arrivals)
                    {
                        sounds.play(sound)
                    }
                    keep_devices(&mut devices, &current, true, sounds.active(), out).await;
                    // A replacement's receivers start from a whole picture.
                    if active {
                        for capture in captures.iter_mut().flatten() {
                            capture.request_keyframe(None);
                        }
                    }
                    (active, session_up, entering) = (true, true, false);
                    replacements.connected(Instant::now());
                    relay.connected();
                    out.emit(Event::Voice(Update::Connected(target.generation)))
                        .await;
                }
                // The media server said goodbye, which can come before the
                // hub's word of it, or without one while that is away. This
                // connection sends nothing any more.
                RtcOutput::Event(RtcEvent::Closed) => {
                    lost = true;
                    break Instant::now();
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
                // A receiver lost pictures and asks for a fresh start.
                RtcOutput::Event(RtcEvent::KeyframeRequest(asked)) => {
                    let i = if asked.mid == peer.camera {
                        0
                    } else if asked.mid == peer.screen {
                        1
                    } else {
                        continue;
                    };
                    if let Some(capture) = captures[i].as_mut() {
                        let layer = asked.rid.and_then(|rid| video::Layer::from_rid(&rid));
                        capture.request_keyframe(layer);
                    }
                }
                RtcOutput::Event(RtcEvent::MediaData(data))
                    if (!target.direct || link.directory.ready())
                        && data.params.spec().codec == Codec::Opus
                        && peer.tracks.contains_key(&*data.mid) =>
                {
                    let user = &peer.tracks[&*data.mid].0;
                    let plain;
                    let packet = if let Some(session) = &mut peer.crypto {
                        let Some(opened) = session.open(&data.mid, user, Codec::Opus, &data.data)
                        else {
                            continue;
                        };
                        plain = opened;
                        &plain[..]
                    } else {
                        &data.data[..]
                    };
                    // Opened even while you hear nobody, which tells whether
                    // it opens at all.
                    if deaf {
                        continue;
                    }
                    let packet = arrived(&data, packet.to_vec());
                    let stream = &peer.tracks[&*data.mid].1;
                    let mut person = current.people.get(user).copied().unwrap_or_default();
                    if !link.directory.voice(user, stream) {
                        person.volume = person.screen_volume;
                    }
                    peer.mixer.push(
                        &data.mid,
                        packet,
                        person,
                        link.directory.stereo(user, stream, peer.watching.as_ref()),
                    );
                }
                RtcOutput::Event(RtcEvent::MediaData(data))
                    if (!target.direct || link.directory.ready())
                        && let Some(remote) =
                            decoders.iter_mut().find(|r| r.track.mid == *data.mid) =>
                {
                    let codec = data.params.spec().codec;
                    let plain;
                    let packet = if let Some(session) = &mut peer.crypto {
                        let user = &remote.track.user;
                        let Some(opened) = session.open(&data.mid, user, codec, &data.data) else {
                            continue;
                        };
                        plain = opened;
                        &plain[..]
                    } else {
                        &data.data[..]
                    };
                    if remote.push(codec, packet, data.time.as_micros())
                        && let Some(mut writer) = peer.rtc.writer(data.mid)
                    {
                        let _ = writer.request_keyframe(data.rid, KeyframeRequestKind::Pli);
                    }
                }
                // Only kept here; the tick shares it out among the layers.
                RtcOutput::Event(RtcEvent::EgressBitrateEstimate(BweKind::Twcc {
                    can_probe,
                    ..
                })) => peer.uplink.ready(can_probe),
                _ => {}
            }
        };
        if lost {
            continue;
        }
        let mut screens = shared != published[1].is_some();
        if peer.sources != sources {
            sources.clone_from(&peer.sources);
            screens = true;
            out.emit(Event::Voice(Update::Sources(
                target.generation,
                sources.clone(),
            )))
            .await;
        }
        if screens {
            shared = published[1].is_some();
            if let Some(sound) = chimes.shares(fx::shares(&sources, shared)) {
                sounds.play(sound)
            }
        }
        for play in std::mem::take(&mut link.board.told) {
            out.emit(Event::Voice(Update::RoomPlay(target.generation, play)))
                .await;
        }
        let mut now_streams = link.directory.streams(&peer.entries, &peer.sources);
        now_streams.sealed = (link.directory).sealed(&peer.entries, |mid| {
            peer.crypto.as_ref().is_some_and(|c| c.failing(mid))
        });
        let mine = published[1].map(|run| Source::Screen.stream(run));
        let mine = mine.as_deref().map(|stream| (target.me.as_str(), stream));
        now_streams.watchers = link.directory.watchers(mine);
        if now_streams != streams {
            streams = now_streams;
            out.emit(Event::Voice(Update::Streams(
                target.generation,
                streams.clone(),
            )))
            .await;
        }
        if active && !target.direct && link.directory.activity != activity {
            activity.clone_from(&link.directory.activity);
            out.emit(Event::Voice(Update::Activity(
                target.generation,
                activity.clone(),
            )))
            .await;
        }
        if active
            && let Some(roster) = &link.directory.roster
            && roster_seq != Some(roster.sequence)
        {
            roster_seq = Some(roster.sequence);
            let everyone = || roster.participants.iter();
            // Before this seat is among them nobody's sound is awaited.
            let here = everyone().any(|m| m.user_id == current.me);
            let others = everyone().filter(|m| here && m.user_id != current.me);
            let others = others.map(|m| (m.user_id.as_str(), m.muted));
            arrivals.people(Instant::now(), others);
            let ids = everyone().map(|m| m.user_id.as_str());
            if let Some(sound) = chimes.roster(ids, Instant::now(), current.board.arrivals) {
                sounds.play(sound)
            }
            out.emit(Event::Voice(Update::Roster(roster.clone()))).await;
        }
        decoders.retain(|r| peer.wanted.contains(&r.track));
        for track in &peer.wanted {
            if !decoders.iter().any(|r| r.track == *track) {
                decoders.push(Remote::new(track.clone(), &news));
            }
        }
        tokio::select! {
            result=settings.changed()=>{
                result.map_err(|_|LOST)?;
                let old=[current.capture.clone(),current.sharing.clone()];
                let was_held=current.held;
                current=settings.borrow_and_update().clone().ok_or(LOST)?;
                if target.generation!=current.generation{return Ok(())}
                repair|=std::mem::replace(&mut repairs,current.repairs)!=current.repairs;
                shown.order(&current.cameras);
                devices.route(&current.routes);
                peer.mixer.configure(&current.routes)?;
                let mut changed=false;
                for (i,next) in [current.capture.as_ref(),current.sharing.as_ref()].into_iter().enumerate(){
                    if old[i].as_ref().is_some_and(|p|next.is_none_or(|q|!Arc::ptr_eq(p,q))){
                        captures[i]=None;published[i]=None;changed=true;
                    }
                }
                // By the pictures they are, whatever sections the session
                // gives them.
                let named=|t:&Track|peer.sources.iter().find(|s|s.same(t)).cloned();
                let watch=current.watching.as_ref().and_then(named);
                let focus=current.focus.as_ref().and_then(named);
                let wanted=current.wanted.iter().filter_map(named).take(stage::STREAMS).collect::<Vec<_>>();
                if wanted!=peer.wanted || watch!=peer.watching || focus!=peer.focus || peer.listen!=current.routes.listen || peer.large!=current.large {
                    peer.wanted=wanted;
                    peer.large=current.large;
                    peer.watching=watch;
                    peer.focus=focus;
                    peer.listen=current.routes.listen;
                    peer.refresh(&link.directory);
                    link.signal("subscriptions",peer.subscriptions()).await?;
                    changed=true;
                }
                talk.follow(was_held,&current,Instant::now());
                deaf=current.deaf;
                link.deaf=deaf;
                if !target.direct && let Some(id)=link.board.apply(&current.board,deaf){
                   if link.away(){
                       out.emit(Event::Voice(Update::BoardError(target.generation))).await;
                   }else{
                       link.call("PlaySoundboard",json!([link.channel,id])).await?;
                       link.board.request(link.id);
                   }
                }
                for (n,sound) in &current.fx{
                    if *n>sounds_seen{sounds_seen= *n;sounds.play(*sound);}
                }
                keep_devices(&mut devices,&current,active,sounds.active(),out).await;
                let was_muted=std::mem::replace(&mut muted,current.muted || devices.speechless());
                changed|=was_muted!=muted;
                if deaf{peer.mixer.clear()}
                // The first packet goes before the word that the seat is
                // unmuted, after which the others expect one.
                if session_up && was_muted && !muted && (!target.direct || link.directory.ready()){peer.keep(Instant::now())?;}
                if changed{link.state(muted,published,peer.watching.as_ref()).await?;}
            }
            call=shown.next_call(), if !link.away()=>{
                let id=link.aside(call.method,call.args).await?;
                shown.sent(id,call.of);
            }
            packet=relay.receive()=>{
                arrivals.carried(Instant::now());
                lost|=relay.input(&mut peer.rtc,packet).is_err()
            }
            packet=tcp.receive()=>{
                arrivals.carried(Instant::now());
                lost|=tcp.input(&mut peer.rtc,packet).is_err()
            }
            packet=async{socket.as_ref().unwrap().recv_from(&mut buf).await}, if socket.is_some() && Instant::now()>=udp_retry=>{
                // Windows may report an ICMP port rejection on the next UDP
                // read. It must not tear down the independent TCP path.
                let Ok((n,source))=packet else {udp_retry=Instant::now()+Duration::from_millis(100);continue};
                if let Ok(contents)=buf[..n].try_into(){
                    let input=Input::Receive(Instant::now(),Receive{proto:Protocol::Udp,source,destination:local,contents});
                    if peer.rtc.accepts(&input){
                        arrivals.carried(Instant::now());
                        lost|=peer.rtc.handle_input(input).is_err()
                    }
                }
            }
            frame=link.read()=>{
                let frame=frame?;
                last_message=Instant::now();
                for answer in link.answers.drain(..){shown.answer(&answer)}
                shown.event(&frame);
                if frame["type"]=="error"{out.emit(Event::Voice(Update::BoardError(target.generation))).await;}
                let data=&frame["data"];
                if std::mem::take(&mut link.directory.joined) {
                    link.state(muted,published,peer.watching.as_ref()).await?;
                }
                if matches!(frame["name"].as_str(),Some("VoiceSignal"|"VoiceParticipantChanged")) && peer.refresh(&link.directory){
                    link.signal("subscriptions",peer.subscriptions()).await?;
                }
                if frame["name"]=="MediaSignal" && data["sessionId"]==link.session && data["channelId"]==link.channel && data["protocolVersion"]==1 {
                    let payload:Value=serde_json::from_str(data["payload"].as_str().ok_or(INVALID)?).map_err(|_|INVALID)?;
                    let kind=data["kind"].as_str().ok_or(INVALID)?;
                    let answer=payload["sdp"].as_str().filter(|_|kind=="answer").map(str::to_owned);
                    let replies=match peer.signal(&link.directory,kind,payload){
                        // A description the connection would not take loses
                        // the session, as a refused one does on the web.
                        Err(CONNECT)=>{lost=true;continue}
                        replies=>replies?,
                    };
                    if let Some(sdp)=answer && !session_up {
                        let hosts=tcp.authorize(&sdp);
                        relay.start(ip,turn::config::refresh(link.api.clone(),link.directory.local_id.clone(),hosts));
                    }
                    for (kind,reply) in replies{
                        link.signal(kind,reply).await?;
                    }
                }
                lost|=std::mem::take(&mut link.gone);
                if std::mem::take(&mut link.unsaid){
                    out.emit(Event::Voice(Update::SignalFailed(target.generation))).await;
                }
                // The hub opened the next session: its connection is offered.
                if std::mem::take(&mut link.opened) && let Some(offer)=offer.take(){
                    if std::mem::take(&mut restate){link.state(muted,published,peer.watching.as_ref()).await?;}
                    link.signal("offer",offer).await?;
                }
            }
            _=sleep_until(deadline.into())=>lost|=peer.look(Instant::now()).is_err(),
            // Not at the tick, which comes 50 times a second: a stream may
            // have more pictures than that.
            _=news.notified(), if active=>hand_over(&mut decoders,target.generation,out).await,
            // Nor do those of this side wait for it: it held each back by
            // another time and sent some in pairs. It sees to the first ones,
            // which the others are told of.
            _=encoded(&captures), if active=>{
                let up=session_up && (!target.direct || link.directory.ready());
                let permits=[&current.capture,&current.sharing];
                for (i,kind) in [Source::Camera,Source::Screen].into_iter().enumerate(){
                    let Some(capture)=captures[i].as_mut().filter(|_|published[i].is_some()) else {continue};
                    for packet in capture.packets(){
                        if permits[i].as_ref().is_none_or(|permit|permit.revoked()){break}
                        if i==0{shown.packet(&packet)}
                        if up{
                            let captured=clock+Duration::from_micros(packet.at_us);
                            refused[i]|=peer.video(kind,packet,captured).is_err();
                        }
                    }
                }
            }
            answer=async{asked.as_mut().unwrap().await}, if asked.is_some()=>{
                asked=None;
                // The chat has no connection yet either: asked again later.
                if matches!(answer,Ok(Err(NETWORK))){again=Some(Instant::now()+ASK_AGAIN);}
                // Keys that cannot be had leave the call on the epoch it has.
                if let Ok(Ok(epoch))=answer
                    && let Some(session)=&mut peer.crypto
                    && let Ok(sequence)=epoch.give_to(session,&target.id,&target.peer_id)
                {
                    if !link.epochs.iter().any(|id|id==epoch.id()){link.epochs.push(epoch.id().to_owned());}
                    if sequence>session.sending(){switch=Some((Instant::now()+SWITCH_GRACE,sequence));}
                }
            }
            _=play.tick(), if active=>{
                // Once its speaker is open, the call plays what the taps
                // hold in its own mix; until then the shared speaker does.
                if devices.speaker().is_some(){sounds.take_taps();}
                if !deaf || sounds.active() {
                    let now=Instant::now();
                    let tracks=&peer.tracks;
                    let opening=devices.speaker_opening();
                    peer.mixer.play(devices.speaker(),opening,&mut link.board,&mut sounds,now,|mid|{
                        if let Some((user,_))=tracks.get(mid){active_voices.insert(user.clone(),now);}
                    });
                    for (id,start,len) in link.board.started.drain(..){
                        out.emit(Event::Voice(Update::RoomClip(target.generation,id,start,len))).await;
                    }
                }
            }
            answer=async{looking.as_mut().unwrap().await}, if looking.is_some()=>{
                looking=None;
                // One that cannot be had leaves its frames dropped.
                if let Ok(Ok(epoch))=answer
                    && let Some(session)=&mut peer.crypto
                    && epoch.give_to(session,&target.id,&target.peer_id).is_ok()
                    && !link.epochs.iter().any(|id|id==epoch.id())
                {
                    link.epochs.push(epoch.id().to_owned());
                }
            }
            // A call that followed its conversation into encryption ends with
            // this device's keys, as one that began with them does.
            _=ends.changed(), if link.encrypted && !target.encrypted=>return Err(LOST),
            answer=async{following.as_mut().unwrap().await}, if following.is_some()=>{
                following=None;
                let gone=ends.has_changed().unwrap_or(true);
                // Nor is there a key while the conversation is not open here
                // yet: once it is, the call follows.
                if gone || matches!(answer,Ok(Err(NETWORK|crate::e2ee::NOT_OPEN))){again=Some(Instant::now()+ASK_AGAIN);}
                // Keys that went since are not followed with.
                if gone{continue}
                // No keys to follow with: the call stays as it is.
                if let Ok(Ok(epoch))=answer
                    && let Ok(session)=epoch.session(&target.id,&target.peer_id)
                {
                    link.epochs.push(epoch.id().to_owned());
                    // As the web's follow (webrtc.ts 1087–1115, webrtcSfu.ts
                    // `renew`): the seat stays, and a new media session
                    // carries the call encrypted from now on, opened at once
                    // with a fresh run of replacements.
                    link.encrypted=true;
                    link.directory.encrypt();
                    link.directory.local_id=Some(session.local_id.clone());
                    followed=Some(session);
                }
            }
            _=tick.tick()=>{
                match replacements.tick(Instant::now()){
                    Some(renewal::Step::Open)=>link.open_session().await?,
                    Some(renewal::Step::Lost)=>{lost=true;continue}
                    None=>{}
                }
                if let Some((at,sequence))=switch && Instant::now()>=at{
                    switch=None;
                    if let Some(session)=&mut peer.crypto{session.switch(sequence)?;}
                }
                if again.is_some_and(|at|Instant::now()>=at){
                    again=None;
                    link.rekey|=peer.crypto.is_some();
                    link.follow|=target.direct && peer.crypto.is_none();
                }
                if link.silent(last_message){continue}
                if link.unconfirmed(){return Err(UNFOLLOWED)}
                shown.tick(&current.routes);
                if ice_lost.is_some_and(|at|at.elapsed()>=ICE_GRACE){lost=true;continue}
                // In a private call nothing of yours goes out while the other
                // person is away, or has yet to say whether they encrypt as
                // this side does. The devices stay open, as on the web, and
                // whoever comes back starts from a whole picture.
                let heard=!target.direct || link.directory.ready();
                if heard && !was_heard{
                    for capture in captures.iter_mut().flatten(){capture.request_keyframe(None);}
                }
                was_heard=heard;
                let session_up=session_up && heard;
                let carries=session_up && ice_lost.is_none();
                let voices=peer.tracks.iter().filter(|(_,(user,stream))|link.directory.voice(user,stream));
                if let Some(missing)=arrivals.look(Instant::now(),carries,voices.map(|(mid,(user,_))|(mid.as_str(),user.as_str()))){
                    out.emit(Event::Voice(Update::Unheard(target.generation,missing))).await;
                }
                // A call whose first session never comes up ends; the
                // sessions that replace one have a time of their own.
                if !active && !link.away() && !replacements.renewing() && start.elapsed()>Duration::from_secs(18){return Err(CONNECT)}
                if active && let Some(sound)=chimes.tick(Instant::now(),current.board.arrivals){sounds.play(sound)}
                keep_devices(&mut devices,&current,active,sounds.active(),out).await;
                // The microphone and its chain run from the join on, and in
                // push to talk between presses, where the key holds the gate.
                // What they hear before anybody can be sent it goes nowhere.
                // Settings that came while the call was busy may have muted
                // it: they are taken up first, and it waits until then. It is
                // read only as far as it was before they were looked for, so
                // nothing it hears after a mute goes out, however late the
                // call gets to either.
                let now=Instant::now();
                let microphone=devices.microphone().filter(|_|!current.muted);
                let recorded=microphone.as_ref().map_or(0,|frames|frames.available());
                let changed=settings.has_changed().unwrap_or(true);
                match microphone{
                    _ if changed=>{}
                    Some(frames)=>if peer.say(&current,&talk,(frames,recorded),session_up,now)?{active_voices.insert(String::new(),now);},
                    None=>peer.mixer.unfed(),
                }
                // The others expect a sound from a microphone that opened, and
                // none from one that did not. As with an unmute, the first
                // packet goes before the word of it.
                if !changed{
                    let was_muted=std::mem::replace(&mut muted,current.muted || devices.speechless());
                    if was_muted!=muted{
                        if session_up && !muted{peer.keep(now)?;}
                        link.state(muted,published,peer.watching.as_ref()).await?;
                    }
                }
                if active{
                    if session_up && !muted && !changed{peer.keep(now)?;}
                    if voice_tick.elapsed()>=Duration::from_millis(100){
                        voice_tick=Instant::now();
                        active_voices.retain(|id,t| (if id.is_empty(){talk.transmits(&current,now)}else{!deaf}) && t.elapsed()<Duration::from_millis(320));
                        let mut voices=active_voices.keys().cloned().collect::<Vec<_>>();
                        voices.sort();
                        if last_voices!=voices {
                            last_voices=voices.clone();
                            out.emit(Event::Voice(Update::Speakers(target.generation,voices))).await;
                        }
                    }
                    for (i,kind) in [Source::Camera,Source::Screen].into_iter().enumerate(){
                        let (slot,epoch)=if i==0{(&mut current.capture,current.video_epoch)}else{(&mut current.sharing,current.share_epoch)};
                        let Some(permit)=slot.as_ref() else {continue};
                        if permit.revoked() || captures[i].as_ref().is_some_and(|capture|capture.ended()){
                            // Ended on the system's side, as by a cancelled
                            // portal or a closed shared window: it stops
                            // quietly, and the window learns.
                            permit.stop();
                            *slot=None;
                            captures[i]=None;
                            if published[i].take().is_some(){link.state(muted,published,peer.watching.as_ref()).await?;}
                            out.emit(Event::Voice(Update::VideoEnded(target.generation,epoch,kind))).await;
                            continue
                        }
                        let monitor=if i==0{current.routes.monitor}else{current.share_monitor};
                        let mut failed=std::mem::take(&mut refused[i]) && captures[i].is_some();
                        // The preset follows the menu while the camera or
                        // share goes on.
                        let plan=video::Plan::new(kind,&current.routes,peer.crypto.is_some(),peer.simulcast);
                        match captures[i].as_mut(){
                            Some(capture)=>{
                                capture.retune(plan);
                                if i==0{capture.choose(&current.routes);}
                            }
                            None=>{
                                starts[i]+=1;
                                captures[i]=video::Capture::in_call(kind,permit.clone(),&current.routes,plan,clock).ok();
                            }
                        }
                        let trouble=captures[i].as_mut().map_or(Some(video::ERROR),|capture|capture.failure());
                        // The camera's switch is only remembered, as on the
                        // web. The window's word on it takes the choice away.
                        if i==0 && captures[0].as_ref().is_some_and(|capture|capture.gave_way()) && current.routes.selected[2].is_some(){
                            out.emit(Event::Voice(Update::Device(target.generation,devices::DeviceKind::Camera,devices::Fallback::Switched))).await;
                        }
                        if i==0 && opened!=starts[0] && captures[0].as_ref().is_some_and(|capture|capture.opened()){
                            opened=starts[0];
                            out.emit(Event::Voice(Update::CameraOpen(target.generation,epoch))).await;
                        }
                        if i==0 && let Some(became)=captures[0].as_ref().and_then(|capture|capture.changed()){
                            out.emit(Event::Voice(Update::CameraChanged(target.generation,epoch,became))).await;
                        }
                        // Whoever takes them starts from a whole picture.
                        let took=std::mem::replace(&mut taken[i],peer.carries(kind));
                        if taken[i] && !took && let Some(capture)=captures[i].as_mut(){capture.request_keyframe(None);}
                        match captures[i].as_mut(){
                            Some(capture) if trouble.is_none()=>{
                                let mut sent=false;
                                if i==0{
                                    shown.follow(peer.uplink.sends_main());
                                    if let Some(layer)=shown.key_wanted(){capture.request_keyframe(Some(layer));}
                                }
                                for packet in capture.packets(){
                                    if permit.revoked(){break}
                                    if i==0{shown.packet(&packet)}
                                    // Here the pictures go nowhere either.
                                    if !session_up{continue}
                                    let captured=clock+Duration::from_micros(packet.at_us);
                                    match peer.video(kind,packet,captured){
                                        Ok(went)=>sent|=went,
                                        Err(_)=>{failed=true;break}
                                    }
                                }
                                if sent && !failed && published[i].is_none(){published[i]=Some(starts[i]);link.state(muted,published,peer.watching.as_ref()).await?;}
                            }
                            _=>failed=true,
                        }
                        if !failed && i==1 && published[i].is_some() && let Some(screen)=captures[i].as_mut(){
                            match screen.sound(peer.crypto.is_some(),peer.mixer.planned_loss()){
                                Ok(Some(packet)) if !permit.revoked() && session_up=>peer.send(media_ms,Instant::now(),packet,true)?,
                                Err(_)=>failed=true,
                                _=>{}
                            }
                        }
                        // Every picture goes: the outbox keeps only the
                        // newest preview for the window.
                        let shares=i==0 && shown.shares();
                        if (monitor || shares) && !failed && let Some(capture)=captures[i].as_mut() && let Some(picture)=capture.preview(){
                            if shares{shown.picture(&picture)}
                            if !monitor{continue}
                            let update=if i==0{Update::Preview(target.generation,epoch,picture)}else{Update::SharePreview(target.generation,epoch,picture)};
                            out.emit(Event::Voice(update)).await;
                        }
                        if failed{
                            permit.stop();
                            *slot=None;
                            captures[i]=None;
                            published[i]=None;
                            link.state(muted,published,peer.watching.as_ref()).await?;
                            let why=trouble.filter(|why|i==0 && !why.is_empty()).unwrap_or(video::ERROR);
                            out.emit(Event::Voice(Update::VideoError(target.generation,epoch,kind,why))).await;
                        }
                    }
                    // The uplink's estimate shared out among the layers
                    // sent, each capture known by its permit.
                    let plans=[Source::Camera,Source::Screen].map(|kind|video::Plan::new(kind,&current.routes,peer.crypto.is_some(),peer.simulcast));
                    let permits=[&current.capture,&current.sharing];
                    let sending=[0,1].map(|i|{
                        outgoing(&captures,i).filter(|_|heard)?;
                        let permit=permits[i].as_ref()?;
                        Some(video::allocator::Sending{id:Arc::as_ptr(permit) as usize,plan:&plans[i],sound:permit.system})
                    });
                    for change in peer.share_uplink(now,sending){
                        if let Some(capture)=captures[usize::from(change.source==Source::Screen)].as_mut(){capture.limit(change.layer,change.limit)}
                    }
                    // After the streams were given what they send with.
                    if !link.away() && let Some(offer)=peer.offer(runs(&current,&captures,starts)){
                        link.signal("offer",offer).await?;
                    }
                    // A decoder that stalls says nothing, so it is looked at
                    // here too.
                    hand_over(&mut decoders,target.generation,out).await;
                    media_ms+=20;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_media::core::{Core, CoreConfig};

    // A call with layers that follows into encryption renews into one
    // layer, and a picture its capture still encoded in two goes nowhere.
    #[test]
    fn following_into_encryption_drops_the_layers() {
        let local = "192.0.2.9:45000".parse().unwrap();
        let now = Instant::now();
        let layered = |offer: &Value| offer["sdp"].as_str().unwrap().contains("a=simulcast");
        let (mut peer, offer) = Peer::new(local, now, true).unwrap();
        assert!(layered(&offer));
        let none = Runs::default();
        assert!(layered(&peer.renew(local, now, none).unwrap()));
        peer.simulcast = false;
        assert!(!layered(&peer.renew(local, now, none).unwrap()));
        let picture = video::Encoded {
            layer: video::Layer::Thumb,
            codec: Codec::Vp8,
            data: vec![0; 10],
            keyframe: true,
            at_us: 0,
            simulcast: true,
        };
        assert_eq!(peer.video(Source::Camera, picture, now), Ok(false));
    }
    // A new media session, after a lost one or on a seat taken again from
    // another network, goes on under the same keys, and no counter starts
    // over: a frame sealed twice under one would open the key.
    #[test]
    fn no_frame_key_counts_from_the_start_again_on_a_new_session() {
        let now = Instant::now();
        let at = |n| format!("192.0.2.{n}:45000").parse().unwrap();
        let (mut peer, _) = Peer::new(at(9), now, false).unwrap();
        peer.encrypt(sframe::fixture("me", "peer")).unwrap();
        let mut seen = HashMap::<u64, u64>::new();
        for session in 0..4 {
            for _ in 0..3 {
                for track in 0..4 {
                    let crypto = peer.crypto.as_mut().unwrap();
                    let (key, counter) = crypto.next(track);
                    let last = seen.insert(key, counter);
                    assert!(last.is_none_or(|last| counter == last + 1));
                    crypto.seal(track, Codec::Opus, vec![0; 20]).unwrap();
                }
            }
            peer.renew(at(10 + session), now, Runs::default()).unwrap();
        }
        // One key for each track, all along.
        assert!(seen.len() == 4 && seen.values().all(|last| *last == 11));
    }
    #[test]
    fn layered_subscriptions_are_the_webs() {
        let local = "192.0.2.9:45000".parse().unwrap();
        let (mut peer, _) = Peer::new(local, Instant::now(), true).unwrap();
        let track = |mid: &str, user: &str, source: Source| Track {
            mid: mid.into(),
            user: user.into(),
            stream: source.name().into(),
            source,
        };
        peer.entries = [
            ("a1", "u1", "voice", "audio"),
            ("c1", "u1", "camera", "video"),
            ("a2", "u2", "voice", "audio"),
            ("c2", "u2", "camera", "video"),
            ("s2", "u2", "screen", "video"),
            ("sa2", "u2", "screen", "audio"),
        ]
        .map(|(mid, user, stream, kind)| {
            json!({"mid":mid,"userId":user,"streamId":stream,"kind":kind})
        })
        .to_vec();
        peer.tracks = [
            ("a1", "u1", "voice"),
            ("a2", "u2", "voice"),
            ("sa2", "u2", "screen"),
        ]
        .map(|(mid, user, stream)| (mid.into(), (user.into(), stream.into())))
        .into();
        let (c1, c2) = (
            track("c1", "u1", Source::Camera),
            track("c2", "u2", Source::Camera),
        );
        let s2 = track("s2", "u2", Source::Screen);
        peer.watching = Some(s2.clone());
        peer.focus = Some(c2.clone());
        peer.wanted = vec![s2, c1, c2];
        // What encodeMediaSubscriptions (protocol.ts) makes of the web's
        // list: voices, the watched screen, its sound, the focused camera,
        // then the small one, which alone is a thumbnail.
        assert_eq!(
            peer.subscriptions().to_string(),
            r#"{"mids":["a1","a2","s2","sa2","c2","c1"],"thumbnailMids":["c1"]}"#
        );
        // Two tiles are both large: no thumbnails, and the field is left out.
        peer.large = true;
        assert_eq!(
            peer.subscriptions().to_string(),
            r#"{"mids":["a1","a2","s2","sa2","c1","c2"]}"#
        );
        // A call without layers asks as it always has.
        peer.simulcast = false;
        peer.large = false;
        assert_eq!(
            peer.subscriptions().to_string(),
            r#"{"mids":["a1","a2","sa2","s2","c1","c2"],"thumbnailMids":["c1"]}"#
        );
    }

    // No OS sockets or device handles. Relay SDP and datagrams in memory through
    // the same SFU core used by the server, advancing a deterministic clock.
    #[test]
    fn two_desktop_peers_exchange_opus_over_sfu() {
        exchange(None, false, Says::Frames);
        exchange(None, true, Says::Frames);
    }
    // An open microphone that lets nothing through still arrives, sealed in
    // an encrypted call like the voice.
    #[test]
    fn a_quiet_seat_arrives_over_sfu() {
        exchange(None, false, Says::Nothing);
        exchange(None, true, Says::Nothing);
    }
    // Deafening is about what you hear: the others hear you all the same.
    #[test]
    fn a_deafened_seats_voice_arrives_over_sfu() {
        exchange(None, false, Says::Deafened);
        exchange(None, true, Says::Deafened);
    }
    // A turn that is late writes several frames, and none of them waits in the
    // connection for the turns after it.
    #[test]
    fn all_the_voice_a_turn_writes_goes_out_in_it() {
        let [here, server] = ["192.0.2.2:45000", "192.0.2.1:49000"].map(|a| a.parse().unwrap());
        let config = CoreConfig {
            candidates: vec![server],
            receive_label: None,
        };
        let mut core = Core::new(config, "test".into());
        let (mut peer, offer) = Peer::new(here, Instant::now(), false).unwrap();
        let id = "00000000-0000-4000-8000-000000000001";
        let id = core.create_session(Instant::now(), id, id).unwrap();
        let id = id.session_id;
        core.offer(Instant::now(), &id, offer["sdp"].as_str().unwrap())
            .unwrap();
        let (mut seq, mut up) = (0, false);
        let began = Instant::now();
        while !up {
            assert!(began.elapsed() < Duration::from_secs(20), "no connection");
            for event in core.events(Some("test"), seq).events {
                seq = event.seq;
                let v = serde_json::to_value(&*event).unwrap();
                let (kind, payload) = (v["kind"].as_str().unwrap(), v["payload"].clone());
                peer.signal(&Directory::default(), kind, payload).unwrap();
            }
            core.handle_timeout(Instant::now());
            for t in core.take_outgoing() {
                let r = Receive::new(Protocol::Udp, server, here, &t.contents).unwrap();
                let input = Input::Receive(Instant::now(), r);
                peer.rtc.handle_input(input).unwrap();
            }
            let mut looks = LOOKS;
            loop {
                match peer.output(&mut looks).unwrap() {
                    RtcOutput::Timeout(_) => break,
                    RtcOutput::Transmit(t) => {
                        core.handle_datagram(Instant::now(), here, &t.contents)
                    }
                    RtcOutput::Event(event) => up |= matches!(event, RtcEvent::Connected),
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        for n in 0..5 {
            let packet = vec![0xf8, 0xff, 0xfe];
            peer.send(n * 20, Instant::now(), packet, false).unwrap();
        }
        let (mut sent, mut looks) = (0, LOOKS);
        loop {
            match peer.output(&mut looks).unwrap() {
                RtcOutput::Timeout(_) => break,
                // RTP, without the RTCP that shares its first bits.
                RtcOutput::Transmit(t) => {
                    let of = t.contents[1] & 0x7f;
                    sent += usize::from(t.contents[0] >> 6 == 2 && !(64..96).contains(&of));
                }
                _ => {}
            }
        }
        assert_eq!(sent, 5);
        assert!(looks > 0);
    }
    /// What the seats of an exchange send.
    #[derive(Clone, Copy, PartialEq)]
    enum Says {
        Frames,
        /// Their microphones are open and give nothing.
        Nothing,
        /// A tone, deafened and with the talk key held.
        Deafened,
    }
    /// A deafened seat with its microphone open.
    fn deafened() -> Target {
        let room = Channel {
            id: "room".into(),
            name: "room".into(),
        };
        let (mut ui, rx) = fresh_controller(vec![room], HashMap::new());
        ui.toggle_talk_mode();
        ui.select(Some(0));
        ui.update(Update::Connected(1));
        ui.talk(true);
        ui.deafen();
        let target = rx.borrow().clone().unwrap();
        assert!(target.deaf && !target.muted);
        target
    }
    #[test]
    #[ignore = "optional system FFmpeg; synthetic frames only"]
    fn synthetic_video_over_sfu() {
        // Screens go as VP9 unless the call is encrypted, as on the web.
        for kind in [Source::Camera, Source::Screen] {
            for encrypted in [false, true] {
                let codec = video::profile::codec(kind, encrypted);
                exchange(
                    Some((kind, codec, video::keyframe(codec))),
                    encrypted,
                    Says::Frames,
                );
            }
        }
    }
    fn exchange(video: Option<(Source, Codec, Vec<u8>)>, encrypted: bool, says: Says) {
        let end = if encrypted { 4 } else { 5 };
        let mut received = std::collections::HashSet::new();
        let mut sounds = std::collections::HashSet::new();
        let with_sound = matches!(video, Some((Source::Screen, ..)));
        let server = "192.0.2.1:49000".parse().unwrap();
        let mut core = Core::new(
            CoreConfig {
                candidates: vec![server],
                receive_label: None,
            },
            "test".into(),
        );
        let start = Instant::now();
        let mut peers = Vec::new();
        for n in 2..end {
            let client = format!("192.0.2.{n}:45000").parse().unwrap();
            let id = core
                .create_session(
                    start,
                    "00000000-0000-4000-8000-000000000001",
                    &format!("00000000-0000-4000-8000-00000000000{n}"),
                )
                .unwrap()
                .session_id;
            let (mut peer, offer) = Peer::new(client, start, false).unwrap();
            peer.mixer = match says {
                Says::Deafened => audio::talking(true),
                _ => audio::Mixer::ungated(),
            };
            let user = |n| format!("00000000-0000-4000-8000-{n:012x}");
            if encrypted {
                peer.encrypt(sframe::fixture(&user(n), &user(5 - n)))
                    .unwrap();
            }
            core.offer(start, &id, offer["sdp"].as_str().unwrap())
                .unwrap();
            peers.push((client, id, peer, false));
        }
        let mut directory = Directory::default();
        directory.receive(&json!({"name":"VoiceParticipantChanged","data":{"channelId":"room","sequence":1,"participants":(2..end).map(|n|json!({"userId":format!("00000000-0000-4000-8000-{n:012x}"),"displayName":"Test","muted":false})).collect::<Vec<_>>()}})).unwrap();
        for n in 2..end {
            directory.receive(&json!({"name":"VoiceSignal","data":{"fromUserId":format!("00000000-0000-4000-8000-{n:012x}"),"kind":"state","protocolVersion":1,"payload":json!({"cameraStreamId":"camera-1","screenStreamId":"screen-1"}).to_string()}})).unwrap();
        }
        let seat = deafened();
        let mut mics: Vec<_> = peers.iter().map(|_| audio::ring(48_000)).collect();
        let mut seq = 0;
        for ms in 0..4000 {
            let now = start + Duration::from_millis(ms);
            for e in core.events(Some("test"), seq).events {
                seq = e.seq;
                let v = serde_json::to_value(&*e).unwrap();
                let (_, id, peer, _) = peers.iter_mut().find(|p| p.1 == v["sessionId"]).unwrap();
                for (kind, mut data) in peer
                    .signal(
                        &directory,
                        v["kind"].as_str().unwrap(),
                        v["payload"].clone(),
                    )
                    .unwrap()
                {
                    if kind == "subscriptions"
                        && let Some((source, ..)) = &video
                    {
                        peer.watching = peer.sources.iter().find(|t| t.source == *source).cloned();
                        peer.wanted = peer
                            .sources
                            .iter()
                            .filter(|t| {
                                t.source == Source::Camera || Some(*t) == peer.watching.as_ref()
                            })
                            .cloned()
                            .collect();
                        peer.listen = with_sound;
                        peer.refresh(&directory);
                        data = peer.subscriptions();
                    }
                    match kind {
                        "subscriptions" => core
                            .set_camera_subscriptions(
                                now,
                                id,
                                &serde_json::from_value::<Vec<String>>(data["mids"].clone())
                                    .unwrap(),
                                &serde_json::from_value::<Vec<String>>(
                                    data["thumbnailMids"].clone(),
                                )
                                .unwrap_or_default(),
                            )
                            .unwrap(),
                        "answer" => core
                            .answer(
                                now,
                                id,
                                data["sdp"].as_str().unwrap(),
                                data["negotiationId"].as_u64().unwrap(),
                            )
                            .unwrap(),
                        _ => panic!(),
                    }
                }
            }
            if core.poll_timeout().is_some_and(|t| t <= now) {
                core.handle_timeout(now);
            }
            for ((addr, id, peer, got), (mic, frames)) in peers.iter_mut().zip(&mut mics) {
                if ms % 20 == 0 && peer.rtc.is_connected() {
                    if let Some((source, ..)) = &video {
                        let screen = (*source == Source::Screen).then_some(1);
                        if let Some(offer) = peer.offer([Some(1), screen, screen]) {
                            core.offer(now, id, offer["sdp"].as_str().unwrap()).unwrap()
                        }
                    }
                    if says == Says::Nothing {
                        peer.keep(now).unwrap();
                    } else if says == Says::Deafened {
                        let at = ms as usize * 48;
                        let tone: Vec<f32> = (at..at + audio::N)
                            .map(|j| (j as f32 * 0.05).sin() * 0.5)
                            .collect();
                        mic.write(&tone);
                        let talk = talk::Talk::default();
                        peer.say(&seat, &talk, (frames, usize::MAX), true, now)
                            .unwrap();
                    } else {
                        let packet = peer
                            .mixer
                            .encode_frame(&mut [0.; audio::N], None, now)
                            .unwrap();
                        if with_sound {
                            peer.send(ms, now, packet.clone(), true).unwrap();
                        }
                        peer.send(ms, now, packet, false).unwrap();
                    }
                    let heard = peer.mixer.mix_once(now);
                    *got = match says {
                        Says::Deafened => heard.iter().any(|x| x.abs() > 0.02),
                        _ => peer.mixer.voices_played() > 0,
                    };
                    if let Some((source, codec, frame)) = &video
                        && ms % 100 == 0
                    {
                        let packet = || video::Encoded::main(*codec, frame.clone(), ms);
                        peer.video(*source, packet(), now).unwrap();
                        if with_sound {
                            peer.video(Source::Camera, packet(), now).unwrap();
                        }
                    }
                }
                loop {
                    match peer.rtc.poll_output().unwrap() {
                        RtcOutput::Timeout(t) if peer.due(t) <= now => peer.look(now).unwrap(),
                        RtcOutput::Timeout(_) => break,
                        RtcOutput::Transmit(t) => core.handle_datagram(now, *addr, &t.contents),
                        RtcOutput::Event(RtcEvent::MediaData(data)) => {
                            let codec = data.params.spec().codec;
                            let user = if codec != Codec::Opus {
                                &peer
                                    .wanted
                                    .iter()
                                    .find(|t| t.mid == *data.mid)
                                    .unwrap()
                                    .user
                            } else {
                                &peer.tracks[&*data.mid].0
                            };
                            let plain = if let Some(session) = &mut peer.crypto {
                                let opened =
                                    session.open(&data.mid, user, codec, &data.data).unwrap();
                                assert_ne!(&data.data[..], &opened[..]);
                                assert!(session.open(&data.mid, user, codec, &data.data).is_none());
                                opened
                            } else {
                                data.data.to_vec()
                            };
                            if codec != Codec::Opus {
                                let (_, sent, frame) = video.as_ref().unwrap();
                                assert_eq!(codec, *sent);
                                assert!(peer.wanted.iter().any(|t| t.mid == *data.mid));
                                assert_eq!(&plain[..], &frame[..]);
                                received.insert((*addr, data.mid));
                                continue;
                            }
                            assert!(peer.tracks.contains_key(&*data.mid));
                            let screen = peer.tracks[&*data.mid].1 == "screen-1";
                            peer.mixer.push(
                                &data.mid,
                                arrived(&data, plain),
                                Default::default(),
                                screen,
                            );
                            if screen {
                                assert!(with_sound);
                                sounds.insert(*addr);
                            }
                        }
                        _ => {}
                    }
                }
            }
            for t in core.take_outgoing() {
                let (addr, _, peer, _) = peers.iter_mut().find(|p| p.0 == t.destination).unwrap();
                let r = Receive::new(Protocol::Udp, server, *addr, &t.contents).unwrap();
                peer.rtc.handle_input(Input::Receive(now, r)).unwrap();
            }
            if peers.iter().all(|p| p.3)
                && (video.is_none()
                    || received.len() == peers.len() * (peers.len() - 1 + usize::from(with_sound)))
                && (!with_sound || sounds.len() == peers.len())
            {
                return;
            }
        }
        panic!("incomplete exchange, video peers {received:?}");
    }
    // A session the media server lost is replaced by a new one: the voices
    // come back both ways, in a call with layers too, and the keys go on,
    // their counters with them.
    #[test]
    fn a_lost_session_is_replaced_and_the_voices_come_back() {
        for (encrypted, simulcast) in [(false, false), (true, false), (false, true)] {
            replaced(encrypted, simulcast)
        }
    }
    fn replaced(encrypted: bool, simulcast: bool) {
        let server = "192.0.2.1:49000".parse().unwrap();
        let mut core = Core::new(
            CoreConfig {
                candidates: vec![server],
                receive_label: None,
            },
            "test".into(),
        );
        let user = |n: u32| format!("00000000-0000-4000-8000-{n:012x}");
        let room = "00000000-0000-4000-8000-000000000001";
        let start = Instant::now();
        let mut peers = Vec::new();
        for n in 2..4 {
            let client: SocketAddr = format!("192.0.2.{n}:45000").parse().unwrap();
            let id = core
                .create_session(start, room, &user(n))
                .unwrap()
                .session_id;
            let (mut peer, offer) = Peer::new(client, start, simulcast).unwrap();
            peer.mixer = audio::Mixer::ungated();
            if encrypted {
                peer.encrypt(sframe::fixture(&user(n), &user(5 - n)))
                    .unwrap();
            }
            core.offer(start, &id, offer["sdp"].as_str().unwrap())
                .unwrap();
            peers.push((client, id, peer));
        }
        let mut directory = Directory::default();
        directory.receive(&json!({"name":"VoiceParticipantChanged","data":{"channelId":"room","sequence":1,"participants":(2..4).map(|n|json!({"userId":user(n),"displayName":"Test","muted":false})).collect::<Vec<_>>()}})).unwrap();
        let lost = 2_000;
        // Frames heard since the replacement, and each mixer's count at the
        // last look: a voice that starts afresh counts from naught again.
        let (mut heard, mut last) = ([0; 2], [0; 2]);
        let mut seq = 0;
        for ms in 0..6_000u64 {
            let now = start + Duration::from_millis(ms);
            if ms == lost {
                for (.., peer) in &peers {
                    let played = peer.mixer.voices_played();
                    assert!(
                        played > 20,
                        "{encrypted} {simulcast}: the call is under way"
                    );
                }
                // The first one's session goes, and it asks for another.
                let (addr, id, peer) = &mut peers[0];
                core.delete_session(now, id);
                let offer = peer.renew(*addr, now, Runs::default()).unwrap();
                *id = core.create_session(now, room, &user(2)).unwrap().session_id;
                core.offer(now, id, offer["sdp"].as_str().unwrap()).unwrap();
                for (i, (.., peer)) in peers.iter().enumerate() {
                    last[i] = peer.mixer.voices_played();
                }
            }
            for e in core.events(Some("test"), seq).events {
                seq = e.seq;
                let v = serde_json::to_value(&*e).unwrap();
                // The lost session's own words reach no one.
                let Some((_, id, peer)) = peers.iter_mut().find(|p| p.1 == v["sessionId"]) else {
                    continue;
                };
                let kind = v["kind"].as_str().unwrap();
                for (kind, data) in peer.signal(&directory, kind, v["payload"].clone()).unwrap() {
                    match kind {
                        "subscriptions" => core
                            .set_camera_subscriptions(
                                now,
                                id,
                                &serde_json::from_value::<Vec<String>>(data["mids"].clone())
                                    .unwrap(),
                                &[],
                            )
                            .unwrap(),
                        "answer" => core
                            .answer(
                                now,
                                id,
                                data["sdp"].as_str().unwrap(),
                                data["negotiationId"].as_u64().unwrap(),
                            )
                            .unwrap(),
                        _ => panic!(),
                    }
                }
            }
            if core.poll_timeout().is_some_and(|t| t <= now) {
                core.handle_timeout(now);
            }
            for (addr, _, peer) in &mut peers {
                if ms % 20 == 0 && peer.rtc.is_connected() {
                    let packet = peer
                        .mixer
                        .encode_frame(&mut [0.; audio::N], None, now)
                        .unwrap();
                    peer.send(ms, now, packet, false).unwrap();
                    peer.mixer.mix_once(now);
                }
                loop {
                    match peer.rtc.poll_output().unwrap() {
                        RtcOutput::Timeout(t) if peer.due(t) <= now => peer.look(now).unwrap(),
                        RtcOutput::Timeout(_) => break,
                        RtcOutput::Transmit(t) => core.handle_datagram(now, *addr, &t.contents),
                        RtcOutput::Event(RtcEvent::MediaData(data))
                            if data.params.spec().codec == Codec::Opus =>
                        {
                            let Some((user, _)) = peer.tracks.get(&*data.mid).cloned() else {
                                continue;
                            };
                            let plain = match &mut peer.crypto {
                                Some(session) => {
                                    session.open(&data.mid, &user, Codec::Opus, &data.data)
                                }
                                None => Some(data.data.to_vec()),
                            };
                            let plain = plain.expect("every frame opens");
                            peer.mixer.push(
                                &data.mid,
                                arrived(&data, plain),
                                Default::default(),
                                false,
                            );
                        }
                        _ => {}
                    }
                }
            }
            for t in core.take_outgoing() {
                let Some((addr, _, peer)) = peers.iter_mut().find(|p| p.0 == t.destination) else {
                    continue;
                };
                let r = Receive::new(Protocol::Udp, server, *addr, &t.contents).unwrap();
                let input = Input::Receive(now, r);
                if peer.rtc.accepts(&input) {
                    peer.rtc.handle_input(input).unwrap();
                }
            }
            if ms > lost {
                for (i, (.., peer)) in peers.iter().enumerate() {
                    let played = peer.mixer.voices_played();
                    heard[i] += played.checked_sub(last[i]).unwrap_or(played);
                    last[i] = played;
                }
            }
        }
        // Both hear each other again for most of the four seconds after.
        for (i, (.., peer)) in peers.iter().enumerate() {
            let after = heard[i];
            assert!(
                after > 150,
                "{encrypted} {simulcast} {i}: {after} after the replacement"
            );
            assert_eq!(peer.crypto.is_some(), encrypted);
        }
    }
    // A 300 ms stall is ridden out, whether the network held the packets
    // back or the listener's own loop stood still: the voice comes back at
    // once, and within a second plays no later than its target allows,
    // instead of keeping the stall as delay for the rest of the call.
    #[test]
    fn a_call_rides_out_a_stall_with_bounded_delay() {
        for loop_stalled in [false, true] {
            ride_out(loop_stalled)
        }
    }
    fn ride_out(loop_stalled: bool) {
        let name = if loop_stalled { "loop" } else { "network" };
        let server = "192.0.2.1:49000".parse().unwrap();
        let mut core = Core::new(
            CoreConfig {
                candidates: vec![server],
                receive_label: None,
            },
            "test".into(),
        );
        let user = |n: u32| format!("00000000-0000-4000-8000-{n:012x}");
        let start = Instant::now();
        let mut peers = Vec::new();
        for n in 2..4 {
            let client: SocketAddr = format!("192.0.2.{n}:45000").parse().unwrap();
            let id = core
                .create_session(start, "00000000-0000-4000-8000-000000000001", &user(n))
                .unwrap()
                .session_id;
            let (peer, offer) = Peer::new(client, start, false).unwrap();
            core.offer(start, &id, offer["sdp"].as_str().unwrap())
                .unwrap();
            peers.push((client, id, peer));
        }
        let (talker, listener) = (peers[0].0, peers[1].0);
        let mut directory = Directory::default();
        directory.receive(&json!({"name":"VoiceParticipantChanged","data":{"channelId":"room","sequence":1,"participants":(2..4).map(|n|json!({"userId":user(n),"displayName":"Test","muted":false})).collect::<Vec<_>>()}})).unwrap();
        let mut encoder =
            opus::Encoder::new(48000, opus::Channels::Mono, opus::Application::Voip).unwrap();
        let (stall, end) = (3_000, 3_300);
        let stalled = |ms: u64| (stall..end).contains(&ms);
        let mut held = vec![];
        let mut seq = 0;
        let mut played_before = 0;
        let mut checked = 0;
        for ms in 0..6_000u64 {
            let now = start + Duration::from_millis(ms);
            for e in core.events(Some("test"), seq).events {
                seq = e.seq;
                let v = serde_json::to_value(&*e).unwrap();
                let (_, id, peer) = peers.iter_mut().find(|p| p.1 == v["sessionId"]).unwrap();
                for (kind, data) in peer
                    .signal(
                        &directory,
                        v["kind"].as_str().unwrap(),
                        v["payload"].clone(),
                    )
                    .unwrap()
                {
                    match kind {
                        "subscriptions" => core
                            .set_camera_subscriptions(
                                now,
                                id,
                                &serde_json::from_value::<Vec<String>>(data["mids"].clone())
                                    .unwrap(),
                                &[],
                            )
                            .unwrap(),
                        "answer" => core
                            .answer(
                                now,
                                id,
                                data["sdp"].as_str().unwrap(),
                                data["negotiationId"].as_u64().unwrap(),
                            )
                            .unwrap(),
                        _ => panic!(),
                    }
                }
            }
            if core.poll_timeout().is_some_and(|t| t <= now) {
                core.handle_timeout(now);
            }
            for (addr, _, peer) in &mut peers {
                let standing = *addr == listener && loop_stalled && stalled(ms);
                if standing {
                    continue;
                }
                if ms % 20 == 0 && *addr == talker && peer.rtc.is_connected() {
                    let tone: Vec<f32> = (0..audio::N)
                        .map(|j| ((ms as usize * 48 + j) as f32 * 0.05).sin() * 0.3)
                        .collect();
                    let packet = encoder.encode_vec_float(&tone, 1275).unwrap();
                    peer.send(ms, now, packet, false).unwrap();
                }
                // The listener's device takes 20 ms at a time.
                if ms % 20 == 10 && *addr == listener {
                    peer.mixer.mix_once(now);
                }
                loop {
                    match peer.rtc.poll_output().unwrap() {
                        RtcOutput::Timeout(t) if peer.due(t) <= now => peer.look(now).unwrap(),
                        RtcOutput::Timeout(_) => break,
                        RtcOutput::Transmit(t) => core.handle_datagram(now, *addr, &t.contents),
                        RtcOutput::Event(RtcEvent::MediaData(data))
                            if data.params.spec().codec == Codec::Opus =>
                        {
                            let payload = data.data.to_vec();
                            peer.mixer.push(
                                &data.mid,
                                arrived(&data, payload),
                                Default::default(),
                                false,
                            );
                        }
                        _ => {}
                    }
                }
            }
            for t in core.take_outgoing() {
                // What the listener is sent during the stall waits, and
                // comes all at once at its end.
                if t.destination == listener && stalled(ms) {
                    held.push(t.contents.to_vec());
                    continue;
                }
                let (addr, _, peer) = peers.iter_mut().find(|p| p.0 == t.destination).unwrap();
                let r = Receive::new(Protocol::Udp, server, *addr, &t.contents).unwrap();
                peer.rtc.handle_input(Input::Receive(now, r)).unwrap();
            }
            if ms == end {
                let peer = &mut peers[1].2;
                for contents in held.drain(..) {
                    let r = Receive::new(Protocol::Udp, server, listener, &contents).unwrap();
                    peer.rtc.handle_input(Input::Receive(now, r)).unwrap();
                }
            }
            let peer = &peers[1].2;
            let Some(mid) = peer.tracks.keys().next() else {
                continue;
            };
            if ms == stall {
                played_before = peer.mixer.voices_played();
                assert!(played_before > 50, "{name}: the call is under way");
            }
            if ms % 20 == 10 && ms > end + 20 && ms < 5_900 {
                let (delay, target) = peer.mixer.delay(mid).unwrap();
                assert!(delay <= target + 120., "{name} {ms}: {delay} over {target}");
                if ms > end + 1_000 {
                    assert!(delay <= target + 40., "{name} {ms}: {delay} over {target}");
                    checked += 1;
                }
            }
        }
        let peer = &peers[1].2;
        // It played on after the stall: near every 20 ms of the 2.7 s left.
        assert!(
            peer.mixer.voices_played() > played_before + 120,
            "{name}: {} then {}",
            played_before,
            peer.mixer.voices_played()
        );
        // Every 20 ms from a second after the stall to the end.
        assert_eq!(checked, 80, "{name}");
    }

    /// One sender in two layers and two receivers through the media
    /// server's core: one with the camera on a large tile, one on a small
    /// one. Each gets its layer, and while the sender's uplink estimate
    /// keeps main paused the large one falls back to the thumb, and returns
    /// to main once it comes back. The estimate is given, not measured.
    #[test]
    fn layers_over_sfu() {
        use video::{Layer, Plan, profile::thumb};
        let server = "192.0.2.1:49000".parse().unwrap();
        let mut core = Core::new(
            CoreConfig {
                candidates: vec![server],
                receive_label: None,
            },
            "test".into(),
        );
        let start = Instant::now();
        let user = |n: u64| format!("00000000-0000-4000-8000-{n:012x}");
        let room = "00000000-0000-4000-8000-000000000001";
        // 2 sends; 3 has its camera large, 4 small.
        let mut peers = Vec::new();
        for n in 2..5 {
            let client: SocketAddr = format!("192.0.2.{n}:45000").parse().unwrap();
            let id = core
                .create_session(start, room, &user(n))
                .unwrap()
                .session_id;
            let (mut peer, offer) = Peer::new(client, start, true).unwrap();
            peer.mixer = audio::Mixer::ungated();
            peer.large = n == 3;
            core.offer(start, &id, offer["sdp"].as_str().unwrap())
                .unwrap();
            peers.push((client, id, peer));
        }
        let mut directory = Directory::default();
        directory.receive(&json!({"name":"VoiceParticipantChanged","data":{"channelId":"room","sequence":1,"participants":(2..5).map(|n|json!({"userId":user(n),"displayName":"Test","muted":false})).collect::<Vec<_>>()}})).unwrap();
        directory.receive(&json!({"name":"VoiceSignal","data":{"fromUserId":user(2),"kind":"state","protocolVersion":1,"payload":json!({"cameraStreamId":"camera-1"}).to_string()}})).unwrap();
        let plan = Plan {
            main: video::profile::preset(Source::Camera, 0),
            thumb: Some(thumb(Source::Camera)),
            codec: Codec::Vp8,
        };
        // A VP8 key frame's header, then the layer's mark to its length.
        let frame = |layer: Layer| {
            let (len, mark) = match layer {
                Layer::Main => (1_100, 0x22),
                Layer::Thumb => (300, 0x11),
            };
            let mut frame = vec![0x10, 0x02, 0x00, 0x9d, 0x01, 0x2a, 0x40, 0x01, 0xb4, 0x00];
            frame.resize(len, mark);
            frame
        };
        let mut seq = 0;
        let mut main_on = true;
        let mut paused = Vec::new();
        // Which layer each receiver got, when.
        let mut got: Vec<(u64, usize, Layer)> = Vec::new();
        for ms in 0..17_000u64 {
            let now = start + Duration::from_millis(ms);
            for e in core.events(Some("test"), seq).events {
                seq = e.seq;
                let v = serde_json::to_value(&*e).unwrap();
                let (_, id, peer) = peers.iter_mut().find(|p| p.1 == v["sessionId"]).unwrap();
                let kind = v["kind"].as_str().unwrap();
                for (kind, mut data) in peer.signal(&directory, kind, v["payload"].clone()).unwrap()
                {
                    match kind {
                        "subscriptions" => {
                            peer.wanted = peer
                                .sources
                                .iter()
                                .filter(|t| t.source == Source::Camera)
                                .cloned()
                                .collect();
                            data = peer.subscriptions();
                            let list = |key: &str| {
                                serde_json::from_value::<Vec<String>>(data[key].clone())
                                    .unwrap_or_default()
                            };
                            core.set_camera_subscriptions(
                                now,
                                id,
                                &list("mids"),
                                &list("thumbnailMids"),
                            )
                            .unwrap()
                        }
                        "answer" => core
                            .answer(
                                now,
                                id,
                                data["sdp"].as_str().unwrap(),
                                data["negotiationId"].as_u64().unwrap(),
                            )
                            .unwrap(),
                        _ => panic!(),
                    }
                }
            }
            if core.poll_timeout().is_some_and(|t| t <= now) {
                core.handle_timeout(now);
            }
            // The sender's uplink: wide, 400 kbps and dropping packets from
            // 4 s, wide from 9 s.
            let (_, id, sender) = &mut peers[0];
            if let Some(offer) = sender.offer([Some(1), None, None]) {
                core.offer(now, id, offer["sdp"].as_str().unwrap()).unwrap()
            }
            let (estimate, loss) = if (4_000..9_000).contains(&ms) {
                (400_000, 0.3)
            } else {
                (5_000_000, 0.)
            };
            sender.uplink.ready(true);
            sender.uplink.estimate(now, estimate, None, loss);
            let camera = video::allocator::Sending {
                id: 1,
                plan: &plan,
                sound: false,
            };
            let sending = [Some(camera), None];
            for Change { layer, limit, .. } in sender.share_uplink(now, sending) {
                if layer == Layer::Main && limit.paused != !main_on {
                    main_on = !limit.paused;
                    paused.push((ms, limit.paused));
                }
            }
            if ms % 50 == 0 && sender.rtc.is_connected() {
                for layer in [Layer::Thumb, Layer::Main] {
                    if layer == Layer::Main && !main_on {
                        continue;
                    }
                    let picture = video::Encoded {
                        layer,
                        codec: Codec::Vp8,
                        data: frame(layer),
                        keyframe: true,
                        at_us: ms * 1_000,
                        simulcast: true,
                    };
                    sender.video(Source::Camera, picture, now).unwrap();
                }
            }
            for (n, (addr, _, peer)) in peers.iter_mut().enumerate() {
                loop {
                    match peer.rtc.poll_output().unwrap() {
                        RtcOutput::Timeout(t) if peer.due(t) <= now => peer.look(now).unwrap(),
                        RtcOutput::Timeout(_) => break,
                        RtcOutput::Transmit(t) => core.handle_datagram(now, *addr, &t.contents),
                        RtcOutput::Event(RtcEvent::MediaData(data))
                            if data.params.spec().codec == Codec::Vp8 =>
                        {
                            assert!(n > 0, "the sender is sent nothing");
                            let layer = match data.data.last() {
                                Some(0x22) => Layer::Main,
                                Some(0x11) => Layer::Thumb,
                                other => panic!("{other:?}"),
                            };
                            got.push((ms, n, layer));
                        }
                        _ => {}
                    }
                }
            }
            for t in core.take_outgoing() {
                let (addr, _, peer) = peers.iter_mut().find(|p| p.0 == t.destination).unwrap();
                let r = Receive::new(Protocol::Udp, server, *addr, &t.contents).unwrap();
                peer.rtc.handle_input(Input::Receive(now, r)).unwrap();
            }
        }
        let layers = |n: usize, from: u64, to: u64| {
            let mut layers: Vec<Layer> = got
                .iter()
                .filter(|(ms, m, _)| *m == n && (from..to).contains(ms))
                .map(|(.., layer)| *layer)
                .collect();
            layers.dedup();
            layers
        };
        // Main went within 300 ms of the narrow uplink and came back four
        // seconds into the wide one.
        assert_eq!(paused.len(), 2, "{paused:?}");
        assert!(
            (4_000..4_500).contains(&paused[0].0) && paused[0].1,
            "{paused:?}"
        );
        assert!(
            (13_000..13_500).contains(&paused[1].0) && !paused[1].1,
            "{paused:?}"
        );
        // Both layers reach the media server, and each receiver gets its own.
        assert_eq!(layers(1, 1_000, 4_000), [Layer::Main]);
        assert_eq!(layers(2, 1_000, 17_000), [Layer::Thumb]);
        // With main paused, the large tile gets the thumb...
        assert_eq!(layers(1, 7_500, 13_000), [Layer::Thumb]);
        // ...and main again once it is back.
        assert_eq!(layers(1, 15_000, 17_000), [Layer::Main]);
    }
}

#[cfg(test)]
mod browser;
#[cfg(test)]
mod handed;
#[cfg(test)]
mod lone;
#[cfg(test)]
mod sealed;
#[cfg(test)]
mod shaped;
