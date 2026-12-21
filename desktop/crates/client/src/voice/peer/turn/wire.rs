use super::*;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpSocket, TcpStream},
};
use tokio_rustls::{TlsConnector, client::TlsStream, rustls::pki_types::ServerName};

pub(super) enum Wire {
    Tcp(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
    Udp(Arc<UdpSocket>),
}
impl Wire {
    pub async fn connect(ip: IpAddr, route: &Route) -> Option<(Self, SocketAddr, TransportType)> {
        let bind = SocketAddr::new(ip, 0);
        if route.mode == Mode::Udp {
            let socket = UdpSocket::bind(bind).await.ok()?;
            socket.connect(route.server).await.ok()?;
            let addr = socket.local_addr().ok()?;
            return Some((Self::Udp(Arc::new(socket)), addr, TransportType::Udp));
        }
        let socket = TcpSocket::new_v4().ok()?;
        socket.bind(bind).ok()?;
        let socket = socket.connect(route.server).await.ok()?;
        socket.set_nodelay(true).ok()?;
        let addr = socket.local_addr().ok()?;
        let wire = if route.mode == Mode::Tls {
            let roots = crate::trust::roots();
            #[cfg(test)]
            let roots = match &route.anchor {
                Some(cert) => {
                    let mut r = (*roots).clone();
                    r.add(cert.clone()).ok()?;
                    Arc::new(r)
                }
                None => roots,
            };
            let config = crate::trust::relay(&route.origin, &route.host, roots)?;
            let name = ServerName::try_from(route.host.clone()).ok()?;
            let tls = TlsConnector::from(Arc::new(config))
                .connect(name, socket)
                .await
                .ok()?;
            Self::Tls(Box::new(tls))
        } else {
            Self::Tcp(socket)
        };
        Some((wire, addr, TransportType::Tcp))
    }
    pub async fn read(&mut self, buf: &mut [u8; 8193]) -> Option<usize> {
        // Only UDP needs a sentinel byte to detect oversized datagrams.
        // A TCP read can contain parts of several TURN messages.
        let n = match self {
            Self::Tcp(s) => s.read(&mut buf[..8192]).await,
            Self::Tls(s) => s.read(&mut buf[..8192]).await,
            Self::Udp(s) => s.recv(buf).await,
        }
        .ok()?;
        (n > 0 && n <= 8192).then_some(n)
    }
    pub async fn write<T: AsRef<[u8]> + std::fmt::Debug>(
        &mut self,
        server: SocketAddr,
        t: Transmit<T>,
    ) -> Option<()> {
        let bytes = t.data.as_ref();
        if t.to != server || bytes.len() > 4096 {
            return None;
        }
        timeout(Duration::from_millis(750), async {
            match self {
                Self::Tcp(s) => s.write_all(bytes).await.ok(),
                Self::Tls(s) => {
                    s.write_all(bytes).await.ok()?;
                    s.flush().await.ok()
                }
                Self::Udp(s) => (s.send(bytes).await.ok()? == bytes.len()).then_some(()),
            }
        })
        .await
        .ok()?
    }
}
