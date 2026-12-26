//! What appears over the shelf: a game's actions, rooms, and what is on
//! while a game runs.

use super::*;
use crate::{app::Panel, room::{HostRoom, Setup}};
use emuhub_remote::{Input as With, Player, ready};

/// Whatever is open over the shelf.
pub fn panels(app: &mut App) {
    if matches!(app.room, Room::Host(_)) {
        return host(app);
    }
    match std::mem::replace(&mut app.panel, Panel::None) {
        Panel::Game(id) => game(app, id),
        Panel::Setup(s) => setup(app, s),
        Panel::Join { code, invited } => join(app, code, invited),
        other => app.panel = other,
    }
}

/// A button as wide as its menu.
fn item(ui: &mut Ui, text: &str, danger: bool) -> bool {
    let p = pal(ui.ctx());
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    let t = ui.ctx().animate_bool_with_time(r.id, hot(ui, &r), 0.08);
    ui.painter().rect_filled(rect, 7.0, p.raised.gamma_multiply(t));
    ui.painter().text(rect.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, text, theme::strong(16.0), if danger { p.bad } else { p.text });
    control(ui, &r, 7.0);
    r.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn game(app: &mut App, id: String) {
    let Some(g) = app.store.game(&id).cloned() else { return };
    let mut then: Option<fn(&mut App, &str)> = None;
    let closed = dialog(app, "game", 420.0, |app, ui| {
        let p = pal(ui.ctx());
        heading(ui, &g.title, 21.0);
        let path = lines(ui.painter(), &g.path.to_string_lossy(), theme::text(13.0), p.muted, ui.available_width(), 2);
        ui.label(path);
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        let mut on = |ui: &mut Ui, text: &str, danger: bool, f: fn(&mut App, &str)| {
            if item(ui, text, danger) {
                then = Some(f);
            }
        };
        on(ui, "Jugar", false, App::play);
        on(ui, "Invitar amigos…", false, App::invite);
        on(ui, if g.favorite { "Quitar de favoritos" } else { "Añadir a favoritos" }, false, App::toggle_favorite);
        on(ui, "Cambiar portada…", false, |a, id| a.choose_cover(id.into()));
        let able: Vec<_> = app.store.emulators().iter().filter(|e| e.runs(&g.console)).map(|e| (e.id.clone(), e.name.clone())).collect();
        if able.len() > 1 {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                label(ui, "Abrir con");
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                let usual = app.store.console_emulator(&g.console).map_or("El de siempre".into(), |e| format!("El de siempre ({})", e.name));
                let mut options: Vec<(Option<String>, &str)> = vec![(None, usual.as_str())];
                options.extend(able.iter().map(|(id, name)| (Some(id.clone()), name.as_str())));
                let mut chosen = g.emulator.clone();
                if choice(ui, &mut chosen, &options) {
                    let r = app.store.update_game(&g.id, |g| g.emulator = chosen);
                    app.check(r);
                    app.shelf.refresh(&app.store);
                }
            });
            ui.add_space(8.0);
        }
        on(ui, "Unirse a la sala de un amigo…", false, |a, _| a.ask_code());
        on(ui, "Quitar de la biblioteca", true, |a, id| {
            let title = a.store.game(id).map_or(String::new(), |g| g.title.clone());
            let r = a.store.remove_game(id);
            if a.check(r).is_some() {
                a.say(format!("{title} quitado. Si el archivo sigue ahí, volverá al buscar juegos."));
            }
            a.shelf.refresh(&a.store);
        });
        on(ui, "Cancelar", false, |_, _| {});
    });
    match then {
        Some(f) => f(app, &id),
        None if closed || app.input.take(Act::Options) => app.close_panel(),
        None => app.panel = Panel::Game(id),
    }
}

/// Small text over a dialog's title.
fn over(ui: &mut Ui, text: &str) {
    let p = pal(ui.ctx());
    ui.label(egui::RichText::new(text).font(theme::strong(14.0)).color(p.accent));
}

