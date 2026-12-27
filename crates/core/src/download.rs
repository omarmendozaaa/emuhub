//! Fetching files over HTTP. Large ones resume where they were cut short and
//! are checked against their size and SHA-256 before being handed over.

use anyhow::{Context, Result, anyhow, bail};
use sha2::{Digest, Sha256};
use std::{fs::File, io::{Read, Seek, SeekFrom, Write}, path::Path, sync::LazyLock, time::Duration};
use ureq::{Agent, http::StatusCode, tls::{RootCerts, TlsConfig}};

/// Longest wait for the next bytes of a download; without it a dropped
/// connection hangs forever.
const STALL: Duration = Duration::from_secs(60);

static AGENT: LazyLock<Agent> = LazyLock::new(|| {
    Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .user_agent("EmuHub")
        // The certificates this computer trusts, as its browsers do.
        .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build())
        .build()
        .into()
});

/// Fetches a small document, without waiting long for it.
pub fn get(url: &str, limit: u64) -> Result<Vec<u8>> {
    let mut resp = AGENT
        .get(url)
        .config()
        .timeout_global(Some(Duration::from_secs(25)))
        .build()
        .call()
        .context("no se pudo conectar")?;
    if resp.status() != StatusCode::OK {
        bail!("HTTP {}", resp.status().as_u16());
    }
    Ok(resp.body_mut().with_config().limit(limit).read_to_vec()?)
}

/// Downloads `url` into `dst`. The data goes to `dst.part` first, so a
/// download cut short continues the next time; `dst` only appears once its
/// size and SHA-256 match. `progress` gets the bytes so far.
pub fn file(url: &str, dst: &Path, size: u64, sha: &str, mut progress: impl FnMut(u64)) -> Result<()> {
    file_while(url, dst, size, sha, |n| {
        progress(n);
        true
    })
}

/// The same, for as long as `progress` says so. What there is when it says no
/// is kept for the next time.
pub fn file_while(url: &str, dst: &Path, size: u64, sha: &str, mut progress: impl FnMut(u64) -> bool) -> Result<()> {
    let sha = sha.trim_start_matches("sha256:").to_lowercase();
    if size == 0 || sha.len() != 64 {
        bail!("descarga sin tamaño o suma de comprobación");
    }
    let mut part = dst.as_os_str().to_owned();
    part.push(".part");
    let part = Path::new(&part);
    fetch(url, part, size, &mut progress)?;
    if sha256(part)? != sha {
        let _ = std::fs::remove_file(part);
        bail!("el archivo descargado está dañado (la suma de comprobación no coincide); vuelve a intentarlo");
    }
    Ok(std::fs::rename(part, dst)?)
}

fn fetch(url: &str, part: &Path, size: u64, progress: &mut dyn FnMut(u64) -> bool) -> Result<()> {
    let mut f = File::options().create(true).append(false).truncate(false).write(true).open(part)?;
    let mut have = f.seek(SeekFrom::End(0))?;
    if have == size {
        return Ok(());
    }
    if have > size {
        have = 0;
    }
    let mut req = AGENT.get(url).config().timeout_recv_body(None).build();
    if have > 0 {
        req = req.header("Range", format!("bytes={have}-"));
    }
    let resp = req.call().context("no se pudo descargar")?;
    match resp.status().as_u16() {
        206 if have > 0 => {}
        200 => have = 0, // the server ignored the range: start over
        404 => bail!("el archivo no está publicado (HTTP 404)"),
        n => bail!("el servidor respondió HTTP {n}"),
    }
    f.set_len(have)?;
    f.seek(SeekFrom::Start(have))?;

    // Reading happens apart so a stalled connection can be given up on.
    let (tx, rx) = std::sync::mpsc::sync_channel(8);
    let mut body = resp.into_body().into_reader();
    std::thread::spawn(move || {
        loop {
            let mut buf = vec![0; 128 << 10];
            let r = body.read(&mut buf).map(|n| {
                buf.truncate(n);
                buf
            });
            let last = !matches!(&r, Ok(b) if !b.is_empty());
            if tx.send(r).is_err() || last {
                return;
            }
        }
    });
    let mut done = have;
    while done < size {
        let chunk = rx
            .recv_timeout(STALL)
            .map_err(|_| anyhow!("la descarga se quedó parada; vuelve a intentarlo y seguirá donde se quedó"))?
            .context("no se pudo descargar")?;
        if chunk.is_empty() {
            bail!("la descarga se cortó; vuelve a intentarlo y seguirá donde se quedó");
        }
        if chunk.len() as u64 > size - done {
            bail!("el servidor envió más datos de los esperados");
        }
        f.write_all(&chunk)?;
        done += chunk.len() as u64;
        if !progress(done) {
            f.sync_all()?;
            bail!("la descarga se detuvo");
        }
    }
    Ok(f.sync_all()?)
}

