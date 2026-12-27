//! Invitations: a link or a code with everything a guest needs to reach and
//! pair with a host. The format is the one EmuHub 0.2 uses.

use crate::server;
use anyhow::{Result, anyhow, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use std::net::Ipv4Addr;
use url::Url;

/// Everything a guest needs to reach a host. The host shares it over any
/// chat.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Invite {
    /// Addresses to try, in order of preference.
    pub addrs: Vec<Ipv4Addr>,
    /// Sunshine's base (HTTP) port.
    pub port: u16,
    /// Four digits, valid for this session only.
    pub pin: String,
    /// How to meet the host on a signaling server, when it has one.
    pub tunnel: Option<Meeting>,
}

/// Where to set up a tunnel to the host.
#[derive(Debug, Clone, PartialEq)]
pub struct Meeting {
    /// Names the room on the server and authenticates the tunnel.
    pub secret: [u8; SECRET_LEN],
    /// The server's address, without its key.
    pub server: String,
}

pub(crate) const SECRET_LEN: usize = 8;
pub(crate) const MAX_ADDRS: usize = 6;
const VERSION: u8 = 2;
const PREFIX: &str = "EH";
/// Where an invitation sits in a room link and in the one that opens EmuHub.
const LINK_PATH: &str = "/j/";
const LINK_SCHEME: &str = "emuhub://join/";
/// Crockford's alphabet: no I, L, O or U, so codes survive being read aloud.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

pub(crate) fn bad_code() -> anyhow::Error {
    anyhow!("la invitación no es válida; cópiala de nuevo")
}

impl Invite {
    /// What the host sends: a link to the room when it has a signaling
    /// server, which opens EmuHub straight into the room, or else a code.
    pub fn share(&self) -> Result<String> {
        if self.tunnel.is_some() { self.link() } else { self.encode() }
    }

    /// Renders the invitation as a code like `EH-1A2B-3C4D-…`.
    pub fn encode(&self) -> Result<String> {
        let raw = base32(&self.payload()?);
        let groups = raw.as_bytes().chunks(4).map(|c| std::str::from_utf8(c).unwrap_or_default());
        Ok(std::iter::once(PREFIX).chain(groups).collect::<Vec<_>>().join("-"))
    }

    /// Renders the invitation as a link to the page the signaling server
    /// serves at `/j/`: it opens EmuHub through the `emuhub://` scheme, or
    /// tells the guest what to do. The link carries the whole invitation, so
    /// nothing is stored on the server.
    pub fn link(&self) -> Result<String> {
        let t = self.tunnel.as_ref().ok_or_else(|| anyhow!("solo las salas con servidor tienen enlace"))?;
        let token = URL_SAFE_NO_PAD.encode(self.payload()?);
        let mut u = Url::parse(&server::public(&t.server))?;
        let path = format!("{}{LINK_PATH}{token}", u.path().trim_end_matches('/'));
        u.set_path(&path);
        Ok(u.into())
    }

    fn payload(&self) -> Result<Vec<u8>> {
        ensure!((1..=MAX_ADDRS).contains(&self.addrs.len()), "la invitación necesita entre 1 y {MAX_ADDRS} direcciones");
        ensure!(self.pin.len() == 4 && self.pin.bytes().all(|b| b.is_ascii_digit()), "el PIN debe tener 4 dígitos");
        let mut b = vec![VERSION];
        b.extend(self.port.to_be_bytes());
        b.extend(self.pin.parse::<u16>()?.to_be_bytes());
        b.push(self.addrs.len() as u8);
        for a in &self.addrs {
            b.extend(a.octets());
        }
        if let Some(t) = &self.tunnel {
            b.extend(t.secret);
            b.extend(server::pack(&t.server)?);
        }
        b.push(checksum(&b));
        Ok(b)
    }

