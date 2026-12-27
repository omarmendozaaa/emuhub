//! Playing with friends, and what is on while a game runs.

use super::{*, write::Write};
use crate::seats::Sitter;
use emuhub_core::players::MOST;

/// The ways to play with someone.
#[derive(Default)]
pub struct Friends {
    list: List,
}

#[derive(Clone)]
enum Way {
    Open,
    Join,
    Settings,
}

impl Page for Friends {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let rows = [
            Row::new(Way::Open, "Abrir una sala").note("Tus amigos ven tu pantalla y juegan con sus mandos, al juego que elijáis después. Sigue abierta hasta que la cierres."),
            Row::new(Way::Join, "Unirse a la sala de un amigo").note("No necesitas tener el juego: lo ves y lo juegas desde el equipo de tu amigo."),
            Row::new(Way::Settings, "Ajustes de las salas"),
        ];
        let head = Head { title: "Jugar con amigos".into(), about: "Cada uno en su casa, como si estuvierais en el mismo sofá.".into(), tile: Tile::Icon(Icon::Friends) };
        match sheet(app, ui, head, &mut self.list, &rows) {
            Did::Ok(Way::Join) => app.ask_code(),
            Did::Ok(Way::Open) => {
                app.invite(None);
                // Back from the room is back to the games.
                return !app.room.hosting();
            }
            Did::Ok(Way::Settings) => app.open_settings(settings::Section::Friends),
            Did::Other(Act::Back) => return false,
            _ => {}
        }
        true
    }
}

impl App {
    /// Whether this computer can join rooms; if not, says what to do.
    fn can_join(&mut self) -> bool {
        let Some(why) = self.cannot_join().filter(|_| !self.looking) else { return true };
        self.open(game::Ask::new("Falta Moonlight", why, "Ir a los ajustes", |app| app.open_settings(settings::Section::Friends)));
        false
    }

    /// Asks for the code of a friend's room.
    pub fn ask_code(&mut self) {
        if self.can_join() {
            let page = Write::new("Unirse a una sala", "Pega o escribe el código o el enlace que te ha enviado tu amigo.", "", |app, t| app.join(t));
            self.open(page.hint("Código o enlace de la sala"));
        }
    }

    /// Asks whether to go into the room of a link that was opened.
    pub fn ask_link(&mut self, link: String) {
        if self.can_join() {
            let pads = if self.seats.own_pads() == 0 { " Conecta antes un mando: sin él ves la partida pero no juegas." } else { "" };
            self.open(game::Ask::new("Te han invitado a una sala", format!("No necesitas tener el juego: lo ves y lo juegas desde el equipo de tu amigo.{pads}"), "Unirse", move |app| {
                if let Err(e) = app.join(&link) {
                    app.fail(e);
                }
            }));
        }
    }
}

fn copy_invite(app: &mut App, code: &str) {
    app.ctx.copy_text(code.into());
    app.sound(Sound::Ok);
    app.say(if code.contains("://") { "Enlace copiado: envíaselo a tus amigos" } else { "Código copiado: envíaselo a tus amigos" });
}

/// "Ana, Leo y Mar".
fn all_of(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => one.to_string(),
        [some @ .., last] => format!("{} y {last}", some.join(", ")),
    }
}

/// Who is left out when the room closes, if anyone is in.
pub fn cut(app: &App) -> String {
    match app.seats.guest_names()[..] {
        [] => String::new(),
        ref names => format!("Se cortará la conexión con {}.", all_of(names)),
    }
}

/// The room of this computer: who is in and who plays, whatever the game.
pub struct RoomPage {
    /// The game it was opened for, if it was.
    game: Option<String>,
    up: bool,
    at: usize,
    button: usize,
}

impl RoomPage {
    pub fn new(game: Option<String>) -> Self {
        // Inviting comes first.
        Self { game, up: false, at: 0, button: 1 }
    }

    fn close(app: &mut App) {
        if app.seats.guests() == 0 {
            app.close_room();
        } else {
            app.open(game::Ask::new("¿Cerrar la sala?", cut(app), "Cerrar la sala", |app| app.close_room()));
        }
    }
}