/// The size and SHA-256 GitHub gives now for a file of a release, for the
/// projects that publish every version at the same address.
pub fn published(url: &str) -> Result<(u64, String)> {
    #[derive(serde::Deserialize)]
    struct Release {
        assets: Vec<Asset>,
    }
    #[derive(serde::Deserialize)]
    struct Asset {
        name: String,
        size: u64,
        digest: Option<String>,
    }
    let (api, name) = release_api(url).context("no se sabe la suma de comprobación del archivo")?;
    let r: Release = serde_json::from_slice(&get(&api, 4 << 20).context("no se pudo preguntar a GitHub por la versión actual")?)?;
    let a = r.assets.into_iter().find(|a| a.name == name).with_context(|| format!("{name} ya no está publicado"))?;
    let sha = a.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")).context("GitHub no da la suma de comprobación del archivo")?;
    Ok((a.size, sha.to_string()))
}

/// Where GitHub describes the release a file is in, and the file's name.
fn release_api(url: &str) -> Option<(String, &str)> {
    let parts: Vec<&str> = url.strip_prefix("https://github.com/")?.split('/').collect();
    let [owner, repo, "releases", "download", tag, name] = parts[..] else { return None };
    Some((format!("https://api.github.com/repos/{owner}/{repo}/releases/tags/{tag}"), name))
}

/// The size of a file that is not going to be downloaded.
pub fn size(url: &str) -> Result<u64> {
    let r = AGENT.head(url).config().timeout_global(Some(Duration::from_secs(40))).build().call().context("no se pudo conectar")?;
    if r.status() != StatusCode::OK {
        bail!("HTTP {}", r.status().as_u16());
    }
    let n = r.headers().get("content-length").and_then(|v| v.to_str().ok()?.parse().ok());
    n.context("sin tamaño")
}

/// The hex SHA-256 of a file.
pub fn sha256(path: &Path) -> Result<String> {
    let mut h = Sha256::new();
    std::io::copy(&mut File::open(path)?, &mut h)?;
    Ok(hex::encode(h.finalize()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::{io::{BufRead, BufReader}, net::TcpListener};

    #[test]
    fn asks_the_right_release() {
        let url = "https://github.com/a/b/releases/download/latest/c.AppImage";
        assert_eq!(release_api(url), Some(("https://api.github.com/repos/a/b/releases/tags/latest".into(), "c.AppImage")));
        assert_eq!(release_api("https://github.com/a/b/archive/c.zip"), None);
    }

    /// A tiny HTTP server: `f` gets the path and the Range start.
    pub(crate) fn serve(f: impl Fn(&str, Option<usize>) -> (u16, Vec<u8>) + Send + 'static) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                let mut lines = BufReader::new(s.try_clone().unwrap()).lines().map_while(Result::ok);
                let Some(first) = lines.next() else { continue };
                let mut range = None;
                for l in lines.take_while(|l| !l.is_empty()) {
                    if let Some(r) = l.to_lowercase().strip_prefix("range: bytes=") {
                        range = r.trim_end_matches('-').parse().ok();
                    }
                }
                let (code, body) = f(first.split(' ').nth(1).unwrap_or("/"), range);
                let _ = write!(s, "HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(&body);
            }
        });
        base
    }

    #[test]
    fn resumes_and_verifies() {
        let data: Vec<u8> = (0..300_000u32).map(|i| i as u8).collect();
        let sha = hex::encode(Sha256::digest(&data));
        let body = data.clone();
        let base = serve(move |p, r| match (p, r) {
            ("/f", Some(n)) => (206, body[n..].to_vec()),
            ("/f", None) => (200, body.clone()),
            _ => (404, vec![]),
        });
        let d = tempfile::tempdir().unwrap();
        let dst = d.path().join("out");
        std::fs::write(d.path().join("out.part"), &data[..1000]).unwrap();
        let mut last = 0;
        file(&format!("{base}/f"), &dst, data.len() as u64, &sha, |n| last = n).unwrap();
        assert_eq!(std::fs::read(&dst).unwrap(), data);
        assert_eq!(last, data.len() as u64);

        let bad = file(&format!("{base}/f"), &d.path().join("bad"), data.len() as u64, &"0".repeat(64), |_| {});
        assert!(bad.unwrap_err().to_string().contains("dañado"));
        assert!(!d.path().join("bad").exists() && !d.path().join("bad.part").exists());
        assert!(file(&format!("{base}/x"), &dst, 5, &sha, |_| {}).unwrap_err().to_string().contains("404"));
    }
}