    /// Reads an invitation: `EH-…` codes, `https://…/j/…` room links and the
    /// `emuhub://join/…` links they open.
    pub fn decode(s: &str) -> Result<Self> {
        let s = s.trim();
        match link_token(s) {
            Some(t) if !t.get(..2).is_some_and(|p| p.eq_ignore_ascii_case(PREFIX)) => {
                parse(&URL_SAFE_NO_PAD.decode(t).map_err(|_| bad_code())?)
            }
            Some(t) => decode_code(&t),
            None => decode_code(s),
        }
    }
}

/// Finds the invitation in a room link or an `emuhub://` one.
fn link_token(s: &str) -> Option<String> {
    let token = if s.get(..LINK_SCHEME.len()).is_some_and(|p| p.eq_ignore_ascii_case(LINK_SCHEME)) {
        s[LINK_SCHEME.len()..].to_string()
    } else {
        let u = Url::parse(s).ok()?;
        let i = u.path().rfind(LINK_PATH)?;
        u.path()[i + LINK_PATH.len()..].to_string()
    };
    Some(token.split(['?', '#']).next()?.trim_matches(['/', ' ']).to_string())
}

/// Parses a code, forgiving spaces, dashes, lower case and the letters
/// people confuse with digits.
fn decode_code(code: &str) -> Result<Invite> {
    let s: String = code.chars().filter(|c| !c.is_whitespace() && *c != '-').map(|c| c.to_ascii_uppercase()).collect();
    let s = s.strip_prefix(PREFIX).ok_or_else(bad_code)?;
    let (mut acc, mut bits, mut out) = (0u32, 0, Vec::new());
    for c in s.chars() {
        let c = match c {
            'O' => '0',
            'I' | 'L' => '1',
            'U' => 'V',
            c => c,
        };
        let v = ALPHABET.iter().position(|a| *a as char == c).ok_or_else(bad_code)?;
        acc = acc << 5 | v as u32;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    parse(&out)
}

fn base32(b: &[u8]) -> String {
    let (mut acc, mut bits, mut out) = (0u32, 0, String::new());
    for x in b {
        acc = acc << 8 | *x as u32;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(ALPHABET[(acc >> bits & 31) as usize] as char);
        }
        acc &= (1 << bits) - 1;
    }
    if bits > 0 {
        out.push(ALPHABET[(acc << (5 - bits) & 31) as usize] as char);
    }
    out
}

fn parse(b: &[u8]) -> Result<Invite> {
    let Some((sum, body)) = b.split_last().filter(|(sum, body)| body.len() >= 6 && checksum(body) == **sum) else {
        return Err(bad_code());
    };
    let _ = sum;
    ensure!(body[0] == VERSION, "la invitación es de otra versión de EmuHub; actualizad los dos a la misma");
    let n = body[5] as usize;
    let end = 6 + 4 * n;
    if n == 0 || n > MAX_ADDRS || body.len() < end {
        return Err(bad_code());
    }
    let port = u16::from_be_bytes([body[1], body[2]]);
    let pin = format!("{:04}", u16::from_be_bytes([body[3], body[4]]));
    if port == 0 || pin.len() != 4 {
        return Err(bad_code());
    }
    let tunnel = match body[end..].split_first_chunk::<SECRET_LEN>() {
        Some((secret, server)) => Some(Meeting { secret: *secret, server: server::unpack(server)? }),
        None if body.len() == end => None,
        None => return Err(bad_code()),
    };
    let addrs = body[6..end].as_chunks::<4>().0.iter().map(|c| Ipv4Addr::from(*c)).collect();
    Ok(Invite { addrs, port, pin, tunnel })
}