fn setup(app: &mut App, mut s: Setup) {
    let title = app.store.game(&s.game).map_or(String::new(), |g| g.title.clone());
    let (mut open, mut cancel) = (false, false);
    let closed = dialog(app, "setup", 520.0, |_, ui| {
        over(ui, "Sala para jugar con amigos");
        heading(ui, title, 24.0);
        ui.add_space(10.0);
        label(ui, "¿Vas a jugar tú?");
        if choice(ui, &mut s.host_plays, &[(true, "Sí, juego"), (false, "Solo comparto la pantalla")]) {
            let (least, most) = s.range();
            s.players = s.players.clamp(least, most);
        }
        if !s.host_plays {
            muted(
                ui,
                if s.limits.seat_control {
                    "Tus mandos no llegan al juego. El primer invitado será el jugador 1."
                } else {
                    "Apaga tu mando antes de abrir la sala: con este emulador, el primer mando conectado es el jugador 1."
                },
            );
        }
        ui.add_space(10.0);
        label(ui, "¿Cuántos juegan?");
        let (least, most) = s.range();
        let options: Vec<(usize, String)> = (least..=most).map(|n| (n, n.to_string())).collect();
        let options: Vec<(usize, &str)> = options.iter().map(|(n, t)| (*n, t.as_str())).collect();
        choice(ui, &mut s.players, &options);
        let guests = human::count(s.players - s.host_plays as usize, "invitado", "invitados");
        muted(ui, if s.host_plays { format!("{guests} y tú.") } else { format!("{guests}. Tú miras.") });
        if s.limits.multitap_over > 0 && s.players > s.limits.multitap_over {
            status(ui, Mark::Ok, format!("Para {} jugadores EmuHub activa el multitap, solo en esta partida.", s.players));
        } else if most < 4 {
            status(ui, Mark::Idle, format!("Con este emulador pueden jugar {} en una sala.", human::count(most, "persona", "personas")));
        }
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            open = button(ui, "Abrir sala", Look::Primary);
            cancel = button(ui, "Cancelar", Look::Normal);
        });
    });
    if open {
        app.open_room(s);
    } else if cancel || closed {
        app.close_panel();
    } else {
        app.panel = Panel::Setup(s);
    }
}

fn copy_invite(app: &mut App, code: &str) {
    app.ctx.copy_text(code.into());
    app.sound(Sound::Ok);
    app.say(if code.contains("://") { "Enlace copiado" } else { "Código copiado" });
}

