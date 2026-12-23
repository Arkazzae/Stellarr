//! The shell around the core: the media sockets, the clock, the control API and
//! the life of the process.

use std::fmt;
use std::future::Future;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::{Duration, Instant};

use str0m::net::Protocol;
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tracing::{debug, error, info, warn};

use crate::config::{Config, ConfigError, check_candidate_ip, primary_ipv4};
use crate::core::{Core, CoreConfig, random_id};
use crate::http::{self, AppState, Job};
use crate::tcp::TcpMedia;

/// How many datagrams are read in one go before the loop looks at anything
/// else.
const RECV_BATCH: usize = 64;

/// The longest the loop sleeps when the core asks for nothing sooner.
const IDLE_WAKE: Duration = Duration::from_secs(1);

/// The longest one lookup of the public host may take before it counts as
/// failed.
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub enum ServerError {
    Config(ConfigError),
    Bind {
        what: &'static str,
        addr: SocketAddr,
        source: io::Error,
    },
    Http(io::Error),
    MediaPlane(String),
}

impl fmt::Display for ServerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ServerError::Config(e) => write!(f, "{e}"),
            ServerError::Bind { what, addr, source } => {
                write!(f, "cannot bind the {what} on {addr}: {source}")
            }
            ServerError::Http(e) => write!(f, "the control API failed: {e}"),
            ServerError::MediaPlane(e) => write!(f, "the media plane failed: {e}"),
        }
    }
}

impl std::error::Error for ServerError {}

/// A media server that is running.
pub struct Server {
    control_addr: SocketAddr,
    media_addr: SocketAddr,
    candidates: watch::Receiver<Vec<SocketAddr>>,
    epoch: String,
    stop: watch::Sender<bool>,
    media: JoinHandle<()>,
    http: JoinHandle<io::Result<()>>,
}

impl Server {
    pub fn control_addr(&self) -> SocketAddr {
        self.control_addr
    }

    pub fn media_addr(&self) -> SocketAddr {
        self.media_addr
    }

    /// What a session created now advertises, as the public host last
    /// resolved.
    pub fn candidates(&self) -> Vec<SocketAddr> {
        self.candidates.borrow().clone()
    }

    pub fn epoch(&self) -> &str {
        &self.epoch
    }

    /// Stops both halves and waits for them.
    pub async fn shutdown(self) -> Result<(), ServerError> {
        let _ = self.stop.send(true);
        let media = self.media.await;
        let http = self.http.await;
        outcome(media, http)
    }

    /// Runs until `signal` resolves or either half fails.
    pub async fn run_until(self, signal: impl Future<Output = ()>) -> Result<(), ServerError> {
        let Server {
            stop,
            mut media,
            mut http,
            ..
        } = self;

        let (media, http) = tokio::select! {
            _ = signal => {
                info!("stopping");
                let _ = stop.send(true);
                (media.await, http.await)
            }
            m = &mut media => {
                let _ = stop.send(true);
                (m, http.await)
            }
            h = &mut http => {
                let _ = stop.send(true);
                (media.await, h)
            }
        };
        outcome(media, http)
    }
}

type Joined<T> = Result<T, tokio::task::JoinError>;

fn outcome(media: Joined<()>, http: Joined<io::Result<()>>) -> Result<(), ServerError> {
    match media {
        Ok(()) => {}
        Err(e) if e.is_panic() => {
            return Err(ServerError::MediaPlane("the media task panicked".into()));
        }
        Err(e) => return Err(ServerError::MediaPlane(e.to_string())),
    }
    match http {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(ServerError::Http(e)),
        Err(e) => Err(ServerError::Http(io::Error::other(e.to_string()))),
    }
}

/// Reserves the same numbered port for both media transports. An ephemeral
/// UDP port can be taken on TCP, so try another port in that case. Windows
/// says "permission denied" of one that is held exclusively.
async fn bind_media(
    bind: SocketAddrV4,
) -> Result<(UdpSocket, TcpListener, SocketAddrV4), ServerError> {
    let mut retries = 15;
    loop {
        let addr = SocketAddr::V4(bind);
        let socket = UdpSocket::bind(addr)
            .await
            .map_err(|source| ServerError::Bind {
                what: "UDP media socket",
                addr,
                source,
            })?;
        let bound = socket.local_addr().map_err(|source| ServerError::Bind {
            what: "UDP media socket",
            addr,
            source,
        })?;
        match TcpListener::bind(bound).await {
            Ok(listener) => {
                return Ok((
                    socket,
                    listener,
                    SocketAddrV4::new(*bind.ip(), bound.port()),
                ));
            }
            Err(error)
                if bind.port() == 0
                    && retries > 0
                    && matches!(
                        error.kind(),
                        io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied
                    ) =>
            {
                retries -= 1;
            }
            Err(source) => {
                return Err(ServerError::Bind {
                    what: "TCP media socket",
                    addr: bound,
                    source,
                });
            }
        }
    }
}

