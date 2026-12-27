//! Joining a room with Moonlight.

use crate::{Cancel, block_on, host::APP, invite::Invite, names::{PairRelay, clean_name}, net, runtime, tools::{Tool, finish}, tunnel::{Net, TunnelGuest}};
use anyhow::{Context, Result, bail};
use std::{net::Ipv4Addr, path::Path, process::Stdio, sync::{Arc, Mutex}, time::Duration};
use tokio::{io::AsyncReadExt, time::timeout};
use tokio_util::sync::CancellationToken;

/// Configures joining a room.
pub struct GuestOptions {
    pub moonlight: Tool,
    /// 1080p instead of 720p; needs a faster connection on both sides.
    pub hd: bool,
    /// How the host sees this guest. Empty leaves it to the host, who shows
    /// "Invitado N".
    pub name: String,
    /// Reports progress in words.
    pub status: Box<dyn Fn(&str) + Send + Sync>,
}

/// A Moonlight session connected to a host. Dropping it closes the stream.
pub struct Guest {
    stop: CancellationToken,
    ended: CancellationToken,
    error: Arc<Mutex<Option<String>>>,
}

impl Guest {
    /// Reaches the host named by the invitation, pairs with its PIN and
    /// starts streaming. It returns once Moonlight is running.
    pub fn join(code: &str, opts: GuestOptions, cancel: &Cancel) -> Result<Self> {
        let invite = Invite::decode(code)?;
        block_on(cancel, Self::connect(invite, opts))
    }

    async fn connect(invite: Invite, opts: GuestOptions) -> Result<Self> {
        let status = &opts.status;
        let name = clean_name(&opts.name);
        let port = invite.port;
        status("Buscando la sala…");
        let (addr, id, tunnel) = match (net::reachable(&invite).await, &invite.tunnel) {
            (Ok((addr, id)), _) => (addr, id, None),
            (Err(e), None) => bail!("{e:#}. Para jugar desde otra red, el anfitrión necesita un servidor de salas en Ajustes → Jugar con amigos"),
            // No direct way in: meet the host on its signaling server.
            (Err(_), Some(m)) => {
                status("Abriendo un túnel hasta el anfitrión…");
                let t = TunnelGuest::dial(&m.server, &m.secret, port, &name, Net::default()).await?;
                let here = Invite { addrs: vec![Ipv4Addr::LOCALHOST], ..invite.clone() };
                let (addr, id) = net::reachable(&here).await?;
                (addr, id, Some(t))
            }
        };
        let host = format!("{addr}:{port}");
        forget_old_rooms(&opts.moonlight, &id).context("no se pudo preparar Moonlight")?;

        // A guest who comes back in the same session is still paired.
        if !paired(&opts.moonlight, &host).await {
            status("Emparejando con el anfitrión…");
            // Through the tunnel the name is added on the way already.
            // Reaching the host directly, pairing goes through a relay on
            // loopback that adds it; Moonlight then streams from the host's
            // own address.
            let relay = match name.is_empty() || tunnel.is_some() {
                true => None,
                false => PairRelay::start(Ipv4Addr::LOCALHOST, addr, port, &name).await.ok(),
            };
            let with = if relay.is_some() { format!("127.0.0.1:{port}") } else { host.clone() };
            let pair = ["pair", &with, "--pin", &invite.pin];
            let out = tokio::select! {
                out = run(&opts.moonlight, &pair, 45) => out,
                // Once paired it only waits for someone to press OK: there is
                // no need to.
                _ = noted(&opts.moonlight, &id) => None,
            };
            drop(relay);
            // Moonlight exits with 0 either way, so ask the host.
            if !paired(&opts.moonlight, &host).await {
                bail!(
                    "esa invitación es de una sala que ya se cerró, o la sala está completa. Pide al anfitrión la que aparece ahora en su sala\n{}",
                    last_lines(&out.unwrap_or_default(), 2)
                );
            }
        }

        status("Conectando…");
        // The host is playing too, so its speakers must keep sounding.
        let mut args = vec!["stream", &host, APP, "--no-quit-after", "--audio-on-host", "--display-mode", "fullscreen", "--fps", "60"];
        args.extend(if opts.hd { ["--1080", "--bitrate", "20000"] } else { ["--720", "--bitrate", "10000"] });
        let mut child = command(&opts.moonlight, &args)?.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        let output = Arc::new(Mutex::new(Vec::new()));
        collect(child.stdout.take(), output.clone());
        collect(child.stderr.take(), output.clone());
        let g = Self { stop: CancellationToken::new(), ended: CancellationToken::new(), error: Arc::default() };
        let (stop, ended, error) = (g.stop.clone(), g.ended.clone().drop_guard(), g.error.clone());
        tokio::spawn(async move {
            let _ended = ended;
            let _tunnel = tunnel;
            match stop.run_until_cancelled(child.wait()).await {
                None => finish(&mut child).await,
                Some(Ok(s)) if s.success() => {}
                Some(r) => {
                    let why = r.map_or_else(|e| e.to_string(), |s| s.to_string());
                    // Give what it wrote last time to arrive.
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    *error.lock().unwrap() = Some(format!("{why}\n{}", last_lines(&output.lock().unwrap(), 3)));
                }
            }
        });
        Ok(g)
    }