/// Who plays as which player, in the order the game sees them.
fn seats(ui: &mut Ui, r: &mut HostRoom, playing: bool) {
    let p = pal(ui.ctx());
    let can_move = r.seat_control && !playing && r.seats.len() > 1;
    let mut step = None;
    for (i, seat) in r.seats.iter().enumerate() {
        let sense = if can_move && seat.is_some() { Sense::click() } else { Sense::hover() };
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), sense);
        let moving = r.moving == Some(i);
        let fill = if moving { theme::mix(p.raised, p.accent, 0.3) } else if resp.hovered() && can_move { p.raised } else { p.bg };
        let pnt = ui.painter();
        pnt.rect_filled(rect, 8.0, fill);
        pnt.text(rect.left_center() + vec2(24.0, 0.0), Align2::CENTER_CENTER, (i + 1).to_string(), theme::title(22.0), if seat.is_some() { p.text } else { p.muted });
        let with = seat.as_ref().and_then(|s| ready(s, r.pads.0, r.pads.1));
        let (who, what, state) = match (seat, with) {
            (None, _) => ("Libre".into(), "Esperando a un invitado", Mark::Idle),
            (Some(s @ Player::Host), Some(With::Gamepad)) => (s.label(), "Con mando", Mark::Ok),
            (Some(s @ Player::Host), _) => (s.label(), "Con teclado", Mark::Ok),
            (Some(s), Some(_)) => (s.label(), "Con mando", Mark::Ok),
            (Some(s), None) => (s.label(), "Que pulse un botón de su mando", Mark::Warn),
        };
        let x = rect.left() + 52.0;
        let name = lines(pnt, &who, theme::strong(16.0), if seat.is_some() { p.text } else { p.muted }, rect.width() * 0.4, 1);
        pnt.galley(pos2(x, rect.center().y - name.size().y / 2.0), name, p.text);
        let (text, color) = if moving { ("Súbelo o bájalo", p.text) } else { (what, state_color(&p, state)) };
        let g = lines(pnt, text, theme::text(14.0), color, rect.width() * 0.45, 1);
        let gx = rect.right() - 16.0 - g.size().x;
        pnt.galley(pos2(gx, rect.center().y - g.size().y / 2.0), g, color);
        if !moving {
            state_mark(pnt, pos2(gx - 14.0, rect.center().y), state, color);
        }
        if sense.interactive() {
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Jugador {}: {who}. Mover", i + 1)));
            control(ui, &resp, 8.0);
            if resp.clicked() {
                r.moving = if moving { None } else { Some(i) };
            }
            // While held, the arrows move the player, not the focus.
            let held = r.moving == Some(i);
            let filter = EventFilter { vertical_arrows: held, horizontal_arrows: held, ..Default::default() };
            ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, filter));
            if moving {
                let (up, down) = ui.input(|i| (i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown)));
                if up || down {
                    step = Some((i, if up { -1 } else { 1 }));
                }
            }
        }
        // The one that moved takes the focus along.
        if r.moving == Some(i) && !resp.has_focus() {
            resp.request_focus();
        }
    }
    if let Some((i, d)) = step {
        r.moving = Some(emuhub_remote::move_seat(&mut r.seats, i, d));
        ui.ctx().request_repaint();
    }
}

fn invitation(app: &mut App, ui: &mut Ui, code: &str) {
    let p = pal(ui.ctx());
    ui.horizontal(|ui| {
        let copy = lines(ui.painter(), "Copiar", theme::strong(15.0), p.text, 200.0, 1).size().x + 32.0;
        let w = ui.available_width() - copy - ui.spacing().item_spacing.x;
        let (rect, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
        ui.painter().rect_filled(rect, 7.0, p.bg);
        let g = lines(ui.painter(), code, theme::text(15.0), p.text, w - 24.0, 1);
        ui.painter().galley(pos2(rect.left() + 12.0, rect.center().y - g.size().y / 2.0), g, p.text);
        if button_with(ui, "Copiar", Look::Primary, None).clicked() {
            copy_invite(app, code);
        }
    });
    if code.contains("://") {
        muted(ui, "Envía este enlace a tus amigos: al abrirlo, EmuHub entra directamente en tu sala.");
    } else {
        muted(ui, "Envía este código a tus amigos: lo pegan en «Unirse a una sala». Sirve en la misma red o con una VPN.");
    }
}

/// The room of this computer, until its game starts.
fn host(app: &mut App) {
    let Room::Host(mut r) = std::mem::take(&mut app.room) else { return };
    let title = app.store.game(&r.game).map_or(String::new(), |g| g.title.clone());
    let (mut start, mut close) = (false, false);
    let back = dialog(app, "room", 600.0, |app, ui| {
        over(ui, if r.code.is_empty() { "Abriendo la sala…" } else if r.host_plays { "Sala abierta" } else { "Sala abierta. Tú no juegas" });
        heading(ui, title, 24.0);
        ui.add_space(8.0);
        if r.code.is_empty() {
            muted(ui, "Si tu escritorio pregunta si quieres compartir la pantalla, acepta: es lo que verán tus invitados.");
            ui.add_space(10.0);
            close = button(ui, "Cancelar", Look::Normal);
            return;
        }
        let code = r.code.clone();
        invitation(app, ui, &code);
        ui.add_space(8.0);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            seats(ui, &mut r, false);
        });
        ui.add_space(4.0);
        let free = r.seats.iter().filter(|s| s.is_none()).count();
        let filled = r.seats.len() - free;
        let waiting: Vec<String> = r.waiting().iter().map(|p| p.label()).collect();
        if !waiting.is_empty() {
            let one = waiting.len() == 1;
            status(ui, Mark::Warn, format!("{} aún no {}: {} pulsar un botón de su mando.", waiting.join(", "), if one { "puede jugar" } else { "pueden jugar" }, if one { "tiene que" } else { "tienen que" }));
        } else if free == 0 {
            status(ui, Mark::Ok, "Todos listos. Puedes empezar.");
        } else if filled > r.host_plays as usize {
            status(ui, Mark::Idle, format!("{}. Espera o empieza con los que están.", if free == 1 { "Falta 1 jugador".into() } else { format!("Faltan {free} jugadores") }));
        }
        if !r.seat_control {
            muted(ui, "Con este emulador, el número de jugador lo decide el orden en que se conectan los mandos.");
        }
        for w in &r.warnings {
            status(ui, Mark::Warn, w);
        }
        muted(ui, "Tus invitados ven toda tu pantalla mientras la sala esté abierta. Se cierra sola al salir del juego.");
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_enabled_ui(r.all_ready() && !app.launching, |ui| {
                let text = if app.launching { "Abriendo el juego…".into() } else if free == 0 || filled == 0 { "Empezar partida".into() } else { format!("Empezar con {filled} de {}", r.seats.len()) };
                start = button(ui, &text, Look::Primary);
            });
            close = button(ui, "Cerrar sala", Look::Normal);
        });
    });
    if app.input.take(Act::Friends) && !r.code.is_empty() {
        copy_invite(app, &r.code);
    }
    let game = r.game.clone();
    // Going back leaves the seat first. A click outside does nothing: the
    // room is not something to close by accident.
    let escaped = back && app.ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let settle = escaped && r.moving.take().is_some();
    app.room = Room::Host(r);
    if close || (escaped && !settle) {
        app.close_room();
        app.sound(Sound::Back);
    } else if start {
        app.play(&game);
    }
}

