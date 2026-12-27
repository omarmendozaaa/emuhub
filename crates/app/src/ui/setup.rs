//! From nothing to playing: finding the games there are, and what each
//! console needs for them.

use super::{*, browse::{Browse, Want}, list::Tone, steps::{Chose, Mark, Plan, Step, steps}};
use crate::installs::State;
use emuhub_core::{Console, consoles::CONSOLES, launch, packages, paths, requirements::{self, Requirement}, scan::NOT_A_GAME, store::ConsoleConfig};
use std::{collections::HashSet, path::PathBuf};

/// The folder EmuHub makes for the games of someone who has none.
pub fn games_dir() -> PathBuf {
    paths::home().join("ROMs")
}

/// How a console is.
struct Need {
    c: &'static Console,
    games: usize,
    /// The emulator that already opens its games.
    ready: Option<String>,
    /// The one EmuHub can install: its id, its name and its size.
    package: Option<(String, String, u64)>,
    /// The system files it still lacks.
    lacks: Vec<&'static Requirement>,
}

impl Need {
    fn of(app: &App, c: &'static Console, games: usize) -> Self {
        let e = app.store.ready(c.id);
        let package = app.installs.list.for_console(c.id).and_then(|p| Some((p.id.clone(), p.name.clone(), p.here()?.bytes())));
        // One of the user's own may have them somewhere EmuHub cannot tell.
        let lacks = launch::requirements(c.id, e).into_iter().filter(|r| !r.1.ok && (e.is_none() || r.1.blocks)).map(|r| r.0).collect();
        Self { c, games, ready: e.map(|e| e.name.clone()), package, lacks }
    }

    /// Those of the consoles with games, the ones with more first.
    fn all(app: &App) -> Vec<Self> {
        let games = app.store.games();
        let mut all: Vec<Self> = CONSOLES
            .iter()
            .map(|c| (c, games.iter().filter(|g| g.console == c.id).count()))
            .filter(|c| c.1 > 0)
            .map(|(c, n)| Self::of(app, c, n))
            .collect();
        all.sort_by_key(|n| std::cmp::Reverse(n.games));
        all
    }

    /// What there is to install for it.
    fn install(&self) -> Option<&str> {
        self.package.as_ref().filter(|_| self.ready.is_none()).map(|p| p.0.as_str())
    }

    fn step(&self) -> Step {
        let mut about = human::count(self.games, "juego", "juegos");
        if !self.lacks.is_empty() {
            about += " · Pide un archivo de tu consola";
        }
        let s = Step::new(Mark::Console(self.c), self.c.name, about);
        match (&self.ready, &self.package) {
            (Some(e), _) => s.state(Tone::Ok, e),
            (None, Some((_, name, bytes))) => s.state(Tone::Plain, format!("{name} · {}", human::mb(*bytes))),
            (None, None) => s.state(Tone::Warn, "Con un programa tuyo"),
        }
    }
}

/// One of each, for consoles that share an emulator.
fn unique<'a>(ids: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut seen = HashSet::new();
    ids.into_iter().filter(|id| seen.insert(*id)).map(String::from).collect()
}

fn size(app: &App, ids: &[String]) -> u64 {
    app.installs.bytes(ids.iter().map(String::as_str))
}

impl App {
    /// Asks for the folder with the user's games.
    pub fn ask_folder(&mut self) {
        self.open(Browse::new("¿Dónde están tus juegos?", Want::Folder, |app, dir| app.look_in(dir)));
    }

    /// Looks for games of any console in a folder, and for the system files
    /// some of them need.
    fn look_in(&mut self, dir: PathBuf) {
        let r = self.store.add_folder(dir.clone());
        if self.check(r).is_none() {
            return;
        }
        let from = dir.clone();
        self.spawn(move || {
            let found = requirements::gather(&from);
            move |app: &mut App| drop(app.check(found))
        });
        self.scan(false);
        self.open(Found { dir, at: 0 });
    }

    /// Back to the games.
    fn go_home(&mut self) {
        self.pages.clear();
        self.home.undock();
    }

