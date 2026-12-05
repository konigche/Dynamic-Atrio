//! Dynamic Atrio: sends the island's values and notices to PhoneBox's agent
//! on this PC (`poni_core::isla_phonebox`), while "PhoneBox" is on in
//! Settings.
//!
//! One thread, asleep on a channel until the app hands it something: nothing
//! runs at rest and nothing repeats on a timer. The app sends a value only
//! when it changed. A value that could not go (PhoneBox closed) waits, and
//! goes with the next thing the app sends; a notice that could not go is
//! dropped, as it would be late. Dropping the handle stops the thread.

use crate::services::http::{Client, Method, MtaGuard};
use poni_core::isla_phonebox as pb;
use std::collections::BTreeMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

const USER_AGENT: &str = concat!("DynamicAtrio/", env!("CARGO_PKG_VERSION"));
/// PhoneBox answers on this PC in milliseconds; a closed one refuses at once.
const TIMEOUT: Duration = Duration::from_secs(3);

enum Msg {
    /// A key's new value (JSON), and seconds until PhoneBox drops it.
    Push { key: &'static str, body: String, ttl: Option<u64> },
    /// A key emptied.
    Clear(&'static str),
    /// A notice (JSON).
    Notify(String),
}

pub struct PhoneBox {
    tx: Sender<Msg>,
}

impl PhoneBox {
    pub fn start() -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new().name("poni-phonebox".into()).spawn(move || run(rx))?;
        Ok(Self { tx })
    }

    pub fn push(&self, key: &'static str, body: String, ttl: Option<u64>) {
        let _ = self.tx.send(Msg::Push { key, body, ttl });
    }

    pub fn clear(&self, key: &'static str) {
        let _ = self.tx.send(Msg::Clear(key));
    }

    pub fn notify(&self, body: String) {
        let _ = self.tx.send(Msg::Notify(body));
    }
}

/// What waits for PhoneBox, per key: the newest value only.
enum Pending {
    Value(String, Option<u64>),
    Clear,
}

fn run(rx: Receiver<Msg>) {
    let _com = MtaGuard::new();
    let client = match Client::new(USER_AGENT) {
        Ok(c) => c,
        Err(e) => {
            crate::pwarn!("phonebox: no HTTP client ({e})");
            return;
        }
    };
    let mut pending: BTreeMap<&'static str, Pending> = BTreeMap::new();
    let mut reachable = true;
    // Blocks until the app sends something; ends when the app drops the handle.
    while let Ok(first) = rx.recv() {
        let mut notices = Vec::new();
        for m in std::iter::once(first).chain(rx.try_iter()) {
            match m {
                Msg::Push { key, body, ttl } => {
                    pending.insert(key, Pending::Value(body, ttl));
                }
                Msg::Clear(key) => {
                    pending.insert(key, Pending::Clear);
                }
                Msg::Notify(body) => notices.push(body),
            }
        }
        let mut sent_all = true;
        let keys: Vec<&'static str> = pending.keys().copied().collect();
        for key in keys {
            let ok = match &pending[key] {
                Pending::Value(body, ttl) => {
                    let url = match ttl {
                        Some(s) => format!("{}?ttl={s}", pb::push_url(key)),
                        None => pb::push_url(key),
                    };
                    send(&client, Method::Post, &url, Some(body))
                }
                Pending::Clear => send(&client, Method::Delete, &pb::push_url(key), None),
            };
            if !ok {
                sent_all = false;
                break;
            }
            pending.remove(key);
        }
        if sent_all {
            for n in notices {
                if !send(&client, Method::Post, &pb::notify_url(), Some(&n)) {
                    sent_all = false;
                    break;
                }
            }
        }
        if sent_all != reachable {
            reachable = sent_all;
            if reachable {
                crate::pinfo!("phonebox: reached the agent");
            } else {
                crate::pinfo!("phonebox: the agent isn't answering on {}; values wait for the next change", pb::AGENT);
            }
        }
    }
}

/// True when PhoneBox took it (any answer but a server error counts: a 4xx
/// would fail the same way again).
fn send(client: &Client, method: Method, url: &str, body: Option<&str>) -> bool {
    match client.send(method, url, &[], body, TIMEOUT) {
        Ok(r) if r.status < 500 => {
            if r.status >= 400 {
                crate::pwarn!("phonebox: {url} answered HTTP {}", r.status);
            }
            true
        }
        Ok(_) | Err(_) => false,
    }
}

/// Windows started a moment ago (`isla_phonebox::BOOT_WINDOW_S`): the island
/// starting now is the PC turning on.
pub fn windows_just_started() -> bool {
    let up_s = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() } / 1000;
    up_s < poni_core::isla_phonebox::BOOT_WINDOW_S
}

/// "Bloquear al encender": with Windows signing in by itself (Autologon), the
/// island locks the screen as soon as it starts after boot; what runs keeps
/// running behind the lock.
pub fn lock_after_boot() {
    if windows_just_started() {
        crate::pinfo!("locking the screen: Windows just started and \"Bloquear al encender\" is on");
        if let Err(e) = unsafe { windows::Win32::System::Shutdown::LockWorkStation() } {
            crate::pwarn!("could not lock the screen: {e}");
        }
    }
}