/// Binds the media and control sockets and starts serving.
pub async fn start(config: Config) -> Result<Server, ServerError> {
    config.validate().map_err(ServerError::Config)?;

    let (socket, tcp_listener, bound) = bind_media(config.media_bind).await?;
    let media_addr = SocketAddr::V4(bound);
    // Asked once: the candidates the public host brings later keep the
    // machine's address the sessions already have.
    let local_ip = if bound.ip().is_unspecified() {
        primary_ipv4()
    } else {
        None
    };
    let candidates = config
        .candidates(bound, || local_ip)
        .map_err(ServerError::Config)?;
    let receive_label = config.receive_label(&candidates);

    let listener = TcpListener::bind(config.control_bind)
        .await
        .map_err(|source| ServerError::Bind {
            what: "control API",
            addr: config.control_bind,
            source,
        })?;
    let control_addr = listener.local_addr().map_err(|source| ServerError::Bind {
        what: "control API",
        addr: config.control_bind,
        source,
    })?;

    let epoch = random_id();
    let core = Core::with_tcp(
        CoreConfig {
            candidates: candidates.clone(),
            receive_label: Some(receive_label),
        },
        epoch.clone(),
        true,
    );

    let (jobs_tx, jobs_rx) = mpsc::channel::<Job>(1024);
    let (seq_tx, seq_rx) = watch::channel(0u64);
    let (stop_tx, stop_rx) = watch::channel(false);
    let (candidates_tx, candidates_rx) = watch::channel(candidates.clone());

    let following = config.follows_public_host();
    if following {
        tokio::spawn(follow_public_host(
            config.clone(),
            bound,
            local_ip,
            candidates_tx,
            stop_rx.clone(),
        ));
    }

    let tcp = TcpMedia::new(tcp_listener, candidates.clone(), receive_label);
    let media = tokio::spawn(media_loop(
        core,
        socket,
        tcp,
        jobs_rx,
        seq_tx,
        following.then(|| candidates_rx.clone()),
        stop_rx.clone(),
    ));

    let app = http::router(AppState::new(jobs_tx, seq_rx, &config.control_secret));
    let mut http_stop = stop_rx;
    let http = tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = http_stop.wait_for(|stop| *stop).await;
            })
            .await
    });

    info!(
        control = %control_addr,
        media = %media_addr,
        candidates = ?candidates,
        public_host = config.follows_public_host().then_some(config.public_host.as_deref()).flatten(),
        epoch = %epoch,
        "stellarr-media is running"
    );

    Ok(Server {
        control_addr,
        media_addr,
        candidates: candidates_rx,
        epoch,
        stop: stop_tx,
        media,
        http,
    })
}

/// Starts the media server and runs it until `signal`.
pub async fn run(config: Config, signal: impl Future<Output = ()>) -> Result<(), ServerError> {
    start(config).await?.run_until(signal).await
}

/// Looks the public host up every interval and hands the media loop new
/// candidates when it resolves to another address. A failed lookup keeps the
/// address there is: a stale address is no worse than none.
async fn follow_public_host(
    config: Config,
    bound: SocketAddrV4,
    local_ip: Option<Ipv4Addr>,
    candidates: watch::Sender<Vec<SocketAddr>>,
    mut stop: watch::Receiver<bool>,
) {
    let Some(host) = config.public_host.clone() else {
        return;
    };
    let mut current = config.public_ip;
    let mut failing = false;
    loop {
        tokio::select! {
            _ = stop.wait_for(|stop| *stop) => return,
            _ = tokio::time::sleep(config.public_host_interval) => {}
        }
        let addresses = match lookup_public_ipv4(&host).await {
            Ok(addresses) => addresses,
            Err(error) => {
                if !failing {
                    warn!(
                        host = %host,
                        %error,
                        kept = ?current,
                        "the public host could not be looked up; the public address stays"
                    );
                    failing = true;
                }
                continue;
            }
        };
        // A name with several addresses may list them in any order; the one
        // advertised changes only when the name no longer has it.
        let ip = match current {
            Some(ip) if addresses.contains(&ip) => ip,
            _ => addresses[0],
        };
        if failing {
            info!(host = %host, address = %ip, "the public host can be looked up again");
            failing = false;
        }
        if current == Some(ip) {
            continue;
        }
        match config.candidates_with(Some(ip), bound, || local_ip) {
            Ok(list) => {
                info!(
                    host = %host,
                    old = ?current,
                    new = %ip,
                    candidates = ?list,
                    "the public address changed; new sessions advertise the new one"
                );
                current = Some(ip);
                if candidates.send(list).is_err() {
                    return;
                }
            }
            Err(error) => {
                warn!(host = %host, %error, "the new public address cannot be advertised")
            }
        }
    }
}

