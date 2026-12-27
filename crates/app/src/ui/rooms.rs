//! Playing with friends, and what is on while a game runs.

use super::{*, browse::{Browse, Want}, list::Tone, steps::{Chose, Mark, Plan, Step, steps}, write::Write};
use crate::{installs::State, seats::Sitter};
use emuhub_core::{Target, players::MOST};
use emuhub_remote::{self as remote, DRIVER, MOONLIGHT, SUNSHINE};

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
    /// Asks for the code of a friend's room.
    pub fn ask_code(&mut self) {
        let page = Write::new("Unirse a una sala", "Pega o escribe el código o el enlace que te ha enviado tu amigo.", "", |app, t| {
            if app.moonlight().is_some() {
                return app.join(t);
            }
            remote::Invite::decode(t).map_err(|e| format!("{e:#}"))?;
            app.open(Join::new(t));
            Ok(())
        });
        self.open(page.hint("Código o enlace de la sala"));
    }

    /// Asks whether to go into the room of a link that was opened.
    pub fn ask_link(&mut self, link: String) {
        self.open(Join::new(&link));
    }
}

/// The way into a friend's room: what is missing, and in.
struct Join {
    link: String,
    at: usize,
    /// It goes in as soon as everything is there.
    go: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum JoinDo {
    Go,
    Name,
    Retry,
    Own,
    Site,
    Back,
}

impl Join {
    fn new(link: &str) -> Self {
        Self { link: link.into(), at: 0, go: false }
    }
}

impl Page for Join {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        use JoinDo as D;
        let have = app.moonlight().is_some();
        if have && self.go {
            let r = app.join(&self.link);
            r.err().into_iter().for_each(|e| app.fail(e));
            return false;
        }
        let build = app.installs.list.get(MOONLIGHT.id).and_then(|p| p.here()).map(|b| b.bytes());
        let job = app.installs.job(MOONLIGHT.id);
        let (busy, failed) = (job.is_some_and(|j| !j.over()), job.is_some_and(|j| matches!(j.state, State::Failed(_))) && !have);
        let tool = Step::new(Mark::Icon(Icon::Friends), MOONLIGHT.name, if have { "El programa que muestra la partida." } else { "El programa que muestra la partida. EmuHub lo baja de su web oficial." });
        let tool = match (job, build) {
            _ if have => tool.state(Tone::Ok, "Listo"),
            (Some(j), _) => tool.job(j, app.installs.paused),
            (None, Some(b)) => tool.state(Tone::Plain, format!("{}, solo esta vez", human::mb(b))),
            (None, None) => tool.state(Tone::Warn, "Instálalo tú"),
        };
        let pad = Step::new(Mark::Icon(Icon::Pad), "Tu mando", "Sin mando puedes entrar, pero solo miras.");
        let pad = if app.seats.own_pads() > 0 { pad.state(Tone::Ok, "Conectado") } else { pad.state(Tone::Warn, "Sin conectar") };
        let name = match remote::clean_name(&app.store.settings().remote_name) {
            n if n.is_empty() => remote::default_name(),
            n => n,
        };
        let steps_ = vec![tool, pad, Step::new(Mark::Icon(Icon::Settings), "Tu nombre", "Así te ve quien te invita.").state(Tone::Plain, if name.is_empty() { "Sin poner" } else { &name })];
        let (title, about) = if failed {
            ("Se cortó la descarga", "Revisa tu conexión. Lo que ya bajó no se pierde, y la invitación sirve mientras tu amigo no cierre la sala.")
        } else if busy {
            ("Preparando la entrada…", "Entras solo en cuanto termine. No hace falta que hagas nada más.")
        } else {
            ("Te han invitado a una sala", "No necesitas tener el juego: lo ves y lo juegas desde el equipo de tu amigo.")
        };
        let mut buttons = vec![];
        if failed {
            buttons.push((D::Retry, "Seguir donde quedó"));
        } else if !busy && (have || build.is_some()) {
            buttons.push((D::Go, if have { "Entrar" } else { "Instalar y entrar" }));
        } else if !busy {
            buttons.extend([(D::Own, "Elegir el programa"), (D::Site, "Abrir su web")]);
        }
        if !busy {
            buttons.push((D::Name, "Cambiar mi nombre"));
        }
        buttons.push((D::Back, if busy { "Cancelar" } else if failed { "Salir" } else { "Ahora no" }));
        let buttons: Vec<_> = buttons.into_iter().map(|b| (b.0, b.1.to_string())).collect();
        let note = "Sin cuenta y sin permisos de administrador. Entra solo en salas de gente que conozcas.";
        match steps(app, ui, Plan { title, about, steps: steps_, warn: "", note }, &buttons, &mut self.at) {
            Chose::Nothing => {}
            Chose::Back | Chose::This(D::Back) => {
                app.cancel_install(MOONLIGHT.id);
                return false;
            }
            Chose::This(D::Go) => {
                self.go = true;
                if !have {
                    app.install([MOONLIGHT.id]);
                }
            }
            Chose::This(D::Retry) => {
                self.go = true;
                app.retry_installs();
            }
            Chose::This(D::Name) => app.open(settings::write_name(app)),
            Chose::This(D::Own) => app.open(Browse::new("¿Dónde está Moonlight?", Want::Program, |app, p| app.change_settings(|s| s.moonlight = Target::chosen(p).to_string()))),
            Chose::This(D::Site) => {
                let r = emuhub_core::paths::open_external(MOONLIGHT.website.as_ref());
                app.check(r);
            }
        }
        true
    }
}

