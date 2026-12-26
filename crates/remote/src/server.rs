//! Addresses of signaling servers: what the user types in the settings, what
//! travels in an invitation and what EmuHub connects to.
//!
//! The server travels inside the invitation, so guests need no settings of
//! their own. Its key does not: only the host needs it, to open the room.

use crate::invite::bad_code;
use anyhow::{Result, anyhow, bail, ensure};
use sha2::{Digest, Sha256};
use url::Url;

// The packed address is flags, len(host), host. https:// is implied and the
// usual Cloudflare address shrinks to the account's subdomain, which keeps
// codes short.
const INSECURE: u8 = 1 << 0; // http:// rather than https://
const WORKERS: u8 = 1 << 1; // host is <host>.workers.dev
const DEFAULT: u8 = 1 << 2; // host is emuhub-signal.<host>.workers.dev
const WORKERS_DEV: &str = ".workers.dev";
const DEFAULT_NAME: &str = "emuhub-signal.";

/// Validates the address of a signaling server as the user typed it. Empty
/// means none.
pub fn check_server(server: &str) -> Result<()> {
    if !server.trim().is_empty() {
        parse(server)?;
    }
    Ok(())
}

/// Joins a server's address and its key into the address the host dials.
/// The key lets the host open rooms and never leaves this computer.
pub fn with_key(server: &str, key: &str) -> String {
    let (server, key) = (server.trim(), key.trim());
    match Url::parse(server) {
        Ok(mut u) if !key.is_empty() => {
            u.query_pairs_mut().clear().append_pair("key", key);
            u.into()
        }
        _ => server.into(),
    }
}

/// The server's address without its key, as guests get it.
pub(crate) fn public(server: &str) -> String {
    let Ok(mut u) = Url::parse(server.trim()) else { return server.into() };
    u.set_query(None);
    u.set_fragment(None);
    u.into()
}

/// Parses an address and turns it into a WebSocket one.
fn parse(server: &str) -> Result<Url> {
    let mut u = Url::parse(server.trim()).ok().filter(|u| u.has_host()).ok_or_else(|| {
        anyhow!("la dirección del servidor de salas no es válida: debe ser como https://emuhub-signal.tu-cuenta.workers.dev")
    })?;
    let scheme = match u.scheme() {
        "https" | "wss" => "wss",
        "http" | "ws" => "ws",
        _ => bail!("la dirección del servidor de salas debe empezar por https://"),
    };
    let _ = u.set_scheme(scheme);
    Ok(u)
}

/// The WebSocket address of one room. Only the host sends the server's key:
/// guests are let in by knowing the room's name.
pub(crate) fn room_url(server: &str, secret: &[u8], host: bool) -> Result<String> {
    let mut u = parse(server)?;
    let key = u.query_pairs().find(|(k, _)| k == "key").map(|(_, v)| v.into_owned()).filter(|k| host && !k.is_empty());
    let path = format!("{}/v1/rooms/{}", u.path().trim_end_matches('/'), room_key(secret));
    u.set_path(&path);
    u.set_fragment(None);
    let mut q = u.query_pairs_mut();
    q.clear();
    if let Some(k) = key {
        q.append_pair("key", &k);
    }
    q.append_pair("role", if host { "host" } else { "guest" });
    drop(q);
    Ok(u.into())
}

/// The room's name on the server. It is a hash, so the server never learns
/// the secret that authenticates the tunnel.
fn room_key(secret: &[u8]) -> String {
    let sum = Sha256::new().chain_update(b"emuhub-room\0").chain_update(secret).finalize();
    hex::encode(&sum[..16])
}

pub(crate) fn pack(server: &str) -> Result<Vec<u8>> {
    let u = parse(server)?;
    let mut flags = if u.scheme() == "ws" { INSECURE } else { 0 };
    let mut host = u.host_str().unwrap_or_default().to_lowercase();
    if let Some(p) = u.port() {
        host += &format!(":{p}");
    }
    let path = u.path().trim_end_matches('/');
    if let Some(account) = host.strip_suffix(WORKERS_DEV).filter(|_| path.is_empty()) {
        flags |= WORKERS;
        match account.strip_prefix(DEFAULT_NAME).filter(|r| !r.is_empty()) {
            Some(rest) => {
                flags |= DEFAULT;
                host = rest.into();
            }
            None => host = account.into(),
        }
    } else {
        host += path;
    }
    ensure!(host.len() <= 255, "la dirección del servidor de salas es demasiado larga");
    Ok([&[flags, host.len() as u8], host.as_bytes()].concat())
}

/// Reads a packed address that takes the whole of `b`.
pub(crate) fn unpack(b: &[u8]) -> Result<String> {
    let [flags, len, host @ ..] = b else { return Err(bad_code()) };
    if *len == 0 || host.len() != *len as usize || flags & !(INSECURE | WORKERS | DEFAULT) != 0 {
        return Err(bad_code());
    }
    let host = std::str::from_utf8(host).map_err(|_| bad_code())?;
    let host = match (flags & DEFAULT != 0, flags & WORKERS != 0) {
        (true, _) => format!("{DEFAULT_NAME}{host}{WORKERS_DEV}"),
        (_, true) => format!("{host}{WORKERS_DEV}"),
        _ => host.into(),
    };
    let server = format!("{}://{host}", if flags & INSECURE != 0 { "http" } else { "https" });
    parse(&server).map_err(|_| bad_code())?;
    Ok(server)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_stay_with_the_host() {
        assert_eq!(with_key("https://x.workers.dev", "k&1"), "https://x.workers.dev/?key=k%261");
        assert_eq!(with_key(" https://x.workers.dev ", ""), "https://x.workers.dev");
        assert_eq!(with_key("", "k"), "");
        assert_eq!(public(" https://x.workers.dev/?key=s3creto#x"), "https://x.workers.dev/");
        let secret = b"12345678";
        let room = format!("/v1/rooms/{}", room_key(secret));
        for (server, host, want) in [
            ("https://a.workers.dev", true, format!("wss://a.workers.dev{room}?role=host")),
            (" https://a.workers.dev/?key=x%2By#f ", true, format!("wss://a.workers.dev{room}?key=x%2By&role=host")),
            ("https://a.workers.dev/?key=x", false, format!("wss://a.workers.dev{room}?role=guest")),
            ("http://127.0.0.1:8787/", true, format!("ws://127.0.0.1:8787{room}?role=host")),
        ] {
            assert_eq!(room_url(server, secret, host).unwrap(), want);
        }
    }

    #[test]
    fn checks_addresses() {
        assert!(check_server("  ").is_ok() && check_server("https://a.workers.dev").is_ok());
        for bad in ["emuhub-signal.workers.dev", "ftp://a.dev", "https://"] {
            assert!(check_server(bad).is_err(), "{bad}");
        }
    }
}