    /// What is left once the emulators are there.
    fn after_setup(&mut self) {
        self.pages.clear();
        if Need::all(self).iter().any(|n| n.ready.is_some() && !n.lacks.is_empty()) {
            self.open(Bios::default());
        } else if !self.unknown.is_empty() {
            self.open(Unknown::default());
        } else {
            self.home.undock();
            self.turn(Sound::Ok);
        }
    }
}

// ---- What there is ----

/// The games of the folder that was chosen.
struct Found {
    dir: PathBuf,
    at: usize,
}

#[derive(Clone)]
enum FoundDo {
    Install,
    Choose,
    Folder,
    None,
    Games,
    Own,
}

impl Page for Found {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        use FoundDo as D;
        let here = human::path(&self.dir);
        if app.scanning {
            ui.ctx().request_repaint_after(Duration::from_millis(200));
            let plan = Plan { title: "Buscando juegos…", about: &here, steps: vec![], warn: "", note: "EmuHub solo lee los juegos: no los mueve ni los cambia." };
            return match steps(app, ui, plan, &[(D::Folder, "Cambiar carpeta".into())], &mut self.at) {
                Chose::Back => false,
                Chose::This(_) => self.other(app),
                Chose::Nothing => true,
            };
        }
        let all = Need::all(app);
        let ids = unique(all.iter().filter_map(Need::install));
        let games: usize = all.iter().map(|n| n.games).sum();
        let (title, about) = match (games, ids.len()) {
            (0, _) => ("Ahí no hay ningún juego".to_string(), format!("EmuHub ha mirado en {here} y en sus subcarpetas.")),
            (_, 0) => (
                format!("{} de {}", human::count(games, "juego", "juegos"), human::count(all.len(), "consola", "consolas")),
                "Ya tienes con qué abrirlos.".into(),
            ),
            _ => (
                format!("{} de {}", human::count(games, "juego", "juegos"), human::count(all.len(), "consola", "consolas")),
                "Para abrirlos, EmuHub instala un emulador por consola. Los baja de su web oficial y los deja configurados.".into(),
            ),
        };
        let without = all.iter().find(|n| n.ready.is_none() && n.package.is_none()).map(|n| n.c);
        let mut buttons = vec![];
        if games == 0 {
            buttons.push((D::Folder, "Elegir otra carpeta".to_string()));
            buttons.push((D::None, "Todavía no tengo juegos".into()));
        } else {
            if ids.is_empty() {
                buttons.push((D::Games, "Seguir".into()));
            } else {
                buttons.push((D::Install, format!("Preparar todo · {}", human::mb(size(app, &ids)))));
                if ids.len() > 1 {
                    buttons.push((D::Choose, "Elegir consolas".into()));
                }
            }
            if without.is_some() {
                buttons.push((D::Own, "Usar un programa mío".into()));
            }
            buttons.push((D::Folder, "Cambiar carpeta".into()));
        }
        let note = match app.unknown.len() {
            0 => "EmuHub solo lee los juegos: no los mueve ni los cambia.".into(),
            1 => "Un archivo no dice de qué consola es. Te lo preguntamos al final.".into(),
            n => format!("{n} archivos no dicen de qué consola son. Te lo preguntamos al final."),
        };
        let part = app.installs.list.with_needs(ids.iter().map(String::as_str)).contains(&packages::RUNTIME);
        let warn = if part { "Windows te pedirá permiso una vez, para añadir una parte de Microsoft que a tu equipo le falta." } else { "" };
        let plan = Plan { title: &title, about: &about, steps: all.iter().map(Need::step).collect(), warn, note: &note };
        match steps(app, ui, plan, &buttons, &mut self.at) {
            Chose::Nothing => {}
            Chose::Back => return false,
            Chose::This(d) => match d {
                D::Install => {
                    app.install(ids.iter().map(String::as_str));
                    app.open(Preparing::default());
                }
                D::Choose => app.open(Consoles::with(all.iter().filter(|n| n.install().is_some()).map(|n| n.c.id))),
                D::Folder => return self.other(app),
                D::None => {
                    let r = app.store.remove_folder(&self.dir);
                    app.check(r);
                    app.open(Consoles::default());
                    return false;
                }
                D::Games => app.after_setup(),
                D::Own => app.open(emulators::Add::new(without.map(|c| c.id))),
            },
        }
        true
    }
}

