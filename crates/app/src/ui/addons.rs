//! The programs EmuHub puts in place, in the settings: how each one is, and
//! what can be done with it.

use super::{*, browse::{Browse, Want}, list::Tone};
use crate::installs::State;
use emuhub_core::{Target, consoles::CONSOLES, packages::{Package, Shelf}, paths};
use emuhub_remote::{self as remote, DRIVER, MOONLIGHT, SUNSHINE};

/// What a row of the section opens.
#[derive(Clone)]
pub enum Open {
    Package(String),
    Emulator(String),
    Own,
    None,
}

impl Open {
    pub fn go(self, app: &mut App) {
        match self {
            Open::Package(id) => app.open(Addon { id, list: List::default() }),
            Open::Emulator(id) => app.open(emulators::Panel::new(id)),
            Open::Own => app.open(emulators::Add::new(None)),
            Open::None => {}
        }
    }
}

/// The emulator of the user's that EmuHub installed as this package.
fn emulator_of(app: &App, id: &str) -> Option<String> {
    let folder = Shelf::ours().folder(id);
    app.store.emulators().iter().find(|e| matches!(&e.target, Target::Program(p) if p.starts_with(&folder))).map(|e| e.id.clone())
}

/// What it is for, in the user's words.
fn purpose(p: &Package) -> String {
    match p.id.as_str() {
        id if id == MOONLIGHT.id => "Entrar a salas".into(),
        id if id == SUNSHINE.id => "Abrir salas".into(),
        DRIVER => "Mandos de tus invitados".into(),
        _ => {
            let ids = p.here().map_or(&[][..], |b| &b.consoles);
            let names: Vec<&str> = ids.iter().filter_map(|c| emuhub_core::console(c)).map(|c| if ids.len() > 1 { c.short } else { c.name }).collect();
            human::all_of(&names)
        }
    }
}

/// The program the user prefers to EmuHub's, for rooms.
fn own<'a>(app: &'a App, id: &str) -> &'a str {
    let s = app.store.settings();
    if id == SUNSHINE.id { &s.sunshine } else if id == MOONLIGHT.id { &s.moonlight } else { "" }
}

fn set_own(app: &mut App, id: &str, v: String) {
    let sunshine = id == SUNSHINE.id;
    app.change_settings(|s| *(if sunshine { &mut s.sunshine } else { &mut s.moonlight }) = v);
}

/// Whether it is there, by whatever name.
fn here(app: &App, id: &str) -> bool {
    match id {
        DRIVER => remote::gamepads_ready(),
        _ if !own(app, id).is_empty() => Target::parse(own(app, id)).resolve().is_some(),
        _ => app.installs.version(id).is_some(),
    }
}

/// How it is, in a few words.
fn state(app: &App, p: &Package) -> (Tone, String) {
    let i = &app.installs;
    match i.job(&p.id).filter(|j| j.state != State::Done).map(|j| (&j.state, j)) {
        Some((State::Failed(_), _)) => return (Tone::Bad, "No se pudo".into()),
        Some((State::Denied, _)) => return (Tone::Warn, "Sin permiso".into()),
        Some((State::Restart, _)) => return (Tone::Warn, "Falta reiniciar".into()),
        Some((State::Downloading(_), j)) => return (Tone::Plain, format!("{} %", (j.part() * 100.0) as u32)),
        Some((State::Waiting, _)) => return (Tone::Plain, if i.paused { "En pausa" } else { "En espera" }.into()),
        Some(_) => return (Tone::Plain, "Instalando…".into()),
        None => {}
    }
    match (here(app, &p.id), p.here()) {
        (true, _) if !own(app, &p.id).is_empty() => (Tone::Ok, "Un programa tuyo".into()),
        (false, _) if !own(app, &p.id).is_empty() => (Tone::Bad, "No se encuentra".into()),
        (true, _) if i.outdated(&p.id) => (Tone::Warn, "Actualizar".into()),
        (true, _) => (Tone::Ok, if p.id == DRIVER { "Listo" } else { "Al día" }.into()),
        (false, Some(b)) => (Tone::Plain, format!("Instalar · {}", human::mb(b.bytes()))),
        (false, None) if p.id == DRIVER => (Tone::Plain, "Dar permiso".into()),
        (false, None) => (Tone::Plain, "Sin elegir".into()),
    }
}

