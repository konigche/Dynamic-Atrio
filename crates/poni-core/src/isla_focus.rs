//! Focus with Diseños (Atrio's studio): the projects the island's Focus page
//! can log its time to, and the focus blocks it sends back. Atrio's side is
//! Social-manage `worker/routes/isla.ts` (`docs/isla.md`, "Focus"): `GET
//! /api/isla/focus` lists the studio's active projects, `POST
//! /api/isla/focus/log` stores a finished block as a work log of the project,
//! and Diseños adds it to the project's hours and its Pomodoro history.
//!
//! Pure: the addresses, reading the list, and the body of a block. The HTTP
//! is the Atrio worker's (`services/oyenza.rs`), which asks for the list only
//! when the Focus page opens.

use crate::oyenza::ATRIO_API;
use serde::{Deserialize, Serialize};

/// Opening the Focus page asks for the projects again only after this.
pub const LIST_GAP_S: f64 = 120.0;
/// A block that couldn't be sent waits this long before the next try, then
/// twice as long, up to [`RETRY_MAX_S`]. Blocks wait in memory only.
pub const RETRY_S: u64 = 60;
pub const RETRY_MAX_S: u64 = 30 * 60;
/// Blocks kept waiting at most (the oldest go first).
pub const MAX_WAITING: usize = 50;

pub fn list_url() -> String {
    format!("{ATRIO_API}/focus")
}

pub fn log_url() -> String {
    format!("{ATRIO_API}/focus/log")
}

/// One of Diseños' projects.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub client: Option<String>,
}

/// Diseños' own pomodoro lengths, in minutes (None where it has none).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Lengths {
    #[serde(default)]
    pub work: Option<u32>,
    #[serde(default)]
    pub short: Option<u32>,
    #[serde(default)]
    pub long: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Info {
    #[serde(default)]
    pub projects: Vec<Project>,
    #[serde(default)]
    pub pomodoro: Lengths,
}

/// The list as Atrio answers it. Projects without an id or a name are left
/// out, and names are kept short for the island.
pub fn parse(body: &str) -> Option<Info> {
    let mut info: Info = serde_json::from_str(body).ok()?;
    info.projects.retain(|p| !p.id.is_empty() && !p.name.trim().is_empty());
    for p in &mut info.projects {
        p.name = short(p.name.trim(), 60);
        p.client = p.client.as_deref().map(str::trim).filter(|c| !c.is_empty()).map(|c| short(c, 40));
    }
    Some(info)
}

fn short(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max - 1).collect();
    out.push('…');
    out
}

/// The project a Focus block goes to, as the island keeps it between runs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chosen {
    pub id: String,
    pub name: String,
}

/// A finished focus block on its way to Atrio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    /// The island's own id (`isla_…`): a retry never logs twice.
    pub id: String,
    pub project: Option<Chosen>,
    pub started_ms: i64,
    pub ended_ms: i64,
}

impl Block {
    /// A block of `secs` that ended at `ended_ms`; `salt` keeps two ids made in
    /// the same millisecond apart.
    pub fn new(project: Option<Chosen>, ended_ms: i64, secs: u32, salt: u32) -> Self {
        Self { id: format!("isla_{ended_ms:x}{:04x}", salt & 0xffff), project, started_ms: ended_ms - i64::from(secs) * 1000, ended_ms }
    }

    pub fn body(&self) -> String {
        serde_json::json!({
            "id": self.id,
            "projectId": self.project.as_ref().map(|p| p.id.as_str()),
            "projectName": self.project.as_ref().map(|p| p.name.as_str()),
            "startedAt": self.started_ms,
            "endedAt": self.ended_ms,
        })
        .to_string()
    }
}

/// What Atrio said about a block: logged (or already there), refused for good
/// (no Diseños, a bad block: never sent again), or worth another try.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sent {
    Done,
    Refused,
    Retry,
}

pub fn sent(status: u16) -> Sent {
    match status {
        200 | 201 => Sent::Done,
        400 | 403 | 404 | 413 | 422 => Sent::Refused,
        _ => Sent::Retry,
    }
}

/// The next wait after `fails` failed tries.
pub fn retry_after_s(fails: u32) -> u64 {
    RETRY_S.saturating_mul(1u64 << fails.min(10)).min(RETRY_MAX_S)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_atrios() {
        assert_eq!(list_url(), "https://atrio.rastudio.com.mx/api/isla/focus");
        assert_eq!(log_url(), "https://atrio.rastudio.com.mx/api/isla/focus/log");
    }

    #[test]
    fn reads_the_list() {
        let info = parse(
            r#"{"projects":[{"id":"q1","name":" Casa Lomas ","client":"Grupo Norte"},{"id":"m1","name":"Render cocina","client":null},{"id":"","name":"x"},{"id":"z","name":"  "}],"pomodoro":{"work":50,"short":null}}"#,
        )
        .unwrap();
        assert_eq!(
            info.projects,
            vec![
                Project { id: "q1".into(), name: "Casa Lomas".into(), client: Some("Grupo Norte".into()) },
                Project { id: "m1".into(), name: "Render cocina".into(), client: None },
            ]
        );
        assert_eq!(info.pomodoro, Lengths { work: Some(50), short: None, long: None });
        assert_eq!(parse("{}").unwrap(), Info::default());
        assert_eq!(parse("<html>"), None);
        let long = format!(r#"{{"projects":[{{"id":"a","name":"{}"}}]}}"#, "x".repeat(80));
        assert_eq!(parse(&long).unwrap().projects[0].name.chars().count(), 60);
    }

    #[test]
    fn a_block_says_what_and_when() {
        let p = Chosen { id: "q1".into(), name: "Casa Lomas".into() };
        let b = Block::new(Some(p), 1_764_800_000_000, 1500, 0x1_2345);
        assert_eq!(b.started_ms, 1_764_800_000_000 - 1_500_000);
        assert!(b.id.starts_with("isla_") && b.id.ends_with("2345"));
        assert!(b.id.len() >= 13 && b.id.len() <= 45 && b.id[5..].chars().all(|c| c.is_ascii_alphanumeric()));
        let v: serde_json::Value = serde_json::from_str(&b.body()).unwrap();
        assert_eq!(v["projectId"], "q1");
        assert_eq!(v["projectName"], "Casa Lomas");
        assert_eq!(v["endedAt"], 1_764_800_000_000i64);
        let free: serde_json::Value = serde_json::from_str(&Block::new(None, 10_000, 60, 1).body()).unwrap();
        assert!(free["projectId"].is_null());
    }

    #[test]
    fn answers_and_waits() {
        assert_eq!(sent(201), Sent::Done);
        assert_eq!(sent(200), Sent::Done);
        assert_eq!(sent(403), Sent::Refused);
        assert_eq!(sent(400), Sent::Refused);
        assert_eq!(sent(500), Sent::Retry);
        assert_eq!(sent(429), Sent::Retry);
        assert_eq!(retry_after_s(0), 60);
        assert_eq!(retry_after_s(1), 120);
        assert_eq!(retry_after_s(9), RETRY_MAX_S);
    }
}
