//! The host's end of the tunnels.

use super::{ALPN, Net, SETUP, answer_mac, guest_proof, provider, ice::Path, packets::{Joiner, Splitter}, tcp_ports, transport, udp, udp_ports};
use crate::{host::MAX_GUESTS, names::pipe, signal::{Msg, Signal}};
use anyhow::{Context, Result, bail};
use hmac::Mac;
use quinn::{Connection, RecvStream, SendStream, ServerConfig, crypto::rustls::QuicServerConfig};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, net::Ipv4Addr, sync::{Arc, atomic::{AtomicUsize, Ordering}}, time::{Duration, Instant}};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::{TcpStream, UdpSocket}, time::{sleep, timeout}};
use tokio_util::{sync::{CancellationToken, DropGuard}, task::TaskTracker};

/// Bounds the guests served at once, counting those still connecting.
const MAX_TUNNELS: usize = MAX_GUESTS * 2;

/// Waits in the room on the signaling server and serves a tunnel to each
/// guest who arrives there. Dropping it ends them all.
pub(crate) struct TunnelHost {
    stop: CancellationToken,
    tasks: TaskTracker,
    _guard: DropGuard,
}

struct Room {
    server: String,
    secret: Vec<u8>,
    base: u16,
    net: Net,
    quic: ServerConfig,
    fp: String,
    active: AtomicUsize,
    stop: CancellationToken,
    tasks: TaskTracker,
}

impl TunnelHost {
    /// Joins the room on the server. The first connection is made here, so a
    /// wrong address or key shows up when the room opens; later drops are
    /// retried in the background.
    pub async fn start(server: &str, secret: &[u8], base: u16, net: Net) -> Result<Self> {
        let signal = Signal::dial(server, secret, true).await?;
        let (quic, fp) = identity()?;
        let (stop, tasks) = (CancellationToken::new(), TaskTracker::new());
        let room = Arc::new(Room {
            server: server.into(),
            secret: secret.into(),
            base,
            net,
            quic,
            fp,
            active: AtomicUsize::new(0),
            stop: stop.clone(),
            tasks: tasks.clone(),
        });
        tasks.spawn(async move { room.stay(signal).await });
        Ok(Self { _guard: stop.clone().drop_guard(), stop, tasks })
    }

    /// Leaves the room and ends every tunnel.
    pub async fn close(&self) {
        self.stop.cancel();
        self.tasks.close();
        let _ = timeout(Duration::from_secs(3), self.tasks.wait()).await;
    }
}

/// Makes the host's certificate for one session. The guest trusts it by
/// fingerprint, which reaches it signed with the room's secret.
fn identity() -> Result<(ServerConfig, String)> {
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ED25519)?;
    let cert = rcgen::CertificateParams::default().self_signed(&key)?;
    let fp = hex::encode(Sha256::digest(cert.der()));
    let mut tls = rustls::ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(vec![cert.der().clone()], rustls::pki_types::PrivatePkcs8KeyDer::from(key.serialize_der()).into())?;
    tls.alpn_protocols = vec![ALPN.to_vec()];
    let mut quic = ServerConfig::with_crypto(Arc::new(QuicServerConfig::try_from(tls)?));
    quic.transport_config(transport());
    Ok((quic, fp))
}

impl Room {
    /// Stays connected to the room for as long as it is open.
    async fn stay(self: Arc<Self>, first: Signal) {
        let mut signal = Some(first);
        let mut wait = Duration::from_secs(1);
        loop {
            let start = Instant::now();
            let served = self.stop.run_until_cancelled(self.serve(signal.take())).await;
            let Some(Err(e)) = served else { return };
            log::warn!("salas: {e:#}");
            if start.elapsed() > Duration::from_secs(60) {
                wait = Duration::from_secs(1);
            }
            if self.stop.run_until_cancelled(sleep(wait)).await.is_none() {
                return;
            }
            wait = (wait * 2).min(Duration::from_secs(30));
        }
    }

    /// Listens in the room until the connection drops.
    async fn serve(self: &Arc<Self>, signal: Option<Signal>) -> Result<()> {
        let signal = Arc::new(match signal {
            Some(s) => s,
            None => Signal::dial(&self.server, &self.secret, true).await?,
        });
        let mut ping = tokio::time::interval(Duration::from_secs(30));
        ping.tick().await;
        loop {
            // Cancelling a read loses nothing: messages stay in the stream.
            let m = tokio::select! {
                m = signal.read() => m?,
                _ = ping.tick() => {
                    signal.ping().await?;
                    continue;
                }
            };
            if m.kind != "offer" || m.from.is_empty() || m.ice.is_none() {
                continue;
            }
            if self.active.load(Ordering::SeqCst) >= MAX_TUNNELS {
                signal.send(&Msg { kind: "error".into(), to: m.from, reason: "full".into(), ..Msg::default() }).await?;
                continue;
            }
            self.active.fetch_add(1, Ordering::SeqCst);
            let (room, signal) = (self.clone(), signal.clone());
            self.tasks.spawn(async move {
                if let Err(e) = room.guest(&signal, &m).await {
                    log::warn!("salas: invitado {}: {e:#}", m.from);
                }
                room.active.fetch_sub(1, Ordering::SeqCst);
            });
        }
    }

