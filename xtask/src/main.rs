//! Builds and publishes EmuHub's releases.
//!
//!     cargo xtask dist linux-amd64      program for one platform, in dist/
//!     cargo xtask publish v0.3.0        dist/ to that tag's GitHub release
//!     cargo xtask packages              checks what EmuHub downloads for users
//!
//! CI does both for Linux and Windows. macOS is built by hand on a Mac:
//! `dist darwin-arm64`, then `publish` with the same tag, which adds it to
//! the release.
//!
//! The version comes from `EMUHUB_VERSION` or, failing that, from a `v*` tag
//! on the current commit. Without either it is a development build, which
//! does not update itself.

use anyhow::{Context, Result, bail, ensure};
use emuhub_core::{download, packages::List, update::{ASSETS, File, Release, parse_version}};
use sha2::{Digest, Sha256};
use std::{env, fs, io, path::{Path, PathBuf}, process::Command};

/// Each platform and the Rust target that builds it.
const TARGETS: [(&str, &str); 4] = [
    ("linux-amd64", "x86_64-unknown-linux-gnu"),
    ("windows-amd64", "x86_64-pc-windows-msvc"),
    ("darwin-arm64", "aarch64-apple-darwin"),
    ("darwin-amd64", "x86_64-apple-darwin"),
];

fn main() -> Result<()> {
    env::set_current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join(".."))?;
    let args: Vec<String> = env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["dist", platform] => dist(platform),
        ["publish", tag] => publish(tag),
        ["packages"] => packages(),
        _ => bail!("uso: cargo xtask dist <{}> | publish <vX.Y.Z> | packages", TARGETS.map(|t| t.0).join("|")),
    }
}

fn repo() -> String {
    env::var("EMUHUB_REPO").ok().filter(|r| !r.is_empty()).unwrap_or("omarmendozaaa/emuhub".into())
}

fn run(c: &mut Command) -> Result<()> {
    let s = c.status().with_context(|| format!("no se pudo ejecutar {c:?}"))?;
    ensure!(s.success(), "{c:?} falló");
    Ok(())
}

