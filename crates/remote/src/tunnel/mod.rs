//! The tunnel carries a room between players on different networks, without
//! opening ports on any router or firewall.
//!
//! Both sides meet on the signaling server, exchange the addresses their NATs
//! give them (ICE, with public STUN servers) and send UDP to each other at
//! the same time, which opens a path through both NATs. A QUIC connection
//! over that path then carries Sunshine's ports: TCP ports as streams and UDP
//! ports as datagrams. On the guest's computer EmuHub listens on the same
//! port numbers on loopback, so Moonlight connects to 127.0.0.1 and neither
//! Sunshine nor Moonlight know about the tunnel.
//!
//! Two NATs that both change port per destination (symmetric NAT, common on
//! mobile data) cannot be traversed this way; the guest then gets an error.
//!
//! What travels is the same as in EmuHub 0.2, so either side can be one.

mod guest;
mod host;
mod ice;
mod packets;

pub(crate) use guest::TunnelGuest;
pub(crate) use host::TunnelHost;

use anyhow::Result;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::{net::Ipv4Addr, sync::Arc, time::Duration};

const ALPN: &[u8] = b"emuhub-tunnel/1";
/// How long each side has to reach the other.
const SETUP: Duration = Duration::from_secs(45);

/// The addresses each end uses. Tests change them so both fit on one
/// computer.
#[derive(Debug, Clone)]
pub(crate) struct Net {
    /// Where the host's Sunshine is.
    pub sunshine: Ipv4Addr,
    /// Where the guest's Moonlight finds it.
    pub listen: Ipv4Addr,
    /// Servers that tell each side its address as seen from the internet.
    pub stun: Vec<&'static str>,
    pub loopback: bool,
}

impl Default for Net {
    fn default() -> Self {
        Self {
            sunshine: Ipv4Addr::LOCALHOST,
            listen: Ipv4Addr::LOCALHOST,
            stun: vec!["stun:stun.l.google.com:19302", "stun:stun.cloudflare.com:3478"],
            loopback: false,
        }
    }
}

/// Sunshine's TCP ports that Moonlight uses: HTTPS, HTTP and RTSP. The web
/// UI (base + 1) stays off the tunnel.
fn tcp_ports(base: u16) -> [u16; 3] {
    [base - 5, base, base + 21]
}

/// Sunshine's video, control and audio ports.
fn udp_ports(base: u16) -> [u16; 3] {
    [base + 9, base + 10, base + 11]
}

fn mac(secret: &[u8], parts: &[&[u8]]) -> Hmac<Sha256> {
    let mut m = Hmac::<Sha256>::new_from_slice(secret).expect("any key length");
    for p in parts {
        m.update(p);
        m.update(&[0]);
    }
    m
}

/// Signs the host's answer, tying it to the guest who asked.
fn answer_mac(secret: &[u8], fp: &str, guest_ufrag: &str, host_ufrag: &str) -> Hmac<Sha256> {
    mac(secret, &[b"answer", fp.as_bytes(), guest_ufrag.as_bytes(), host_ufrag.as_bytes()])
}

/// What the guest sends first to show it knows the room's secret. It is
/// bound to this TLS session, so it cannot be replayed on another one.
fn guest_proof(c: &quinn::Connection, secret: &[u8]) -> Result<Hmac<Sha256>> {
    let mut ekm = [0; 32];
    c.export_keying_material(&mut ekm, b"emuhub tunnel", b"").map_err(|_| anyhow::anyhow!("TLS sin material de clave"))?;
    Ok(mac(secret, &[b"guest", &ekm]))
}

/// The cryptography of rooms. More than one is compiled in, so it has to be
/// chosen every time; ring also builds everywhere without more tools. It has
/// no post-quantum key exchange, nor does it matter for a game's video.
#[allow(deprecated)]
pub(crate) fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn transport() -> Arc<quinn::TransportConfig> {
    let mut t = quinn::TransportConfig::default();
    t.keep_alive_interval(Some(Duration::from_secs(5)))
        .max_idle_timeout(Some(Duration::from_secs(20).try_into().expect("in range")))
        .datagram_receive_buffer_size(Some(4 << 20))
        .datagram_send_buffer_size(4 << 20);
    Arc::new(t)
}

/// A UDP socket with room for the bursts a video keyframe makes.
async fn udp(addr: (Ipv4Addr, u16)) -> std::io::Result<tokio::net::UdpSocket> {
    let s = tokio::net::UdpSocket::bind(addr).await?;
    let sock = socket2::SockRef::from(&s);
    let _ = sock.set_recv_buffer_size(4 << 20);
    let _ = sock.set_send_buffer_size(4 << 20);
    Ok(s)
}

#[cfg(all(test, target_os = "linux"))]
mod tests;
