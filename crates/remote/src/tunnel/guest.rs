//! The guest's end of a tunnel.

use super::{ALPN, Net, SETUP, answer_mac, guest_proof, ice::{PEER, Path}, packets::{Joiner, Splitter}, tcp_ports, transport, udp, udp_ports};
use crate::{names::pipe, signal::{IceInfo, Msg, Signal}};
use anyhow::{Context, Result, anyhow, bail};
use hmac::Mac;
use quinn::{ClientConfig, Connection, crypto::rustls::QuicClientConfig};
use rustls::{DigitallySignedStruct, SignatureScheme, client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier}, crypto::CryptoProvider, pki_types::{CertificateDer, ServerName, UnixTime}};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, io, net::SocketAddr, sync::{Arc, Mutex}, time::Duration};
use tokio::{io::AsyncWriteExt, net::{TcpListener, UdpSocket}, time::{sleep, timeout}};
use tokio_util::sync::{CancellationToken, DropGuard};

/// Listeners on loopback that Moonlight connects to, and the connection to
/// the host. Dropping it ends the tunnel and frees the ports.
pub(crate) struct TunnelGuest {
    /// Cancelled when the tunnel ends, whoever ends it.
    #[allow(dead_code)]
    pub ended: CancellationToken,
    _guard: DropGuard,
}

impl TunnelGuest {
    /// Opens a tunnel to the host of the room. Once it returns, Moonlight
    /// reaches the host on loopback, on the room's port.
    pub async fn dial(server: &str, secret: &[u8], base: u16, name: &str, net: Net) -> Result<Self> {
        // Listen first: there is no point in reaching the host if Moonlight
        // then cannot reach us.
        let busy = |p: u16| {
            move |e: io::Error| anyhow!("no se puede usar el puerto {p} de este equipo para la sala (¿tienes Sunshine abierto?): {e}")
        };
        let (mut tcp, mut sockets) = (Vec::new(), HashMap::new());
        for p in tcp_ports(base) {
            tcp.push((p, TcpListener::bind((net.listen, p)).await.map_err(busy(p))?));
        }
        for p in udp_ports(base) {
            sockets.insert(p, Arc::new(udp((net.listen, p)).await.map_err(busy(p))?));
        }

        let setup = async {
            let path = Path::gather(&net).await?;
            let answer = match exchange(server, secret, &path.info).await {
                Ok(a) => a,
                Err(e) => {
                    path.close().await;
                    return Err(e);
                }
            };
            let theirs = answer.ice.unwrap_or_default();
            let link = timeout(Duration::from_secs(30), path.connect(&theirs, true, None)).await.ok().and_then(Result::ok);
            let link = link.context(
                "no se pudo abrir un camino hasta el anfitrión: vuestras dos redes bloquean las conexiones entre equipos (pasa a menudo con datos móviles). Probad desde otra red, o que el anfitrión abra los puertos de su router",
            )?;
            let connect = async {
                let c = link.endpoint.connect_with(trusting(&answer.fp)?, PEER, "emuhub")?.await?;
                prove(&c, secret).await.context("el anfitrión rechazó el túnel")?;
                anyhow::Ok(c)
            };
            match connect.await {
                Ok(c) => Ok((link, c)),
                Err(e) => {
                    link.close().await;
                    Err(e.context("no se pudo conectar con el anfitrión por el túnel"))
                }
            }
        };
        let (link, c) = timeout(SETUP, setup).await.map_err(|_| anyhow!("el anfitrión no respondió a tiempo"))??;

        let stop = CancellationToken::new();
        for (port, l) in tcp {
            let name = (port == base && !name.is_empty()).then(|| name.to_string());
            tokio::spawn(stop.clone().run_until_cancelled_owned(accept(l, port, c.clone(), name)));
        }
        tokio::spawn(stop.clone().run_until_cancelled_owned(datagrams(c.clone(), sockets)));
        let (ended, guard) = (stop.clone(), stop.clone().drop_guard());
        tokio::spawn(async move {
            tokio::select! {
                _ = c.closed() => stop.cancel(),
                _ = stop.cancelled() => {}
            }
            link.close().await;
        });
        Ok(Self { ended, _guard: guard })
    }
}

