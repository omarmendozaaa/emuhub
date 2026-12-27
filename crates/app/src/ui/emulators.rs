//! The user's emulators: adding one and how each is set up.

use super::{*, browse::{Browse, Want}, list::Tone, settings::bios_row, write::Write};
use emuhub_core::{Emulator, Target, catalog::{self, CUSTOM, Seats}, command, consoles::CONSOLES, launch, paths};
use std::{collections::BTreeMap, path::{Path, PathBuf}};

fn env_text(env: &BTreeMap<String, String>) -> String {
    env.iter().map(|(k, v)| command::quote(&format!("{k}={v}"))).collect::<Vec<_>>().join(" ")
}

/// Reads `A=1 B="two words"`.
fn parse_env(s: &str) -> Result<BTreeMap<String, String>, String> {
    command::split(s)
        .iter()
        .map(|x| match x.split_once('=') {
            Some((k, v)) if !k.is_empty() => Ok((k.to_string(), v.to_string())),
            _ => Err(format!("«{x}» no tiene la forma NOMBRE=valor")),
        })
        .collect()
}

pub fn shorts(consoles: &[String]) -> String {
    let all: Vec<_> = CONSOLES.iter().filter(|c| consoles.iter().any(|x| x == c.id)).map(|c| c.short).collect();
    if all.is_empty() { "Sin consolas".into() } else { all.join(", ") }
}

/// The colour of the console it is mostly for.
fn color(consoles: &[String]) -> Color32 {
    theme::console(consoles.first().map_or("", |c| c))
}

fn change(app: &mut App, id: &str, f: impl FnOnce(&mut Emulator)) {
    if let Some(mut e) = app.store.emulator(id).cloned() {
        f(&mut e);
        let r = app.store.set_emulator(e);
        app.check(r);
    }
}

// ---- Adding one ----

pub struct Add {
    /// Only those for this console.
    console: Option<&'static str>,
    list: List,
}

#[derive(Clone)]
enum AddKey {
    Found(usize),
    Known(&'static str),
    Custom,
    Look,
    None,
}

impl Add {
    pub fn new(console: Option<&'static str>) -> Self {
        Self { console, list: List::default() }
    }
}

impl Page for Add {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        use AddKey as K;
        let fits = |p: &catalog::Profile| self.console.is_none_or(|c| p.consoles.iter().any(|x| x == c));
        let found: Vec<_> = app.system.find_all().into_iter().filter(|f| catalog::profile(&f.profile).is_some_and(fits)).collect();
        let mut rows = vec![Row::head(K::None, "En este equipo")];
        for (i, f) in found.iter().enumerate() {
            let Some(p) = catalog::profile(&f.profile) else { continue };
            let have = app.store.emulators().iter().any(|e| e.target == f.target);
            let r = Row::new(K::Found(i), &p.name).note(format!("{} — {}", shorts(&p.consoles), f.target));
            rows.push(if have { r.state(Tone::Ok, "Ya añadido") } else { r.value(capital(f.source.label())) });
        }
        if found.is_empty() {
            rows.push(Row::new(K::Look, if app.looking { "Buscando…" } else { "Buscar de nuevo" }).note("No se ha encontrado ninguno instalado. Instala uno, o elige abajo el que tengas en una carpeta."));
        }
        rows.push(Row::head(K::None, "Otros que EmuHub conoce"));
        for p in catalog::all().iter().filter(|p| fits(p) && !found.iter().any(|f| f.profile == p.id)) {
            rows.push(Row::new(K::Known(&p.id), &p.name).value(shorts(&p.consoles)).note("Instálalo primero, o indica dónde está si lo tienes en una carpeta."));
        }
        rows.push(Row::head(K::None, "Cualquier otro"));
        rows.push(Row::new(K::Custom, "Uno que no está en la lista").note("Tú indicas el programa, sus consolas y cómo se le pasa el juego."));
        let head = Head {
            title: self.console.map_or("Añadir emulador".into(), |c| format!("Añadir emulador de {}", console_name(c))),
            about: "EmuHub los abre con cada juego; siguen siendo tuyos y con su configuración.".into(),
            tile: Tile::Icon(Icon::Chip),
        };
        let mut e = match sheet(app, ui, head, &mut self.list, &rows) {
            Did::Ok(K::Found(i)) => {
                let f = &found[i];
                if let Some(e) = app.store.emulators().iter().find(|e| e.target == f.target) {
                    let id = e.id.clone();
                    app.open(Panel::new(id));
                    return false;
                }
                let Some(p) = catalog::profile(&f.profile) else { return true };
                Emulator::from_profile(p, f.target.clone())
            }
            Did::Ok(K::Known(id)) => match catalog::profile(id) {
                Some(p) => Emulator::from_profile(p, Target::default()),
                None => return true,
            },
            Did::Ok(K::Custom) => Emulator { consoles: self.console.map(|c| c.to_string()).into_iter().collect(), ..Emulator::custom("Mi emulador") },
            Did::Ok(K::Look) => {
                app.look();
                return true;
            }
            Did::Other(Act::Back) => return false,
            _ => return true,
        };
        e.find_cores();
        let r = app.store.add_emulator(e);
        if let Some(id) = app.check(r) {
            app.open(Panel::new(id));
            return false;
        }
        true
    }
}