    /// Whether Moonlight has closed, and its last words if it failed.
    pub fn ended(&self) -> Option<Option<String>> {
        self.ended.is_cancelled().then(|| self.error.lock().unwrap().clone())
    }

    /// Closes the stream and waits for it.
    pub fn close(self) {
        self.stop.cancel();
        let _ = runtime().block_on(async { timeout(Duration::from_secs(6), self.ended.cancelled()).await });
    }
}

impl Drop for Guest {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

fn command(t: &Tool, args: &[&str]) -> Result<tokio::process::Command> {
    let mut c = t.command(args, &[], None).context("no se encuentra Moonlight")?;
    c.kill_on_drop(true);
    Ok(c)
}

async fn run(t: &Tool, args: &[&str], seconds: u64) -> Option<Vec<u8>> {
    let out = command(t, args).ok()?.output();
    let o = timeout(Duration::from_secs(seconds), out).await.ok()?.ok()?;
    Some([o.stdout, o.stderr].concat())
}

/// Whether the host lists its apps to this Moonlight, which it only does for
/// paired clients.
async fn paired(t: &Tool, host: &str) -> bool {
    let out = run(t, &["list", host], 12).await.unwrap_or_default();
    String::from_utf8_lossy(&out).lines().any(|l| l.trim() == APP)
}

/// Waits until Moonlight has written down that it paired with a room, where
/// it can be told.
async fn noted(t: &Tool, id: &str) {
    let Some(file) = t.moonlight_settings() else { return std::future::pending().await };
    loop {
        tokio::time::sleep(Duration::from_millis(400)).await;
        if tokio::fs::read_to_string(&file).await.is_ok_and(|s| knows(&s, id)) {
            // It may still be writing something else.
            return tokio::time::sleep(Duration::from_millis(600)).await;
        }
    }
}

/// Whether Moonlight's settings have the certificate of a room, which it
/// only keeps once paired.
fn knows(settings: &str, id: &str) -> bool {
    let hosts = settings.lines().map(str::trim).filter_map(|l| l.split_once('\\'));
    let is = |x: &str| x.strip_prefix("uuid=").is_some_and(|u| u.eq_ignore_ascii_case(id));
    let has = |x: &str| x.strip_prefix("srvcert=").is_some_and(|c| c.contains("CERTIFICATE"));
    let ids: Vec<&str> = hosts.clone().filter(|h| is(h.1)).map(|h| h.0).collect();
    hosts.into_iter().any(|h| ids.contains(&h.0) && has(h.1))
}

/// Keeps the end of a program's output.
fn collect(from: Option<impl AsyncReadExt + Unpin + Send + 'static>, to: Arc<Mutex<Vec<u8>>>) {
    let Some(mut from) = from else { return };
    tokio::spawn(async move {
        let mut buf = [0; 4096];
        while let Ok(n @ 1..) = from.read(&mut buf).await {
            let mut to = to.lock().unwrap();
            to.extend(&buf[..n]);
            let extra = to.len().saturating_sub(4096);
            to.drain(..extra);
        }
    });
}

fn last_lines(b: &[u8], n: usize) -> String {
    let s = String::from_utf8_lossy(b);
    let lines: Vec<&str> = s.trim().lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// Makes Moonlight forget the rooms of other days. Every room has a new
/// identifier, and Moonlight cannot connect to an address it remembers under
/// a different one: it waits half a minute and then fails. The room being
/// joined stays, so a guest who comes back is still paired, and so do the
/// computers the user added.
fn forget_old_rooms(t: &Tool, current: &str) -> Result<()> {
    if let Some(file) = t.moonlight_settings() {
        return forget_in_file(&file, current);
    }
    #[cfg(windows)]
    forget_in_registry(current)?;
    Ok(())
}

fn forget_in_file(file: &Path, current: &str) -> Result<()> {
    let Ok(text) = std::fs::read_to_string(file) else { return Ok(()) };
    if let Some(new) = without_old_rooms(&text, current) {
        std::fs::write(file, new)?;
    }
    Ok(())
}

/// Moonlight's settings without old rooms, or `None` if there are none. Its
/// hosts are a Qt array: `1\hostname=…`, `1\uuid=…`, …, `size=1`.
fn without_old_rooms(text: &str, current: &str) -> Option<String> {
    let host_line = |l: &str| -> Option<(usize, String)> {
        let (n, rest) = l.split_once('\\')?;
        Some((n.parse().ok()?, rest.to_string()))
    };
    let mut in_hosts = false;
    let mut hosts: Vec<(usize, String)> = Vec::new();
    let mut other = String::new();
    let mut at = None;
    for line in text.split_inclusive('\n') {
        let l = line.trim();
        if l.starts_with('[') {
            in_hosts = l.eq_ignore_ascii_case("[hosts]");
        }
        if !in_hosts {
            other += line;
        } else if let Some(h) = host_line(l) {
            hosts.push(h);
        } else if at.is_none() {
            at = Some(other.len());
        }
    }
    let value = |n: usize, key: &str| {
        hosts.iter().find_map(|(m, l)| l.strip_prefix(key)?.strip_prefix('=').filter(|_| *m == n)).unwrap_or_default()
    };
    let mut ids: Vec<usize> = hosts.iter().map(|h| h.0).collect();
    ids.sort();
    ids.dedup();
    let old = |n: &usize| value(*n, "hostname") == APP && !value(*n, "uuid").eq_ignore_ascii_case(current);
    if !ids.iter().any(old) {
        return None;
    }
    let kept: Vec<usize> = ids.into_iter().filter(|n| !old(n)).collect();
    let mut section = String::new();
    if !kept.is_empty() {
        section += "[hosts]\n";
        for (i, n) in kept.iter().enumerate() {
            for (_, l) in hosts.iter().filter(|(m, _)| m == n) {
                section += &format!("{}\\{l}\n", i + 1);
            }
        }
        section += &format!("size={}\n\n", kept.len());
    }
    other.insert_str(at?, &section);
    Some(other)
}

/// The same for a Moonlight installed on Windows, which uses the registry.
#[cfg(windows)]
fn forget_in_registry(current: &str) -> Result<()> {
    use winreg::{RegKey, enums::{HKEY_CURRENT_USER, KEY_ALL_ACCESS}};
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let path = r"Software\Moonlight Game Streaming Project\Moonlight\hosts";
    let Ok(hosts) = user.open_subkey_with_flags(path, KEY_ALL_ACCESS) else { return Ok(()) };
    let size: u32 = hosts.get_value("size").unwrap_or(0);
    let mut kept = 0;
    for i in 1..=size {
        let Ok(k) = hosts.open_subkey(i.to_string()) else { continue };
        let text = |name: &str| k.get_value::<String, _>(name).unwrap_or_default();
        if text("hostname") == APP && !text("uuid").eq_ignore_ascii_case(current) {
            hosts.delete_subkey_all(i.to_string())?;
            continue;
        }
        kept += 1;
        if kept != i {
            let (to, _) = hosts.create_subkey(kept.to_string())?;
            k.copy_tree("", &to)?;
            hosts.delete_subkey_all(i.to_string())?;
        }
    }
    if kept != size {
        hosts.set_value("size", &kept)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GENERAL: &str = "[General]\nuniqueid=abc\n\n";
    const AFTER: &str = "[other]\nkey=1\n";

    #[test]
    fn forgets_only_old_rooms() {
        let room = |n: usize, id: &str| format!("{n}\\hostname=EmuHub\n{n}\\uuid={id}\n{n}\\apps\\size=1\n");
        let mine = |n: usize| format!("{n}\\hostname=Salon\n{n}\\uuid=SSS\n");
        let file = |hosts: &str, size: usize| format!("{GENERAL}[hosts]\n{hosts}size={size}\n\n{AFTER}");
        // Only the current room, or only the user's computers: untouched.
        assert_eq!(without_old_rooms(&file(&room(1, "AAAA"), 1), "aaaa"), None);
        assert_eq!(without_old_rooms(&file(&mine(1), 1), "aaaa"), None);
        assert_eq!(without_old_rooms(&format!("{GENERAL}{AFTER}"), "aaaa"), None);
        // The last old room takes the section with it.
        assert_eq!(without_old_rooms(&file(&room(1, "AAAA"), 1), "BBBB").unwrap(), format!("{GENERAL}{AFTER}"));
        // The rest move up.
        let before = file(&(room(1, "AAAA") + &mine(2) + &room(3, "CCCC") + &room(4, "BBBB")), 4);
        assert_eq!(without_old_rooms(&before, "BBBB").unwrap(), file(&(mine(1) + &room(2, "BBBB")), 2));
    }

    #[test]
    fn notices_the_pairing() {
        let host = |n: usize, id: &str, cert: &str| format!("{n}\\hostname=EmuHub\n{n}\\srvcert={cert}\n{n}\\uuid={id}\n");
        let cert = "@ByteArray(-----BEGIN CERTIFICATE-----)";
        let text = format!("{GENERAL}[hosts]\n{}{}size=2\n", host(1, "AAAA", "@ByteArray()"), host(2, "BBBB", cert));
        assert!(knows(&text, "bbbb") && !knows(&text, "aaaa") && !knows(&text, "cccc"));
    }

    #[test]
    fn output() {
        assert_eq!(last_lines(b"a\nb\nc\n", 2), "b\nc");
        assert_eq!(last_lines(b"", 2), "");
    }
}