impl Page for RoomPage {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let Room::Host(r) = &app.room else { return false };
        let (code, warning) = (r.code.clone(), r.warnings.last().cloned());
        if code.is_empty() {
            let head = Head { title: "Tu sala".into(), about: "Abriendo la sala…".into(), tile: Tile::Icon(Icon::Friends) };
            let rows = [Row::new((), "Cancelar").note("Si tu escritorio pregunta si quieres compartir la pantalla, acepta: es lo que verán tus invitados.")];
            let stop = matches!(sheet(app, ui, head, &mut List::default(), &rows), Did::Ok(()) | Did::Other(Act::Back));
            if stop {
                app.close_room();
            }
            return !stop;
        }
        let game = self.game.as_ref().and_then(|id| app.store.game(id)).cloned();
        let play = game.as_ref().map_or("Elegir juego".into(), |g| format!("Jugar a {}", g.title));
        let link = code.contains("://");
        let items = [Item { main: true, ..Item::text(&play) }, Item::text(if link { "Copiar enlace" } else { "Copiar código" }), Item::text("Cerrar sala")];

        let mut chosen = None;
        for a in seats::listen(app, MOST) {
            let before = (self.up, self.at, self.button);
            match a {
                Act::Up => self.up = true,
                Act::Down => self.up = false,
                Act::Left if self.up => self.at = self.at.saturating_sub(1),
                Act::Right if self.up => self.at = (self.at + 1).min(MOST - 1),
                Act::Left => self.button = self.button.saturating_sub(1),
                Act::Right => self.button = (self.button + 1).min(items.len() - 1),
                Act::Ok if self.up => seats::change(app, self.at, seats::me(app)),
                Act::Ok => chosen = Some(self.button),
                Act::Favorite => chosen = Some(1),
                Act::Back => return false,
                _ => {}
            }
            if before != (self.up, self.at, self.button) {
                moved(app);
            }
        }

        let c = pal(ui.ctx());
        let m = spots(ui).middle;
        let height = (m.height() - 270.0).clamp(104.0, 250.0);
        let top = m.top() + (m.height() - height - 270.0).max(0.0) * 0.3;
        let names = app.seats.guest_names();
        let state = match names.len() {
            0 => "Aún no ha entrado nadie. Envía el enlace a tus amigos.".replace("enlace", if link { "enlace" } else { "código" }),
            1 => format!("{} está dentro. {}", names[0], seats::HOW),
            _ => format!("{} están dentro. {}", all_of(&names), seats::HOW),
        };
        let y = title(ui, pos2(m.left(), top), m.width() * 0.58, "Tu sala", &state) + 26.0;
        let p = ui.painter();
        p.text(pos2(m.right(), top + 6.0), Align2::RIGHT_TOP, if link { "Enlace de la sala" } else { "Código de la sala" }, theme::text(17.0), c.muted);
        // Whole if it can be: a code may have to be read aloud.
        let (wide, size) = (m.width() * 0.38, if link { 18.0 } else { 24.0 });
        let whole = p.layout_no_wrap(code.clone(), theme::strong(size), c.text).size().x;
        let shown = lines(p, &code, theme::strong((size * wide / whole.max(1.0)).clamp(14.0, size) - 0.1), c.text, wide, 1);
        p.galley(pos2(m.right() - shown.size().x, top + 32.0), shown, c.text);
        let (clicked, y) = seats::row(app, ui, Rect::from_min_size(pos2(m.left(), y), vec2(m.width(), height)), MOST, self.up.then_some(self.at));
        if let Some(i) = clicked {
            (self.up, self.at) = (true, i);
            seats::change(app, i, Sitter::Keyboard);
        }
        seats::watchers(app, ui, pos2(m.left(), y + 16.0), m.width(), MOST);
        let low = y + 56.0;
        let center = pos2(m.center().x, low + ((m.bottom() - low) * 0.5).max(38.0));
        if let Some(i) = bar(ui, center, &items, (!self.up).then_some(self.button)) {
            (self.up, self.button) = (false, i);
            chosen = Some(i);
        }

