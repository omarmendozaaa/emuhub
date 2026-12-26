//! Playing with friends, and what is on while a game runs.

use super::{*, list::Tone, write::Write};
use crate::room::{HostRoom, Setup};
use emuhub_remote::{Input as With, Player, ready};

/// The ways to play with someone.
#[derive(Default)]
pub struct Friends {
    list: List,
}

#[derive(Clone)]
enum Way {
    Join,
    Invite(String),
    Settings,
}

impl Page for Friends {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let mut rows = vec![Row::new(Way::Join, "Unirse a la sala de un amigo").note("No necesitas tener el juego: lo ves y lo juegas desde el equipo de tu amigo.")];
        if let Some(g) = app.home.current() {
            rows.push(Row::new(Way::Invite(g.id.clone()), format!("Invitar a {}", g.title)).note("Para invitar a otro juego, abre sus opciones desde Inicio o la Colección."));
        }
        rows.push(Row::new(Way::Settings, "Ajustes de las salas"));
        let head = Head { title: "Jugar con amigos".into(), about: "Cada uno en su casa, como si estuvierais en el mismo sofá.".into(), tile: Tile::Icon(Icon::Friends) };
        match sheet(app, ui, head, &mut self.list, &rows) {
            Did::Ok(Way::Join) => app.ask_code(),
            Did::Ok(Way::Invite(id)) => app.invite(&id),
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
            let pads = if self.input.pads() == 0 { " Conecta antes un mando: sin él ves la partida pero no juegas." } else { "" };
            self.open(game::Ask::new("Te han invitado a una sala", format!("No necesitas tener el juego: lo ves y lo juegas desde el equipo de tu amigo.{pads}"), "Unirse", move |app| {
                if let Err(e) = app.join(&link) {
                    app.fail(e);
                }
            }));
        }
    }
}

/// Who plays, before opening a room.
pub struct SetupPage {
    s: Setup,
    list: List,
}

#[derive(Clone)]
enum SetupKey {
    Open,
    Players,
    Mine,
}

impl SetupPage {
    pub fn new(s: Setup) -> Self {
        Self { s, list: List::default() }
    }
}

impl Page for SetupPage {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        use SetupKey as K;
        let s = &mut self.s;
        let Some(g) = app.store.game(&s.game).cloned() else { return false };
        let (least, most) = s.range();
        let guests = human::count(s.players - s.host_plays as usize, "invitado", "invitados");
        let players = if s.limits.multitap_over > 0 && s.players > s.limits.multitap_over {
            format!("Para {} jugadores EmuHub activa el multitap, solo en esta partida.", s.players)
        } else if most < 4 {
            format!("Con este emulador pueden jugar {} en una sala.", human::count(most, "persona", "personas"))
        } else if s.host_plays {
            format!("{guests} y tú.")
        } else {
            format!("{guests}. Tú miras.")
        };
        let mine = match (s.host_plays, s.limits.seat_control) {
            (true, _) => "Si solo compartes la pantalla, juegan tus invitados y tú miras.",
            (false, true) => "Tus mandos no llegan al juego. El primer invitado será el jugador 1.",
            (false, false) => "Apaga tu mando antes de abrir la sala: con este emulador, el primer mando conectado es el jugador 1.",
        };
        let rows = [
            Row::new(K::Open, "Abrir la sala").note("Tus invitados ven toda tu pantalla mientras esté abierta. Se cierra sola al salir del juego."),
            Row::new(K::Players, "Jugadores").pick((least..=most).map(|n| n.to_string()), s.players - least).note(players),
            Row::new(K::Mine, "Juego yo también").switch(s.host_plays).note(mine),
        ];
        let head = Head { title: g.title.clone(), about: "Sala para jugar con amigos".into(), tile: Tile::Game(g) };
        match sheet(app, ui, head, &mut self.list, &rows) {
            Did::Ok(K::Open) => {
                app.open_room(self.s.clone());
                return false;
            }
            Did::Set(K::Players, i) => s.players = least + i,
            Did::Set(K::Mine, on) => {
                s.host_plays = on == 1;
                let (least, most) = s.range();
                s.players = s.players.clamp(least, most);
            }
            Did::Other(Act::Back) => return false,
            _ => {}
        }
        true
    }
}

fn copy_invite(app: &mut App, code: &str) {
    app.ctx.copy_text(code.into());
    app.sound(Sound::Ok);
    app.say(if code.contains("://") { "Enlace copiado: envíaselo a tus amigos" } else { "Código copiado: envíaselo a tus amigos" });
}

/// Someone's place and how they are: name, state and whether they can play.
fn seat(r: &HostRoom, i: usize) -> (String, &'static str, Tone) {
    let Some(s) = &r.seats[i] else { return ("Libre".into(), "Esperando a un invitado", Tone::Plain) };
    match (ready(s, r.pads.0, r.pads.1), s) {
        (Some(With::Gamepad), _) => (s.label(), "Con mando", Tone::Ok),
        (_, Player::Host) => (s.label(), "Con teclado", Tone::Ok),
        _ => (s.label(), "Que pulse un botón", Tone::Warn),
    }
}

