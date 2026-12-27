//! Choosing a folder or a file of this computer with a gamepad.

use super::*;
use emuhub_core::paths;
use std::{collections::HashSet, path::{Path, PathBuf}};

/// What is being looked for.
#[derive(Clone, Copy, PartialEq)]
pub enum Want {
    Folder,
    Program,
    /// Files that end like these.
    Files(&'static [&'static str]),
}

type Then = Box<dyn FnOnce(&mut App, PathBuf)>;

pub struct Browse {
    title: String,
    want: Want,
    /// None for the places to start from.
    dir: Option<PathBuf>,
    rows: Vec<Found>,
    list: List,
    /// Where the player came from: the folders and their places in them.
    trail: Vec<(Option<PathBuf>, usize)>,
    then: Option<Then>,
}

struct Found {
    path: PathBuf,
    name: String,
    folder: bool,
}

#[derive(Clone)]
enum Key {
    This,
    Entry(usize),
}

impl Browse {
    pub fn new(title: impl Into<String>, want: Want, then: impl FnOnce(&mut App, PathBuf) + 'static) -> Self {
        Self { title: title.into(), want, dir: None, rows: places(), list: List::default(), trail: vec![], then: Some(Box::new(then)) }
    }

    fn enter(&mut self, dir: Option<PathBuf>, at: usize) {
        self.rows = dir.as_ref().map_or_else(places, |d| entries(d, self.want));
        (self.dir, self.list) = (dir, List::on(at));
    }
}

/// Where to start: the user's folder and the disks.
fn places() -> Vec<Found> {
    let mut seen = HashSet::new();
    let mut all = vec![];
    let mut add = |path: PathBuf, name: String| {
        if path.is_dir() && seen.insert(path.clone()) {
            all.push(Found { path, name, folder: true });
        }
    };
    let home = paths::home();
    let own = |p: &Path| p.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
    add(home.clone(), "Carpeta personal".into());
    for d in ["Juegos", "Games", "ROMs", "roms", "Emulation", "Descargas", "Downloads"] {
        add(home.join(d), d.into());
    }
    let docs = paths::documents();
    add(docs.clone(), own(&docs));
    if cfg!(windows) {
        for l in 'A'..='Z' {
            add(format!("{l}:\\").into(), format!("Disco {l}:"));
        }
        return all;
    }
    // Where the disks of each system appear.
    let user = own(&home);
    for dir in [Path::new("/run/media").join(&user), Path::new("/media").join(&user), "/mnt".into(), "/Volumes".into()] {
        for d in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            add(d.path(), own(&d.path()));
        }
    }
    add("/".into(), "Todo el equipo".into());
    all
}

fn entries(dir: &Path, want: Want) -> Vec<Found> {
    let mut all: Vec<Found> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let (path, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
            let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            // To macOS, a program is a folder.
            let app = ext == "app";
            let folder = path.is_dir() && !(app && want == Want::Program);
            let fits = match want {
                Want::Folder => false,
                Want::Program => app || ext == "appimage" || paths::is_program(&path),
                Want::Files(list) => list.contains(&ext.as_str()),
            };
            (!name.starts_with('.') && (folder || fits)).then_some(Found { path, name, folder })
        })
        .collect();
    all.sort_by_cached_key(|f| (!f.folder, plain(&f.name)));
    all
}

impl Page for Browse {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let mut rows = vec![];
        if self.want == Want::Folder && self.dir.is_some() {
            rows.push(Row::new(Key::This, "Elegir esta carpeta").note("Se buscan juegos aquí y en sus subcarpetas."));
        }
        rows.extend(self.rows.iter().enumerate().map(|(i, f)| {
            let r = Row::new(Key::Entry(i), &f.name);
            if f.folder { r.value("Carpeta") } else { r }
        }));
        let about = match &self.dir {
            None => "¿Por dónde empezamos?".into(),
            Some(d) if self.rows.is_empty() && self.want != Want::Folder => format!("{} — aquí no hay nada que elegir", d.display()),
            Some(d) => d.display().to_string(),
        };
        // A picture is chosen by looking at it.
        let here = self.rows.get(self.list.at).filter(|f| !f.folder && matches!(self.want, Want::Files(e) if e.contains(&"png")));
        let tile = here.map_or(Tile::Icon(Icon::Folder), |f| Tile::Picture(f.path.clone()));
        let head = Head { title: self.title.clone(), about, tile };
        let chosen = match sheet(app, ui, head, &mut self.list, &rows) {
            Did::Ok(Key::This) => self.dir.clone(),
            Did::Ok(Key::Entry(i)) if self.rows[i].folder => {
                self.trail.push((self.dir.clone(), self.list.at));
                self.enter(Some(self.rows[i].path.clone()), 0);
                app.turn(Sound::Ok);
                None
            }
            Did::Ok(Key::Entry(i)) => Some(self.rows[i].path.clone()),
            Did::Other(Act::Back) => match self.trail.pop() {
                Some((dir, at)) => {
                    self.enter(dir, at);
                    app.turn(Sound::Back);
                    None
                }
                None => return false,
            },
            _ => None,
        };
        let Some(path) = chosen else { return true };
        if let Some(f) = self.then.take() {
            f(app, path);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_what_can_be_chosen() {
        let d = std::env::temp_dir().join(format!("emuhub-browse-{}", std::process::id()));
        std::fs::create_dir_all(d.join("zeta")).unwrap();
        for f in ["b.PNG", "a.jpg", "c.txt", ".oculto.png"] {
            std::fs::write(d.join(f), "").unwrap();
        }
        let names = |w| entries(&d, w).into_iter().map(|f| f.name).collect::<Vec<_>>();
        assert_eq!(names(Want::Files(&["png", "jpg"])), ["zeta", "a.jpg", "b.PNG"]);
        assert_eq!(names(Want::Folder), ["zeta"]);
        assert!(places().iter().any(|p| p.path == paths::home()));
        std::fs::remove_dir_all(d).unwrap();
    }
}