        let note = warning.unwrap_or_else(|| "La sala sigue abierta de un juego a otro. Al abrir cada juego podéis cambiar quién juega.".into());
        let mut hints = if self.up {
            vec![(Act::Ok, if app.seats.at(self.at).is_some() { "Liberar el sitio" } else { "Sentarme aquí" })]
        } else {
            vec![(Act::Ok, "Elegir")]
        };
        hints.extend(seats::own_hints(app));
        footer(app, ui, &hints, &note);

        match (chosen, game) {
            (Some(0), Some(g)) => app.play(&g.id),
            (Some(0), None) => {
                // The room stays open behind.
                app.pages.clear();
                app.home.undock();
                return false;
            }
            (Some(1), _) => copy_invite(app, &code),
            (Some(_), _) => Self::close(app),
            _ => {}
        }
        true
    }
}

fn pads(app: &App) -> String {
    match app.seats.own_pads() {
        0 => "No hay ningún mando conectado: conéctalo por cable o Bluetooth, sin salir de la sala.".into(),
        n => format!("{}. En la sala, pulsa L y R a la vez para jugar, y B para solo mirar.", human::count(n, "mando conectado", "mandos conectados")),
    }
}

#[derive(Clone)]
enum BusyKey {
    Stop,
    Copy,
    Leave,
    Seat,
}

/// While a game runs, here or in a friend's computer.
pub fn busy(app: &mut App, ui: &mut Ui) {
    use BusyKey as K;
    let mut list = std::mem::take(&mut app.busy);
    list.fixed = !matches!(&app.room, Room::Guest(g) if !g.playing);
    if let Some(r) = &app.running {
        let g = app.store.game(&r.id).cloned().unwrap_or_default();
        let played = r.since.elapsed().as_secs() as i64;
        let about = format!("Jugando con {} · Llevas {}, {} en total", r.emulator, human::playtime(played), human::playtime(g.play_seconds + played));
        let mut rows = vec![Row::new(K::Stop, "Cerrar el juego").note(if r.asked { "Si no se cierra, púlsalo otra vez para cerrarlo a la fuerza." } else { "Guarda antes la partida en el propio juego." })];
        let mut code = String::new();
        if let Room::Host(h) = &app.room {
            code = h.code.clone();
            rows.push(Row::new(K::Copy, "Copiar la invitación").note("Quien entre ahora mira, y puede jugar en el siguiente juego."));
        }
        if r.seats > 0 {
            rows.push(Row::head(K::Seat, "Jugadores"));
            for i in 0..r.seats {
                if let Some(who) = app.seats.at(i) {
                    rows.push(Row::new(K::Seat, format!("{}. {}", i + 1, app.seats.name(who))));
                }
            }
            rows.extend(app.seats.watching(r.seats).into_iter().map(|n| Row::new(K::Seat, n).value("Mirando")));
        }
        let head = Head { title: g.title.clone(), about, tile: Tile::Game(g) };
        match sheet(app, ui, head, &mut list, &rows) {
            Did::Ok(K::Stop) => app.stop_game(),
            Did::Ok(K::Copy) => copy_invite(app, &code),
            _ => {}
        }
    } else if let Room::Guest(g) = &app.room {
        let playing = g.playing;
        let head = Head {
            title: if playing { "En la sala de tu amigo".into() } else { "Uniéndote a la sala".into() },
            about: if playing { "Para salir desde el juego: Ctrl + Alt + Mayús + Q".into() } else { g.status.clone() },
            tile: Tile::Icon(Icon::Friends),
        };
        let rows = [Row::new(K::Leave, if playing { "Salir de la sala" } else { "Cancelar" }).note(pads(app))];
        match sheet(app, ui, head, &mut list, &rows) {
            Did::Ok(_) => app.leave(),
            Did::Other(Act::Back) if !playing => app.leave(),
            _ => {}
        }
    }
    app.busy = list;
}
