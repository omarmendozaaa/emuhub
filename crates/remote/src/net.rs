//! This computer's networks and the ports of Sunshine.

use crate::invite::{Invite, MAX_ADDRS};
use anyhow::{Result, bail};
use std::{net::{IpAddr, Ipv4Addr, SocketAddr}, time::Duration};
use tokio::{net::TcpStream, time::timeout};

const DEFAULT_PORT: u16 = 47989;

/// A base port whose TCP ports are all unused, starting at Sunshine's
/// default so router rules written for it keep working. Ports are probed by
/// connecting rather than listening, which on Windows would raise a firewall
/// prompt for EmuHub itself.
pub(crate) async fn free_port() -> Result<u16> {
    'base: for base in (DEFAULT_PORT..DEFAULT_PORT + 1000).step_by(100) {
        // HTTPS, HTTP, web UI and RTSP.
        for port in [base - 5, base, base + 1, base + 21] {
            let probe = TcpStream::connect((Ipv4Addr::LOCALHOST, port));
            if matches!(timeout(Duration::from_millis(300), probe).await, Ok(Ok(_))) {
                continue 'base;
            }
        }
        return Ok(base);
    }
    bail!("no hay puertos libres para la sala (probados desde el {DEFAULT_PORT})")
}

/// Whether an interface's name says it never leads to another player.
pub(crate) fn is_virtual(name: &str) -> bool {
    let name = name.to_lowercase();
    ["docker", "br-", "veth", "virbr", "lxc", "podman", "vmnet", "vboxnet"].iter().any(|p| name.starts_with(p))
}

/// This computer's IPv4 addresses on real or VPN networks, as many as fit in
/// an invitation.
pub(crate) fn local_addrs() -> Vec<Ipv4Addr> {
    let mut out: Vec<Ipv4Addr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !i.is_loopback() && !is_virtual(&i.name))
        .filter_map(|i| match i.ip() {
            IpAddr::V4(a) if !a.is_link_local() => Some(a),
            _ => None,
        })
        .collect();
    out.truncate(MAX_ADDRS);
    out
}

/// The first address, in the invitation's order, where the host's Sunshine
/// answers, together with the identifier that Sunshine reports.
pub(crate) async fn reachable(i: &Invite) -> Result<(Ipv4Addr, String)> {
    let asks: Vec<_> = i.addrs.iter().map(|a| (*a, tokio::spawn(server_id(SocketAddr::from((*a, i.port)))))).collect();
    for (addr, ask) in asks {
        if let Ok(Some(id)) = ask.await {
            return Ok((addr, id));
        }
    }
    bail!("no se pudo conectar con el anfitrión. Comprueba que su sala sigue abierta y que estáis en la misma red o VPN")
}

/// Asks a Sunshine who it is.
async fn server_id(addr: SocketAddr) -> Option<String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let ask = async {
        let mut c = TcpStream::connect(addr).await.ok()?;
        c.write_all(format!("GET /serverinfo HTTP/1.0\r\nHost: {addr}\r\n\r\n").as_bytes()).await.ok()?;
        let mut b = Vec::new();
        let mut c = c.take(8192);
        while !String::from_utf8_lossy(&b).contains("</root>") && c.read_buf(&mut b).await.unwrap_or(0) > 0 {}
        let body = String::from_utf8_lossy(&b).into_owned();
        xml_field(&body, "hostname")?;
        Some(xml_field(&body, "uniqueid").unwrap_or_default())
    };
    timeout(Duration::from_secs(6), ask).await.ok()?
}

/// The text of the first `<name>` element.
fn xml_field(body: &str, name: &str) -> Option<String> {
    let (_, rest) = body.split_once(&format!("<{name}>"))?;
    Some(rest.split_once(&format!("</{name}>"))?.0.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_xml() {
        let b = "<root><hostname>EmuHub</hostname><uniqueid> AB </uniqueid></root>";
        assert_eq!(xml_field(b, "uniqueid").as_deref(), Some("AB"));
        assert_eq!(xml_field(b, "x"), None);
    }

    #[test]
    fn virtual_networks() {
        assert!(is_virtual("Docker0") && is_virtual("veth12") && !is_virtual("eth0") && !is_virtual("tailscale0"));
    }
}
