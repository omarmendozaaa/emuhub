//! Reaching the other player through both NATs, and QUIC over that path.

use super::Net;
use crate::{net::is_virtual, signal::IceInfo};
use anyhow::{Context as _, Result, bail};
use quinn::{AsyncUdpSocket, UdpPoller, udp::{RecvMeta, Transmit}};
use std::{fmt, io::{self, IoSliceMut}, net::{Ipv4Addr, SocketAddr}, pin::Pin, sync::{Arc, Mutex}, task::{Context, Poll}, time::Duration};
use tokio::sync::mpsc;
use tokio_util::sync::{CancellationToken, DropGuard};
use webrtc_ice::{agent::{Agent, agent_config::AgentConfig}, candidate::{Candidate, CandidateType, candidate_base::unmarshal_candidate}, mdns::MulticastDnsMode, network_type::NetworkType, url::Url};
use webrtc_util::Conn;

/// Stands for the peer in QUIC's eyes. It never changes, even when ICE
/// switches to another path, so QUIC does not see a migration.
pub(super) const PEER: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)), 1);

/// One side of the search for a path.
pub(super) struct Path {
    agent: Agent,
    pub info: IceInfo,
}

impl Path {
    /// Collects this computer's candidates. They are sent in one message
    /// rather than trickled, which costs a second at most.
    pub async fn gather(net: &Net) -> Result<Self> {
        let agent = Agent::new(AgentConfig {
            urls: net.stun.iter().map(|s| Url::parse_url(s)).collect::<Result<_, _>>()?,
            network_types: vec![NetworkType::Udp4, NetworkType::Udp6],
            candidate_types: vec![CandidateType::Host, CandidateType::ServerReflexive],
            multicast_dns_mode: MulticastDnsMode::Disabled,
            interface_filter: Arc::new(Some(Box::new(|name: &str| !is_virtual(name)))),
            include_loopback: net.loopback,
            ..Default::default()
        })
        .await?;
        let found = Arc::new(Mutex::new(Vec::new()));
        let (done_tx, mut done) = mpsc::channel::<()>(1);
        let list = found.clone();
        agent.on_candidate(Box::new(move |c| {
            match c {
                Some(c) => list.lock().unwrap().push(c.marshal()),
                None => drop(done_tx.try_send(())),
            }
            Box::pin(async {})
        }));
        agent.gather_candidates()?;
        // Use whatever arrived; a slow STUN server is not fatal.
        let _ = tokio::time::timeout(Duration::from_secs(8), done.recv()).await;
        let (ufrag, pwd) = agent.get_local_user_credentials().await;
        let candidates = std::mem::take(&mut *found.lock().unwrap());
        if candidates.is_empty() {
            bail!("no se encontró ninguna red para el túnel");
        }
        Ok(Self { agent, info: IceInfo { ufrag, pwd, candidates } })
    }

    /// Finds a path to the other side and runs QUIC on it.
    pub async fn connect(self, other: &IceInfo, guest: bool, server: Option<quinn::ServerConfig>) -> Result<Link> {
        let mut added = 0;
        for c in other.candidates.iter().filter_map(|c| unmarshal_candidate(c).ok()) {
            let c: Arc<dyn Candidate + Send + Sync> = Arc::new(c);
            added += self.agent.add_remote_candidate(&c).is_ok() as usize;
        }
        if added == 0 {
            bail!("el otro jugador no envió direcciones válidas");
        }
        // Dropping this future cancels the search.
        let (_cancel, rx) = mpsc::channel(1);
        let (ufrag, pwd) = (other.ufrag.clone(), other.pwd.clone());
        let conn: Arc<dyn Conn + Send + Sync> =
            if guest { self.agent.dial(rx, ufrag, pwd).await? } else { self.agent.accept(rx, ufrag, pwd).await? };
        let socket = Arc::new(Socket::new(conn));
        let runtime = quinn::default_runtime().context("sin tokio")?;
        let endpoint = quinn::Endpoint::new_with_abstract_socket(Default::default(), server, socket, runtime)?;
        Ok(Link { endpoint, agent: self.agent })
    }

    pub async fn close(&self) {
        let _ = self.agent.close().await;
    }
}

/// QUIC over an open path.
pub(super) struct Link {
    pub endpoint: quinn::Endpoint,
    agent: Agent,
}

impl Link {
    /// Says goodbye to the other side and frees the path.
    pub async fn close(self) {
        self.endpoint.close(0u8.into(), b"");
        let _ = tokio::time::timeout(Duration::from_secs(1), self.endpoint.wait_idle()).await;
        let _ = self.agent.close().await;
    }
}

/// Lets QUIC run over an ICE connection.
struct Socket {
    tx: mpsc::Sender<Vec<u8>>,
    rx: Mutex<mpsc::Receiver<io::Result<Vec<u8>>>>,
    _tasks: DropGuard,
}

impl Socket {
    fn new(conn: Arc<dyn Conn + Send + Sync>) -> Self {
        let stop = CancellationToken::new();
        let (tx, mut out) = mpsc::channel::<Vec<u8>>(2048);
        let (input, rx) = mpsc::channel(2048);
        let sender = conn.clone();
        tokio::spawn(stop.clone().run_until_cancelled_owned(async move {
            while let Some(p) = out.recv().await {
                // Like any UDP packet, it may be lost; QUIC copes.
                let _ = sender.send(&p).await;
            }
        }));
        tokio::spawn(stop.clone().run_until_cancelled_owned(async move {
            let mut buf = vec![0; 65536];
            loop {
                let r = conn.recv(&mut buf).await.map(|n| buf[..n].to_vec()).map_err(io::Error::other);
                let failed = r.is_err();
                if input.send(r).await.is_err() || failed {
                    return;
                }
            }
        }));
        Self { tx, rx: Mutex::new(rx), _tasks: stop.drop_guard() }
    }
}

impl fmt::Debug for Socket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ICE")
    }
}

#[derive(Debug)]
struct AlwaysWritable;

impl UdpPoller for AlwaysWritable {
    fn poll_writable(self: Pin<&mut Self>, _: &mut Context) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

impl AsyncUdpSocket for Socket {
    fn create_io_poller(self: Arc<Self>) -> Pin<Box<dyn UdpPoller>> {
        Box::pin(AlwaysWritable)
    }

    fn try_send(&self, t: &Transmit) -> io::Result<()> {
        // A full queue drops the packet, as a network card would.
        let _ = self.tx.try_send(t.contents.to_vec());
        Ok(())
    }

    fn poll_recv(&self, cx: &mut Context, bufs: &mut [IoSliceMut<'_>], meta: &mut [RecvMeta]) -> Poll<io::Result<usize>> {
        let mut rx = self.rx.lock().unwrap();
        let mut n = 0;
        while n < bufs.len().min(meta.len()) {
            match rx.poll_recv(cx) {
                Poll::Ready(Some(Ok(p))) => {
                    let len = p.len().min(bufs[n].len());
                    bufs[n][..len].copy_from_slice(&p[..len]);
                    meta[n] = RecvMeta { addr: PEER, len, stride: len, ecn: None, dst_ip: None };
                    n += 1;
                }
                Poll::Ready(Some(Err(e))) if n == 0 => return Poll::Ready(Err(e)),
                Poll::Ready(None) if n == 0 => return Poll::Ready(Err(io::ErrorKind::NotConnected.into())),
                Poll::Pending if n == 0 => return Poll::Pending,
                _ => break,
            }
        }
        Poll::Ready(Ok(n))
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        Ok(SocketAddr::new(Ipv4Addr::new(192, 0, 2, 2).into(), 1))
    }
}
