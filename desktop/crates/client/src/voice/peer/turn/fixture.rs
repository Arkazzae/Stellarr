//! Test-only authenticated relay with one loopback SFU permission. No
//! configuration, credentials or sockets from a running instance are used.
use super::*;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use turn_server_proto::{
    api::{TurnServerApi, TurnServerPollRet},
    server::TurnServer,
};

pub(in super::super) async fn launch(
    peer: SocketAddr,
    mode: Mode,
) -> (Route, tokio::task::JoinHandle<()>) {
    assert!(peer.ip().is_loopback());
    let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let udp = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let (transport, listen) = if mode != Mode::Udp {
        (TransportType::Tcp, tcp.local_addr().unwrap())
    } else {
        (TransportType::Udp, udp.local_addr().unwrap())
    };
    let relay = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let allocation = relay.local_addr().unwrap();
    let mut server = TurnServer::new(transport, listen, "test".into());
    let user = "loopback";
    let password = uuid::Uuid::new_v4().to_string();
    server.add_user(user.into(), password.clone());
    let (anchor, acceptor) = if mode == Mode::Tls {
        use tokio_rustls::{
            TlsAcceptor,
            rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer},
        };
        let key = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
        let cert = key.cert.der().clone();
        let private = PrivatePkcs8KeyDer::from(key.signing_key.serialize_der());
        let config = ServerConfig::builder_with_provider(crate::trust::provider())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert.clone()], private.into())
            .unwrap();
        (Some(cert), Some(TlsAcceptor::from(Arc::new(config))))
    } else {
        (None, None)
    };
    let route = Route {
        anchor,
        peer,
        server: listen,
        host: "localhost".into(),
        origin: format!("https://instance-{}.test", uuid::Uuid::new_v4().simple()),
        mode,
        credentials: TurnCredentials::new(user, &password),
        expires: Instant::now() + Duration::from_secs(30),
    };
    let task = tokio::spawn(async move {
        let mut connection = if transport == TransportType::Tcp {
            let (socket, addr) = tcp.accept().await.unwrap();
            socket.set_nodelay(true).unwrap();
            trait Io: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send {}
            impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send> Io for T {}
            let stream: Box<dyn Io> = if let Some(acceptor) = acceptor {
                let Ok(tls) = acceptor.accept(socket).await else {
                    return;
                };
                Box::new(tls)
            } else {
                Box::new(socket)
            };
            Some((stream, addr))
        } else {
            None
        };
        let mut data = [0; 8192];
        let mut reply = [0; 4096];
        let mut client = None;
        let start = Instant::now();
        let now = || Clock::ZERO + start.elapsed();
        let mut tick = interval(Duration::from_millis(10));
        loop {
            let mut queue = vec![];
            tokio::select! {
                _=tick.tick()=>(),
                packet=async{
                    match connection.as_mut(){
                        Some((socket,addr))=>(socket.read(&mut data).await.unwrap_or(0),*addr),
                        None=>udp.recv_from(&mut data).await.unwrap(),
                    }
                }=>{
                    let (n,from)=packet;
                    if n==0{return}
                    assert!(from.ip().is_loopback());
                    assert_eq!(*client.get_or_insert(from),from);
                    if let Some(t)=server.recv(Transmit::new(&data[..n],transport,from,listen),now()){queue.push(t.build())}
                }
                packet=relay.recv_from(&mut reply)=>{
                    let(n,from)=packet.unwrap();
                    assert_eq!(from,peer);
                    if let Some(t)=server.recv(Transmit::new(&reply[..n],TransportType::Udp,from,allocation),now()){queue.push(t.build())}
                }
            }
            loop {
                match server.poll(now()) {
                    TurnServerPollRet::AllocateSocket {
                        transport,
                        listen_addr,
                        client_addr,
                        allocation_transport,
                        family,
                    } => {
                        assert_eq!(allocation_transport, TransportType::Udp);
                        server.allocated_socket(
                            transport,
                            listen_addr,
                            client_addr,
                            allocation_transport,
                            family,
                            Ok(allocation),
                            now(),
                        );
                    }
                    TurnServerPollRet::SocketClose { listen_addr, .. }
                        if listen_addr == allocation =>
                    {
                        return;
                    }
                    TurnServerPollRet::WaitUntil(_) => break,
                    _ => panic!("unexpected TURN operation"),
                }
            }
            while let Some(t) = server.poll_transmit(now()) {
                queue.push(t)
            }
            for t in queue {
                if t.to == peer {
                    assert_eq!(t.from, allocation);
                    relay.send_to(&t.data, peer).await.unwrap();
                } else {
                    assert_eq!(Some(t.to), client);
                    if let Some((socket, _)) = &mut connection {
                        if socket.write_all(&t.data[..2]).await.is_err()
                            || socket.flush().await.is_err()
                        {
                            return;
                        }
                        tokio::task::yield_now().await;
                        if socket.write_all(&t.data[2..]).await.is_err()
                            || socket.flush().await.is_err()
                        {
                            return;
                        }
                    } else {
                        udp.send_to(&t.data, t.to).await.unwrap();
                    }
                }
            }
        }
    });
    (route, task)
}

