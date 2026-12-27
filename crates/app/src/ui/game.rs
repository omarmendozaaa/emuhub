//! What can be done with a game, and questions before what has no way back.

use super::*;

/// A game's options.
pub struct Options {
    id: String,
    list: List,
}

#[derive(Clone)]
enum Key {
    Play,
    Invite,
    With,
    Favorite,
    Cover,
    Remove,
}

impl Options {
    pub fn new(id: String) -> Self {
        Self { id, list: List::default() }
    }
}

impl Page for Options {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let Some(g) = app.store.game(&self.id).cloned() else { return false };
        let able: Vec<_> = app.store.emulators().iter().filter(|e| e.runs(&g.console)).map(|e| (e.id.clone(), e.name.clone())).collect();
        let used = app.store.emulator_for(&g);
        let problem = match used {
            Some(e) => e.problem(Some(&g.console)),
            None => Some("No hay ningún emulador para esta consola".into()),
        };
        let mut rows = vec![
            Row::new(Key::Play, "Jugar").note(problem.unwrap_or_else(|| g.path.to_string_lossy().into())),
            if app.room.hosting() { Row::new(Key::Invite, "Tu sala") } else { Row::new(Key::Invite, "Invitar amigos") }
                .note("Tus amigos ven tu pantalla y juegan con sus mandos desde casa. No necesitan tener el juego."),
        ];
        if able.len() > 1 {
            let usual = app.store.console_emulator(&g.console).map_or(String::new(), |e| e.name.clone());
            let names = std::iter::once(format!("El de siempre ({usual})")).chain(able.iter().map(|a| a.1.clone()));
            let at = g.emulator.as_ref().and_then(|id| able.iter().position(|a| a.0 == *id)).map_or(0, |i| i + 1);
            rows.push(Row::new(Key::With, "Abrir con").pick(names, at).note("Solo para este juego. El de siempre se elige en Ajustes › Juegos y BIOS."));
        }
        rows.extend([
            Row::new(Key::Favorite, "Favorito").switch(g.favorite),
            Row::new(Key::Cover, "Cambiar portada").note("Elige una imagen de este equipo."),
            Row::new(Key::Remove, "Quitar de la colección").danger(),
        ]);
        let played = if g.play_seconds > 0 { format!(" · {} en total", human::playtime(g.play_seconds)) } else { String::new() };
        let head = Head { title: g.title.clone(), about: about(&g) + &played, tile: Tile::Game(g.clone()) };
        match sheet(app, ui, head, &mut self.list, &rows) {
            Did::Ok(Key::Play) => app.play(&g.id),
            Did::Ok(Key::Invite) => app.invite(Some(g.id)),
            Did::Set(Key::With, i) => {
                let r = app.store.update_game(&g.id, |g| g.emulator = i.checked_sub(1).map(|i| able[i].0.clone()));
                app.check(r);
            }
            Did::Set(Key::Favorite, _) | Did::Other(Act::Favorite) => app.toggle_favorite(&g.id),
            Did::Ok(Key::Cover) => app.choose_cover(g.id),
            Did::Ok(Key::Remove) => {
                let text = "El archivo del juego no se toca. Si sigue en su carpeta, volverá a aparecer al buscar juegos.";
                app.open(Ask::new(format!("¿Quitar {} de la colección?", g.title), text, "Quitar", move |app| {
                    let r = app.store.remove_game(&g.id);
                    app.check(r);
                    app.library_changed();
                }));
            }
            Did::Other(Act::Back | Act::Options) => return false,
            _ => {}
        }
        true
    }
}

type Then = Box<dyn FnOnce(&mut App)>;

/// A question to answer before going on.
pub struct Ask {
    title: String,
    text: String,
    yes: String,
    then: Option<Then>,
    list: List,
}

impl Ask {
    pub fn new(title: impl Into<String>, text: impl Into<String>, yes: impl Into<String>, then: impl FnOnce(&mut App) + 'static) -> Self {
        Self { title: title.into(), text: text.into(), yes: yes.into(), then: Some(Box::new(then)), list: List::default() }
    }
}

impl Page for Ask {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let rows = [Row::new(true, &self.yes), Row::new(false, "Volver")];
        let head = Head { title: self.title.clone(), about: self.text.clone(), tile: Tile::Icon(Icon::Question) };
        match sheet(app, ui, head, &mut self.list, &rows) {
            Did::Ok(true) => {
                if let Some(f) = self.then.take() {
                    f(app);
                }
                false
            }
            Did::Ok(false) | Did::Other(Act::Back) => false,
            _ => true,
        }
    }
}
