//! Active ICE-TCP for the SFU's passive candidates. The RTC task never waits
//! for a connect or a partial frame. Each socket belongs to just one call.
use super::*;
use std::{io, net::IpAddr};
use str0m::{
    CandidateKind,
    net::{DatagramSend, TcpType, Transmit},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpSocket,
    sync::mpsc,
    task::JoinSet,
};

const MAX_PATHS: usize = 2;
const MAX_FRAME: usize = 2048; // media/src/core MAX_DATAGRAM
const GRACE: Duration = Duration::from_millis(350);

pub(super) fn label(ip: IpAddr) -> SocketAddr {
    // RFC 6544: an active candidate does not listen. Its advertised port
    // is a placeholder, independent of the OS-assigned outbound port.
    SocketAddr::new(ip, 9)
}

pub(super) fn candidate(ip: IpAddr) -> ResultWire<Candidate> {
    Candidate::builder()
        .tcp()
        .host(label(ip))
        .tcptype(TcpType::Active)
        .build()
        .map_err(|_| CONNECT)
}

fn allowed(addr: SocketAddr, hub: IpAddr) -> bool {
    let SocketAddr::V4(addr) = addr else {
        return false;
    };
    let ip = *addr.ip();
    let [a, b, _, _] = ip.octets();
    if addr.port() < 1024 && addr.port() != 443
        || a == 0
        || a >= 224
        || ip.is_link_local()
        || ip.is_documentation()
        || (a == 198 && (b == 18 || b == 19))
    {
        return false;
    }
    // A public instance must never turn a browser-style ICE check into a
    // TCP connection to another service on the user's machine or LAN.
    if ip.is_loopback() || ip.is_private() || (a == 100 && (64..128).contains(&b)) {
        return IpAddr::V4(ip) == hub.to_canonical();
    }
    true
}

// Only the first session answer can authorize destinations. A participant
// state update, peer-reflexive check or subsequent offer cannot add one.
fn hosts(answer: &str, hub: IpAddr) -> (Vec<SocketAddr>, Vec<SocketAddr>) {
    let mut udp = vec![];
    let mut tcp = vec![];
    for line in answer
        .lines()
        .filter_map(|line| line.strip_prefix("a=candidate:"))
        .take(64)
    {
        if line.len() > 512 || line.split_whitespace().nth(1) != Some("1") {
            continue;
        }
        let Ok(c) = Candidate::from_sdp_string(&format!("candidate:{line}")) else {
            continue;
        };
        if c.kind() != CandidateKind::Host || !allowed(c.addr(), hub) {
            continue;
        }
        match c.proto() {
            Protocol::Udp => udp.push(c.addr()),
            Protocol::Tcp if c.tcptype() == Some(TcpType::Passive) && !tcp.contains(&c.addr()) => {
                tcp.push(c.addr())
            }
            _ => {}
        }
    }
    tcp.retain(|addr| udp.contains(addr));
    tcp.truncate(MAX_PATHS);
    (udp, tcp)
}

type Packet = (SocketAddr, Vec<u8>);
pub(super) struct Fallback {
    local: SocketAddr,
    hub: IpAddr,
    after: Option<Instant>,
    paths: Vec<SocketAddr>,
    sockets: HashMap<SocketAddr, mpsc::Sender<DatagramSend>>,
    tx: mpsc::Sender<Packet>,
    rx: mpsc::Receiver<Packet>,
    // Dropping the peer aborts outstanding connects, reads and writes.
    tasks: JoinSet<io::Result<()>>,
}

impl Fallback {
    pub fn new(ip: IpAddr, hub: IpAddr) -> Self {
        let (tx, rx) = mpsc::channel(64);
        Self {
            local: label(ip),
            hub,
            after: None,
            paths: vec![],
            sockets: HashMap::new(),
            tx,
            rx,
            tasks: JoinSet::new(),
        }
    }
    pub fn authorize(&mut self, answer: &str) -> Vec<SocketAddr> {
        if self.after.is_none() && self.local.is_ipv4() {
            let (udp, tcp) = hosts(answer, self.hub);
            self.paths = tcp;
            self.after = Some(Instant::now() + GRACE);
            return udp;
        }
        vec![]
    }
    pub fn send(&mut self, packet: Transmit, connected: bool) {
        let addr = packet.destination;
        if packet.proto != Protocol::Tcp
            || packet.source != self.local
            || packet.contents.is_empty()
            || packet.contents.len() > MAX_FRAME
            || !self.paths.contains(&addr)
        {
            return;
        }
        if !self.sockets.contains_key(&addr) {
            // str0m prioritises UDP, retransmitting ICE checks while waiting.
            // A successful UDP call does not need speculative sockets.
            if connected || self.after.is_none_or(|t| Instant::now() < t) {
                return;
            }
            let (send, outgoing) = mpsc::channel(64);
            self.tasks
                .spawn(run(self.local.ip(), addr, self.tx.clone(), outgoing));
            self.sockets.insert(addr, send);
        }
        let _ = self.sockets[&addr].try_send(packet.contents);
    }
    pub async fn receive(&mut self) -> Packet {
        self.rx.recv().await.expect("fallback owns sender")
    }
    pub fn input(&self, rtc: &mut Rtc, (source, bytes): Packet) -> ResultWire<()> {
        if let Ok(receive) = Receive::new(Protocol::Tcp, source, self.local, &bytes) {
            let input = Input::Receive(Instant::now(), receive);
            if rtc.accepts(&input) {
                rtc.handle_input(input).map_err(|_| LOST)?
            }
        }
        Ok(())
    }
}

async fn read_frame(reader: &mut (impl AsyncRead + Unpin)) -> io::Result<Vec<u8>> {
    loop {
        let len = usize::from(reader.read_u16().await?);
        if len > MAX_FRAME {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if len == 0 {
            continue;
        }
        let mut frame = vec![0; len];
        reader.read_exact(&mut frame).await?;
        return Ok(frame);
    }
}

async fn run(
    ip: IpAddr,
    remote: SocketAddr,
    tx: mpsc::Sender<Packet>,
    mut outgoing: mpsc::Receiver<DatagramSend>,
) -> io::Result<()> {
    let socket = TcpSocket::new_v4()?;
    socket.bind(SocketAddr::new(ip, 0))?;
    let mut stream = timeout(Duration::from_secs(3), socket.connect(remote)).await??;
    stream.set_nodelay(true)?;
    let (reader, mut writer) = stream.split();
    let mut reader = BufReader::new(reader);
    tokio::select! {
        result=async{
            loop{
                let frame=timeout(Duration::from_secs(45),read_frame(&mut reader)).await??;
                if tx.send((remote,frame)).await.is_err(){return Ok(())}
            }
        }=>result,
        result=async{
            let mut buf=Vec::with_capacity(MAX_FRAME+2);
            while let Some(data)=outgoing.recv().await{
                buf.clear();
                buf.extend_from_slice(&(data.len() as u16).to_be_bytes());
                buf.extend_from_slice(&data);
                timeout(Duration::from_secs(2),writer.write_all(&buf)).await??;
            }
            Ok(())
        }=>result
    }
}

#[cfg(test)]
mod tests;
