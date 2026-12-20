//! A single call-scoped TURN allocation. str0m still handles ICE, DTLS and
//! SRTP. Only the authenticated SFU UDP endpoint gets a TURN permission.
pub(super) mod config;
mod wire;
use super::*;
use config::{Mode, Route};
use std::net::IpAddr;
use str0m::net::DatagramSend;
use tokio::{sync::mpsc, task::JoinSet};
use turn_client_proto::{
    api::{Transmit, TurnClientApi, TurnConfig, TurnEvent, TurnPeerData, TurnPollRet, TurnRecvRet},
    client::TurnClient,
    tcp::TurnClientTcp,
    types::{Instant as Clock, TransportType, TurnCredentials},
    udp::TurnClientUdp,
};
use wire::Wire;

const MAX_FRAME: usize = 2048;
pub(super) enum Packet {
    Ready {
        allocation: SocketAddr,
        local: SocketAddr,
        peer: SocketAddr,
    },
    Data(Vec<u8>),
}
pub(super) struct Relay {
    path: Option<(SocketAddr, SocketAddr)>,
    task: JoinSet<Option<()>>,
    tx: mpsc::Sender<Packet>,
    rx: mpsc::Receiver<Packet>,
    outgoing: Option<mpsc::Sender<DatagramSend>>,
}
impl Relay {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel(64);
        Self {
            path: None,
            task: JoinSet::new(),
            tx,
            rx,
            outgoing: None,
        }
    }
    pub fn start(
        &mut self,
        ip: IpAddr,
        route: impl Future<Output = Option<Route>> + Send + 'static,
    ) {
        if !ip.is_ipv4() || self.outgoing.is_some() {
            return;
        }
        let (send, out) = mpsc::channel(64);
        self.outgoing = Some(send);
        let incoming = self.tx.clone();
        self.task.spawn(async move {
            tokio::time::sleep(Duration::from_millis(1200)).await;
            let route = timeout(Duration::from_secs(3), route).await.ok()??;
            run(ip, route, incoming, out).await
        });
    }
    pub fn connected(&mut self) {
        if self.path.is_none() {
            self.task.abort_all()
        }
    }
    pub fn selected(&mut self, source: SocketAddr) {
        if self.path.is_some_and(|(addr, _)| addr != source) {
            self.path = None;
            self.task.abort_all();
        }
    }
    pub fn send(&self, t: str0m::net::Transmit) {
        if self.path == Some((t.source, t.destination))
            && t.contents.len() <= MAX_FRAME
            && let Some(tx) = &self.outgoing
        {
            let _ = tx.try_send(t.contents);
        }
    }
    pub async fn receive(&mut self) -> Packet {
        self.rx.recv().await.expect("relay owns sender")
    }
    pub fn input(&mut self, rtc: &mut Rtc, packet: Packet) -> ResultWire<()> {
        match packet {
            Packet::Ready {
                allocation,
                local,
                peer,
            } => {
                if !rtc.is_connected()
                    && let Ok(c) = Candidate::relayed(allocation, local, Protocol::Udp)
                {
                    self.path = Some((allocation, peer));
                    rtc.add_local_candidate(c);
                }
            }
            Packet::Data(data) => {
                if let Some((allocation, peer)) = self.path
                    && let Ok(r) = Receive::new(Protocol::Udp, peer, allocation, &data)
                {
                    let input = Input::Receive(Instant::now(), r);
                    if rtc.accepts(&input) {
                        rtc.handle_input(input).map_err(|_| LOST)?
                    }
                }
            }
        }
        Ok(())
    }
    #[cfg(test)]
    pub fn drain(&mut self, rtc: &mut Rtc) {
        while let Ok(packet) = self.rx.try_recv() {
            self.input(rtc, packet).unwrap()
        }
    }
}