/// Meets the host on the signaling server: sends this guest's ICE details
/// and waits for the host's, checking they really come from it.
async fn exchange(server: &str, secret: &[u8], mine: &IceInfo) -> Result<Msg> {
    let signal = Signal::dial(server, secret, false).await?;
    signal.send(&Msg { kind: "offer".into(), ice: Some(mine.clone()), ..Msg::default() }).await?;
    loop {
        let m = signal.read().await.context("se perdió la conexión con el servidor de salas")?;
        match (m.kind.as_str(), &m.ice) {
            ("error", _) if m.reason == "full" => bail!("la sala está completa"),
            ("error", _) => bail!(NO_HOST),
            ("answer", Some(ice)) => {
                let mac = hex::decode(&m.mac).unwrap_or_default();
                // Anything else is not from someone who knows the secret;
                // keep waiting.
                if answer_mac(secret, &m.fp, &mine.ufrag, &ice.ufrag).verify_slice(&mac).is_ok() {
                    return Ok(m);
                }
            }
            _ => {}
        }
    }
}

pub(super) const NO_HOST: &str = "la sala no está esperando invitados por internet: puede que ya se haya cerrado. Pide al anfitrión la invitación que aparece ahora en su sala";

/// Sends the proof that this guest knows the room's secret and waits for the
/// host to accept it.
async fn prove(c: &Connection, secret: &[u8]) -> Result<()> {
    let hello = [&[0, 0], guest_proof(c, secret)?.finalize().into_bytes().as_slice()].concat();
    let prove = async {
        let (mut tx, mut rx) = c.open_bi().await?;
        tx.write_all(&hello).await?;
        let mut ack = [0];
        rx.read_exact(&mut ack).await?;
        anyhow::Ok(())
    };
    timeout(Duration::from_secs(10), prove).await?
}

async fn accept(l: TcpListener, port: u16, c: Connection, name: Option<String>) {
    loop {
        let Ok((tcp, _)) = l.accept().await else {
            sleep(Duration::from_millis(50)).await;
            continue;
        };
        let (c, name) = (c.clone(), name.clone());
        tokio::spawn(async move {
            let Ok((mut tx, rx)) = c.open_bi().await else { return };
            if tx.write_u16(port).await.is_ok() {
                pipe(tcp, (rx, tx), name.as_deref()).await;
            }
        });
    }
}

async fn datagrams(c: Connection, sockets: HashMap<u16, Arc<UdpSocket>>) {
    // Where Moonlight listens, per port.
    let peers: Arc<Mutex<HashMap<u16, SocketAddr>>> = Arc::default();
    let frames = Arc::new(Splitter::default());
    let mut reads = tokio::task::JoinSet::new();
    for (port, s) in sockets.clone() {
        let (peers, frames, c) = (peers.clone(), frames.clone(), c.clone());
        reads.spawn(async move {
            let mut buf = vec![0; 65536];
            loop {
                match s.recv_from(&mut buf).await {
                    Ok((n, from)) => {
                        peers.lock().unwrap().insert(port, from);
                        frames.send(&c, port, &buf[..n]);
                    }
                    Err(_) => sleep(Duration::from_millis(10)).await,
                }
            }
        });
    }
    let mut joiner = Joiner::default();
    while let Ok(d) = c.read_datagram().await {
        let Some((port, data)) = joiner.add(&d) else { continue };
        let peer = peers.lock().unwrap().get(&port).copied();
        if let (Some(s), Some(to)) = (sockets.get(&port), peer) {
            let _ = s.send_to(&data, to).await;
        }
    }
}

/// Trusts only the certificate with this fingerprint.
fn trusting(fp: &str) -> Result<ClientConfig> {
    let provider = super::provider();
    let mut tls = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pinned { fp: fp.into(), provider }))
        .with_no_client_auth();
    tls.alpn_protocols = vec![ALPN.to_vec()];
    let mut c = ClientConfig::new(Arc::new(QuicClientConfig::try_from(tls)?));
    c.transport_config(transport());
    Ok(c)
}

/// The host's certificate is self-signed; it is trusted by the fingerprint
/// that came signed with the room's secret.
#[derive(Debug)]
struct Pinned {
    fp: String,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self, cert: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if hex::encode(Sha256::digest(cert)) == self.fp {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General("el certificado del anfitrión no coincide".into()))
        }
    }

    fn verify_tls12_signature(
        &self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.2".into()))
    }

    fn verify_tls13_signature(
        &self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}
