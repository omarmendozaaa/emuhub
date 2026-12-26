//! The user's emulators: which ones there are and how each one is set up.

use super::{*, settings::{bios, crumb, page}};
use emuhub_core::{Emulator, Target, catalog::{self, CUSTOM, Profile}, command, consoles::CONSOLES, paths};
use rfd::FileDialog;
use std::{collections::BTreeMap, path::{Path, PathBuf}};

/// Where the user is.
pub enum Page {
    List,
    Add { query: String },
    Edit(Box<Edit>),
}

/// An emulator being set up. Changes are kept as soon as they are made.
pub struct Edit {
    e: Emulator,
    /// What is written, before it means anything.
    target: String,
    env: String,
    work_dir: String,
    data_dir: String,
    /// The user asked to remove it.
    removing: bool,
}

impl Page {
    pub fn edit(e: &Emulator) -> Self {
        let path = |p: &Option<PathBuf>| p.as_ref().map_or(String::new(), |p| p.to_string_lossy().into());
        Self::Edit(Box::new(Edit {
            target: e.target.to_string(),
            env: env_text(&e.env),
            work_dir: path(&e.work_dir),
            data_dir: path(&e.data_dir),
            e: e.clone(),
            removing: false,
        }))
    }

    /// Tells the pages apart, so each one keeps its place.
    pub fn key(&self) -> String {
        match self {
            Page::List => String::new(),
            Page::Add { .. } => "add".into(),
            Page::Edit(x) => x.e.id.clone(),
        }
    }
}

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

fn shorts(consoles: &[String]) -> String {
    CONSOLES.iter().filter(|c| consoles.iter().any(|x| x == c.id)).map(|c| c.short).collect::<Vec<_>>().join("  ")
}

/// The colour of the console it is mostly for.
fn tint(ui: &Ui, consoles: &[String]) -> Color32 {
    let p = pal(ui.ctx());
    consoles.first().and_then(|c| emuhub_core::console(c)).map_or(p.muted, |c| p.console(c.accent))
}

pub fn show(app: &mut App, ui: &mut Ui, s: &mut settings::State) {
    let next = match &mut s.emulators {
        Page::List => list(app, ui),
        Page::Add { query } => add(app, ui, query),
        Page::Edit(x) => edit(app, ui, x),
    };
    if let Some(n) = next {
        s.emulators = n;
        focus_first(ui.ctx());
    }
}

fn list(app: &mut App, ui: &mut Ui) -> Option<Page> {
    page(ui, "Emuladores", "Los que uses tú, instalados como prefieras. EmuHub no trae ninguno: los abre con cada juego y te deja configurarlos aquí.");
    let mut next = None;
    if button(ui, "Añadir emulador", if app.store.emulators().is_empty() { Look::Primary } else { Look::Normal }) {
        next = Some(Page::Add { query: String::new() });
    }
    ui.add_space(8.0);
    for e in app.store.emulators() {
        let badge = match e.problem(None) {
            Some(why) => (Mark::Bad, why),
            None => (Mark::Ok, "Listo".into()),
        };
        let detail = if e.consoles.is_empty() { "Sin consolas".into() } else { shorts(&e.consoles) };
        if entry(ui, &e.name, &detail, Some((badge.0, &badge.1)), tint(ui, &e.consoles)).clicked() {
            next = Some(Page::edit(e));
        }
    }
    let known: Vec<&str> = app.store.emulators().iter().map(|e| e.profile.as_str()).collect();
    let more = app.system.find_all().iter().filter(|f| !known.contains(&f.profile.as_str())).count();
    if more > 0 {
        ui.add_space(6.0);
        status(ui, Mark::Idle, format!("Hay {} en este equipo que puedes añadir.", if known.is_empty() { human::count(more, "emulador", "emuladores") } else { human::count(more, "emulador más", "emuladores más") }));
    }
    next
}