impl Found {
    /// Another folder in place of this one.
    fn other(&self, app: &mut App) -> bool {
        let r = app.store.remove_folder(&self.dir);
        app.check(r);
        app.scan(false);
        app.ask_folder();
        false
    }
}

// ---- Which consoles ----

/// The consoles to set up: some of those with games, or whichever the user
/// wants when there are no games yet.
#[derive(Default)]
pub struct Consoles {
    on: HashSet<&'static str>,
    /// There are games of these already.
    have: Option<Vec<&'static str>>,
    list: List,
}

#[derive(Clone)]
enum ConsolesKey {
    Go,
    One(&'static str),
    Own,
    Head,
}

impl Consoles {
    fn with(ids: impl Iterator<Item = &'static str>) -> Self {
        let have: Vec<_> = ids.collect();
        Self { on: have.iter().copied().collect(), have: Some(have), list: List::default() }
    }
}

impl Page for Consoles {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        use ConsolesKey as K;
        let all: Vec<&'static Console> = packages::consoles(&app.installs.list).into_iter().filter(|c| self.have.as_ref().is_none_or(|h| h.contains(&c.id))).collect();
        let on: Vec<&'static Console> = all.iter().copied().filter(|c| self.on.contains(c.id)).collect();
        let list = &app.installs.list;
        let ids = unique(on.iter().filter(|c| app.store.ready(c.id).is_none()).filter_map(|c| Some(list.for_console(c.id)?.id.as_str())));
        let about = if self.have.is_some() {
            "Las demás se quedan como están: podrás prepararlas al abrir uno de sus juegos.".to_string()
        } else {
            format!("EmuHub crea una carpeta para cada una en {} y la deja lista.", human::path(&games_dir()))
        };
        let go = match (on.len(), size(app, &ids)) {
            (0, _) => Row::new(K::Go, "Elige al menos una"),
            (n, 0) => Row::new(K::Go, format!("Preparar {}", human::count(n, "consola", "consolas"))),
            (n, b) => Row::new(K::Go, format!("Preparar {}", human::count(n, "consola", "consolas"))).value(human::mb(b)),
        };
        let mut rows = vec![go.note("Los emuladores bajan de la web oficial de cada uno. Puedes añadir más consolas cuando quieras.")];
        for c in &all {
            let r = Row::new(K::One(c.id), c.name).switch(self.on.contains(c.id));
            let lacks = !Need::of(app, c, 0).lacks.is_empty();
            let note = if lacks { "Pide un archivo de tu propia consola, que EmuHub no puede darte." } else { "" };
            rows.push(match (app.store.ready(c.id), list.for_console(c.id)) {
                (Some(e), _) => r.detail(format!("{} · Lista", e.name)),
                (_, Some(p)) => r.detail(format!("{} · {}", p.name, human::mb(p.here().map_or(0, |b| b.bytes())))),
                _ => r,
            }.note(note));
        }
        if self.have.is_none() {
            let others: Vec<&str> = CONSOLES.iter().filter(|c| !all.iter().any(|a| a.id == c.id)).map(|c| c.name).collect();
            rows.push(Row::head(K::Head, "Con un programa tuyo"));
            rows.push(Row::new(K::Own, human::all_of(&others)).note("EmuHub todavía no puede instalar uno para estas. Si tienes el programa, elígelo aquí."));
        }
        let head = Head { title: "¿A qué consolas quieres jugar?".into(), about, tile: Tile::Icon(Icon::Pad) };
        match sheet(app, ui, head, &mut self.list, &rows) {
            Did::Set(K::One(id), 1) => drop(self.on.insert(id)),
            Did::Set(K::One(id), _) => drop(self.on.remove(id)),
            Did::Ok(K::Own) => app.open(emulators::Add::new(None)),
            Did::Ok(K::Go) if !on.is_empty() => {
                if self.have.is_none() && !make_folders(app, &on) {
                    return true;
                }
                if ids.is_empty() {
                    app.go_home();
                    return false;
                }
                app.install(ids.iter().map(String::as_str));
                app.open(Preparing::default());
                return false;
            }
            Did::Other(Act::Back) => return false,
            _ => {}
        }
        true
    }
}

