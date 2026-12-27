//! EmuHub's signaling server.
//!
//! Each room is a Durable Object named after its key: a hash of the secret in
//! the invitation, so the server cannot pose as anyone (messages are signed
//! with that secret). The host keeps a WebSocket open while the room exists;
//! each guest opens another, sends an offer and receives the host's answer.
//! The server only passes them on.
//!
//! It uses the hibernation API: open but silent WebSockets cost neither CPU
//! time nor duration.

mod rules;

use rules::Route;
use serde_json::{Value, json};
use worker::*;

const MAX_MESSAGE: usize = 16 * 1024;
const MAX_GUESTS: usize = 16;
const HTML: &str = include_str!("invite.html");
const DOWNLOAD: &str = "https://github.com/omarmendozaaa/emuhub/releases/latest";

#[event(fetch)]
async fn fetch(req: Request, env: Env, _: Context) -> Result<Response> {
    let url = req.url()?;
    let room = match rules::route(url.path()) {
        Route::Home => return Response::ok("EmuHub signaling server\n"),
        Route::Unknown => return Response::error("EmuHub signaling server\n", 404),
        Route::BadInvite => return Response::error("Enlace de sala no válido\n", 404),
        // The whole invitation is in the address: nothing is kept here. It
        // asks for no key, since the page only opens EmuHub.
        Route::Invite(token) => return invite_page(token),
        Route::BadRoom => return Response::error("bad room\n", 400),
        Route::Room(key) => key.to_string(),
    };
    if req.headers().get("Upgrade")?.as_deref() != Some("websocket") {
        return Response::error("expected websocket\n", 426);
    }
    let role = role(&url);
    if role != "host" && role != "guest" {
        return Response::error("bad role\n", 400);
    }
    // With a key set (wrangler secret put ACCESS_KEY), only who has it opens
    // rooms. Guests do not need it: they can only talk to a room with a host,
    // and to find it they need its name, a hash of the invitation's secret.
    let expected = env.secret("ACCESS_KEY").map(|k| k.to_string()).unwrap_or_default();
    let given = query(&url, "key");
    if role == "host" && !expected.is_empty() && !rules::same_key(&given, &expected) {
        return Response::error("forbidden\n", 403);
    }
    env.durable_object("ROOMS")?.get_by_name(&room)?.fetch_with_request(req).await
}

fn query(url: &Url, name: &str) -> String {
    url.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned()).unwrap_or_default()
}

fn role(url: &Url) -> String {
    query(url, "role")
}

/// The page that opens EmuHub with `emuhub://join/…` and, when it is not
/// installed or the browser does not open it, explains what to do.
fn invite_page(token: &str) -> Result<Response> {
    let html = HTML.replace("{app}", &format!("emuhub://join/{token}")).replace("{download}", DOWNLOAD);
    let headers = Headers::from_iter([
        ("content-type", "text/html; charset=utf-8"),
        ("cache-control", "no-store"),
        ("referrer-policy", "no-referrer"),
        ("x-content-type-options", "nosniff"),
        ("content-security-policy", "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"),
    ]);
    Ok(Response::from_html(html)?.with_headers(headers))
}

/// A room: its host and the guests waiting for an answer.
#[durable_object]
pub struct Room {
    state: State,
}

impl DurableObject for Room {
    fn new(state: State, _: Env) -> Self {
        // Answers the pings that keep the connection alive without waking up.
        if let Ok(pair) = WebSocketRequestResponsePair::new("ping", "pong") {
            state.set_websocket_auto_response(&pair);
        }
        Self { state }
    }

    async fn fetch(&self, req: Request) -> Result<Response> {
        let pair = WebSocketPair::new()?;
        let server = pair.server;
        if role(&req.url()?) == "host" {
            // A host that reconnects takes the place of its old connection.
            for old in self.state.get_websockets_with_tag("host") {
                close(&old, 4000, "replaced");
            }
            self.state.accept_websocket_with_tags(&server, &["host"]);
        } else {
            let mut id = [0; 16];
            getrandom::fill(&mut id).map_err(|e| Error::RustError(e.to_string()))?;
            let id: String = id.iter().map(|b| format!("{b:02x}")).collect();
            self.state.accept_websocket_with_tags(&server, &["guest", &guest_tag(&id)]);
            server.serialize_attachment(&id)?;
            if self.state.get_websockets_with_tag("host").is_empty() {
                refuse(&server, "nohost", 4004, "no host");
            } else if self.state.get_websockets_with_tag("guest").len() > MAX_GUESTS {
                refuse(&server, "full", 4029, "full");
            }
        }
        Response::from_websocket(pair.client)
    }

    async fn websocket_message(&self, ws: WebSocket, message: WebSocketIncomingMessage) -> Result<()> {
        let text = match message {
            WebSocketIncomingMessage::String(s) if s.len() <= MAX_MESSAGE => s,
            _ => {
                close(&ws, 1009, "too big");
                return Ok(());
            }
        };
        let Ok(Value::Object(mut msg)) = serde_json::from_str::<Value>(&text) else { return Ok(()) };
        if self.is_host(&ws) {
            // From the host to one guest.
            if let Some(to) = msg.get("to").and_then(Value::as_str) {
                for guest in self.state.get_websockets_with_tag(&guest_tag(to)) {
                    let _ = guest.send_with_str(&text);
                }
            }
            return Ok(());
        }
        // From a guest to the host, saying which one.
        let Some(id) = ws.deserialize_attachment::<String>()? else { return Ok(()) };
        msg.insert("from".into(), id.into());
        msg.remove("to");
        let text = Value::Object(msg).to_string();
        for host in self.state.get_websockets_with_tag("host") {
            let _ = host.send_with_str(&text);
        }
        Ok(())
    }

    async fn websocket_close(&self, ws: WebSocket, code: usize, reason: String, _: bool) -> Result<()> {
        let was_host = self.is_host(&ws);
        close(&ws, code as u16, &reason);
        let another = self.state.get_websockets_with_tag("host").iter().any(|h| h != &ws);
        if was_host && !another {
            // The guests still waiting will get no answer.
            for guest in self.state.get_websockets_with_tag("guest") {
                refuse(&guest, "nohost", 4004, "no host");
            }
        }
        Ok(())
    }

    async fn websocket_error(&self, ws: WebSocket, _: Error) -> Result<()> {
        close(&ws, 1011, "error");
        Ok(())
    }
}

impl Room {
    fn is_host(&self, ws: &WebSocket) -> bool {
        self.state.get_tags(ws).iter().any(|t| t == "host")
    }
}

fn guest_tag(id: &str) -> String {
    format!("g:{id}")
}

fn refuse(ws: &WebSocket, reason: &str, code: u16, text: &str) {
    let _ = ws.send_with_str(json!({ "type": "error", "reason": reason }).to_string());
    close(ws, code, text);
}

/// Closes a WebSocket, which may already be closed or have been closed with
/// a code that cannot be sent (1005, 1006).
fn close(ws: &WebSocket, code: u16, reason: &str) {
    let _ = ws.close(Some(code), Some(reason));
}
