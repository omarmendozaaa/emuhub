//! Guests' names. They reach the host through Sunshine's pairing: Moonlight
//! always introduces itself as "roth"; the guest's EmuHub rewrites that in
//! the pairing requests, which travel as plain HTTP, and Sunshine shows the
//! host the name in its list of pending pairings.

use percent::encode;
use std::net::{Ipv4Addr, SocketAddrV4};
use tokio::{io::{self, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader}, net::{TcpListener, TcpStream}};
use tokio_util::sync::{CancellationToken, DropGuard};

const MOONLIGHT: &str = "roth";
const MAX_LEN: usize = 24;

mod percent {
    /// Percent-encodes everything but unreserved characters.
    pub fn encode(s: &str) -> String {
        s.bytes()
            .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
            .collect()
    }
}

/// Makes a player's name fit for the room: printable, single spaced and
/// short. It may come back empty.
pub fn clean_name(s: &str) -> String {
    let s: String = s
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control() && *c != char::REPLACEMENT_CHARACTER)
        .collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    s.chars().take(MAX_LEN).collect::<String>().trim().to_string()
}

/// The player's name until they choose one: their user name on this
/// computer.
pub fn default_name() -> String {
    full_name()
        .into_iter()
        .chain(["USER", "USERNAME"].iter().filter_map(|v| std::env::var(v).ok()))
        .map(|n| clean_name(&n))
        .find(|n| !n.is_empty())
        .unwrap_or_default()
}

/// The person's name in `/etc/passwd`.
#[cfg(unix)]
fn full_name() -> Option<String> {
    let user = std::env::var("USER").ok()?;
    let passwd = std::fs::read_to_string("/etc/passwd").ok()?;
    let line = passwd.lines().find(|l| l.split(':').next() == Some(&user))?;
    line.split(':').nth(4)?.split(',').next().map(str::to_string)
}

#[cfg(not(unix))]
fn full_name() -> Option<String> {
    None
}

/// The name Sunshine got for a pairing, or "" when the guest gave none.
pub(crate) fn guest_name(name: &str) -> String {
    let n = clean_name(name);
    if n == MOONLIGHT { String::new() } else { n }
}

/// Tells apart two guests who chose the same name.
pub(crate) fn unique_name(name: &str, taken: &[String]) -> String {
    let mut out = name.to_string();
    let mut i = 2;
    while !name.is_empty() && taken.contains(&out) {
        out = format!("{name} ({i})");
        i += 1;
    }
    out
}

/// Copies Moonlight's HTTP requests, putting the player's name where
/// Moonlight says "roth".
pub(crate) async fn copy_naming(src: impl AsyncRead + Unpin, dst: &mut (impl AsyncWrite + Unpin), name: &str) -> io::Result<()> {
    let (from, to) = (format!("devicename={MOONLIGHT}&"), format!("devicename={}&", encode(name)));
    let mut src = BufReader::new(src);
    let mut line = Vec::new();
    let mut start = true;
    loop {
        line.clear();
        // Request lines are long (the pairing one carries a certificate),
        // but the name comes right after the path.
        if (&mut src).take(64 << 10).read_until(b'\n', &mut line).await? == 0 {
            return Ok(());
        }
        let at = line.windows(from.len()).position(|w| w == from.as_bytes()).filter(|_| start && line.starts_with(b"GET "));
        if let Some(i) = at {
            line.splice(i..i + from.len(), to.bytes());
        }
        start = line.ends_with(b"\n");
        dst.write_all(&line).await?;
    }
}

/// Copies both ways. Each direction passes its end of stream on, as TCP
/// does. With a name, what comes from `a` is taken for Moonlight's requests.
pub(crate) async fn pipe<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(a: TcpStream, (mut br, mut bw): (R, W), name: Option<&str>) {
    let (mut ar, mut aw) = a.into_split();
    let there = async {
        let _ = match name {
            Some(n) => copy_naming(&mut ar, &mut bw, n).await,
            None => io::copy(&mut ar, &mut bw).await.map(drop),
        };
        let _ = bw.shutdown().await;
    };
    let back = async {
        let _ = io::copy(&mut br, &mut aw).await;
        let _ = aw.shutdown().await;
    };
    tokio::join!(there, back);
}

