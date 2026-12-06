//! Dynamic Atrio: "Apagar desde Atrio" (`poni_core::isla_power`). One
//! thread holds a WebSocket to Atrio while the switch is on and this PC is
//! signed in. Atrio knows the PC is on for as long as it is open, and sends
//! the person's orders down it (apagar, reiniciar, bloquear), each after their
//! fingerprint in Atrio.
//!
//! Why this runs at rest, locked or not: its whole job is the time nobody is
//! at the PC (turned on from away, locked behind Autologon). It costs one
//! sleeping thread on a receive, and a "ping" every 50 s on a second
//! sleeping thread, which Atrio's runtime answers without waking anything.
//! It stops as soon as the switch goes off or the PC signs out.

use crate::services::ws::Socket;
use poni_core::isla_power::{self as power, Order};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

const USER_AGENT: &str = concat!("DynamicAtrio/", env!("CARGO_PKG_VERSION"));

struct Shared {
    stop: AtomicBool,
    line: Mutex<Option<Socket>>,
    /// Wakes the waits (between tries, between pings) when it stops.
    bell: Condvar,
}

impl Shared {
    /// Sleeps up to `s` seconds; false once it is told to stop.
    fn rest(&self, s: u64) -> bool {
        let g = self.line.lock().unwrap_or_else(|e| e.into_inner());
        let _ = self.bell.wait_timeout_while(g, Duration::from_secs(s), |_| !self.stop.load(Ordering::SeqCst));
        !self.stop.load(Ordering::SeqCst)
    }
}

pub struct PcPower {
    shared: Arc<Shared>,
    key: String,
}

impl PcPower {
    pub fn start(key: String) -> Option<Self> {
        let shared = Arc::new(Shared { stop: AtomicBool::new(false), line: Mutex::new(None), bell: Condvar::new() });
        let (s, k) = (shared.clone(), key.clone());
        std::thread::Builder::new().name("poni-pc-power".into()).spawn(move || run(s, k)).ok()?;
        Some(Self { shared, key })
    }

    /// The sign-in it holds the line with.
    pub fn key(&self) -> &str {
        &self.key
    }
}

impl Drop for PcPower {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Some(l) = self.shared.line.lock().unwrap_or_else(|e| e.into_inner()).take() {
            l.close();
        }
        self.shared.bell.notify_all();
    }
}

fn run(shared: Arc<Shared>, key: String) {
    let mut fails = 0usize;
    while !shared.stop.load(Ordering::SeqCst) {
        let wait = match Socket::connect_with(power::HOST, 443, true, power::PATH, &key, USER_AGENT, power::RECEIVE_MS) {
            Ok(line) => {
                crate::pinfo!("pc power: connected to Atrio");
                fails = 0;
                serve(&shared, line);
                power::retry_s(0)
            }
            // Signed out, or no waker set up in Atrio: no use asking every minute.
            Err(e) if e == "status 401" || e == "status 404" => {
                crate::pinfo!("pc power: Atrio refused the line ({e})");
                power::REFUSED_S
            }
            Err(e) => {
                let w = power::retry_s(fails);
                fails += 1;
                crate::pinfo!("pc power: no line ({e}); again in {w} s");
                w
            }
        };
        if !shared.rest(wait) {
            break;
        }
    }
}

/// Holds one open line until it drops or the switch goes off.
fn serve(shared: &Arc<Shared>, line: Socket) {
    *shared.line.lock().unwrap_or_else(|e| e.into_inner()) = Some(line.clone());
    if shared.stop.load(Ordering::SeqCst) {
        line.close();
        return;
    }
    let pinger = {
        let (s, l) = (shared.clone(), line.clone());
        std::thread::Builder::new().name("poni-pc-power-ping".into()).spawn(move || {
            while s.rest(power::PING_S) {
                if l.text("ping").is_err() {
                    break;
                }
            }
        })
    };
    while let Ok(Some(msg)) = line.receive() {
        if let Some((id, order)) = power::parse(&msg) {
            let _ = line.text(&power::ok_body(&id));
            carry_out(order);
        }
    }
    // The pinger finds the line closed on its next ping and leaves.
    line.close();
    shared.line.lock().unwrap_or_else(|e| e.into_inner()).take();
    drop(pinger);
}

fn carry_out(order: Order) {
    crate::pinfo!("pc power: Atrio asked for {order:?}");
    match power::shutdown_args(order) {
        Some(args) => {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            if let Err(e) = std::process::Command::new("shutdown.exe").args(args).creation_flags(CREATE_NO_WINDOW).spawn() {
                crate::pwarn!("pc power: shutdown failed: {e}");
            }
        }
        None => {
            if let Err(e) = unsafe { windows::Win32::System::Shutdown::LockWorkStation() } {
                crate::pwarn!("pc power: could not lock: {e}");
            }
        }
    }
}