/// Makes a folder for the games of each console, and looks in it from now on.
fn make_folders(app: &mut App, consoles: &[&'static Console]) -> bool {
    for c in consoles {
        let dir = games_dir().join(c.id);
        let made = std::fs::create_dir_all(&dir).map_err(|e| anyhow::anyhow!("no se pudo crear {}: {e}", dir.display()));
        if app.check(made).is_none() {
            return false;
        }
        let mut cfg = app.store.console(c.id);
        if !cfg.rom_dirs.contains(&dir) {
            cfg.rom_dirs.push(dir);
            let r = app.store.set_console(c.id, ConsoleConfig { ..cfg });
            app.check(r);
        }
    }
    true
}

// ---- While it downloads ----

/// What to know of the question Windows makes for its runtime.
const ASKS: &str = "Es de Microsoft Corporation, y algunos emuladores no se abren sin ello. Ese aviso no responde al mando: usa el teclado o el ratón.";

fn runtime_step() -> Step {
    Step::new(Mark::Icon(Icon::Settings), "Una parte de Windows", "Microsoft Visual C++, que tu equipo no tiene")
}

#[derive(Default)]
struct Preparing {
    at: usize,
}

#[derive(Clone)]
enum PreparingDo {
    Games,
    Next,
    Folder,
    Pause,
    Go,
    Retry,
}

impl Page for Preparing {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        use PreparingDo as D;
        let games = app.store.games();
        let (mut rows, mut done, mut wrong) = (vec![], vec![], false);
        for j in &app.installs.jobs {
            let consoles: Vec<&'static Console> = app.installs.list.get(&j.id).and_then(|p| p.here()).map_or(vec![], |b| b.consoles.iter().filter_map(|c| emuhub_core::console(c)).collect());
            // Only the ones that matter to the user, if there are games.
            let with: Vec<_> = consoles.iter().copied().filter(|c| games.iter().any(|g| g.console == c.id)).collect();
            let consoles = if with.is_empty() { consoles } else { with };
            let Some(first) = consoles.first() else {
                if j.id == packages::RUNTIME {
                    wrong |= j.over() && j.state != State::Done;
                    rows.push(runtime_step().job(j, app.installs.paused));
                }
                continue;
            };
            let names: Vec<&str> = consoles.iter().map(|c| c.name).collect();
            if j.state == State::Done {
                done.extend(consoles.iter().filter(|c| Need::of(app, c, 0).lacks.is_empty()).map(|c| c.name));
            }
            wrong |= j.over() && j.state != State::Done;
            rows.push(Step::new(Mark::Console(first), human::all_of(&names), &j.name).job(j, app.installs.paused));
        }
        if rows.is_empty() {
            return false;
        }
        let (pending, paused, any) = (app.installs.pending(), app.installs.paused, !games.is_empty());
        let more = any && (!app.unknown.is_empty() || Need::all(app).iter().any(|n| n.ready.is_some() && !n.lacks.is_empty()));
        let (asking, no) = (app.installs.asking().is_some(), app.installs.job(packages::RUNTIME).is_some_and(|j| matches!(j.state, State::Denied | State::Restart)));
        let title = match (pending, wrong) {
            _ if asking => "Acepta el aviso de Windows".to_string(),
            _ if no => "Falta un permiso".into(),
            (_, true) => "Se cortó una descarga".into(),
            (true, _) if paused => "En pausa".into(),
            (true, _) if done.is_empty() || !any => "Preparando tus consolas".into(),
            (true, _) => format!("Ya puedes jugar a {}", human::all_of(&done)),
            (false, _) => "Todo listo".into(),
        };
        let about = match (pending, wrong) {
            _ if asking => ASKS.to_string(),
            _ if no => "Algunos emuladores no se abren sin una parte de Windows que a tu equipo le falta. Vuelve a intentarlo, o reinicia el equipo si ya aceptaste.".into(),
            (_, true) => "Revisa tu conexión. Lo que ya bajó no se pierde.".into(),
            _ if !any => format!("Copia tus juegos en la carpeta de cada consola, dentro de {}. EmuHub los encuentra solo.", human::path(&games_dir())),
            (true, _) => "Puedes ir jugando: lo demás sigue descargándose.".into(),
            (false, _) if more => "Falta un último paso.".into(),
            (false, _) => "EmuHub ya sabe abrir tus juegos.".into(),
        };
        let mut buttons = vec![];
        if wrong {
            buttons.push((D::Retry, "Reintentar".to_string()));
        }
        if !any {
            buttons.push((D::Folder, "Abrir la carpeta de juegos".into()));
        } else if !pending && more {
            buttons.push((D::Next, if wrong { "Seguir con lo demás" } else { "Seguir" }.into()));
        } else {
            buttons.push((D::Games, "Ver mis juegos".into()));
        }
        if pending {
            buttons.push(if paused { (D::Go, "Reanudar".into()) } else { (D::Pause, "Pausar".into()) });
        }
        if !any {
            buttons.push((D::Games, "Ir al inicio".into()));
        }
        let plan = Plan { title: &title, about: &about, steps: rows, warn: "", note: "Si se corta la conexión, sigue donde se quedó." };
        match steps(app, ui, plan, &buttons, &mut self.at) {
            Chose::Nothing => return true,
            Chose::Back => app.go_home(),
            Chose::This(d) => match d {
                D::Games => app.go_home(),
                D::Next => app.after_setup(),
                D::Folder => {
                    let r = paths::open_folder(&games_dir());
                    app.check(r);
                    return true;
                }
                D::Pause => {
                    app.pause_installs();
                    return true;
                }
                D::Go => {
                    app.resume_installs();
                    return true;
                }
                D::Retry => {
                    app.retry_installs();
                    return true;
                }
            },
        }
        false
    }
}