/// The colour of each player, as on consoles.
const PLAYERS: [Color32; 4] = [Color32::from_rgb(0x2f, 0x5f, 0xd0), Color32::from_rgb(0xb3, 0x47, 0x2f), Color32::from_rgb(0x2b, 0x7d, 0x4a), Color32::from_rgb(0x8a, 0x5a, 0x12)];

/// The room of this computer, until its game starts.
pub fn host(app: &mut App, ui: &mut Ui) {
    let Room::Host(mut r) = std::mem::take(&mut app.room) else { return };
    let g = app.store.game(&r.game).cloned().unwrap_or_default();
    if r.code.is_empty() {
        let head = Head { title: g.title.clone(), about: "Abriendo la sala…".into(), tile: Tile::Game(g) };
        let rows = [Row::new((), "Cancelar").note("Si tu escritorio pregunta si quieres compartir la pantalla, acepta: es lo que verán tus invitados.")];
        let did = sheet(app, ui, head, &mut List::default(), &rows);
        app.room = Room::Host(r);
        if matches!(did, Did::Ok(()) | Did::Other(Act::Back)) {
            app.close_room();
            app.turn(Sound::Back);
        }
        return;
    }
    let free = r.seats.iter().filter(|s| s.is_none()).count();
    let filled = r.seats.len() - free;
    let can_start = r.all_ready() && !app.launching;
    let can_move = r.seat_control && r.seats.len() > 1;
    let start = if free == 0 || filled == 0 { "Empezar".to_string() } else { format!("Empezar con {filled} de {}", r.seats.len()) };
    let copy = if r.code.contains("://") { "Copiar enlace" } else { "Copiar código" };
    let items = [Item { main: true, off: !can_start, ..Item::text(&start) }, Item::text(copy), Item::text("Cerrar sala")];

    // What the player asks for.
    let (mut chosen, mut close) = (None, false);
    for a in std::mem::take(&mut app.input.acts) {
        let last = r.seats.len() - 1;
        let before = (r.up, r.at, r.button, r.moving);
        match (a, r.moving) {
            (Act::Left | Act::Right, Some(i)) => {
                let to = emuhub_remote::move_seat(&mut r.seats, i, if a == Act::Left { -1 } else { 1 });
                (r.moving, r.at) = (Some(to), to);
            }
            (Act::Ok | Act::Back, Some(_)) => r.moving = None,
            (_, Some(_)) => {}
            (Act::Up, _) if can_move => r.up = true,
            (Act::Down, _) => r.up = false,
            (Act::Left, _) if r.up => r.at = r.at.saturating_sub(1),
            (Act::Right, _) if r.up => r.at = (r.at + 1).min(last),
            (Act::Left, _) => r.button = r.button.saturating_sub(1),
            (Act::Right, _) => r.button = (r.button + 1).min(items.len() - 1),
            (Act::Ok, _) if r.up => r.moving = r.seats[r.at].is_some().then_some(r.at),
            (Act::Ok, _) => chosen = Some(r.button),
            (Act::Favorite, _) => chosen = Some(1),
            (Act::Back, _) => close = true,
            _ => {}
        }
        if before != (r.up, r.at, r.button, r.moving) {
            moved(app);
        }
    }

    let c = pal(ui.ctx());
    let m = spots(ui).middle;
    let side = (m.height() - 270.0).clamp(80.0, 220.0).min((m.width() - 78.0) / 4.0);
    let spare = (m.height() - side - 230.0).max(0.0);
    let waiting: Vec<String> = r.waiting().iter().map(|p| p.label()).collect();
    let state = if !waiting.is_empty() {
        let one = waiting.len() == 1;
        format!("{} aún no {}: {} pulsar un botón de su mando", waiting.join(", "), if one { "puede jugar" } else { "pueden jugar" }, if one { "tiene que" } else { "tienen que" })
    } else if free == 0 {
        "Todos listos".into()
    } else {
        format!("Sala abierta · {}", if free == 1 { "Falta 1 jugador".into() } else { format!("Faltan {free} jugadores") })
    };
    let top = m.top() + spare * 0.3;
    let y = title(ui, pos2(m.left(), top), m.width() * 0.6, &g.title, &state) + 26.0;
    let p = ui.painter();
    let link = r.code.contains("://");
    p.text(pos2(m.right(), top + 6.0), Align2::RIGHT_TOP, if link { "Enlace de la sala" } else { "Código de la sala" }, theme::text(17.0), c.muted);
    let code = lines(p, &r.code, theme::strong(if link { 18.0 } else { 24.0 }), c.text, m.width() * 0.36, 1);
    p.galley(pos2(m.right() - code.size().x, top + 32.0), code, c.text);

    for i in 0..r.seats.len() {
        let lifted = r.moving == Some(i);
        let q = Rect::from_min_size(pos2(m.left() + i as f32 * (side + 26.0), y - if lifted { 10.0 } else { 0.0 }), Vec2::splat(side));
        let (who, how, tone) = seat(&r, i);
        let taken = r.seats[i].is_some();
        let resp = press(ui, q, ("seat", i), &format!("Jugador {}: {who}. {how}", i + 1));
        let p = ui.painter();
        // The colour goes with who plays, not with the place.
        let color = match &r.seats[i] {
            None => c.soft,
            Some(Player::Host) => PLAYERS[0],
            Some(Player::Guest(n, _)) => PLAYERS[*n % 4],
        };
        let ink = if taken { Color32::WHITE } else { c.muted };
        p.rect_filled(q, round(side), color);
        let pad = side * 0.1;
        p.text(q.min + vec2(pad, pad * 0.7), Align2::LEFT_TOP, (i + 1).to_string(), theme::strong(side * 0.2), ink);
        if how == "Con mando" {
            icon(p, pos2(q.right() - pad - side * 0.08, q.top() + pad + side * 0.07), side * 0.16, Icon::Pad, ink, 1.5);
        }
        let name = lines(p, &who, theme::strong((side * 0.1).max(14.0)), ink, side - pad * 2.0, 2);
        p.galley(pos2(q.left() + pad, q.bottom() - pad - name.size().y), name, ink);
        let color = match tone {
            Tone::Warn | Tone::Bad => c.warn,
            _ => c.muted,
        };
        let text = lines(p, if lifted { "Muévelo a los lados" } else { how }, theme::medium(16.0), color, side + 20.0, 1);
        p.galley(pos2(q.left(), y + side + 14.0), text, color);
        if r.up && r.at == i {
            resp.request_focus();
            ring(p, q, round(side));
        }
        if resp.clicked() && can_move {
            (r.up, r.at) = (true, i);
            app.input.later.push(Act::Ok);
            ui.ctx().request_repaint();
        }
    }
    let low = y + side + 40.0;
    let center = pos2(m.center().x, low + ((m.bottom() - low) * 0.5).max(38.0));
    if let Some(i) = bar(ui, center, &items, (!r.up).then_some(r.button)) {
        chosen = Some(i);
    }
    let note = match r.warnings.last() {
        Some(w) => w.clone(),
        None if !r.seat_control => "Con este emulador, el número de jugador lo decide el orden en que se conectan los mandos.".into(),
        None if link => "Tus amigos abren el enlace y entran directamente. Se cierra sola al salir del juego.".into(),
        None => "Tus amigos lo escriben en «Unirse a una sala». Sirve en la misma red o con una VPN.".into(),
    };
    let hints: &[(Act, &str)] = match (r.moving.is_some(), r.up) {
        (true, _) => &[(Act::Left, "Mover"), (Act::Ok, "Dejar aquí")],
        (_, true) => &[(Act::Ok, "Mover jugador"), (Act::Down, "Empezar"), (Act::Back, "Volver")],
        _ if can_move => &[(Act::Ok, "Elegir"), (Act::Up, "Jugadores"), (Act::Back, "Volver")],
        _ => &[(Act::Ok, "Elegir"), (Act::Back, "Volver")],
    };
    footer(app, ui, hints, &note);

    let (code, id) = (r.code.clone(), r.game.clone());
    let alone = filled <= r.host_plays as usize;
    app.room = Room::Host(r);
    match chosen {
        Some(0) if can_start => app.play(&id),
        Some(0) => app.fail("aún no están listos todos los jugadores"),
        Some(1) => copy_invite(app, &code),
        Some(_) => close = true,
        None => {}
    }
    if close {
        // With someone in it, not by accident.
        if alone || app.closing {
            app.close_room();
            app.turn(Sound::Back);
        } else {
            app.closing = true;
            app.say("Hay invitados en la sala. Pulsa otra vez para cerrarla.");
        }
    } else if chosen.is_some() {
        app.closing = false;
    }
}

fn pads(app: &App) -> String {
    match app.input.pads() {
        0 => "No hay ningún mando conectado: conéctalo por cable o Bluetooth, sin salir de la sala.".into(),
        n => format!("{}. Pulsa un botón: así el anfitrión te ve listo.", human::count(n, "mando conectado", "mandos conectados")),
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
            rows.push(Row::new(K::Copy, "Copiar la invitación").note("La sala se cierra sola al salir del juego."));
            rows.push(Row::head(K::Seat, if h.multitap { "Sala abierta, con multitap" } else { "Sala abierta" }));
            for i in 0..h.seats.len() {
                let (who, how, tone) = seat(h, i);
                rows.push(Row::new(K::Seat, format!("{}. {who}", i + 1)).state(tone, how).note(h.warnings.last().map_or("", |w| w)));
            }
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
