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
    /// What the island's button can do without opening Atrio (`act()`).
    #[serde(default)]
    pub act: Option<serde_json::Value>,
}

impl Item {
    pub fn urgent(&self) -> bool {
        self.level == "urgent"
    }

    /// The notice's action, when Atrio offered one this version knows.
    pub fn act(&self) -> Option<Act> {
        let v = self.act.as_ref()?;
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_string);
        let act = match v.get("do")?.as_str()? {
            "done" => Act::Done { task: s("task")? },
            "snooze" => Act::Snooze { reminder: s("reminder")? },
            "retry" => Act::Retry { post: s("post")? },
            "reply" => Act::Reply { comment: s("comment")? },
            _ => return None,
        };
        act.id_ok().then_some(act)
    }
}

/// What the island does with a notice in place (Social-manage `islaAct`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Tick the task a reminder is about.
    Done { task: String },
    /// Snooze a note's reminder [`SNOOZE_MIN`] minutes.
    Snooze { reminder: String },
    /// Publish a failed post again.
    Retry { post: String },
    /// Answer a comment (typed on the island's Reply page).
    Reply { comment: String },
}

/// How long "Posponer" puts a reminder off.
pub const SNOOZE_MIN: u32 = 10;
/// The longest answer to a comment (Atrio's limit).
pub const MAX_REPLY: usize = 2000;

fn safe_id(id: &str, extra: &str) -> bool {
    !id.is_empty() && id.len() <= 200 && id.chars().all(|c| c.is_ascii_alphanumeric() || "_-".contains(c) || extra.contains(c))
}

impl Act {
    fn id_ok(&self) -> bool {
        match self {
            Act::Done { task } => task.starts_with("task_") && safe_id(task, ""),
            Act::Snooze { reminder } => safe_id(reminder, ""),
            Act::Retry { post } => safe_id(post, ""),
            Act::Reply { comment } => safe_id(comment, ":."),
        }
    }

    /// The button's word.
    pub fn label(&self) -> &'static str {
        match self {
            Act::Done { .. } => "Hecha",
            Act::Snooze { .. } => "Posponer",
            Act::Retry { .. } => "Reintentar",
            Act::Reply { .. } => "Responder",
        }
    }

    /// The call: method is POST but for a tick (PUT); address and body.
    pub fn request(&self) -> (bool, String, String) {
        match self {
            Act::Done { task } => (true, format!("{ATRIO}/api/tasks/{task}"), serde_json::json!({ "done": true }).to_string()),
            Act::Snooze { reminder } => (false, format!("{ATRIO}/api/reminders/{reminder}/snooze"), serde_json::json!({ "minutes": SNOOZE_MIN }).to_string()),
            Act::Retry { post } => (false, format!("{ATRIO}/api/posts/{post}/retry"), "{}".into()),
            Act::Reply { comment } => (false, reply_url(comment), String::new()),
        }
    }

    /// What the island says when it didn't work.
    pub fn failed(&self) -> &'static str {
        match self {
            Act::Done { .. } => "No se marcó la tarea en Atrio",
            Act::Snooze { .. } => "No se pospuso el recordatorio",
            Act::Retry { .. } => "No se pudo reintentar el post",
            Act::Reply { .. } => "No se envió la respuesta",
        }
    }
}

pub fn reply_url(comment: &str) -> String {
    format!("{ATRIO}/api/comments/{comment}/reply")
}

pub fn reply_body(text: &str) -> String {
    serde_json::json!({ "text": text.trim().chars().take(MAX_REPLY).collect::<String>() }).to_string()
}

/// Atrio's words in a refusal (`{ "error": "..." }`), short.
pub fn error_words(body: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let e = v.get("error")?.as_str()?.trim();
    (!e.is_empty()).then(|| e.chars().take(90).collect())
}

/// The next post going out soon (within three hours), for the closed
/// island's countdown.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct NextPost {
    pub id: String,
    /// Milliseconds.
    pub at: i64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub network: String,
}

/// The countdown shows in the last minutes before the post.
pub const COUNTDOWN_MIN: i64 = 15;

/// Minutes left before `next` goes out, while the countdown shows.
pub fn minutes_left(next: &NextPost, now_unix: i64) -> Option<i64> {
    let secs = next.at / 1000 - now_unix;
    let min = (secs + 59) / 60;
    (secs > 0 && min <= COUNTDOWN_MIN).then_some(min)
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Answer {
    /// Atrio's clock: the next ask's `since`.
    pub now: i64,
    #[serde(default)]
    pub items: Vec<Item>,
    #[serde(default)]
    pub next: Option<NextPost>,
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

    #[test]
    fn actions_and_the_next_post() {
        let a = parse(r#"{"now":1,"items":[
            {"id":"n1","section":"tareas","title":"Llamar","act":{"do":"done","task":"task_7"}},
            {"id":"n2","section":"notas","title":"Nota","act":{"do":"snooze","reminder":"rem_1"}},
            {"id":"n3","section":"posts","title":"Falló","act":{"do":"retry","post":"post_9"}},
            {"id":"n4","section":"bandeja","title":"Comentario","act":{"do":"reply","comment":"acc_1:c.1"}},
            {"id":"n5","section":"posts","title":"Otro","act":{"do":"dance"}},
            {"id":"n6","section":"tareas","title":"Mala","act":{"do":"done","task":"../x"}},
            {"id":"n7","section":"posts","title":"Nada","act":null}
        ],"next":{"id":"post_1","at":1900000,"title":"Video 12","network":"TikTok"}}"#)
        .unwrap();
        let acts: Vec<Option<Act>> = a.items.iter().map(Item::act).collect();
        assert_eq!(acts[0], Some(Act::Done { task: "task_7".into() }));
        assert_eq!(acts[1], Some(Act::Snooze { reminder: "rem_1".into() }));
        assert_eq!(acts[2], Some(Act::Retry { post: "post_9".into() }));
        assert_eq!(acts[3], Some(Act::Reply { comment: "acc_1:c.1".into() }));
        assert_eq!(&acts[4..], &[None, None, None]);
        assert_eq!(acts[0].as_ref().unwrap().request(), (true, "https://atrio.rastudio.com.mx/api/tasks/task_7".into(), r#"{"done":true}"#.into()));
        assert_eq!(acts[1].as_ref().unwrap().request().2, r#"{"minutes":10}"#);
        assert_eq!(acts[2].as_ref().unwrap().request().1, "https://atrio.rastudio.com.mx/api/posts/post_9/retry");
        assert_eq!(reply_url("acc_1:c.1"), "https://atrio.rastudio.com.mx/api/comments/acc_1:c.1/reply");
        assert_eq!(reply_body("  Gracias "), r#"{"text":"Gracias"}"#);
        assert_eq!(error_words(r#"{"error":"Ya respondiste este comentario"}"#).as_deref(), Some("Ya respondiste este comentario"));
        let next = a.next.unwrap();
        assert_eq!(next.network, "TikTok");
        // 1900 s: 15 min before shows 15, a minute and a second before 2, gone once it's time.
        assert_eq!(minutes_left(&next, 1900 - 16 * 60), None);
        assert_eq!(minutes_left(&next, 1900 - 15 * 60), Some(15));
        assert_eq!(minutes_left(&next, 1900 - 61), Some(2));
        assert_eq!(minutes_left(&next, 1900), None);
        assert!(parse(r#"{"now":1}"#).unwrap().next.is_none());
    }
}
