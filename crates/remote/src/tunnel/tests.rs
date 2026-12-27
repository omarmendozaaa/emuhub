//! A whole tunnel on one computer, with a signaling server and a Sunshine
//! that echoes.

use super::{*, guest::NO_HOST};
use futures_util::{SinkExt, StreamExt};
use std::{collections::HashMap, sync::Mutex};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::{TcpListener, TcpStream, UdpSocket}, sync::mpsc, time::timeout};
use tokio_tungstenite::tungstenite::{Message, handshake::server::{ErrorResponse, Request, Response}};

fn net() -> Net {
    Net { listen: Ipv4Addr::new(127, 0, 0, 2), stun: vec![], loopback: true, ..Net::default() }
}

type Out = mpsc::UnboundedSender<Message>;
#[derive(Default)]
struct Rooms {
    hosts: HashMap<String, Out>,
    guests: HashMap<String, Out>,
}

// The ports are fixed, and under the ones systems hand out to anybody: from
// 32768 on in Linux and from 49152 on in the others.

/// Mirrors the Worker in `signal/` closely enough for tests.
async fn fake_signal(key: &'static str) -> String {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let rooms: Arc<Mutex<Rooms>> = Arc::default();
    tokio::spawn(async move {
        for n in 0..u32::MAX {
            let (c, _) = l.accept().await.unwrap();
            let rooms = rooms.clone();
            tokio::spawn(async move {
                let mut uri = None;
                #[allow(clippy::result_large_err)]
                let check = |r: &Request, ok: Response| {
                    let q = r.uri().query().unwrap_or_default().to_string();
                    uri = Some((r.uri().path().to_string(), q.contains("role=host")));
                    if q.contains("role=host") && !q.split('&').any(|p| p == format!("key={key}")) {
                        let mut e = ErrorResponse::new(None);
                        *e.status_mut() = tokio_tungstenite::tungstenite::http::StatusCode::FORBIDDEN;
                        return Err(e);
                    }
                    Ok(ok)
                };
                let Ok(ws) = tokio_tungstenite::accept_hdr_async(c, check).await else { return };
                let (path, host) = uri.unwrap();
                let (mut tx, mut rx) = ws.split();
                let (out, mut queue) = mpsc::unbounded_channel();
                tokio::spawn(async move {
                    while let Some(m) = queue.recv().await {
                        let _ = tx.send(m).await;
                    }
                });
                let id = format!("g{n}");
                {
                    let mut r = rooms.lock().unwrap();
                    if host {
                        r.hosts.insert(path.clone(), out);
                    } else {
                        if !r.hosts.contains_key(&path) {
                            let _ = out.send(Message::text(r#"{"type":"error","reason":"nohost"}"#));
                        }
                        r.guests.insert(id.clone(), out);
                    }
                }
                while let Some(Ok(Message::Text(t))) = rx.next().await {
                    let Ok(mut m) = serde_json::from_str::<serde_json::Value>(&t) else { continue };
                    let r = rooms.lock().unwrap();
                    let to = if host {
                        r.guests.get(m["to"].as_str().unwrap_or_default())
                    } else {
                        m["from"] = id.clone().into();
                        r.hosts.get(&path)
                    };
                    if let Some(to) = to {
                        let _ = to.send(Message::text(m.to_string()));
                    }
                }
                let mut r = rooms.lock().unwrap();
                if host {
                    r.hosts.remove(&path);
                }
            });
        }
    });
    format!("http://{addr}")
}

/// Stands in for Sunshine: every port sends back what it gets.
async fn echo_sunshine(base: u16) {
    for p in tcp_ports(base) {
        let l = TcpListener::bind(("127.0.0.1", p)).await.unwrap();
        tokio::spawn(async move {
            while let Ok((c, _)) = l.accept().await {
                tokio::spawn(async move {
                    let (mut r, mut w) = c.into_split();
                    let _ = tokio::io::copy(&mut r, &mut w).await;
                });
            }
        });
    }
    for p in udp_ports(base) {
        let s = UdpSocket::bind(("127.0.0.1", p)).await.unwrap();
        tokio::spawn(async move {
            let mut b = vec![0; 65536];
            while let Ok((n, from)) = s.recv_from(&mut b).await {
                let _ = s.send_to(&b[..n], from).await;
            }
        });
    }
}

/// Plays Moonlight against the guest's end of a tunnel.
pub(super) async fn play(base: u16) {
    let to = net().listen;
    // TCP, including passing on the end of the stream.
    for p in tcp_ports(base) {
        let (mut r, mut w) = TcpStream::connect((to, p)).await.unwrap().into_split();
        let msg = vec![p as u8; 100_000];
        let sent = msg.clone();
        tokio::spawn(async move {
            w.write_all(&sent).await.unwrap();
            w.shutdown().await.unwrap();
        });
        let mut got = Vec::new();
        timeout(Duration::from_secs(10), r.read_to_end(&mut got)).await.unwrap().unwrap();
        assert!(got == msg, "tcp {p}: {} bytes back", got.len());
    }
    // Pairing requests on the HTTP port carry the guest's name.
    let mut c = TcpStream::connect((to, base)).await.unwrap();
    c.write_all(b"GET /pair?devicename=roth&x=1 HTTP/1.1\r\n\r\n").await.unwrap();
    c.shutdown().await.unwrap();
    let mut got = String::new();
    c.read_to_string(&mut got).await.unwrap();
    assert!(got.contains("devicename=Ana&"), "{got}");
    // The web UI is not forwarded.
    assert!(TcpStream::connect((to, base + 1)).await.is_err());
    // UDP, with packets that need splitting.
    for p in udp_ports(base) {
        let s = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        s.connect((to, p)).await.unwrap();
        let msg = vec![p as u8; 3000];
        let mut buf = vec![0; 65536];
        let mut ok = false;
        for _ in 0..10 {
            s.send(&msg).await.unwrap();
            if let Ok(Ok(n)) = timeout(Duration::from_millis(500), s.recv(&mut buf)).await {
                ok = buf[..n] == msg;
                break;
            }
        }
        assert!(ok, "udp {p}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn tunnel() {
    // Against a real Worker: EMUHUB_SIGNAL_URL=http://127.0.0.1:8787/?key=…
    let host_server = match std::env::var("EMUHUB_SIGNAL_URL") {
        Ok(s) => s,
        Err(_) => fake_signal("k").await + "/?key=k",
    };
    let server = crate::server::public(&host_server);
    let base = 22489;
    echo_sunshine(base).await;
    let secret: [u8; 8] = rand::random();
    let dial = |secret: [u8; 8], base| {
        let server = server.clone();
        async move { TunnelGuest::dial(&server, &secret, base, "Ana", net()).await }
    };

    // Nobody is hosting this room yet.
    assert_eq!(dial(secret, base).await.err().unwrap().to_string(), NO_HOST);
    let host = TunnelHost::start(&host_server, &secret, base, net()).await.unwrap();
    let g = dial(secret, base).await.unwrap();
    play(base).await;
    // A guest with the wrong secret lands in another room.
    let mut other = secret;
    other[0] ^= 1;
    assert_eq!(dial(other, base + 100).await.err().unwrap().to_string(), NO_HOST);

    // Closing the room ends the guest's tunnel, and its ports are free again.
    host.close().await;
    timeout(Duration::from_secs(10), g.ended.cancelled()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    TcpListener::bind((net().listen, base)).await.unwrap();
}

#[tokio::test]
async fn server_key() {
    let server = fake_signal("s3creto").await;
    let start = |s: String| async move { TunnelHost::start(&s, b"12345678", 22789, net()).await };
    assert!(start(server.clone()).await.err().unwrap().to_string().contains("clave"));
    assert!(start(server.clone() + "/?key=otra").await.err().unwrap().to_string().contains("clave"));
    let _host = start(server.clone() + "/?key=s3creto").await.unwrap();
    // Guests need no key, only the room's name.
    crate::signal::Signal::dial(&server, b"12345678", false).await.unwrap();
}

/// One end of a tunnel for trying it against another version: `EMUHUB_END`
/// is `host` or `guest`, with `EMUHUB_SIGNAL_URL` and a fixed secret.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the other end"]
async fn interop() {
    let (server, base, secret) = (std::env::var("EMUHUB_SIGNAL_URL").unwrap(), 24489, b"interop!");
    if std::env::var("EMUHUB_END").unwrap() == "host" {
        echo_sunshine(base).await;
        let _h = TunnelHost::start(&server, secret, base, net()).await.unwrap();
        tokio::time::sleep(Duration::from_secs(20)).await;
    } else {
        let _g = TunnelGuest::dial(&crate::server::public(&server), secret, base, "Ana", net()).await.unwrap();
        play(base).await;
    }
}