/// What a command prints, or nothing if it fails.
fn output(c: &mut Command) -> Option<String> {
    let o = c.output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn version() -> Option<String> {
    let given = env::var("EMUHUB_VERSION").ok().filter(|v| !v.is_empty());
    given.or_else(|| output(Command::new("git").args(["describe", "--tags", "--exact-match", "--match", "v*"])))
}

fn dist(platform: &str) -> Result<()> {
    let target = TARGETS.iter().find(|t| t.0 == platform).context("plataforma desconocida")?.1;
    // What MinGW links crashes as soon as Windows loads it somewhere other
    // than where it asked, which is nearly always; Wine does not show it.
    ensure!(cfg!(windows) || !platform.starts_with("windows"), "el programa de Windows se compila en Windows");
    let asset = ASSETS.iter().find(|a| a.0 == platform).context("plataforma sin nombre")?.1;
    let version = version();
    println!("EmuHub {} para {platform}", version.as_deref().unwrap_or("de desarrollo"));
    let mut build = Command::new("cargo");
    build.args(["build", "--release", "--locked", "--package", "emuhub", "--target", target]);
    build.env("EMUHUB_RELEASES", format!("https://github.com/{}", repo()));
    match &version {
        Some(v) => {
            let v3 = parse_version(v).context("la versión debe ser como v1.2.3")?;
            let ours = env!("CARGO_PKG_VERSION");
            ensure!(v3.map(|n| n.to_string()).join(".") == ours, "la versión {v} no es la de Cargo.toml ({ours})");
            build.env("EMUHUB_VERSION", v)
        }
        None => build.env_remove("EMUHUB_VERSION"),
    };
    if target.ends_with("msvc") {
        // Otherwise it needs a Visual C++ that not every Windows has.
        build.env("RUSTFLAGS", "-C target-feature=+crt-static");
    }
    run(&mut build)?;

    let built = env::var_os("CARGO_TARGET_DIR").map_or("target".into(), PathBuf::from).join(target).join("release");
    let out = Path::new("dist").join(asset);
    fs::create_dir_all("dist")?;
    if platform.starts_with("darwin") {
        bundle(&built, &out)?;
    } else {
        fs::copy(built.join(if platform.starts_with("windows") { "emuhub.exe" } else { "emuhub" }), &out)?;
    }
    println!("{} ({:.1} MB)", out.display(), out.metadata()?.len() as f64 / 1e6);
    Ok(())
}

/// Puts the program in `EmuHub.app` and zips it. Needs macOS's tools.
fn bundle(built: &Path, zip: &Path) -> Result<()> {
    let app = built.join("EmuHub.app");
    let _ = fs::remove_dir_all(&app);
    let (bin, res) = (app.join("Contents/MacOS"), app.join("Contents/Resources"));
    fs::create_dir_all(&bin)?;
    fs::create_dir_all(&res)?;
    fs::copy(built.join("emuhub"), bin.join("emuhub"))?;
    let plist = fs::read_to_string("build/darwin/Info.plist")?.replace("{version}", env!("CARGO_PKG_VERSION"));
    fs::write(app.join("Contents/Info.plist"), plist)?;
    run(Command::new("sips").args(["-s", "format", "icns", "-z", "512", "512", "build/appicon.png", "--out"]).arg(res.join("icon.icns")))?;
    // Ad-hoc signature: macOS refuses unsigned arm64 programs outright.
    run(Command::new("codesign").args(["--force", "--deep", "--sign", "-"]).arg(&app))?;
    let _ = fs::remove_file(zip);
    run(Command::new("ditto").args(["-c", "-k", "--keepParent"]).arg(&app).arg(zip))
}

/// Uploads the programs in dist/ to the release of a tag, creating it if
/// needed. Uses `gh`, which has to be logged in (`GH_TOKEN` in CI).
fn publish(tag: &str) -> Result<()> {
    ensure!(parse_version(tag).is_some(), "la versión debe ser como v1.2.3");
    let repo = repo();
    let gh = |args: &[&str]| {
        let mut c = Command::new("gh");
        c.args(args).env("GH_REPO", &repo);
        c
    };
    if output(&mut gh(&["release", "view", tag])).is_none() {
        run(&mut gh(&["release", "create", tag, "--verify-tag", "--generate-notes", "--title", &format!("EmuHub {tag}")]))?;
    }
    // Keeps the platforms published before from another computer.
    let old = output(&mut gh(&["release", "download", tag, "--pattern", "latest.json", "--output", "-"]));
    let old = old.map(|s| serde_json::from_str(&s)).transpose().context("el latest.json publicado no es válido")?;
    let (release, programs) = describe(tag, Path::new("dist"), old)?;
    let latest = Path::new("dist/latest.json");
    fs::write(latest, serde_json::to_string_pretty(&release)? + "\n")?;
    // latest.json goes last: a program only learns of the update once its
    // file is up.
    run(gh(&["release", "upload", tag, "--clobber"]).args(&programs))?;
    run(gh(&["release", "upload", tag, "--clobber"]).arg(latest))
}

/// Checks that every file users may download is where the list says, with
/// the size it says.
fn packages() -> Result<()> {
    let list: List = serde_json::from_slice(&fs::read("crates/core/data/packages.json")?)?;
    let mut bad = 0;
    for p in &list.packages {
        for (platform, b) in &p.builds {
            let r = if b.sha256.is_empty() {
                download::published(&b.url).map(|f| f.0)
            } else {
                download::size(&b.url).and_then(|n| if n == b.size { Ok(n) } else { bail!("mide {n} bytes y no {}", b.size) })
            };
            bad += r.is_err() as usize;
            println!("{} {} {platform}: {}", p.name, p.version, r.map_or_else(|e| format!("MAL: {e:#}\n  {}", b.url), |n| format!("bien ({:.1} MB)", n as f64 / 1e6)));
        }
    }
    ensure!(bad == 0, "{bad} descargas no están bien: corrige crates/core/data/packages.json y su fecha");
    Ok(())
}

/// `latest.json` for the programs in a folder, over what the same version
/// already had.
fn describe(tag: &str, dir: &Path, old: Option<Release>) -> Result<(Release, Vec<PathBuf>)> {
    let mut r = old.filter(|o| o.version == tag).unwrap_or(Release { version: tag.into(), ..Default::default() });
    let mut programs = vec![];
    for (platform, name) in ASSETS {
        let path = dir.join(name);
        let Ok(mut f) = fs::File::open(&path) else { continue };
        let mut sum = Sha256::new();
        let size = io::copy(&mut f, &mut sum)?;
        println!("{platform}: {name} ({:.1} MB)", size as f64 / 1e6);
        r.files.insert(platform.into(), File { name: name.into(), sha256: hex::encode(sum.finalize()), size });
        programs.push(path);
    }
    ensure!(!programs.is_empty(), "no hay programas en {}: usa antes «cargo xtask dist»", dir.display());
    Ok((r, programs))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_platforms_to_a_release() {
        let d = tempfile::tempdir().unwrap();
        assert!(describe("v1.0.0", d.path(), None).is_err());
        fs::write(d.path().join("EmuHub-macos-arm64.zip"), "abc").unwrap();
        fs::write(d.path().join("otra cosa"), "abc").unwrap();
        let file = File { name: "EmuHub-linux-x86_64".into(), sha256: "00".into(), size: 1 };
        let old = |v: &str| Some(Release { version: v.into(), files: [("linux-amd64".to_string(), file.clone())].into() });

        let (r, programs) = describe("v1.0.0", d.path(), old("v1.0.0")).unwrap();
        assert_eq!((r.files.len(), programs.len()), (2, 1));
        assert_eq!(r.files["linux-amd64"], file);
        let mac = &r.files["darwin-arm64"];
        assert_eq!((mac.size, &mac.sha256[..8]), (3, "ba7816bf"));
        assert_eq!(describe("v1.0.1", d.path(), old("v1.0.0")).unwrap().0.files.len(), 1);
    }

    #[test]
    fn every_platform_has_a_name() {
        assert_eq!(TARGETS.map(|t| t.0), ASSETS.map(|a| a.0));
    }
}
