//! One EmuHub at a time: opening it again, for instance with a room link,
//! hands the link to the window already open.

use interprocess::local_socket::{GenericNamespaced, Listener, ListenerOptions, Stream, ToNsName, prelude::*};
use std::{io::{Read, Write}, thread};

pub struct Instance(Option<Listener>);

/// Longer than any invitation.
const MAX_LINK: u64 = 4096;

/// The user's own name: others may have EmuHub open on this computer too.
fn name() -> String {
    let user = std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).unwrap_or_default();
    let test = std::env::var("EMUHUB_INSTANCE").unwrap_or_default();
    format!("{}.{user}{test}.sock", crate::APP_ID)
}

impl Instance {
    /// Becomes the open EmuHub, or passes the link to it and returns `None`.
    pub fn claim(link: Option<&str>) -> Option<Self> {
        let name = name();
        let open = || name.clone().to_ns_name::<GenericNamespaced>();
        if let Ok(mut s) = open().and_then(Stream::connect) {
            // Even without a link it brings the window to the front.
            let sent = s.write_all(link.unwrap_or_default().as_bytes());
            log::info!("EmuHub ya estaba abierto ({sent:?})");
            return None;
        }
        let listener = open().and_then(|n| ListenerOptions::new().name(n).create_sync());
        Some(Self(listener.inspect_err(|e| log::warn!("instancia única: {e}")).ok()))
    }

    /// Calls `on_open` with the link, maybe empty, whenever EmuHub is opened
    /// again.
    pub fn listen(self, on_open: impl Fn(String) + Send + 'static) {
        let Some(listener) = self.0 else { return };
        thread::spawn(move || {
            for s in listener.incoming().flatten() {
                let mut link = String::new();
                if s.take(MAX_LINK).read_to_string(&mut link).is_ok() {
                    on_open(link);
                }
            }
        });
    }
}