/// The IPv4 addresses of `host` that can be advertised, at least one.
async fn lookup_public_ipv4(host: &str) -> Result<Vec<Ipv4Addr>, String> {
    let addresses = tokio::time::timeout(LOOKUP_TIMEOUT, tokio::net::lookup_host((host, 0)))
        .await
        .map_err(|_| format!("no answer in {} s", LOOKUP_TIMEOUT.as_secs()))?
        .map_err(|e| e.to_string())?;
    let addresses = addresses
        .filter_map(|a| match a.ip() {
            IpAddr::V4(ip) => Some(ip),
            IpAddr::V6(_) => None,
        })
        .filter(|ip| check_candidate_ip(*ip, "").is_ok())
        .collect::<Vec<_>>();
    if addresses.is_empty() {
        return Err("no IPv4 address that can be advertised".into());
    }
    Ok(addresses)
}

/// The one task that owns the core and with it every `Rtc`.
async fn media_loop(
    mut core: Core,
    socket: UdpSocket,
    mut tcp: TcpMedia,
    mut jobs: mpsc::Receiver<Job>,
    seq: watch::Sender<u64>,
    mut candidates: Option<watch::Receiver<Vec<SocketAddr>>>,
    mut stop: watch::Receiver<bool>,
) {
    let mut buf = vec![0u8; 2048];

    loop {
        let now = Instant::now();
        if core.poll_timeout().is_some_and(|t| t <= now) {
            core.handle_timeout(now);
        }

        for out in core.take_outgoing() {
            match out.protocol {
                Protocol::Udp => {
                    if let Err(e) = socket.send_to(&out.contents, out.destination).await {
                        debug!(error = %e, destination = %out.destination, "a datagram could not be sent");
                    }
                }
                Protocol::Tcp => tcp.send(out),
                Protocol::SslTcp | Protocol::Tls => {}
            }
        }

        let closed = core.take_closed_sessions();
        tcp.remove_sessions(&closed);

        let last = core.last_seq();
        seq.send_if_modified(|current| {
            let changed = *current != last;
            *current = last;
            changed
        });

        let wake = core
            .poll_timeout()
            .map_or(now + IDLE_WAKE, |t| t.min(now + IDLE_WAKE));

        tokio::select! {
            _ = stop.wait_for(|stop| *stop) => break,
            job = jobs.recv() => match job {
                Some(job) => job(&mut core, Instant::now()),
                None => break,
            },
            event = tcp.next() => tcp.handle(&mut core, event),
            changed = async { candidates.as_mut()?.changed().await.ok() }, if candidates.is_some() => {
                match changed.and(candidates.as_mut()) {
                    Some(rx) => {
                        let list = rx.borrow_and_update().clone();
                        if core.set_candidates(list.clone()) {
                            tcp.set_candidates(list);
                        } else {
                            error!(candidates = ?list, "the new candidates leave out the receive label");
                        }
                    }
                    None => candidates = None,
                }
            }
            received = socket.recv_from(&mut buf) => {
                match received {
                    Ok((n, source)) => core.handle_datagram(Instant::now(), source, &buf[..n]),
                    Err(e) => debug!(error = %e, "receiving failed"),
                }
                for _ in 0..RECV_BATCH {
                    match socket.try_recv_from(&mut buf) {
                        Ok((n, source)) => core.handle_datagram(Instant::now(), source, &buf[..n]),
                        Err(_) => break,
                    }
                }
            }
            _ = tokio::time::sleep_until(wake.into()) => core.handle_timeout(Instant::now()),
        }
    }

    // A clean stop says goodbye to every browser that is still connected.
    core.reset(Instant::now());
    for out in core.take_outgoing() {
        match out.protocol {
            Protocol::Udp => {
                let _ = socket.try_send_to(&out.contents, out.destination);
            }
            Protocol::Tcp => tcp.send(out),
            Protocol::SslTcp | Protocol::Tls => {}
        }
    }
    if !*stop.borrow() {
        error!("the media loop ended unexpectedly");
    }
}