/// Carries Moonlight's pairing with a host it reaches directly through
/// loopback, so the guest's name can be added on the way. It listens on
/// Sunshine's own HTTP and HTTPS port numbers, which Sunshine tells Moonlight
/// to use. Dropping it stops accepting; open connections finish on their own.
pub(crate) struct PairRelay(#[allow(dead_code)] DropGuard);

impl PairRelay {
    pub async fn start(listen: Ipv4Addr, host: Ipv4Addr, port: u16, name: &str) -> io::Result<Self> {
        let cancel = CancellationToken::new();
        let guard = cancel.clone().drop_guard();
        for p in [port, port - 5] {
            let l = TcpListener::bind((listen, p)).await?;
            let name = (p == port).then(|| name.to_string());
            let target = SocketAddrV4::new(host, p);
            tokio::spawn(cancel.clone().run_until_cancelled_owned(async move {
                while let Ok((c, _)) = l.accept().await {
                    let name = name.clone();
                    tokio::spawn(async move {
                        if let Ok(u) = TcpStream::connect(target).await {
                            pipe(c, u.into_split(), name.as_deref()).await;
                        }
                    });
                }
            }));
        }
        Ok(Self(guard))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_names() {
        for (s, want) in [
            ("  Omar   Mendoza ", "Omar Mendoza"), ("Ana\0\n\tLa\u{7} Grande", "Ana La Grande"), ("🎮 Pepe", "🎮 Pepe"),
            (&"abcdefghij".repeat(4), "abcdefghijabcdefghijabcd"), ("\u{1}\u{2}", ""),
        ] {
            assert_eq!(clean_name(s), want);
        }
        assert_eq!((guest_name("roth"), guest_name(" Ana ")), ("".into(), "Ana".into()));
        assert_eq!(unique_name("Ana", &["Ana".into(), "Ana (2)".into()]), "Ana (3)");
    }

    #[tokio::test]
    async fn names_requests() {
        let cert = "ab".repeat(70_000); // longer than what is read at once
        let input = format!(
            "GET /pair?uniqueid=1&devicename=roth&phrase=getservercert&clientcert={cert} HTTP/1.1\r\nHost: x\r\n\r\n\
             GET /serverinfo?devicename=roth&x=1 HTTP/1.1\r\nUser-Agent: devicename=roth&\r\n\r\n"
        );
        let mut out = Vec::new();
        copy_naming(input.as_bytes(), &mut out, "Ana María 🎮").await.unwrap();
        let named = "devicename=Ana%20Mar%C3%ADa%20%F0%9F%8E%AE&";
        // Headers stay untouched.
        assert_eq!(String::from_utf8(out).unwrap(), input.replacen("devicename=roth&", named, 2));
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn relays_pairing() {
        // A pretend Sunshine that answers with what it gets.
        let (host, listen) = (Ipv4Addr::LOCALHOST, Ipv4Addr::new(127, 0, 0, 2));
        let port = 53489;
        for p in [port, port - 5] {
            let l = TcpListener::bind((host, p)).await.unwrap();
            tokio::spawn(async move {
                while let Ok((c, _)) = l.accept().await {
                    tokio::spawn(async move {
                        let (mut r, mut w) = c.into_split();
                        let _ = io::copy(&mut r, &mut w).await;
                    });
                }
            });
        }
        let _relay = PairRelay::start(listen, host, port, "Ana").await.unwrap();
        for (p, want) in [(port, "devicename=Ana&"), (port - 5, "devicename=roth&")] {
            let mut c = TcpStream::connect((listen, p)).await.unwrap();
            c.write_all(b"GET /pair?devicename=roth&a=1 HTTP/1.1\r\n\r\n").await.unwrap();
            c.shutdown().await.unwrap();
            let mut s = String::new();
            c.read_to_string(&mut s).await.unwrap();
            assert!(s.contains(want), "{s}");
        }
    }
}
