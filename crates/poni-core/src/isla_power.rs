//! Dynamic Atrio: "Apagar desde Atrio" (Settings > General > Encender la PC).
//! While it is on, the island keeps one WebSocket open to Atrio
//! (Social-manage `worker/lib/despertador.ts`): Atrio knows the PC is on for
//! as long as it is open, and sends the person's orders down it, each after
//! their fingerprint in Atrio's "Tu PC" sheet.
//!
//! Pure: the address, the waits, and reading an order.

use serde::Deserialize;

pub const HOST: &str = "atrio.rastudio.com.mx";
pub const PATH: &str = "/api/despertar/pc";
/// A "ping" this often keeps the line and Atrio's view of it alive. Atrio's
/// runtime answers "pong" without waking anything, so it costs next to nothing.
pub const PING_S: u64 = 50;
/// A receive that hears nothing (not even a pong) for this long: the line is dead.
pub const RECEIVE_MS: i32 = 130_000;
/// A line that failed: the next try after these waits, then every 5 minutes.
pub const RETRY_S: [u64; 4] = [5, 15, 60, 300];
/// Atrio said no (signed out, or no waker set up): try again much later.
pub const REFUSED_S: u64 = 30 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Off,
    Restart,
    Lock,
}

#[derive(Deserialize)]
struct Msg {
    t: String,
    #[serde(default)]
    id: String,
    #[serde(default, rename = "do")]
    act: String,
}

/// An order from Atrio: its id and what to do; None for anything else.
pub fn parse(msg: &str) -> Option<(String, Order)> {
    let m: Msg = serde_json::from_str(msg).ok()?;
    if m.t != "power" || m.id.is_empty() || m.id.len() > 64 {
        return None;
    }
    let o = match m.act.as_str() {
        "off" => Order::Off,
        "restart" => Order::Restart,
        "lock" => Order::Lock,
        _ => return None,
    };
    Some((m.id, o))
}

/// The answer that tells Atrio the island took the order.
pub fn ok_body(id: &str) -> String {
    serde_json::json!({ "t": "ok", "id": id }).to_string()
}

/// Windows' own `shutdown` for an order that turns the PC off or restarts it
/// (programs are asked to close as on any shutdown); None for a lock.
pub fn shutdown_args(o: Order) -> Option<[&'static str; 3]> {
    match o {
        Order::Off => Some(["/s", "/t", "0"]),
        Order::Restart => Some(["/r", "/t", "0"]),
        Order::Lock => None,
    }
}

/// Seconds before try number `n` (0 is the first retry).
pub fn retry_s(n: usize) -> u64 {
    RETRY_S[n.min(RETRY_S.len() - 1)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_orders() {
        assert_eq!(parse(r#"{"t":"power","id":"a1","do":"off"}"#), Some(("a1".into(), Order::Off)));
        assert_eq!(parse(r#"{"t":"power","id":"a1","do":"restart"}"#), Some(("a1".into(), Order::Restart)));
        assert_eq!(parse(r#"{"t":"power","id":"a1","do":"lock"}"#), Some(("a1".into(), Order::Lock)));
        assert_eq!(parse(r#"{"t":"power","id":"a1","do":"format"}"#), None);
        assert_eq!(parse(r#"{"t":"power","do":"off"}"#), None);
        assert_eq!(parse(r#"{"t":"wake","id":"a1","mac":"x"}"#), None);
        assert_eq!(parse("pong"), None);
    }

    #[test]
    fn answers_and_waits() {
        assert_eq!(ok_body("a1"), r#"{"id":"a1","t":"ok"}"#);
        assert_eq!(shutdown_args(Order::Off), Some(["/s", "/t", "0"]));
        assert_eq!(shutdown_args(Order::Lock), None);
        assert_eq!(retry_s(0), 5);
        assert_eq!(retry_s(99), 300);
    }
}
