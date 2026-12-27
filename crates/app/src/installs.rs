//! Putting in place the programs the user asks for: they download one after
//! another in the background, whatever the user does meanwhile.

use crate::{app::App, updates::updater};
use emuhub_core::{admin::Answer, packages::{self, Format, List, Package, RUNTIME, Shelf, Step, Stopped}};
use emuhub_remote::{self as remote, DRIVER};
use std::{collections::BTreeMap, path::PathBuf, sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}}};

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Waiting,
    /// Bytes so far.
    Downloading(u64),
    Unpacking,
    /// The system is asking the user for permission.
    Asking,
    Done,
    /// The user did not give permission.
    Denied,
    /// It works after restarting the computer.
    Restart,
    Failed(String),
}

/// A program that was asked for.
pub struct Job {
    pub id: String,
    pub name: String,
    pub bytes: u64,
    pub state: State,
}

impl Job {
    /// Whether there is nothing more to wait for.
    pub fn over(&self) -> bool {
        matches!(self.state, State::Done | State::Denied | State::Restart | State::Failed(_))
    }

    /// How much of it there is, from 0 to 1.
    pub fn part(&self) -> f32 {
        match self.state {
            State::Downloading(n) => n as f32 / self.bytes.max(1) as f32,
            State::Unpacking | State::Asking | State::Done => 1.0,
            _ => 0.0,
        }
    }
}

pub struct Installs {
    /// What there is to install.
    pub list: List,
    /// What was asked for, in order. The ones done stay until something else
    /// is asked for.
    pub jobs: Vec<Job>,
    pub paused: bool,
    /// The version of each program installed.
    have: BTreeMap<String, String>,
    working: bool,
    stop: Arc<AtomicBool>,
    /// The list is as new as it can be.
    fresh: bool,
}

impl Default for Installs {
    fn default() -> Self {
        let mut i = Self { list: List::load(), jobs: vec![], paused: false, have: BTreeMap::new(), working: false, stop: Arc::default(), fresh: false };
        i.look();
        i
    }
}

impl Installs {
    /// Notes what is installed.
    fn look(&mut self) {
        let shelf = Shelf::ours();
        self.have = self.list.packages.iter().filter_map(|p| Some((p.id.clone(), shelf.installed(&p.id)?.version))).collect();
    }

    /// The version installed of a program.
    pub fn version(&self, id: &str) -> Option<&str> {
        self.have.get(id).map(String::as_str)
    }

    /// Whether there is a newer version of one that is installed.
    pub fn outdated(&self, id: &str) -> bool {
        self.version(id).is_some_and(|v| self.list.get(id).is_some_and(|p| p.version != v))
    }

    pub fn job(&self, id: &str) -> Option<&Job> {
        self.jobs.iter().find(|j| j.id == id)
    }

    /// Whether something is still on its way.
    pub fn pending(&self) -> bool {
        self.jobs.iter().any(|j| !j.over())
    }

    /// Bytes to download for these, and for what they need.
    pub fn bytes<'a>(&'a self, ids: impl IntoIterator<Item = &'a str>) -> u64 {
        self.list.with_needs(ids).into_iter().filter_map(|id| Some(self.list.get(id)?.here()?.bytes())).sum()
    }

    /// The part of the system that is being installed, if it needs the user.
    pub fn asking(&self) -> Option<&Job> {
        self.jobs.iter().find(|j| j.state == State::Asking)
    }

    /// What is going on, in a few words.
    pub fn news(&self) -> Option<String> {
        let j = self.jobs.iter().find(|j| !j.over())?;
        Some(match j.state {
            _ if self.paused => format!("Descarga de {} en pausa", j.name),
            State::Asking => "Tu sistema te está pidiendo permiso".into(),
            State::Downloading(_) => format!("Descargando {}: {} %", j.name, (j.part() * 100.0) as u32),
            _ => format!("Preparando {}…", j.name),
        })
    }
}

/// What the background work gave.
enum End {
    Installed(PathBuf),
    Answered(Answer),
}

