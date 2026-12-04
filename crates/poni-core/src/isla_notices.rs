//! Atrio's notices on the island. Atrio's side is Social-manage
//! `worker/routes/isla.ts` (`docs/isla.md`, "Avisos"): `GET
//! /api/isla/notices?since=` answers the unread notices that would interrupt
//! the person now (their sections, banners, No molestar), newer than the last
//! answer's `now`; a click marks one read with `POST /api/notifications/read`.
//!
//! Pure: the addresses, reading the answer, and what the island says.

use crate::oyenza::{ATRIO, ATRIO_API};
use serde::Deserialize;

/// While the PC is in use and the switch is on, Atrio is asked this often: a
/// notice shows within a minute (the phone's web app looks every 45 s).
pub const POLL_S: u64 = 60;
/// With battery saver on, less often.
pub const SAVER_POLL_S: u64 = 5 * 60;

pub fn url(since: Option<i64>) -> String {
    match since {
        Some(t) => format!("{ATRIO_API}/notices?since={t}"),
        None => format!("{ATRIO_API}/notices"),
    }
}

pub fn read_url() -> String {
    format!("{ATRIO}/api/notifications/read")
}

pub fn read_body(ids: &[String]) -> String {
    serde_json::json!({ "ids": ids }).to_string()
}

/// Where a click on a notice goes: its page in Atrio (a path), else Atrio.
pub fn open_url(path: Option<&str>) -> String {
    match path {
        Some(p) if p.starts_with('/') && !p.starts_with("//") => format!("{ATRIO}{p}"),
        _ => ATRIO.to_string(),
    }
}

/// Atrio's own protocol: with Atrio installed as an app (Chrome or Edge), this
/// opens the app's window instead of a browser tab (Social-manage
/// `shared/appLink.ts`).
pub const APP_PROTOCOL: &str = "web+atrio";

/// The same page as [`open_url`], as a link into the installed app; None
/// for a path with characters a link can't carry as they are.
pub fn app_link(path: Option<&str>) -> Option<String> {
    let p = match path {
        Some(p) if p.starts_with('/') && !p.starts_with("//") => p,
        _ => "/",
    };
    let safe = p.chars().all(|c| c.is_ascii_alphanumeric() || "/?=&-_.~%:+,".contains(c));
    safe.then(|| format!("{APP_PROTOCOL}:{p}"))
}

/// An Atrio address (`https://atrio…/path`) as a link into the installed
/// app; None for any other address.
pub fn app_link_for(url: &str) -> Option<String> {
    let rest = url.strip_prefix(ATRIO)?;
    if rest.is_empty() {
        return app_link(None);
    }
    rest.starts_with('/').then(|| app_link(Some(rest))).flatten()
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Item {
    pub id: String,
    /// Atrio's app it belongs to (posts, tareas, disenos...).
    pub section: String,
    #[serde(default)]
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub level: String,
}

impl Item {
    pub fn urgent(&self) -> bool {
        self.level == "urgent"
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Answer {
    /// Atrio's clock: the next ask's `since`.
    pub now: i64,
    #[serde(default)]
    pub items: Vec<Item>,
}

pub fn parse(body: &str) -> Option<Answer> {
    let mut a: Answer = serde_json::from_str(body).ok()?;
    a.items.retain(|i| !i.id.is_empty() && !i.title.trim().is_empty());
    Some(a)
}

/// Atrio's name for a section, for a notice without its own body.
pub fn section_label(section: &str) -> &'static str {
    match section {
        "posts" => "Publicaciones",
        "agenda" => "Agenda",
        "bandeja" => "Bandeja",
        "pulso" => "Crecimiento",
        "analitica" => "Analítica",
        "cuentas" => "Cuentas",
        "biblioteca" => "Biblioteca",
        "notas" => "Notas",
        "tareas" => "Tareas",
        "viajes" => "Viajes",
        "disenos" => "Diseños",
        "espacio" => "Tu espacio",
        "admin" => "Administración",
        "cuenta" => "Tu cuenta",
        _ => "Atrio",
    }
}

/// What the island says for what came (newest first): one notice as it is;
/// several as "N avisos de Atrio" with the newest under it.
pub fn say(items: &[Item]) -> Option<(String, String)> {
    let first = items.first()?;
    if items.len() == 1 {
        let sub = if first.body.trim().is_empty() { section_label(&first.section).to_string() } else { first.body.trim().to_string() };
        return Some((first.title.trim().to_string(), sub));
    }
    Some((format!("{} avisos de Atrio", items.len()), first.title.trim().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_says() {
        assert_eq!(url(None), "https://atrio.rastudio.com.mx/api/isla/notices");
        assert_eq!(url(Some(42)), "https://atrio.rastudio.com.mx/api/isla/notices?since=42");
        assert_eq!(open_url(Some("/posts?open=p1")), "https://atrio.rastudio.com.mx/posts?open=p1");
        assert_eq!(open_url(Some("//evil.example")), "https://atrio.rastudio.com.mx");
        assert_eq!(open_url(Some("https://evil.example")), "https://atrio.rastudio.com.mx");
        assert_eq!(read_body(&["ntf_1".into()]), r#"{"ids":["ntf_1"]}"#);
        assert_eq!(app_link(Some("/tareas?open=task_1")).as_deref(), Some("web+atrio:/tareas?open=task_1"));
        assert_eq!(app_link(Some("//evil.example")).as_deref(), Some("web+atrio:/"));
        assert_eq!(app_link(None).as_deref(), Some("web+atrio:/"));
        assert_eq!(app_link_for("https://atrio.rastudio.com.mx/posts?open=p1").as_deref(), Some("web+atrio:/posts?open=p1"));
        assert_eq!(app_link_for("https://atrio.rastudio.com.mx").as_deref(), Some("web+atrio:/"));
        assert_eq!(app_link_for("https://atrio.rastudio.com.mx.evil.example/x"), None);
        assert_eq!(app_link_for("https://calendar.google.com/x"), None);
        assert_eq!(app_link(Some("/notas/a b\"Q")), None);
        let a = parse(r#"{"now":100,"items":[{"id":"ntf_2","section":"posts","kind":"post.failed","title":"No se pudo publicar","body":"","url":"/posts","level":"urgent"},{"id":"","section":"x","title":"y"},{"id":"ntf_1","section":"disenos","title":"Comentario","body":"Casa Lomas"}]}"#).unwrap();
        assert_eq!(a.now, 100);
        assert_eq!(a.items.len(), 2);
        assert!(a.items[0].urgent());
        assert_eq!(say(&a.items[..1]), Some(("No se pudo publicar".into(), "Publicaciones".into())));
        assert_eq!(say(&a.items[1..]), Some(("Comentario".into(), "Casa Lomas".into())));
        assert_eq!(say(&a.items), Some(("2 avisos de Atrio".into(), "No se pudo publicar".into())));
        assert_eq!(say(&[]), None);
        assert!(parse("<html>").is_none());
    }
}