/// Catches typos; it is not a security measure.
fn checksum(b: &[u8]) -> u8 {
    b.iter().enumerate().fold(0x5a, |s: u8, (i, c)| s.rotate_left(1) ^ c.wrapping_add(i as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invite(addrs: &[&str], pin: &str, server: Option<&str>) -> Invite {
        Invite {
            addrs: addrs.iter().map(|a| a.parse().unwrap()).collect(),
            port: 47989,
            pin: pin.into(),
            tunnel: server.map(|s| Meeting { secret: [1, 2, 3, 4, 5, 6, 7, 8], server: s.into() }),
        }
    }

    #[test]
    fn round_trips() {
        for i in [
            invite(&["192.168.1.20"], "0007", None),
            invite(&["192.168.1.20", "100.64.0.3", "203.0.113.9"], "9999", None),
            invite(&["192.168.1.20"], "0420", Some("https://emuhub-signal.omar.workers.dev")),
            invite(&["192.168.1.20"], "0420", Some("https://salas.workers.dev")),
            invite(&["10.0.0.2"], "0420", Some("http://127.0.0.1:8787/emuhub")),
        ] {
            let code = i.encode().unwrap();
            assert!(code.starts_with("EH-"));
            assert_eq!(Invite::decode(&code).unwrap(), i);
            // Codes survive being retyped by hand.
            let messy = format!(" {}\n", code.replace('-', " ").to_lowercase().replace('0', "o").replace('1', "l"));
            assert_eq!(Invite::decode(&messy).unwrap(), i, "{messy}");
        }
    }

    /// Written by EmuHub 0.2.1, whose rooms these must open.
    #[test]
    fn reads_0_2_invitations() {
        let want = invite(&["192.168.18.12", "100.101.102.103"], "0420", Some("https://emuhub-signal.omar.workers.dev"));
        let link = include_str!("../tests/v02_link.txt").trim();
        assert_eq!(Invite::decode(link).unwrap(), want);
        assert_eq!(want.share().unwrap(), link);
        assert_eq!(want.encode().unwrap(), include_str!("../tests/v02_code.txt").trim());
    }

    #[test]
    fn links() {
        let i = invite(&["192.168.18.12"], "0420", Some("https://emuhub-signal.omar.workers.dev"));
        let link = i.share().unwrap();
        let token = link.strip_prefix("https://emuhub-signal.omar.workers.dev/j/").unwrap();
        for s in [
            format!("  {link}\n"), format!("{link}/"), format!("{link}?utm_source=chat#x"), format!("emuhub://join/{token}"),
            format!("EMUHUB://join/{token}/"), format!("emuhub://join/{}", i.encode().unwrap()),
        ] {
            assert_eq!(Invite::decode(&s).unwrap(), i, "{s}");
        }
        let path = invite(&["10.0.0.2"], "0420", Some("http://127.0.0.1:8787/emuhub"));
        let l = path.link().unwrap();
        assert!(l.starts_with("http://127.0.0.1:8787/emuhub/j/"));
        assert_eq!(Invite::decode(&l).unwrap(), path);
        // The key never travels.
        let key = invite(&["10.0.0.2"], "0420", Some("https://a.workers.dev/?key=s3creto")).link().unwrap();
        assert!(!key.contains("s3creto"));
        assert_eq!(Invite::decode(&key).unwrap().tunnel.unwrap().server, "https://a.workers.dev");
        for bad in [&link[..link.len() - 3], "https://example.com/", "emuhub://join/", "https://x.dev/j/!!!!"] {
            assert!(Invite::decode(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn refuses_damage() {
        let code = invite(&["10.0.0.2"], "1234", None).encode().unwrap();
        let (cut, last) = code.split_at(code.len() - 1);
        let typo = format!("{cut}{}", if last == "7" { '8' } else { '7' });
        for bad in ["", "hola", "ñandú", "EH-", &code[..code.len() - 2], &typo, &code.replace("EH", "XX")] {
            assert!(Invite::decode(bad).is_err(), "{bad}");
        }
        assert!(invite(&[], "1234", None).encode().is_err());
        assert!(invite(&["10.0.0.2"], "12a4", None).encode().is_err());
    }
}