impl App {
    /// Installs these programs, or updates them, before any other that was
    /// waiting: they are what the user wants now.
    pub fn install<'a>(&mut self, ids: impl IntoIterator<Item = &'a str>) {
        let i = &mut self.installs;
        if !i.pending() {
            i.jobs.clear();
        }
        let ids: Vec<&str> = ids.into_iter().collect();
        let mut new = vec![];
        for id in i.list.with_needs(ids.iter().copied()) {
            let Some(p) = i.list.get(id) else { continue };
            if i.jobs.iter().any(|j| j.id == id && !j.over()) {
                continue;
            }
            i.jobs.retain(|j| j.id != id);
            new.push(Job { id: p.id.clone(), name: p.name.clone(), bytes: p.here().map_or(0, |b| b.bytes()), state: State::Waiting });
        }
        if new.is_empty() {
            return self.resume_installs();
        }
        let at = i.jobs.iter().position(|j| !j.over()).unwrap_or(i.jobs.len());
        // It goes on later from where it was.
        i.stop.store(true, Relaxed);
        i.jobs.splice(at..at, new);
        self.resume_installs();
    }

    pub fn resume_installs(&mut self) {
        self.installs.paused = false;
        self.next_install();
    }

    pub fn pause_installs(&mut self) {
        self.installs.paused = true;
        self.installs.stop.store(true, Relaxed);
    }

    /// Forgets one that is not done. What was downloaded is kept for the next
    /// time.
    pub fn cancel_install(&mut self, id: &str) {
        let i = &mut self.installs;
        if i.job(id).is_some_and(|j| matches!(j.state, State::Downloading(_))) {
            i.stop.store(true, Relaxed);
        }
        i.jobs.retain(|j| j.id != id || j.state == State::Done);
        if !i.pending() {
            i.paused = false;
        }
    }

    /// Tries again the ones that went wrong.
    pub fn retry_installs(&mut self) {
        // What they need may be needed still, even if it was let go.
        let wrong: Vec<String> = self.installs.jobs.iter().filter(|j| j.over() && j.state != State::Done).map(|j| j.id.clone()).collect();
        if !self.installs.pending() {
            return self.install(wrong.iter().map(String::as_str));
        }
        for j in self.installs.jobs.iter_mut().filter(|j| j.over() && j.state != State::Done) {
            j.state = State::Waiting;
        }
        self.resume_installs();
    }

    /// Gets the list of what there is to install, once.
    pub fn refresh_packages(&mut self) {
        if self.installs.fresh || self.installs.working {
            return;
        }
        self.installs.fresh = true;
        self.spawn(|| {
            let list = newest();
            move |app: &mut App| app.installs.list = list
        });
    }

    fn next_install(&mut self) {
        let i = &mut self.installs;
        if i.working || i.paused {
            return;
        }
        let Some(id) = i.jobs.iter().find(|j| j.state == State::Waiting).map(|j| j.id.clone()) else { return };
        i.working = true;
        i.stop = Arc::default();
        let (stop, fresh, tasks) = (i.stop.clone(), std::mem::replace(&mut i.fresh, true), self.tasks.clone());
        self.spawn(move || {
            // Projects take old files down: the list may have changed.
            let list = if fresh { None } else { Some(newest()) };
            let mut last = u64::MAX;
            let (of, on) = (id.clone(), tasks.clone());
            let mut go = move |s: Step| {
                let state = match s {
                    // Enough for the eye.
                    Step::Downloading(n, all) if last != u64::MAX && n < all && n.abs_diff(last) * 200 < all => return !stop.load(Relaxed),
                    Step::Downloading(n, _) => {
                        last = n;
                        State::Downloading(n)
                    }
                    Step::Unpacking => State::Unpacking,
                };
                let of = of.clone();
                on.send(move |app| app.install_state(&of, state));
                !stop.load(Relaxed)
            };
            let all = list.clone().unwrap_or_else(List::load);
            let asking = |id: &str| {
                let id = id.to_string();
                tasks.send(move |app| app.install_state(&id, State::Asking));
            };
            let end = all.get(&id).ok_or_else(|| anyhow::anyhow!("ya no está en la lista")).and_then(|p| work(p, &mut go, &asking));
            move |app: &mut App| {
                if let Some(l) = list {
                    app.installs.list = l;
                }
                app.installs.working = false;
                app.install_ended(&id, end);
                app.next_install();
            }
        });
    }

    fn install_state(&mut self, id: &str, state: State) {
        if let Some(j) = self.installs.jobs.iter_mut().find(|j| j.id == id) {
            j.state = state;
        }
    }

    fn install_ended(&mut self, id: &str, end: anyhow::Result<End>) {
        let state = match end {
            Ok(End::Installed(program)) => {
                self.installs.look();
                if let Some(p) = self.installs.list.get(id).cloned() {
                    let r = self.store.add_package(&p, &Shelf::ours().folder(id), program);
                    self.check(r);
                    self.library_changed();
                }
                State::Done
            }
            Ok(End::Answered(Answer::Done)) => State::Done,
            Ok(End::Answered(Answer::Denied)) => State::Denied,
            Ok(End::Answered(Answer::Restart)) => State::Restart,
            // To go on from there.
            Err(e) if e.is::<Stopped>() => State::Waiting,
            Err(e) => {
                log::warn!("{id}: {e:#}");
                State::Failed(format!("{e:#}"))
            }
        };
        self.install_state(id, state);
    }

    /// Takes a program EmuHub installed away, and the emulator it was.
    pub fn uninstall(&mut self, id: &str) {
        let shelf = Shelf::ours();
        let ours: Vec<String> = self.store.emulators().iter().filter(|e| matches!(&e.target, emuhub_core::Target::Program(p) if p.starts_with(shelf.folder(id)))).map(|e| e.id.clone()).collect();
        let r = shelf.remove(id);
        if self.check(r).is_some() {
            for e in ours {
                let r = self.store.remove_emulator(&e);
                self.check(r);
            }
        }
        self.installs.look();
        self.installs.jobs.retain(|j| j.id != id);
        self.library_changed();
    }
}

/// The newest list there is.
fn newest() -> List {
    packages::refresh(&updater().base).unwrap_or_else(|e| {
        log::warn!("{e:#}");
        List::load()
    })
}

/// Does one of them.
fn work(p: &Package, go: &mut dyn FnMut(Step) -> bool, asking: &dyn Fn(&str)) -> anyhow::Result<End> {
    let shelf = Shelf::ours();
    let own = p.here().is_some_and(|b| b.format == Format::Installer);
    if !own && p.id != DRIVER {
        // It would not open.
        if p.here().is_some_and(|b| b.needs.iter().any(|n| !packages::system_has(n))) {
            return Ok(End::Answered(Answer::Denied));
        }
        return shelf.install(p, go).map(End::Installed);
    }
    // For the gamepads, on Linux there is only a permission to ask for.
    let file = if own { Some(shelf.download(p, go)?) } else { None };
    asking(&p.id);
    let answer = match file.as_deref() {
        Some(f) if p.id == RUNTIME => packages::install_runtime(f)?,
        f => remote::allow_gamepads(f)?,
    };
    if answer != Answer::Denied {
        shelf.sweep(&p.id);
    }
    Ok(End::Answered(answer))
}