// ---- One emulator ----

/// An emulator's own panel, and the pages under it.
pub struct Panel {
    id: String,
    part: Part,
    list: List,
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Main,
    Program,
    Consoles,
    Cores,
    Bios,
    Advanced,
}

#[derive(Clone)]
enum Key {
    Part(Part),
    Fullscreen,
    Setup,
    Remove,
    Choose,
    Use(Target),
    WritePath,
    Site,
    Run,
    Console(&'static str),
    FindCores,
    Core(&'static str),
    Bios(usize),
    Name,
    Args,
    UsualArgs,
    Env,
    WorkDir,
    DataDir,
}

impl Panel {
    pub fn new(id: String) -> Self {
        Self { id, part: Part::Main, list: List::default() }
    }

    fn part(&self, part: Part) -> Self {
        Self { id: self.id.clone(), part, list: List::default() }
    }

    fn rows(&self, app: &App, e: &Emulator, needs: &[Need]) -> Vec<Row<Key>> {
        match self.part {
            Part::Main => main_rows(app, e, needs),
            Part::Program => program_rows(app, e),
            Part::Consoles => CONSOLES
                .iter()
                // What it cannot run would only be in the way.
                .filter(|c| e.runs(c.id) || e.profile().is_none_or(|p| p.consoles.iter().any(|x| x == c.id)))
                .map(|c| Row::new(Key::Console(c.id), c.name).switch(e.runs(c.id)).note("Si varios emuladores valen para una consola, en Ajustes › Juegos y BIOS eliges cuál se usa."))
                .collect(),
            Part::Cores => core_rows(e),
            Part::Bios => needs.iter().enumerate().map(|(i, n)| bios_row(Key::Bios(i), n, Some(e))).collect(),
            Part::Advanced => advanced_rows(e),
        }
    }
}

type Need = (&'static emuhub_core::requirements::Requirement, launch::Status);

fn main_rows(app: &App, e: &Emulator, needs: &[Need]) -> Vec<Row<Key>> {
    let program = Row::new(Key::Part(Part::Program), "Programa");
    let target_ok = e.target != Target::default() && e.target.resolve().is_some();
    let mut rows = vec![if target_ok {
        program.state(Tone::Ok, "Encontrado").note(e.target.to_string())
    } else {
        program.state(Tone::Bad, if e.target == Target::default() { "Sin elegir" } else { "No se encuentra" }).note(e.problem(None).unwrap_or_default())
    }];
    let used: Vec<String> = CONSOLES.iter().filter(|c| app.store.console_emulator(c.id).is_some_and(|x| x.id == e.id)).map(|c| c.id.to_string()).collect();
    let consoles = Row::new(Key::Part(Part::Consoles), "Consolas").value(shorts(&e.consoles));
    rows.push(if used.is_empty() { consoles.note("De qué consolas abre juegos.") } else { consoles.note(format!("Ahora abre los juegos de {}", shorts(&used))) });
    if e.args.contains("{core}") {
        let missing = e.consoles.iter().filter(|c| !e.cores.get(*c).is_some_and(|p| p.is_file())).count();
        let r = Row::new(Key::Part(Part::Cores), "Núcleos").note(format!("{} usa uno para cada consola.", e.name));
        rows.push(if missing == 0 { r.state(Tone::Ok, "Todos listos") } else { r.state(Tone::Warn, human::count(missing, "consola sin núcleo", "consolas sin núcleo")) });
    }
    if !needs.is_empty() {
        let r = Row::new(Key::Part(Part::Bios), "BIOS").note("Los archivos de sistema de la consola. No se pueden distribuir: tienes que sacarlos de la tuya.");
        rows.push(match needs.iter().find(|n| !n.1.ok) {
            None => r.state(Tone::Ok, "Lista"),
            Some(n) => r.state(if n.1.blocks { Tone::Bad } else { Tone::Warn }, "Falta"),
        });
    }
    if let Some(on) = e.fullscreen() {
        rows.push(Row::new(Key::Fullscreen, "Pantalla completa").switch(on).note("Los juegos se abren sin la ventana del emulador."));
    }
    let profile = e.profile();
    let does: Vec<&str> = [
        profile.and_then(|p| p.setup.as_ref()).map(|s| s.summary.as_str()),
        profile.is_some_and(|p| matches!(p.seats, Some(Seats::Ini(_)))).then_some("Cuando repartes los sitios, da a cada jugador su mando durante esa partida."),
    ].into_iter().flatten().collect();
    if !does.is_empty() {
        rows.push(Row::new(Key::Setup, "Dejar que EmuHub lo prepare").switch(e.setup).note(format!("{} El resto de su configuración no se toca.", does.join(" "))));
    }
    rows.push(Row::new(Key::Run, "Abrir solo el emulador").note("Para cambiar sus gráficos, sus mandos y lo demás en su propia ventana."));
    rows.push(Row::new(Key::Part(Part::Advanced), "Avanzado").note("Nombre, argumentos, variables y carpetas."));
    rows.push(Row::new(Key::Remove, "Quitar de EmuHub").danger().note("El emulador, sus partidas y su configuración siguen en tu equipo."));
    rows
}

fn program_rows(app: &App, e: &Emulator) -> Vec<Row<Key>> {
    let mut rows = vec![];
    for f in e.profile().map_or(vec![], |p| app.system.find(p)) {
        let r = Row::new(Key::Use(f.target.clone()), format!("Usar el {}", f.source.label())).note(f.target.to_string());
        rows.push(if f.target == e.target { r.state(Tone::Ok, "En uso") } else { r });
    }
    rows.push(Row::new(Key::Choose, "Elegir el programa").note("Búscalo en las carpetas de este equipo."));
    rows.push(Row::new(Key::WritePath, "Escribir dónde está").note("Su ruta, su nombre o flatpak:org.ejemplo.App"));
    if let Some(p) = e.profile() {
        rows.push(Row::new(Key::Site, "Web oficial").note(format!("Abre {}", p.site)));
    }
    rows
}

fn core_rows(e: &Emulator) -> Vec<Row<Key>> {
    let mut rows = vec![Row::new(Key::FindCores, "Buscar los instalados").note("Se descargan desde el propio emulador.")];
    for c in CONSOLES.iter().filter(|c| e.runs(c.id)) {
        let r = Row::new(Key::Core(c.id), c.name);
        rows.push(match e.cores.get(c.id) {
            Some(p) if p.is_file() => r.state(Tone::Ok, p.file_stem().unwrap_or_default().to_string_lossy().trim_end_matches("_libretro")).note(p.to_string_lossy()),
            Some(p) => r.state(Tone::Bad, "No se encuentra").note(p.to_string_lossy()),
            None => r.state(Tone::Warn, "Sin núcleo"),
        });
    }
    rows
}

/// How a game would be opened, as a command.
fn preview(e: &Emulator) -> String {
    let console = e.consoles.first().and_then(|c| emuhub_core::console(c));
    let rom = Path::new("/juegos").join(console.map_or("juego.rom".into(), |c| format!("juego.{}", c.extensions[0])));
    let Some(run) = e.command(console.map_or("", |c| c.id), &rom) else { return "Aún no se puede abrir".into() };
    let mut all: Vec<String> = run.env.iter().filter(|(k, _)| e.env.contains_key(*k)).map(|(k, v)| command::quote(&format!("{k}={v}"))).collect();
    all.push(command::quote(&run.program.to_string_lossy()));
    all.extend(run.args.iter().map(|a| command::quote(a)));
    all.join(" ")
}

fn advanced_rows(e: &Emulator) -> Vec<Row<Key>> {
    let usual = e.profile().map_or("{rom}", |p| p.default_args());
    let dir = |key, name: &str, d: &Option<PathBuf>, none: &str| {
        let r = Row::new(key, name);
        match d {
            None => r.value(none),
            Some(d) if d.is_dir() => r.value(d.to_string_lossy()),
            Some(d) => r.state(Tone::Bad, "No existe").note(d.to_string_lossy()),
        }
    };
    let mut rows = vec![Row::new(Key::Name, "Nombre").value(&e.name), Row::new(Key::Args, "Argumentos").value(&e.args).note(format!("Así se abre un juego: {}", preview(e)))];
    if e.args != usual {
        rows.push(Row::new(Key::UsualArgs, "Volver a los argumentos de siempre").note(usual));
    }
    rows.push(Row::new(Key::Env, "Variables de entorno").value(if e.env.is_empty() { "Ninguna".into() } else { env_text(&e.env) }));
    rows.push(dir(Key::WorkDir, "Carpeta de trabajo", &e.work_dir, "La del juego"));
    let known = e.default_data().map_or("No se conoce".into(), |d| d.to_string_lossy().into_owned());
    let data = dir(Key::DataDir, "Carpeta de datos", &e.data_dir, &known);
    rows.push(if e.profile == CUSTOM || e.data_dir.is_some() { data } else { data.note("Donde guarda su configuración y sus BIOS. Cámbiala solo si lo usas en modo portátil.") });
    rows
}

impl Page for Panel {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let Some(e) = app.store.emulator(&self.id).cloned() else { return false };
        let needs: Vec<Need> = e.consoles.iter().flat_map(|c| launch::requirements(c, Some(&e))).collect();
        let rows = self.rows(app, &e, &needs);
        let about = match self.part {
            Part::Main => match e.problem(None) {
                Some(why) => why,
                None if needs.iter().any(|n| !n.1.ok && n.1.blocks) => "Falta la BIOS para poder jugar".into(),
                None => "Listo para jugar".into(),
            },
            Part::Program => "Dónde está el programa".into(),
            Part::Consoles => "De qué consolas abre juegos".into(),
            Part::Cores => "El núcleo que usa para cada consola".into(),
            Part::Bios => "Los archivos de sistema de la consola".into(),
            Part::Advanced => "Para casos especiales".into(),
        };
        let small = if e.consoles.len() > 3 { human::count(e.consoles.len(), "consola", "consolas") } else { shorts(&e.consoles) };
        let head = Head { title: e.name.clone(), about, tile: Tile::Name(color(&e.consoles), small, e.name.clone()) };
        let did = sheet(app, ui, head, &mut self.list, &rows);
        let id = self.id.clone();
        match did {
            Did::Other(Act::Back) => return false,
            Did::Ok(Key::Part(p)) => app.open(self.part(p)),
            Did::Set(Key::Fullscreen, on) => change(app, &id, |e| e.set_fullscreen(on == 1)),
            Did::Set(Key::Setup, on) => change(app, &id, |e| e.setup = on == 1),
            Did::Ok(Key::Run) => match e.open().map(|r| r.to_command().spawn()) {
                // Reaped in its own time, without stopping EmuHub.
                Some(Ok(mut c)) => drop(std::thread::spawn(move || c.wait())),
                Some(Err(err)) => app.fail(format!("no se pudo abrir {}: {err}", e.name)),
                None => app.fail(e.problem(None).unwrap_or_default()),
            },
            Did::Ok(Key::Remove) => app.open(game::Ask::new(format!("¿Quitar {} de EmuHub?", e.name), "El emulador, sus partidas y su configuración siguen en tu equipo.", "Quitar", move |app| {
                let r = app.store.remove_emulator(&id);
                app.check(r);
            })),
            Did::Ok(Key::Use(t)) => {
                change(app, &id, |e| e.target = t);
                return false;
            }
            Did::Ok(Key::Choose) => app.open(Browse::new(format!("¿Dónde está {}?", e.name), Want::Program, move |app, p| change(app, &id, |e| e.target = Target::Program(p)))),
            Did::Ok(Key::WritePath) => {
                let text = "Su ruta, su nombre o flatpak:org.ejemplo.App";
                app.open(Write::new(format!("¿Dónde está {}?", e.name), text, e.target.to_string(), move |app, t| {
                    change(app, &id, |e| e.target = Target::parse(t));
                    Ok(())
                }));
            }
            Did::Ok(Key::Site) => {
                if let Some(p) = e.profile() {
                    let r = paths::open_external(p.site.as_ref());
                    app.check(r);
                }
            }
            Did::Set(Key::Console(c), on) => change(app, &id, |e| {
                e.consoles.retain(|x| x != c);
                if on == 1 {
                    e.consoles.push(c.into());
                }
                e.consoles.sort_by_key(|x| CONSOLES.iter().position(|c| c.id == x));
            }),
            Did::Ok(Key::FindCores) => {
                change(app, &id, |e| e.find_cores());
                app.say("Núcleos buscados");
            }
            Did::Ok(Key::Core(c)) => {
                app.open(Browse::new(format!("Núcleo para {}", console_name(c)), Want::Files(&["so", "dll", "dylib"]), move |app, p| change(app, &id, |e| drop(e.cores.insert(c.into(), p)))));
            }
            Did::Ok(Key::Bios(i)) => {
                let r = paths::open_folder(&needs[i].0.dir());
                app.check(r);
            }
            Did::Ok(Key::Name) => app.open(Write::new("Nombre", "Cómo se llama en EmuHub.", e.name, move |app, t| {
                if t.is_empty() {
                    return Err("escribe un nombre".into());
                }
                change(app, &id, |e| e.name = t.into());
                Ok(())
            })),
            Did::Ok(Key::Args) => {
                let text = "{rom} es el juego. También valen {core}, {data} (sus datos), {root} (su carpeta) y {home}. Sin {rom}, el juego va al final.";
                app.open(Write::new("Argumentos", text, e.args, move |app, t| {
                    change(app, &id, |e| e.args = t.into());
                    Ok(())
                }));
            }
            Did::Ok(Key::UsualArgs) => change(app, &id, |e| e.args = e.profile().map_or("{rom}", |p| p.default_args()).into()),
            Did::Ok(Key::Env) => {
                let page = Write::new("Variables de entorno", "Separadas por espacios.", env_text(&e.env), move |app, t| {
                    let env = parse_env(t)?;
                    change(app, &id, |e| e.env = env);
                    Ok(())
                });
                app.open(page.hint("NOMBRE=valor OTRA=\"con espacios\""));
            }
            Did::Ok(Key::WorkDir) => folder(app, id, "Carpeta de trabajo", e.work_dir.is_some(), |e| &mut e.work_dir),
            Did::Ok(Key::DataDir) => folder(app, id, "Carpeta de datos del emulador", e.data_dir.is_some(), |e| &mut e.data_dir),
            _ => {}
        }
        true
    }
}

/// Chooses one of an emulator's folders, or goes back to the usual one.
fn folder(app: &mut App, id: String, title: &'static str, set: bool, which: fn(&mut Emulator) -> &mut Option<PathBuf>) {
    if set {
        change(app, &id, |e| *which(e) = None);
        return app.say(format!("{title}: la de siempre"));
    }
    app.open(Browse::new(title, Want::Folder, move |app, p| change(app, &id, |e| *which(e) = Some(p))));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment() {
        let env = parse_env(r#"A=1 B="dos palabras" C="#).unwrap();
        assert_eq!((env["A"].as_str(), env["B"].as_str(), env["C"].as_str()), ("1", "dos palabras", ""));
        assert_eq!(parse_env(&env_text(&env)).unwrap(), env);
        assert!(parse_env("suelto").is_err());
        assert!(parse_env("").unwrap().is_empty());
    }
}