fn add(app: &mut App, ui: &mut Ui, query: &mut String) -> Option<Page> {
    if crumb(ui, "Emuladores") {
        return Some(Page::List);
    }
    page(ui, "Añadir emulador", "");
    let w = ui.available_width();
    field(ui, "query", query, "Busca por nombre o consola", w);
    let words = library::plain(query);
    let matches = |p: &Profile| {
        let consoles = p.consoles.iter().filter_map(|c| emuhub_core::console(c)).any(|c| c.short.to_lowercase() == words || library::plain(c.name).contains(&words));
        words.is_empty() || library::plain(&p.name).contains(&words) || consoles
    };
    let mut new: Option<Emulator> = None;
    let found = app.system.find_all();
    ui.add_space(8.0);
    heading(ui, "En este equipo", 17.0);
    if app.looking {
        muted(ui, "Buscando emuladores…");
    }
    let mut none = true;
    for f in &found {
        let Some(p) = catalog::profile(&f.profile).filter(|p| matches(p)) else { continue };
        none = false;
        let have = app.store.emulators().iter().any(|e| e.target == f.target);
        let detail = format!("{}  —  {}", shorts(&p.consoles), f.target);
        let badge = if have { (Mark::Ok, "Ya añadido") } else { (Mark::Idle, f.source.label()) };
        if entry(ui, &p.name, &detail, Some(badge), tint(ui, &p.consoles)).clicked() {
            match app.store.emulators().iter().find(|e| e.target == f.target) {
                Some(e) => return Some(Page::edit(e)),
                None => new = Some(Emulator::from_profile(p, f.target.clone())),
            }
        }
    }
    if none && !app.looking {
        muted(ui, "No se ha encontrado ninguno instalado.");
    }
    ui.add_space(12.0);
    heading(ui, "Otros que EmuHub conoce", 17.0);
    muted(ui, "Instálalos primero, o indica dónde están si los tienes en una carpeta.");
    for p in catalog::all() {
        if found.iter().any(|f| f.profile == p.id) || !matches(p) {
            continue;
        }
        if entry(ui, &p.name, &shorts(&p.consoles), None, tint(ui, &p.consoles)).clicked() {
            new = Some(Emulator::from_profile(p, Target::default()));
        }
    }
    ui.add_space(12.0);
    heading(ui, "Cualquier otro", 17.0);
    if entry(ui, "Un emulador que no está en la lista", "Tú indicas el programa, sus consolas y cómo se le pasa el juego", None, pal(ui.ctx()).muted).clicked() {
        new = Some(Emulator::custom("Mi emulador"));
    }
    let mut e = new?;
    e.find_cores();
    let r = app.store.add_emulator(e);
    let id = app.check(r)?;
    app.sound(Sound::Ok);
    app.store.emulator(&id).map(Page::edit)
}

fn edit(app: &mut App, ui: &mut Ui, x: &mut Edit) -> Option<Page> {
    // A file chosen in a dialog arrives through the library.
    if let Some(now) = app.store.emulator(&x.e.id).filter(|e| **e != x.e).cloned() {
        let removing = x.removing;
        if let Page::Edit(n) = Page::edit(&now) {
            *x = *n;
            x.removing = removing;
        }
    }
    if crumb(ui, "Emuladores") {
        return Some(Page::List);
    }
    let before = x.e.clone();
    let profile = x.e.profile();
    page(ui, &x.e.name.clone(), "");
    let mut typing = false;
    program(app, ui, x, profile, &mut typing);
    consoles(app, ui, &mut x.e, profile);
    if x.e.args.contains("{core}") {
        cores(app, ui, &mut x.e);
    }
    launch(ui, x, profile, &mut typing);
    if let Some(s) = profile.and_then(|p| p.setup.as_ref()) {
        card(ui, |ui| {
            heading(ui, "Configuración del emulador", 17.0);
            ui.add_space(2.0);
            toggle(ui, &mut x.e.setup, "Dejar que EmuHub la prepare", &format!("{} El resto de su configuración no se toca.", s.summary));
        });
    }
    bios(app, ui, &x.e.consoles.clone(), Some(&x.e));
    if x.e.name.trim().is_empty() && !typing {
        x.e.name = before.name.clone();
    }
    if x.e != before {
        let r = app.store.set_emulator(x.e.clone());
        app.check(r);
    }
    let mut next = None;
    card(ui, |ui| {
        if !x.removing {
            if button(ui, "Quitar de EmuHub", Look::Danger) {
                x.removing = true;
                focus_first(ui.ctx());
            }
            muted(ui, "El emulador, sus partidas y su configuración siguen en tu equipo.");
            return;
        }
        paragraph(ui, format!("¿Quitar {} de EmuHub?", x.e.name), 16.0, pal(ui.ctx()).text);
        ui.horizontal(|ui| {
            if button(ui, "No, dejarlo", Look::Normal) {
                x.removing = false;
            }
            if button(ui, "Sí, quitarlo", Look::Danger) {
                let r = app.store.remove_emulator(&x.e.id);
                app.check(r);
                next = Some(Page::List);
            }
        });
    });
    next
}