// ---- The files of the console ----

/// Asks for the folder with the system files the user took from their
/// consoles.
fn ask_bios(app: &mut App) {
    app.open(Browse::new("¿Dónde están esos archivos?", Want::Folder, |app, dir| {
        app.spawn(move || {
            let found = requirements::gather(&dir);
            move |app: &mut App| {
                let Some(found) = app.check(found) else { return };
                if found.is_empty() {
                    app.fail(format!("En {} no hay ninguno que valga", human::path(&dir)));
                } else {
                    app.say(format!("Encontrado: {}", human::all_of(&found.iter().map(|r| r.label).collect::<Vec<_>>())));
                }
            }
        });
    }));
}

fn bios_step(r: &'static Requirement, ok: bool) -> Step {
    let s = Step::new(Mark::Icon(Icon::Chip), r.label, r.hint);
    if ok { s.state(Tone::Ok, "Lista") } else { s.state(Tone::Warn, "Falta") }
}

#[derive(Default)]
struct Bios {
    at: usize,
    /// Those that were missing, to see them turn to ready.
    all: Vec<&'static Requirement>,
}

impl Page for Bios {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let needs = Need::all(app);
        let lacks: Vec<_> = needs.iter().filter(|n| n.ready.is_some()).flat_map(|n| n.lacks.clone()).collect();
        for r in &lacks {
            if !self.all.iter().any(|x| x.id == r.id) {
                self.all.push(r);
            }
        }
        let title = match lacks.len() {
            0 => "Ya está todo".to_string(),
            1 => "A una consola le falta un archivo".into(),
            n => format!("A {n} consolas les falta un archivo"),
        };
        let about = if lacks.is_empty() {
            "EmuHub los ha comprobado y los ha puesto en su sitio."
        } else {
            "Viene dentro de cada consola. EmuHub no puede dártelo ni decirte dónde bajarlo: tiene que salir de la tuya. Elige la carpeta donde los tengas; EmuHub comprueba que valgan."
        };
        let works: Vec<&str> = needs.iter().filter(|n| n.ready.is_some() && n.lacks.is_empty()).map(|n| n.c.name).collect();
        let note = if works.is_empty() { String::new() } else { format!("{} ya funciona{} sin esto.", human::all_of(&works), if works.len() > 1 { "n" } else { "" }) };
        let rows = self.all.iter().map(|r| bios_step(r, !lacks.iter().any(|l| l.id == r.id))).collect();
        let buttons = if lacks.is_empty() { vec![(false, "Seguir".to_string())] } else { vec![(true, "Elegir carpeta".to_string()), (false, "Más tarde".into())] };
        match steps(app, ui, Plan { title: &title, about, steps: rows, warn: "", note: &note }, &buttons, &mut self.at) {
            Chose::Nothing => true,
            Chose::This(true) => {
                ask_bios(app);
                true
            }
            Chose::Back | Chose::This(false) => {
                if app.unknown.is_empty() {
                    app.go_home();
                } else {
                    app.open(Unknown::default());
                }
                false
            }
        }
    }
}