fn row(app: &App, p: &Package) -> Row<Open> {
    let (tone, state) = state(app, p);
    let name = if p.id == DRIVER { String::new() } else { format!("{} · ", p.name) };
    Row::new(Open::Package(p.id.clone()), purpose(p)).state(tone, format!("{name}{state}")).note(about(p))
}

fn about(p: &Package) -> String {
    match p.id.as_str() {
        id if id == MOONLIGHT.id => MOONLIGHT.purpose.into(),
        id if id == SUNSHINE.id => SUNSHINE.purpose.into(),
        DRIVER if cfg!(windows) => "ViGEmBus, el mando virtual de Windows. Sin él, tus amigos solo miran.".into(),
        DRIVER => "El permiso para crear mandos virtuales. Sin él, tus amigos solo miran.".into(),
        _ => format!("Versión {}. EmuHub lo baja de {}.", p.version, site(p)),
    }
}

/// Where it comes from, to read: "github.com/x/y".
fn site(p: &Package) -> &str {
    let s = p.from.trim_start_matches("https://");
    s.split("/releases/").next().unwrap_or(s).trim_end_matches('/')
}

/// The section of the settings.
pub fn rows(app: &App) -> Vec<Row<Open>> {
    let list = &app.installs.list.packages;
    // Moonlight can be chosen by hand where there is none to install.
    let fits = |p: &&Package| p.here().is_some() || (p.id == DRIVER && cfg!(target_os = "linux")) || p.id == MOONLIGHT.id;
    let mut rows = vec![Row::head(Open::None, "Tus consolas")];
    let at = |p: &&Package| CONSOLES.iter().position(|c| p.here().is_some_and(|b| b.consoles.iter().any(|x| x == c.id)));
    let mut all: Vec<_> = list.iter().filter(|p| at(p).is_some()).collect();
    all.sort_by_key(at);
    rows.extend(all.into_iter().map(|p| row(app, p)));
    let ours = Shelf::ours().folder("");
    for e in app.store.emulators().iter().filter(|e| !matches!(&e.target, Target::Program(p) if p.starts_with(&ours))) {
        let r = Row::new(Open::Emulator(e.id.clone()), &e.name);
        rows.push(match e.problem(None) {
            None => r.state(Tone::Ok, "Tuyo").note(emulators::shorts(&e.consoles)),
            Some(why) => r.state(Tone::Bad, "Necesita atención").note(why),
        });
    }
    rows.push(Row::new(Open::Own, "Usar un programa mío").note("EmuHub no revisa qué programas tienes instalados: elígelo tú."));
    rows.push(Row::head(Open::None, "Las salas"));
    rows.extend(list.iter().filter(|p| [MOONLIGHT.id, SUNSHINE.id, DRIVER].contains(&p.id.as_str())).filter(fits).map(|p| row(app, p)));
    rows
}

/// One of them.
struct Addon {
    id: String,
    list: List,
}

#[derive(Clone)]
enum Key {
    Install,
    Cancel,
    Settings(String),
    Remove,
    Own,
    Forget,
    Site,
    None,
}