// TCP/TLS allocations end with the stream. UDP deletion is best-effort.
// If the protocol's STUN request pacer is active, only the connected UDP
// socket and the signed delete may outlive this task, never queued media.
struct Session {
    client: TurnClient,
    wire: Wire,
    server: SocketAddr,
    start: Instant,
}
impl Drop for Session {
    fn drop(&mut self) {
        use turn_client_proto::types::{
            attribute::Lifetime, message::REFRESH, stun::message::Message,
        };
        let Wire::Udp(s) = &self.wire else { return };
        let now = Clock::ZERO + self.start.elapsed();
        if self.client.delete(now).is_err() {
            return;
        }
        let pacing = Duration::from_millis(50);
        let immediate = self.client.poll_transmit(now);
        let deferred = immediate.is_none();
        let Some(t) = immediate.or_else(|| self.client.poll_transmit(now + pacing)) else {
            return;
        };
        let bytes = t.data.as_ref();
        if t.to != self.server
            || bytes.len() > 4096
            || !Message::from_bytes(bytes).is_ok_and(|msg| {
                msg.method() == REFRESH
                    && msg
                        .attribute::<Lifetime>()
                        .is_ok_and(|lt| lt.seconds() == 0)
            })
        {
            return;
        }
        if !deferred {
            let _ = s.try_send(bytes);
        } else if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let socket = s.clone();
            handle.spawn(async move {
                tokio::time::sleep(pacing).await;
                let _ = socket.try_send(t.data.as_ref());
            });
        }
    }
}
async fn run(
    ip: IpAddr,
    route: Route,
    incoming: mpsc::Sender<Packet>,
    mut outgoing: mpsc::Receiver<DatagramSend>,
) -> Option<()> {
    let (wire, local, transport) = timeout(Duration::from_secs(3), Wire::connect(ip, &route))
        .await
        .ok()??;
    let Route {
        server,
        peer,
        credentials,
        expires,
        ..
    } = route;
    let config = TurnConfig::new(credentials);
    let client = match transport {
        TransportType::Udp => TurnClientUdp::allocate(local, server, config).into(),
        TransportType::Tcp => TurnClientTcp::allocate(local, server, config).into(),
    };
    let start = Instant::now();
    let mut session = Session {
        wire,
        client,
        server,
        start,
    };
    let Session { client, wire, .. } = &mut session;
    let mut buf = [0; 8193];
    let mut tick = interval(Duration::from_millis(25));
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut allocation = None;
    let mut ready = false;
    let now = || Clock::ZERO + start.elapsed();
    let deliver = |data: TurnPeerData<Vec<u8>>| {
        if data.transport == TransportType::Udp
            && data.peer == peer
            && data.data().len() <= MAX_FRAME
        {
            let _ = incoming.try_send(Packet::Data(data.data().to_vec()));
        }
    };
    loop {
        if Instant::now() >= expires || (!ready && start.elapsed() > Duration::from_secs(5)) {
            return None;
        }
        if !matches!(client.poll(now()), TurnPollRet::WaitUntil(_)) {
            return None;
        }
        while let Some(t) = client.poll_transmit(now()) {
            wire.write(server, t).await?
        }
        while let Some(event) = client.poll_event() {
            match event {
                TurnEvent::AllocationCreated(TransportType::Udp, addr)
                    if addr.ip() == server.ip()
                        && addr.port() >= 1024
                        && addr != peer
                        && addr != local =>
                {
                    allocation = Some(addr);
                    client
                        .create_permission(TransportType::Udp, peer.ip(), now())
                        .ok()?;
                }
                TurnEvent::PermissionCreated(TransportType::Udp, ip) if ip == peer.ip() => {
                    if !ready {
                        incoming
                            .try_send(Packet::Ready {
                                allocation: allocation?,
                                local,
                                peer,
                            })
                            .ok()?;
                        ready = true;
                    }
                }
                _ => return None,
            }
        }
        tokio::select! {
            _=tick.tick()=>(),
            packet=outgoing.recv(),if ready=>{
                if let Some(t)=client.send_to(TransportType::Udp,peer,&packet?[..],now()).ok()?{
                    wire.write(server,t.build()).await?
                }
            }
            read=wire.read(&mut buf)=>{
                let t=Transmit::new(&buf[..read?],transport,server,local);
                if let TurnRecvRet::PeerData(data)=client.recv(t,now()){deliver(data.into_owned())}
                while let Some(data)=client.poll_recv(now()){deliver(data)}
            }
        }
    }
}

#[cfg(test)]
pub(super) mod fixture;