/// What this computer needs to open its first room.
pub struct FirstRoom {
    game: Option<String>,
    at: usize,
    /// It opens as soon as everything is there.
    go: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum FirstDo {
    Go,
    Ask,
    Watch,
    Retry,
    Back,
}

impl FirstRoom {
    pub fn new(game: Option<String>) -> Self {
        Self { game, at: 0, go: false }
    }

    fn open(&self, app: &mut App, gamepads: bool) -> bool {
        app.open_room(gamepads);
        app.open(RoomPage::new(self.game.clone()));
        false
    }
}

impl Page for FirstRoom {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        use FirstDo as D;
        let (have, pads) = (app.sunshine().is_some(), remote::gamepads_ready());
        if have && pads && self.go {
            return self.open(app, true);
        }
        let list = &app.installs.list;
        let bytes = |id: &str| list.get(id).and_then(|p| p.here()).map(|b| b.bytes());
        let state = |id: &str| app.installs.job(id).map(|j| j.state.clone());
        let (tool, driver) = (state(SUNSHINE.id).filter(|_| !have), state(DRIVER).filter(|_| !pads));
        let is = |s: &Option<State>, f: fn(&State) -> bool| s.as_ref().is_some_and(f);
        let busy = [&tool, &driver].into_iter().any(|s| is(s, |s| matches!(s, State::Waiting | State::Downloading(_) | State::Unpacking | State::Asking)));
        let failed = !busy && [&tool, &driver].into_iter().any(|s| is(s, |s| matches!(s, State::Failed(_))));
        let (denied, restart, asking) = (driver == Some(State::Denied), driver == Some(State::Restart), driver == Some(State::Asking));

