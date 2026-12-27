//! Playing together from two computers: the host streams the game with
//! Sunshine and the guest watches and plays through Moonlight, so only the
//! host needs the game.
//!
//! Everything public here blocks; the work runs on a runtime of its own.

mod audio;
mod guest;
mod host;
mod invite;
mod names;
mod net;
mod pads;
mod seats;
mod server;
mod signal;
mod tools;
mod tunnel;

pub use guest::{Guest, GuestOptions};
pub use host::{Host, HostEvent, HostOptions, host_supported};
pub use invite::Invite;
pub use names::{clean_name, default_name};
pub use pads::{gamepads, pad_counts};
pub use seats::{Input, MAX_GUESTS, MAX_SEATS, Player, Seat, all_ready, clamp_players, guest_seats, move_seat, new_seats, pad_indexes, ready, seat_guest};
pub use server::{check_server, with_key};
pub use tokio_util::sync::CancellationToken as Cancel;
pub use tools::{MOONLIGHT, SUNSHINE, Tool, ToolInfo};

use anyhow::{Result, bail};
use std::{future::Future, sync::OnceLock};

/// The runtime every room uses. Its threads live as long as EmuHub, which
/// matters on Linux: a child told to die with its parent dies with the
/// thread that started it.
fn runtime() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("salas").enable_all().build().expect("tokio")
    })
}

/// Runs a task to its end, or drops it when cancelled.
fn block_on<T: Send + 'static>(cancel: &Cancel, task: impl Future<Output = Result<T>> + Send + 'static) -> Result<T> {
    let cancel = cancel.clone();
    let task = runtime().spawn(async move {
        tokio::select! {
            r = task => r,
            _ = cancel.cancelled() => bail!("cancelado"),
        }
    });
    runtime().block_on(task)?
}

/// Runs blocking work from a task.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await?
}