fn pads(app: &App, ui: &mut Ui) {
    match app.input.pads() {
        0 => status(ui, Mark::Warn, "No hay ningún mando conectado"),
        n => status(ui, Mark::Ok, human::count(n, "mando conectado", "mandos conectados")),
    }
}

impl App {
    /// Asks for the invitation to a friend's room.
    pub fn ask_code(&mut self) {
        self.panel = Panel::Join { code: String::new(), invited: false };
        focus_first(&self.ctx);
    }
}

fn join(app: &mut App, mut code: String, invited: bool) {
    let (mut go, mut cancel, mut friends) = (false, false, false);
    let blocked = if app.looking { None } else { app.cannot_join() };
    let closed = dialog(app, "join", 540.0, |app, ui| {
        over(ui, "Jugar con amigos");
        heading(ui, if invited { "Te han invitado a una sala" } else { "Unirse a una sala" }, 24.0);
        ui.add_space(6.0);
        if let Some(why) = &blocked {
            status(ui, Mark::Bad, why);
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                friends = button(ui, "Ir a los ajustes", Look::Primary);
                cancel = button(ui, "Cancelar", Look::Normal);
            });
            return;
        }
        muted(ui, "No necesitas tener el juego: lo ves y lo juegas desde el equipo de tu amigo.");
        ui.add_space(6.0);
        let have = !code.trim().is_empty();
        let mut pasted = false;
        ui.horizontal(|ui| {
            let w = ui.available_width() - 100.0;
            let start = ui.data(|d| d.get_temp::<bool>(Id::unique("focus-first"))).is_some();
            let r = field(ui, "code", &mut code, "Código o enlace de la sala", w);
            go |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && have;
            if start && !have && app.glyphs == Glyphs::Keyboard {
                ui.data_mut(|d| d.remove_temp::<bool>(Id::unique("focus-first")));
                r.request_focus();
            }
            // Come from a link, there is nothing to write: on to the button.
            let paste = if have { not_first(ui, |ui| button(ui, "Pegar", Look::Normal)) } else { button(ui, "Pegar", Look::Normal) };
            if paste
                && let Ok(t) = arboard::Clipboard::new().and_then(|mut c| c.get_text())
            {
                code = t.trim().into();
                pasted = !code.is_empty();
            }
        });
        ui.add_space(4.0);
        pads(app, ui);
        if app.input.pads() == 0 {
            muted(ui, "Sin mando ves la partida pero no juegas: tu teclado y tu ratón no se envían. Conéctalo antes de entrar.");
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.add_enabled_ui(have || pasted, |ui| {
                let r = button_with(ui, "Unirse", Look::Primary, None);
                if pasted {
                    r.request_focus();
                }
                go |= r.clicked();
            });
            cancel = button(ui, "Cancelar", Look::Normal);
        });
    });
    if friends {
        app.open_settings(settings::Section::Friends);
    } else if cancel || closed {
        app.close_panel();
    } else {
        app.panel = Panel::Join { code: code.clone(), invited };
        if go {
            app.join(&code);
        }
    }
}