        let paused = app.installs.paused;
        let row = |s: Step, ok: bool, id: &str, else_: String| match app.installs.job(id) {
            _ if ok => s.state(Tone::Ok, "Listo"),
            Some(j) => s.job(j, paused),
            None => s.state(Tone::Plain, else_),
        };
        let share = Step::new(Mark::Icon(Icon::Friends), "Compartir el juego", if have { "Con Sunshine" } else { "Instala Sunshine desde su web oficial" });
        let how = if cfg!(windows) { "Instala ViGEmBus, el mando virtual de Windows" } else { "Permiso para crear mandos virtuales" };
        let asks = match bytes(DRIVER) {
            Some(b) => format!("{} · Windows pedirá permiso", human::mb(b)),
            None => "Tu contraseña, una vez".into(),
        };
        let rows = vec![
            row(share, have, SUNSHINE.id, bytes(SUNSHINE.id).map_or("Instálalo tú".into(), human::mb)),
            row(Step::new(Mark::Icon(Icon::Pad), "Los mandos de tus amigos", how), pads, DRIVER, asks),
        ];
        let (title, about) = if failed && have {
            ("Tus amigos solo podrían mirar", "Tu equipo todavía no puede crear sus mandos.")
        } else if failed {
            ("Se cortó la descarga", "Lo que ya bajó no se pierde. Comprueba tu conexión y vuelve a intentarlo.")
        } else if asking && cfg!(windows) {
            ("Acepta el aviso de Windows", "Debe decir Nefarius Software Solutions; si dice otra cosa, cancélalo. Ese aviso no responde al mando: usa el teclado o el ratón.")
        } else if asking {
            ("Escribe tu contraseña", "Tu sistema pregunta si EmuHub puede crear los mandos de tus amigos. Esa ventana no responde al mando: usa el teclado o el ratón.")
        } else if busy {
            ("Preparando tu sala…", "Se abre sola en cuanto termine.")
        } else if restart {
            ("Falta reiniciar el equipo", "Los mandos de tus amigos funcionarán después. Mientras, puedes abrir una sala solo para mirar.")
        } else if denied {
            ("Sin ese permiso, tus amigos solo miran", "Tu equipo no puede crear sus mandos. Puedes dar el permiso ahora o más tarde.")
        } else {
            ("Prepara tu primera sala", "Se hace una vez. Después, abrir una sala es un solo botón.")
        };
        let warn = if cfg!(windows) || busy {
            "Mientras la sala esté abierta, tus amigos ven toda tu pantalla, también las notificaciones."
        } else {
            "Mientras la sala esté abierta, tus amigos ven toda tu pantalla, también las notificaciones. Al abrirla, tu escritorio puede preguntar qué pantalla compartir."
        };
        let mut buttons = vec![];
        if busy {
            buttons.push((D::Back, "Cancelar"));
        } else {
            if failed {
                buttons.push((D::Retry, if have { "Reintentar" } else { "Seguir donde quedó" }));
            } else if denied {
                buttons.push((D::Ask, "Volver a pedirlo"));
            } else if !restart {
                buttons.push((D::Go, "Preparar y abrir la sala"));
            }
            if have {
                buttons.push((D::Watch, "Abrir solo para mirar"));
            }
            buttons.push((D::Back, if denied || restart || failed { "Volver" } else { "Ahora no" }));
        }
        let buttons: Vec<_> = buttons.into_iter().map(|b| (b.0, b.1.to_string())).collect();
        let plan = Plan { title, about, steps: rows, warn, note: "Tus amigos no instalan nada de esto: solo EmuHub." };
        match steps(app, ui, plan, &buttons, &mut self.at) {
            Chose::Nothing => {}
            Chose::Back | Chose::This(D::Back) => {
                app.cancel_install(DRIVER);
                app.cancel_install(SUNSHINE.id);
                return false;
            }
            Chose::This(D::Go | D::Ask) => {
                self.go = true;
                app.install([(SUNSHINE.id, have), (DRIVER, pads)].into_iter().filter(|x| !x.1).map(|x| x.0));
            }
            Chose::This(D::Retry) => {
                self.go = true;
                app.retry_installs();
            }
            Chose::This(D::Watch) => return self.open(app, false),
        }
        true
    }
}

fn copy_invite(app: &mut App, code: &str) {
    app.ctx.copy_text(code.into());
    app.sound(Sound::Ok);
    app.say(if code.contains("://") { "Enlace copiado: envíaselo a tus amigos" } else { "Código copiado: envíaselo a tus amigos" });
}

/// Who is left out when the room closes, if anyone is in.
pub fn cut(app: &App) -> String {
    match app.seats.guest_names()[..] {
        [] => String::new(),
        ref names => format!("Se cortará la conexión con {}.", human::all_of(names)),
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
        let (code, warning, plays) = (r.code.clone(), r.warnings.last().cloned(), r.gamepads);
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
            1 if !plays => format!("{} está dentro y ve tu pantalla.", names[0]),
            _ if !plays => format!("{} están dentro y ven tu pantalla.", human::all_of(&names)),
            1 => format!("{} está dentro. {}", names[0], seats::HOW),
            _ => format!("{} están dentro. {}", human::all_of(&names), seats::HOW),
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