#[tokio::test]
async fn reject_untrusted_and_wrong_name() {
    for trusted in [false, true] {
        let (mut route, task) = launch("127.0.0.1:8000".parse().unwrap(), Mode::Tls).await;
        if trusted {
            route.host = "wrong.invalid".into()
        } else {
            route.anchor = None
        }
        assert!(
            timeout(
                Duration::from_secs(2),
                Wire::connect(route.peer.ip(), &route)
            )
            .await
            .unwrap()
            .is_none()
        );
        timeout(Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap();
    }
}

#[tokio::test]
async fn a_relay_may_present_the_certificate_trusted_for_its_instance() {
    let (mut route, task) = launch("127.0.0.1:8000".parse().unwrap(), Mode::Tls).await;
    let certificate = route.anchor.take().unwrap();
    crate::trust::fixture::pin(&route.origin, &certificate);
    let wire = timeout(
        Duration::from_secs(2),
        Wire::connect(route.peer.ip(), &route),
    )
    .await
    .unwrap();
    assert!(matches!(wire, Some((Wire::Tls(_), _, TransportType::Tcp))));
    task.abort();
}

#[tokio::test]
async fn expiry_and_direct_win_close_allocations() {
    for expire in [true, false] {
        let peer = "127.0.0.1:8000".parse().unwrap();
        let (mut route, server) = launch(peer, Mode::Tcp).await;
        let mut relay = Relay::new();
        let (tx, rx) = mpsc::channel(64);
        relay.outgoing = Some(tx);
        if expire {
            route.expires = Instant::now() + Duration::from_secs(1)
        }
        relay
            .task
            .spawn(run(peer.ip(), route, relay.tx.clone(), rx));
        let packet = timeout(Duration::from_secs(2), relay.receive())
            .await
            .unwrap();
        let Packet::Ready { allocation, .. } = packet else {
            panic!("missing allocation")
        };
        let mut rtc = Rtc::new(Instant::now());
        relay.input(&mut rtc, packet).unwrap();
        relay.connected();
        relay.selected(allocation);
        assert!(relay.path.is_some());
        if !expire {
            relay.selected("127.0.0.1:9".parse().unwrap());
            assert!(relay.path.is_none());
        }
        timeout(Duration::from_secs(2), server)
            .await
            .unwrap()
            .unwrap();
    }
}

#[tokio::test]
async fn direct_connection_cancels_pending_lookup() {
    let mut relay = Relay::new();
    relay.start("127.0.0.1".parse().unwrap(), async {
        panic!("unexpected credential lookup")
    });
    relay.connected();
    let result = timeout(Duration::from_secs(1), relay.task.join_next())
        .await
        .unwrap()
        .unwrap();
    assert!(result.unwrap_err().is_cancelled());
}