    /// Answers one guest's offer, waits for it to connect and then forwards
    /// its traffic to Sunshine until either side leaves.
    async fn guest(&self, signal: &Signal, offer: &Msg) -> Result<()> {
        let theirs = offer.ice.as_ref().context("oferta vacía")?;
        let deadline = tokio::time::Instant::now() + SETUP;
        let path = self.until(deadline, Path::gather(&self.net)).await?;
        let mine = path.info.clone();
        let mac = answer_mac(&self.secret, &self.fp, &theirs.ufrag, &mine.ufrag).finalize().into_bytes();
        signal
            .send(&Msg {
                kind: "answer".into(),
                to: offer.from.clone(),
                ice: Some(mine),
                fp: self.fp.clone(),
                mac: hex::encode(mac),
                ..Msg::default()
            })
            .await?;
        let link = self.until(deadline, path.connect(theirs, false, Some(self.quic.clone()))).await?;
        let accepted = self.until(deadline, async {
            let c = link.endpoint.accept().await.context("sin conexión")?.await?;
            if let Err(e) = check_guest(&c, &self.secret).await {
                c.close(1u8.into(), b"unauthorized");
                return Err(e);
            }
            Ok(c)
        });
        let r = match accepted.await {
            Ok(c) => {
                self.stop.run_until_cancelled(forward(&c, self.net.sunshine, self.base)).await;
                Ok(())
            }
            Err(e) => Err(e),
        };
        link.close().await;
        r
    }

    async fn until<T>(&self, deadline: tokio::time::Instant, f: impl Future<Output = Result<T>>) -> Result<T> {
        let f = tokio::time::timeout_at(deadline, f);
        self.stop.run_until_cancelled(f).await.context("sala cerrada")?.context("el invitado no llegó a conectar")?
    }
}

/// Reads the guest's proof that it knows the room's secret, which must come
/// before anything is forwarded.
async fn check_guest(c: &Connection, secret: &[u8]) -> Result<()> {
    let check = async {
        let (mut tx, mut rx) = c.accept_bi().await?;
        let mut hello = [0; 34];
        rx.read_exact(&mut hello).await?;
        if hello[..2] != [0, 0] || guest_proof(c, secret)?.verify_slice(&hello[2..]).is_err() {
            bail!("el invitado no conoce el secreto de la sala");
        }
        tx.write_all(&[1]).await?;
        tx.finish()?;
        Ok(())
    };
    timeout(Duration::from_secs(10), check).await?
}

/// Forwards one guest's tunnel to Sunshine until the guest leaves.
async fn forward(c: &Connection, sunshine: Ipv4Addr, base: u16) {
    let streams = async {
        while let Ok((tx, rx)) = c.accept_bi().await {
            tokio::spawn(stream(tx, rx, sunshine, base));
        }
    };
    let datagrams = async {
        let mut joiner = Joiner::default();
        let frames = Arc::new(Splitter::default());
        // The socket that stands for the guest on each of Sunshine's UDP
        // ports. Sunshine answers to it, and its replies go back through the
        // tunnel.
        let mut sockets: HashMap<u16, (Arc<UdpSocket>, DropGuard)> = HashMap::new();
        while let Ok(d) = c.read_datagram().await {
            let Some((port, data)) = joiner.add(&d) else { continue };
            if !udp_ports(base).contains(&port) {
                continue;
            }
            if let std::collections::hash_map::Entry::Vacant(e) = sockets.entry(port) {
                let Ok(s) = udp((Ipv4Addr::UNSPECIFIED, 0)).await else { continue };
                if s.connect((sunshine, port)).await.is_err() {
                    continue;
                }
                let (s, stop) = (Arc::new(s), CancellationToken::new());
                e.insert((s.clone(), stop.clone().drop_guard()));
                tokio::spawn(stop.run_until_cancelled_owned(replies(s, c.clone(), frames.clone(), port)));
            }
            let _ = sockets[&port].0.send(&data).await;
        }
    };
    tokio::join!(streams, datagrams);
}

async fn replies(s: Arc<UdpSocket>, c: Connection, frames: Arc<Splitter>, port: u16) {
    let mut buf = vec![0; 65536];
    loop {
        match s.recv(&mut buf).await {
            Ok(n) => frames.send(&c, port, &buf[..n]),
            // Refused while Sunshine is not listening yet; keep going.
            Err(_) => sleep(Duration::from_millis(10)).await,
        }
    }
}

async fn stream(mut tx: SendStream, mut rx: RecvStream, sunshine: Ipv4Addr, base: u16) {
    let port = timeout(Duration::from_secs(10), rx.read_u16()).await;
    let Ok(Ok(port)) = port else { return };
    let connect = timeout(Duration::from_secs(5), TcpStream::connect((sunshine, port)));
    match tcp_ports(base).contains(&port) {
        true if let Ok(Ok(c)) = connect.await => pipe(c, (rx, tx), None).await,
        _ => drop(tx.shutdown().await),
    }
}
