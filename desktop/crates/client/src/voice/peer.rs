use super::*;
use std::net::SocketAddr;
use str0m::{
    Candidate, Event as RtcEvent, IceConnectionState, Input, Output as RtcOutput, Rtc,
    change::{SdpAnswer, SdpOffer, SdpPendingOffer},
    format::Codec,
    media::{Direction, MediaKind, MediaTime, Mid},
    net::{Protocol, Receive},
};
use tokio::{
    net::UdpSocket,
    time::{MissedTickBehavior, interval, sleep_until},
};

struct Peer {
    rtc: Rtc,
    mic: Mid,
    pending: Option<SdpPendingOffer>,
    tracks: HashMap<String, (String, String)>,
    entries: Vec<Value>,
    mixer: audio::Mixer,
}
impl Peer {
    fn new(local: SocketAddr, now: Instant) -> ResultWire<(Self, Value)> {
        let mut rtc = Rtc::builder().enable_opus(true, false).build(now);
        rtc.add_local_candidate(Candidate::host(local, "udp").map_err(|_| CONNECT)?);
        let mut changes = rtc.sdp_api();
        let mic = changes.add_media(
            MediaKind::Audio,
            Direction::SendOnly,
            Some("voice".into()),
            None,
            None,
        );
        let (offer, pending) = changes.apply().ok_or(CONNECT)?;
        Ok((
            Self {
                rtc,
                mic,
                pending: Some(pending),
                tracks: HashMap::new(),
                entries: Vec::new(),
                mixer: audio::Mixer::new()?,
            },
            json!({"type":"offer","sdp":offer.to_sdp_string()}),
        ))
    }
    fn refresh(&mut self, directory: &Directory) -> bool {
        let active = directory.microphones(&self.entries);
        if self.tracks == active {
            return false;
        }
        self.mixer.clear();
        self.tracks = active;
        true
    }
    fn subscriptions(&self) -> Value {
        json!({"mids":self.tracks.keys().collect::<Vec<_>>()})
    }
    fn signal(
        &mut self,
        directory: &Directory,
        kind: &str,
        payload: Value,
    ) -> ResultWire<Vec<(&'static str, Value)>> {
        let mut replies = Vec::new();
        if kind == "answer" {
            let answer = SdpAnswer::from_sdp_string(payload["sdp"].as_str().ok_or(INVALID)?)
                .map_err(|_| INVALID)?;
            self.rtc
                .sdp_api()
                .accept_answer(self.pending.take().ok_or(INVALID)?, answer)
                .map_err(|_| CONNECT)?;
        } else if matches!(kind, "offer" | "tracks") {
            self.entries = payload["tracks"].as_array().ok_or(INVALID)?.clone();
            self.refresh(directory);
            replies.push(("subscriptions", self.subscriptions()));
            if kind == "offer" && self.pending.is_none() {
                let offer = SdpOffer::from_sdp_string(payload["sdp"].as_str().ok_or(INVALID)?)
                    .map_err(|_| INVALID)?;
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
    fn send(&mut self, ms: u64, now: Instant, packet: Vec<u8>) -> ResultWire<()> {
        let writer = self.rtc.writer(self.mic).ok_or(CONNECT)?;
        let pt = writer
            .payload_params()
            .find(|p| p.spec().codec == Codec::Opus)
            .ok_or(CONNECT)?
            .pt();
        writer
            .write(pt, now, MediaTime::from_millis(ms), packet)
            .map_err(|_| LOST)
    }
}

pub(super) async fn run(
    link: &mut Link,
    target: &Target,
    settings: &mut Receiver,
    out: &Output,
) -> ResultWire<()> {
    let ip = link
        .ws
        .get_ref()
        .get_ref()
        .local_addr()
        .map_err(|_| NETWORK)?
        .ip();
    let socket = UdpSocket::bind((ip, 0)).await.map_err(|_| NETWORK)?;
    let local = socket.local_addr().map_err(|_| NETWORK)?;
    let start = Instant::now();
    let (mut peer, offer) = Peer::new(local, start)?;
    link.signal("offer", offer).await?;
    let mut devices = audio::Devices::default();
    let mut tick = interval(Duration::from_millis(20));
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut buf = [0; 4096];
    let mut active = false;
    let mut gain = target.gain.clone();
    let mut muted = true;
    let mut deaf = false;
    let mut last_message = Instant::now();
    let mut media_ms = 0;
    loop {
        let deadline = loop {
            match peer.rtc.poll_output().map_err(|_| LOST)? {
                RtcOutput::Timeout(t) => break t,
                RtcOutput::Transmit(t) => {
                    if t.destination.is_ipv4() == ip.is_ipv4() {
                        let _ = socket.send_to(&t.contents, t.destination).await;
                    }
                }
                RtcOutput::Event(RtcEvent::Connected) => {
                    devices.update(muted, deaf)?;
                    active = true;
                    out.emit(Event::Voice(Update::Connected(target.generation)))
                        .await;
                }
                RtcOutput::Event(RtcEvent::IceConnectionStateChange(
                    IceConnectionState::Disconnected,
                )) => return Err(LOST),
                RtcOutput::Event(RtcEvent::MediaData(data))
                    if (!target.direct || link.directory.ready())
                        && !deaf
                        && data.params.spec().codec == Codec::Opus
                        && peer.tracks.contains_key(&*data.mid) =>
                {
                    let user = &peer.tracks[&*data.mid].0;
                    peer.mixer.decode(
                        &data.mid,
                        &data.data,
                        gain.get(user).copied().unwrap_or(100),
                    );
                }
                _ => {}
            }
        };
        tokio::select! {
            result=settings.changed()=>{
                result.map_err(|_|LOST)?;
                let current=settings.borrow_and_update().clone().ok_or(LOST)?;
                if target.generation!=current.generation{return Ok(())}
                if current.gain!=gain{
                    gain=current.gain;
                    peer.mixer.clear();
                    devices.playback.lock().unwrap().clear();
                }
                let changed=muted!=current.muted;
                muted=current.muted;
                deaf=current.deaf;
                if active {devices.update(muted || (target.direct && !link.directory.ready()),deaf)?;}
                if deaf{peer.mixer.clear()}
                if changed{link.state(muted).await?;}
            }
            packet=socket.recv_from(&mut buf)=>{
                let (n,source)=packet.map_err(|_|LOST)?;
                if let Ok(contents)=buf[..n].try_into(){
                    let input=Input::Receive(Instant::now(),Receive{proto:Protocol::Udp,source,destination:local,contents});
                    if peer.rtc.accepts(&input){peer.rtc.handle_input(input).map_err(|_|LOST)?;}
                }
            }
            frame=link.read()=>{
                let frame=frame?;
                last_message=Instant::now();
                let data=&frame["data"];
                if std::mem::take(&mut link.directory.joined) {
                    link.state(muted).await?;
                }
                if matches!(frame["name"].as_str(),Some("VoiceSignal"|"VoiceParticipantChanged")) && peer.refresh(&link.directory){
                    devices.playback.lock().unwrap().clear();
                    link.signal("subscriptions",peer.subscriptions()).await?;
                }
                if frame["name"]=="MediaSignal" && data["sessionId"]==link.session && data["channelId"]==link.channel && data["protocolVersion"]==1 {
                    let payload=serde_json::from_str(data["payload"].as_str().ok_or(INVALID)?).map_err(|_|INVALID)?;
                    for (kind,reply) in peer.signal(&link.directory,data["kind"].as_str().ok_or(INVALID)?,payload)?{
                        link.signal(kind,reply).await?;
                    }
                }
            }
            _=sleep_until(deadline.into())=>peer.rtc.handle_input(Input::Timeout(Instant::now())).map_err(|_|LOST)?,
            _=tick.tick()=>{
                if last_message.elapsed()>Duration::from_secs(45){return Err(LOST)}
                if !active && start.elapsed()>Duration::from_secs(18){return Err(CONNECT)}
                if target.direct && !link.directory.ready() {
                    if start.elapsed()>Duration::from_secs(60) { return Err(LOST) }
                    continue;
                }
                if active{
                    devices.update(muted,deaf)?;
                    if !deaf {peer.mixer.play(&devices.playback);}
                    if !muted && !deaf && let Some(data)=peer.mixer.encode(&devices.capture){
                        peer.send(media_ms,Instant::now(),data)?;
                    }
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

    // No OS sockets or device handles. Relay SDP and datagrams in memory through
    // the same SFU core used by the server, advancing a deterministic clock.
    #[test]
    fn two_desktop_peers_exchange_opus_over_sfu() {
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
        for n in 2..4 {
            let client = format!("192.0.2.{n}:45000").parse().unwrap();
            let id = core
                .create_session(
                    start,
                    "00000000-0000-4000-8000-000000000001",
                    &format!("00000000-0000-4000-8000-00000000000{n}"),
                )
                .unwrap()
                .session_id;
            let (peer, offer) = Peer::new(client, start).unwrap();
            core.offer(start, &id, offer["sdp"].as_str().unwrap())
                .unwrap();
            peers.push((client, id, peer, false));
        }
        let mut directory = Directory::default();
        directory.receive(&json!({"name":"VoiceParticipantChanged","data":{"channelId":"room","sequence":1,"participants":(2..4).map(|n|json!({"userId":format!("00000000-0000-4000-8000-{n:012x}"),"displayName":"Test","muted":false})).collect::<Vec<_>>()}})).unwrap();
        let mut seq = 0;
        for ms in 0..4000 {
            let now = start + Duration::from_millis(ms);
            for e in core.events(Some("test"), seq).events {
                seq = e.seq;
                let v = serde_json::to_value(&*e).unwrap();
                let (_, id, peer, _) = peers.iter_mut().find(|p| p.1 == v["sessionId"]).unwrap();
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
                            .set_subscriptions(
                                now,
                                id,
                                &serde_json::from_value::<Vec<String>>(data["mids"].clone())
                                    .unwrap(),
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
            for (addr, _, peer, got) in &mut peers {
                if ms % 20 == 0 && peer.rtc.is_connected() {
                    let samples = Arc::new(std::sync::Mutex::new(
                        std::collections::VecDeque::from([0.; audio::N]),
                    ));
                    let packet = peer.mixer.encode(&samples).unwrap();
                    peer.send(ms, now, packet).unwrap();
                }
                loop {
                    match peer.rtc.poll_output().unwrap() {
                        RtcOutput::Timeout(t) if t <= now => {
                            peer.rtc.handle_input(Input::Timeout(now)).unwrap()
                        }
                        RtcOutput::Timeout(_) => break,
                        RtcOutput::Transmit(t) => core.handle_datagram(now, *addr, &t.contents),
                        RtcOutput::Event(RtcEvent::MediaData(data)) => {
                            assert!(peer.tracks.contains_key(&*data.mid));
                            peer.mixer.decode(&data.mid, &data.data, 100);
                            let out = Default::default();
                            peer.mixer.play(&out);
                            *got = out.lock().unwrap().len() == audio::N;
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
            if peers.iter().all(|p| p.3) {
                return;
            }
        }
        panic!("no bidirectional audio");
    }
}
