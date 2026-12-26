//! The signaling server (see `signal/`), where a guest and a host meet to
//! set up a tunnel.

use crate::server;
use anyhow::{Context, Result, anyhow, bail};
use futures_util::{SinkExt, StreamExt, stream::{SplitSink, SplitStream}};
use rustls::ClientConfig;
use rustls_platform_verifier::BuilderVerifierExt;
use serde::{Deserialize, Serialize};
use std::{sync::Arc, time::Duration};
use tokio::{net::TcpStream, sync::Mutex, time::timeout};
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream, connect_async_tls_with_config, tungstenite::{Error, Message, client::IntoClientRequest, http::{HeaderValue, StatusCode}, protocol::WebSocketConfig}};

/// Everything that travels through the server, which adds `from` to a
/// guest's messages and routes the host's by `to`.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Msg {
    /// `offer`, `answer` or `error`.
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub from: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub to: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ice: Option<IceInfo>,
    /// The host certificate's fingerprint.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub fp: String,
    /// Proves the answer comes from the host.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub mac: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub reason: String,
}

/// One side's ICE credentials and candidates.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub(crate) struct IceInfo {
    pub ufrag: String,
    pub pwd: String,
    pub candidates: Vec<String>,
}

/// Trusts the certificates this computer trusts.
fn tls() -> Result<Arc<ClientConfig>> {
    let tls = ClientConfig::builder_with_provider(crate::tunnel::provider());
    Ok(Arc::new(tls.with_safe_default_protocol_versions()?.with_platform_verifier()?.with_no_client_auth()))
}

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// A WebSocket to one room on the server.
pub(crate) struct Signal {
    tx: Mutex<SplitSink<Ws, Message>>,
    rx: Mutex<SplitStream<Ws>>,
}

impl Signal {
    pub async fn dial(server: &str, secret: &[u8], host: bool) -> Result<Self> {
        let mut req = server::room_url(server, secret, host)?.into_client_request()?;
        req.headers_mut().insert("User-Agent", HeaderValue::from_static("emuhub"));
        let config = WebSocketConfig::default().max_message_size(Some(64 << 10));
        let dial = connect_async_tls_with_config(req, Some(config), true, Some(Connector::Rustls(tls()?)));
        let ws = match timeout(Duration::from_secs(10), dial).await.map_err(|_| anyhow!("el servidor de salas no responde"))? {
            Ok((ws, _)) => ws,
            Err(Error::Http(r)) => match r.status() {
                StatusCode::FORBIDDEN => bail!("el servidor de salas rechazó la clave: revísala en Ajustes → Jugar con amigos"),
                s if s.is_client_error() || s.is_success() || s.is_redirection() => {
                    bail!("la dirección de Ajustes → Jugar con amigos no es un servidor de salas de EmuHub")
                }
                s => bail!("el servidor de salas respondió {s}"),
            },
            Err(e) => return Err(e).context("no se pudo contactar con el servidor de salas"),
        };
        let (tx, rx) = ws.split();
        Ok(Self { tx: Mutex::new(tx), rx: Mutex::new(rx) })
    }

    pub async fn send(&self, m: &Msg) -> Result<()> {
        self.write(serde_json::to_string(m)?).await
    }

    /// Keeps the connection from being dropped as idle. The server answers
    /// "pong" without waking up.
    pub async fn ping(&self) -> Result<()> {
        self.write("ping".into()).await
    }

    async fn write(&self, s: String) -> Result<()> {
        let mut tx = self.tx.lock().await;
        Ok(timeout(Duration::from_secs(10), tx.send(Message::text(s))).await??)
    }

    /// The next message, skipping pongs and anything unreadable.
    pub async fn read(&self) -> Result<Msg> {
        let mut rx = self.rx.lock().await;
        while let Some(m) = rx.next().await {
            if let Message::Text(t) = m?
                && let Ok(m) = serde_json::from_str::<Msg>(&t)
            {
                return Ok(m);
            }
        }
        bail!("el servidor de salas cerró la conexión")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn encrypts() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = format!("https://{}/?key=x", l.local_addr().unwrap());
        // What a TLS client says first, before anything answers.
        let hello = tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            s.readable().await.unwrap();
            let mut b = [0; 1];
            s.try_read(&mut b).map(|_| b[0])
        });
        assert!(Signal::dial(&server, b"secreto!", true).await.is_err());
        assert_eq!(hello.await.unwrap().unwrap(), 0x16);
    }
}