/// Changes an emulator from a dialog.
fn change(app: &mut App, id: &str, f: impl FnOnce(&mut Emulator)) {
    if let Some(mut e) = app.store.emulator(id).cloned() {
        f(&mut e);
        let r = app.store.set_emulator(e);
        app.check(r);
    }
}

fn program(app: &mut App, ui: &mut Ui, x: &mut Edit, profile: Option<&'static Profile>, typing: &mut bool) {
    card(ui, |ui| {
        heading(ui, "Programa", 17.0);
        ui.add_space(4.0);
        label(ui, "Nombre");
        let w = ui.available_width();
        *typing |= field(ui, "name", &mut x.e.name, "", w).has_focus();
        ui.add_space(6.0);
        label(ui, "Dónde está");
        let r = field(ui, "target", &mut x.target, "Ruta del programa, su nombre o flatpak:org.ejemplo.App", w);
        *typing |= r.has_focus();
        if r.changed() {
            x.e.target = Target::parse(x.target.trim());
        }
        match x.e.problem(None) {
            None => status(ui, Mark::Ok, "Listo para usar"),
            Some(why) => status(ui, if x.e.target == Target::default() { Mark::Warn } else { Mark::Bad }, why),
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if button(ui, "Elegir programa…", Look::Normal) {
                let id = x.e.id.clone();
                app.ask(FileDialog::new().set_title(format!("¿Dónde está {}?", x.e.name)), false, move |app, p| {
                    change(app, &id, |e| e.target = Target::Program(p));
                });
            }
            if let Some(p) = profile {
                for f in app.system.find(p) {
                    if f.target != x.e.target && button(ui, &format!("Usar el {}", f.source.label()), Look::Normal) {
                        x.target = f.target.to_string();
                        x.e.target = f.target;
                    }
                }
                if button(ui, "Web oficial", Look::Quiet) {
                    let r = paths::open_external(p.site.as_ref());
                    app.check(r);
                }
            }
            if let Some(run) = x.e.open()
                && button(ui, "Abrir solo el emulador", Look::Quiet)
            {
                match run.to_command().spawn() {
                    // Reaped in its own time, without stopping EmuHub.
                    Ok(mut c) => drop(std::thread::spawn(move || c.wait())),
                    Err(e) => app.fail(format!("no se pudo abrir {}: {e}", x.e.name)),
                }
            }
        });
    });
}

fn consoles(app: &mut App, ui: &mut Ui, e: &mut Emulator, profile: Option<&Profile>) {
    card(ui, |ui| {
        heading(ui, "Consolas", 17.0);
        muted(ui, "De qué consolas abre juegos. Si varios emuladores valen para una, en «Juegos y BIOS» eliges cuál se usa.");
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for c in CONSOLES {
                let on = e.runs(c.id);
                // What it cannot run would only be in the way.
                if !on && profile.is_some_and(|p| !p.consoles.iter().any(|x| x == c.id)) {
                    continue;
                }
                if chip(ui, c.short, on).on_hover_text(c.name).clicked() {
                    if on {
                        e.consoles.retain(|x| x != c.id);
                    } else {
                        e.consoles.push(c.id.into());
                    }
                }
            }
        });
        let used: Vec<String> = CONSOLES.iter().filter(|c| app.store.console_emulator(c.id).is_some_and(|x| x.id == e.id)).map(|c| c.id.to_string()).collect();
        if !used.is_empty() {
            status(ui, Mark::Ok, format!("Ahora abre los juegos de {}", shorts(&used).replace("  ", ", ")));
        }
    });
}