// ---- What says nothing of itself ----

/// Asks of which console each of those files is, one by one.
#[derive(Default)]
struct Unknown {
    list: List,
    later: usize,
}

impl Page for Unknown {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let Some(file) = app.unknown.get(self.later).cloned() else {
            app.scan(false);
            app.go_home();
            return false;
        };
        let ext = file.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let mut rows: Vec<Row<Option<&'static str>>> = CONSOLES.iter().filter(|c| c.extensions.contains(&ext.as_str())).map(|c| Row::new(Some(c.id), c.name)).collect();
        rows.push(Row::new(Some(NOT_A_GAME), "No es un juego"));
        rows.push(Row::new(None, "Más tarde").note("Te lo volveremos a preguntar cuando añadas otra carpeta."));
        let left = app.unknown.len() - self.later;
        let about = format!("{}{}", human::path(&file), if left > 1 { format!(" — y {} más", left - 1) } else { String::new() });
        let name = file.file_stem().unwrap_or_default().to_string_lossy();
        let head = Head { title: format!("¿De qué consola es {name}?"), about, tile: Tile::Icon(Icon::Question) };
        match sheet(app, ui, head, &mut self.list, &rows) {
            Did::Ok(Some(id)) => {
                let r = app.store.say_console(file, id);
                app.check(r);
                app.unknown.remove(self.later);
                self.list = List::default();
            }
            Did::Ok(None) | Did::Other(Act::Back) => self.later = app.unknown.len(),
            _ => {}
        }
        true
    }
}

// ---- A game that lacks something ----

/// What a game needs before it can be played.
pub struct Missing {
    id: String,
    at: usize,
    /// It opens as soon as everything is there.
    go: bool,
}

#[derive(Clone)]
enum MissingDo {
    Install,
    Play,
    Bios,
    Own,
    Fix(String),
    Retry,
    Cancel,
    Back,
}

impl Missing {
    pub fn new(id: String) -> Self {
        Self { id, at: 0, go: false }
    }
}