/// While a game runs, here or in a friend's computer.
pub fn busy(app: &mut App, ui: &mut Ui) {
    let screen = ui.max_rect();
    let p = pal(ui.ctx());
    ui.painter().rect_filled(screen, 0.0, p.bg);
    library::backdrop(app, ui.painter(), screen, 0.8);
    let margin = if screen.width() < 900.0 { 28.0 } else { 64.0 };
    let w = (screen.width() - margin * 2.0).min(620.0);
    let mut inner = area(ui, Rect::from_min_size(pos2(screen.left() + margin, screen.top() + screen.height() * 0.2), vec2(w, screen.height() * 0.76)));
    let ui = &mut inner;
    let head = |ui: &mut Ui, over: String, title: &str| {
        paragraph(ui, over, 17.0, theme::mix(p.muted, p.text, 0.4));
        ui.add(egui::Label::new(egui::RichText::new(title).font(theme::title(46.0)).color(p.text)).wrap());
        ui.add_space(8.0);
    };
    if let Some(r) = &app.running {
        let g = app.store.game(&r.id).cloned().unwrap_or_default();
        let played = r.since.elapsed().as_secs() as i64;
        head(ui, format!("Jugando con {}", r.emulator), &g.title);
        paragraph(ui, format!("Llevas {}. En total, {}.", human::playtime(played), human::playtime(g.play_seconds + played)), 16.0, p.text);
        ui.ctx().request_repaint_after(Duration::from_secs(20));
        ui.add_space(10.0);
        if button(ui, "Cerrar el juego", Look::Normal) {
            app.stop_game();
        }
        if let Room::Host(mut r) = std::mem::take(&mut app.room) {
            ui.add_space(18.0);
            card(ui, |ui| {
                heading(ui, if r.multitap { "Sala abierta, con multitap" } else { "Sala abierta" }, 17.0);
                let code = r.code.clone();
                invitation(app, ui, &code);
                ui.spacing_mut().item_spacing.y = 6.0;
                seats(ui, &mut r, true);
                for w in &r.warnings {
                    status(ui, Mark::Warn, w);
                }
            });
            app.room = Room::Host(r);
        }
        return;
    }
    let Room::Guest(g) = &app.room else { return };
    let playing = g.playing;
    if playing {
        head(ui, "En la sala de tu amigo".into(), "Jugando a distancia");
    } else {
        head(ui, "Uniéndote a la sala".into(), &g.status.clone());
    }
    pads(app, ui);
    if app.input.pads() == 0 {
        muted(ui, "Conecta un mando por cable o Bluetooth; no hace falta salir de la sala.");
    } else if playing {
        muted(ui, "Pulsa un botón de tu mando: así el anfitrión te ve listo y puede empezar la partida.");
    }
    if playing {
        muted(ui, "Para salir desde el juego: Ctrl + Alt + Mayús + Q.");
    }
    ui.add_space(12.0);
    let leave = button_with(ui, if playing { "Salir de la sala" } else { "Cancelar" }, Look::Normal, None).clicked();
    if leave || (!playing && app.back()) {
        app.leave();
    }
}