impl Page for Addon {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        use Key as K;
        let Some(p) = app.installs.list.get(&self.id).cloned() else { return false };
        let (id, driver) = (p.id.clone(), p.id == DRIVER);
        let tool = id == MOONLIGHT.id || id == SUNSHINE.id;
        let version = app.installs.version(&id).map(String::from);
        let (tone, now) = state(app, &p);
        let job = app.installs.job(&id).filter(|j| j.state != State::Done);
        let mut rows = vec![];
        match job.map(|j| (j.over(), &j.state)) {
            Some((false, State::Asking)) => rows.push(Row::new(K::None, "Esperando tu permiso").note("Responde al aviso de tu sistema con el teclado o el ratón.")),
            Some((false, _)) => rows.push(Row::new(K::Cancel, "Cancelar la descarga").value(now).note("Lo que ya bajó se guarda para la próxima vez.")),
            Some((true, s)) => {
                let why = if let State::Failed(e) = s { capital(e) } else { about(&p) };
                rows.push(Row::new(K::Install, "Volver a intentarlo").state(tone, now).note(why));
            }
            None if here(app, &id) && !app.installs.outdated(&id) => rows.push(Row::new(K::None, "Estado").state(tone, now).note(version.as_ref().map_or(about(&p), |v| format!("{} {v}", p.name)))),
            None if version.is_some() => rows.push(Row::new(K::Install, format!("Actualizar a {}", p.version)).state(Tone::Ok, human::mb(p.here().map_or(0, |b| b.bytes()))).note(format!("Tienes la {}. Tus partidas y tus ajustes se quedan como están.", version.clone().unwrap_or_default()))),
            None if p.here().is_some() || driver => {
                let r = Row::new(K::Install, if driver && p.here().is_none() { "Dar permiso" } else { "Instalar" });
                let r = p.here().map(|b| human::mb(b.bytes())).map_or(r, |b| Row::new(K::Install, "Instalar").value(b));
                let part = app.installs.list.with_needs([id.as_str()]).len() > 1;
                rows.push(r.note(match (driver, part) {
                    (true, _) => "Tu sistema te preguntará antes de cambiar nada.".into(),
                    (_, true) => format!("Se baja de {} y se guarda en una carpeta de EmuHub. Windows te pedirá permiso una vez, para añadir una parte de Microsoft que a tu equipo le falta.", site(&p)),
                    _ => format!("Se baja de {} y se guarda en una carpeta de EmuHub. No necesita permisos de administrador.", site(&p)),
                }));
            }
            None => {}
        }
        if let Some(e) = emulator_of(app, &id) {
            rows.push(Row::new(K::Settings(e), "Ajustes").note("Pantalla completa, consolas, archivos de sistema y lo demás."));
        }
        if tool {
            rows.push(Row::new(K::Own, "Usar un programa mío").note("Si prefieres el que ya tienes, elígelo en este equipo."));
            if !own(app, &id).is_empty() {
                rows.push(Row::new(K::Forget, "Usar el de EmuHub").note(format!("Ahora se usa {}", own(app, &id))));
            }
        }
        if p.here().is_some() || !driver {
            rows.push(Row::new(K::Site, "Web oficial").note(format!("Abre {}. Licencia: {}.", site(&p), p.license)));
        }
        if version.is_some() {
            rows.push(Row::new(K::Remove, "Quitar").danger().note("Borra el programa. Las partidas que guardaste se quedan en tu equipo."));
        }
        let head = Head { title: if driver { purpose(&p) } else { p.name.clone() }, about: if driver || tool { about(&p) } else { purpose(&p) }, tile: Tile::Icon(if driver { Icon::Pad } else if tool { Icon::Friends } else { Icon::Chip }) };
        match sheet(app, ui, head, &mut self.list, &rows) {
            Did::Ok(K::Install) => app.install([id.as_str()]),
            Did::Ok(K::Cancel) => app.cancel_install(&id),
            Did::Ok(K::Settings(e)) => app.open(emulators::Panel::new(e)),
            Did::Ok(K::Own) => app.open(Browse::new(format!("¿Dónde está {}?", p.name), Want::Program, move |app, f| set_own(app, &id, Target::chosen(f).to_string()))),
            Did::Ok(K::Forget) => set_own(app, &id, String::new()),
            Did::Ok(K::Site) => {
                let r = paths::open_external(format!("https://{}", site(&p)).as_ref());
                app.check(r);
            }
            Did::Ok(K::Remove) => {
                let text = "Tus partidas y tus juegos se quedan. Puedes volver a instalarlo cuando quieras.";
                app.open(game::Ask::new(format!("¿Quitar {}?", p.name), text, "Quitar", move |app| app.uninstall(&id)));
            }
            Did::Other(Act::Back) => return false,
            _ => {}
        }
        true
    }
}