impl Page for Missing {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        use MissingDo as D;
        let Some(g) = app.store.game(&self.id).cloned() else { return false };
        let Some(c) = emuhub_core::console(&g.console) else { return false };
        let e = app.store.emulator_for(&g).cloned();
        let problem = e.as_ref().and_then(|e| e.problem(Some(c.id)));
        let ready = e.is_some() && problem.is_none();
        let need = Need::of(app, c, 0);
        let needs = launch::requirements(c.id, e.as_ref());
        let lacks = needs.iter().any(|n| !n.1.ok && (n.1.blocks || !ready));
        if ready && !lacks && self.go {
            app.play(&g.id);
            return false;
        }
        let job = need.package.as_ref().filter(|_| !ready).and_then(|p| app.installs.job(&p.0));
        // It only shows while it is wanted for this.
        let part = app.installs.job(packages::RUNTIME).filter(|j| job.is_some() && j.state != State::Done);
        let mut rows = vec![];
        let mark = Mark::Icon(Icon::Chip);
        rows.push(match (&e, &need.package) {
            (Some(e), _) if ready => Step::new(mark, &e.name, "El emulador de esta consola").state(Tone::Ok, "Listo"),
            (_, Some((_, name, bytes))) => {
                let s = Step::new(mark, name, "El emulador de esta consola, de su web oficial").state(Tone::Plain, human::mb(*bytes));
                match job {
                    Some(j) => s.job(j, app.installs.paused),
                    None => s,
                }
            }
            _ => Step::new(mark, "Emulador", "EmuHub todavía no puede instalar uno para esta consola").state(Tone::Warn, "Falta"),
        });
        rows.extend(part.map(|j| runtime_step().job(j, app.installs.paused)));
        rows.extend(needs.iter().map(|n| bios_step(n.0, n.1.ok)));
        let busy = job.is_some_and(|j| !j.over());
        let (failed, asking) = (!busy && job.is_some_and(|j| j.state != State::Done), part.is_some_and(|j| j.state == State::Asking));
        let no = failed && job.is_some_and(|j| j.state == State::Denied);
        let mut buttons = vec![];
        if busy {
            buttons.push((D::Back, "Seguir en EmuHub".to_string()));
            buttons.push((D::Cancel, "Cancelar".into()));
        } else {
            if failed {
                buttons.push((D::Retry, if no { "Reintentar" } else { "Seguir donde quedó" }.into()));
            } else if !ready && need.package.is_some() {
                buttons.push((D::Install, if lacks { "Instalar".into() } else { "Instalar y jugar".into() }));
            } else if ready && !lacks {
                buttons.push((D::Play, "Jugar".into()));
            }
            if lacks {
                buttons.push((D::Bios, "Elegir carpeta".into()));
            }
            match &e {
                Some(e) if !ready => buttons.push((D::Fix(e.id.clone()), format!("Revisar {}", e.name))),
                None => buttons.push((D::Own, "Usar un programa mío".into())),
                _ => {}
            }
            buttons.push((D::Back, "Volver".into()));
        }
        let about = match (&problem, ready, lacks) {
            (Some(p), ..) => format!("{}: {p}", e.as_ref().map_or("", |e| &e.name)),
            _ if asking => format!("Acepta el aviso de Windows. {ASKS}"),
            _ if no => "Este emulador no se abre sin una parte de Windows que a tu equipo le falta. Vuelve a intentarlo, o reinicia el equipo si ya aceptaste.".into(),
            _ if failed => "Se cortó la descarga. Lo que ya bajó no se pierde.".into(),
            _ if busy && self.go && !lacks => "El juego se abre en cuanto termine.".into(),
            (_, false, false) if need.package.is_some() => format!("Es tu primer juego de {}. EmuHub instala lo que falta y lo abre al terminar.", c.name),
            (_, false, _) if need.package.is_none() => format!("Para jugar a {} hace falta un programa tuyo.", c.name),
            (_, _, true) => "Falta un archivo que viene dentro de tu consola. EmuHub no puede dártelo: elige la carpeta donde lo tengas.".into(),
            _ => "Ya está todo.".into(),
        };
        let note = need.package.as_ref().and_then(|p| emuhub_core::catalog::profile(&p.0)?.tip.clone()).unwrap_or_default();
        match steps(app, ui, Plan { title: &g.title, about: &about, steps: rows, warn: "", note: &note }, &buttons, &mut self.at) {
            Chose::Nothing => {}
            Chose::Back | Chose::This(D::Back) => return false,
            Chose::This(d) => match d {
                D::Install => {
                    self.go = true;
                    let id = need.package.map(|p| p.0);
                    app.install(id.as_deref());
                }
                D::Retry => {
                    self.go = true;
                    app.retry_installs();
                }
                D::Cancel => {
                    self.go = false;
                    if let Some(p) = &need.package {
                        app.cancel_install(&p.0);
                    }
                }
                D::Play => self.go = true,
                D::Bios => ask_bios(app),
                D::Own => app.open(emulators::Add::new(Some(c.id))),
                D::Fix(id) => app.open(emulators::Panel::new(id)),
                D::Back => {}
            },
        }
        true
    }
}