fn cores(app: &mut App, ui: &mut Ui, e: &mut Emulator) {
    card(ui, |ui| {
        heading(ui, "Núcleos", 17.0);
        muted(ui, format!("{} usa un núcleo distinto para cada consola. Se descargan desde el propio emulador.", e.name));
        if button(ui, "Buscar los instalados", Look::Normal) {
            e.find_cores();
        }
        for id in e.consoles.clone() {
            let Some(c) = emuhub_core::console(&id) else { continue };
            ui.add_space(6.0);
            label(ui, c.name);
            match e.cores.get(&id) {
                Some(p) if p.is_file() => status(ui, Mark::Ok, p.file_name().unwrap_or_default().to_string_lossy()),
                Some(p) => status(ui, Mark::Bad, format!("No se encuentra {}", p.display())),
                None => status(ui, Mark::Warn, "Sin núcleo"),
            }
            let emulator = e.id.clone();
            if button_with(ui, "Elegir núcleo…", Look::Quiet, None).clicked() {
                let dialog = FileDialog::new().set_title(format!("Núcleo para {}", c.short)).add_filter("Núcleos de libretro", &["so", "dll", "dylib"]);
                app.ask(dialog, false, move |app, p| {
                    change(app, &emulator, |e| drop(e.cores.insert(id, p)));
                });
            }
        }
    });
}

fn launch(ui: &mut Ui, x: &mut Edit, profile: Option<&Profile>, typing: &mut bool) {
    card(ui, |ui| {
        heading(ui, "Cómo se abre un juego", 17.0);
        ui.add_space(4.0);
        let w = ui.available_width();
        label(ui, "Argumentos");
        *typing |= field(ui, "args", &mut x.e.args, "{rom}", w).has_focus();
        muted(ui, "{rom} es el archivo del juego. También valen {core}, {data} (carpeta de datos del emulador), {root} (carpeta del programa) y {home}.");
        if !x.e.args.contains("{rom}") {
            status(ui, Mark::Warn, "Sin {rom}, el juego se añade al final.");
        }
        let normal = profile.map_or("{rom}", |p| p.default_args());
        if x.e.args != normal && button(ui, "Volver a los de siempre", Look::Quiet) {
            x.e.args = normal.into();
        }
        ui.add_space(4.0);
        let console = x.e.consoles.first().and_then(|c| emuhub_core::console(c));
        let rom = Path::new("/juegos").join(console.map_or("juego.rom".into(), |c| format!("juego.{}", c.extensions[0])));
        if let Some(run) = x.e.command(console.map_or("", |c| c.id), &rom) {
            label(ui, "Así queda la orden");
            let mut all: Vec<String> = run.env.iter().filter(|(k, _)| x.e.env.contains_key(*k)).map(|(k, v)| command::quote(&format!("{k}={v}"))).collect();
            all.push(command::quote(&run.program.to_string_lossy()));
            all.extend(run.args.iter().map(|a| command::quote(a)));
            let p = pal(ui.ctx());
            Frame::new().fill(p.bg).corner_radius(7).inner_margin(Margin::same(12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                paragraph(ui, all.join(" "), 14.0, p.text);
            });
        }
        ui.add_space(8.0);
        let more = egui::CollapsingHeader::new(egui::RichText::new("Para casos especiales").font(theme::strong(15.0))).id_salt("more").show_unindented(ui, |ui| {
            ui.add_space(4.0);
            label(ui, "Variables de entorno");
            let r = field(ui, "env", &mut x.env, "NOMBRE=valor OTRA=\"con espacios\"", w);
            *typing |= r.has_focus();
            match parse_env(&x.env) {
                Ok(env) => x.e.env = env,
                Err(why) => status(ui, Mark::Bad, why),
            }
            let mut folder = |ui: &mut Ui, name: &str, id: &str, text: &mut String, value: &mut Option<PathBuf>, hint: &str| {
                ui.add_space(6.0);
                label(ui, name);
                let r = field(ui, id, text, hint, w);
                *typing |= r.has_focus();
                if r.changed() {
                    *value = Some(text.trim()).filter(|t| !t.is_empty()).map(PathBuf::from);
                }
                if value.as_ref().is_some_and(|d| !d.is_dir()) {
                    status(ui, Mark::Bad, "Esa carpeta no existe");
                }
            };
            folder(ui, "Carpeta de trabajo", "work", &mut x.work_dir, &mut x.e.work_dir, "La del juego");
            let usual = x.e.default_data().map_or("No se conoce".into(), |d| d.to_string_lossy().into_owned());
            folder(ui, "Carpeta de datos del emulador", "data", &mut x.data_dir, &mut x.e.data_dir, &usual);
            if x.e.profile != CUSTOM {
                muted(ui, "Donde guarda su configuración y sus BIOS. Cámbiala solo si lo usas en modo portátil.");
            }
        });
        control(ui, &more.header_response, 5.0);
    });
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
