//! Atrio's tasks on the island's Tasks page, and a quick note into Notas.
//! Atrio's side is Social-manage `worker/routes/tasks.ts` and
//! `worker/routes/notes.ts` (the island's key acts as the person there):
//! `GET /api/tasks` lists the open tasks and the ones done lately, `PUT
//! /api/tasks/:id {done}` ticks one, `POST /api/tasks` adds one and `POST
//! /api/notes` saves a note.
//!
//! The page shows what is for today: open tasks due today, late or without a
//! day, and the ones done today. Pure: the addresses, the bodies, reading the
//! answers, and [`Mirror`], which keeps Atrio's list in the shape of the
//! island's own list (`todo::TaskList`), so the page draws and animates both
//! the same way. A tick or a new task shows at once and goes to Atrio behind
//! it; an answer that comes back meanwhile never undoes it.

use crate::datetime::{civil_from_days, days_from_civil};
use crate::oyenza::ATRIO;
use crate::todo::{Task, TaskList, MAX_TASKS, MAX_TASK_LEN};
use serde::Deserialize;
use std::collections::HashMap;

/// While the Tasks page stays open, Atrio is asked again this often (a task
/// ticked on the phone shows within a minute). Never while it is closed.
pub const POLL_S: u64 = 60;
/// Opening the page asks again only after this.
pub const OPEN_GAP_S: u64 = 10;
/// With the page closed, PhoneBox's list asks this often (it only shows
/// today's tasks; ticks made on the island show at once).
pub const PHONEBOX_POLL_S: u64 = 10 * 60;
/// A server without these routes (404) or without the permission (403) is
/// asked again only after this.
pub const UNAVAILABLE_S: u64 = 30 * 60;
/// The longest quick note.
pub const MAX_NOTE_LEN: usize = 1000;
/// A note up to this long is its own title; a longer one gets its first words.
const TITLE_MAX: usize = 80;

pub fn list_url() -> String {
    format!("{ATRIO}/api/tasks")
}

/// One task's address; None for an id Atrio never gives (so nothing odd
/// reaches the path).
pub fn task_url(id: &str) -> Option<String> {
    id_ok(id).then(|| format!("{ATRIO}/api/tasks/{id}"))
}

pub fn notes_url() -> String {
    format!("{ATRIO}/api/notes")
}

fn id_ok(id: &str) -> bool {
    let rest = id.strip_prefix("task_").unwrap_or("");
    !rest.is_empty() && rest.len() <= 60 && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub fn done_body(done: bool) -> String {
    serde_json::json!({ "done": done }).to_string()
}

/// A task typed on the island: for today (`day`, YYYY-MM-DD), like the page it
/// was typed on.
pub fn add_body(title: &str, day: &str) -> String {
    serde_json::json!({ "title": clean(title, MAX_TASK_LEN), "dueDate": day }).to_string()
}

/// A quick note: short ones are their title; longer ones get their first
/// words as the title and the whole text inside.
pub fn note_body(text: &str) -> String {
    let text = text.trim();
    let one_line = clean(text, MAX_NOTE_LEN);
    let (title, body) = if one_line.chars().count() <= TITLE_MAX { (one_line, None) } else { (first_words(&one_line, TITLE_MAX - 1) + "…", Some(text)) };
    let mut v = serde_json::json!({ "title": title, "tags": ["isla"] });
    if let Some(b) = body {
        let paragraphs: Vec<serde_json::Value> = b
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(|l| serde_json::json!({ "type": "paragraph", "content": [{ "type": "text", "text": l.chars().take(MAX_NOTE_LEN).collect::<String>() }] }))
            .collect();
        v["content"] = serde_json::json!({ "type": "doc", "content": paragraphs });
    }
    v.to_string()
}

/// Whitespace folded to single spaces, at most `max` characters.
fn clean(s: &str, max: usize) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect()
}

/// The words of `s` that fit in `max` characters (a single long word is cut).
fn first_words(s: &str, max: usize) -> String {
    let mut out = String::new();
    for w in s.split(' ') {
        let len = out.chars().count() + usize::from(!out.is_empty()) + w.chars().count();
        if len > max {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    if out.is_empty() {
        out = s.chars().take(max).collect();
    }
    out
}

// ---------------------------------------------------------------- answers

/// One of Atrio's tasks, as `TaskDTO` (only what the island uses).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AtrioTask {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub done: bool,
    /// Milliseconds.
    #[serde(default)]
    pub done_at: Option<i64>,
    /// YYYY-MM-DD.
    #[serde(default)]
    pub due_date: Option<String>,
    /// HH:MM.
    #[serde(default)]
    pub due_time: Option<String>,
    #[serde(default)]
    pub position: f64,
}

#[derive(Deserialize)]
struct List {
    tasks: Vec<AtrioTask>,
}

pub fn parse_list(body: &str) -> Option<Vec<AtrioTask>> {
    let mut l: List = serde_json::from_str(body).ok()?;
    l.tasks.retain(|t| id_ok(&t.id) && !t.title.trim().is_empty());
    Some(l.tasks)
}

pub fn parse_task(body: &str) -> Option<AtrioTask> {
    serde_json::from_str::<AtrioTask>(body).ok().filter(|t| id_ok(&t.id))
}

/// A note's id from `POST /api/notes`, for its address in Atrio.
pub fn parse_note_id(body: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let id = v.get("id")?.as_str()?;
    id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-').then(|| id.to_string())
}

/// Where a note opens in Atrio.
pub fn note_path(id: Option<&str>) -> String {
    match id {
        Some(id) => format!("/notas/{id}"),
        None => "/notas".into(),
    }
}

pub const TASKS_PATH: &str = "/tareas";

// ---------------------------------------------------------------- what shows

/// How a due label reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Dim,
    Late,
}

const MONTHS: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"];

fn day_number(day: &str) -> Option<i64> {
    let mut p = day.splitn(3, '-');
    let y: i32 = p.next()?.parse().ok()?;
    let m: u8 = p.next()?.parse().ok()?;
    let d: u8 = p.next()?.parse().ok()?;
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then(|| days_from_civil(y, m, d))
}

/// "16:30", or "4:30 pm" on a 12-hour clock.
fn time_label(hm: &str, h24: bool) -> String {
    let Some((h, m)) = hm.split_once(':') else { return hm.to_string() };
    let (Ok(h), Ok(m)) = (h.parse::<u32>(), m.parse::<u32>()) else { return hm.to_string() };
    if h24 {
        format!("{h:02}:{m:02}")
    } else {
        let (h12, ap) = match h {
            0 => (12, "am"),
            1..=11 => (h, "am"),
            12 => (12, "pm"),
            _ => (h - 12, "pm"),
        };
        format!("{h12}:{m:02} {ap}")
    }
}

/// What a row says on its right: a time today ("16:30", late once past), or
/// the day a late task was due ("Ayer", "28 nov"). None for today without a
/// time and for tasks without a day.
pub fn due_label(date: Option<&str>, time: Option<&str>, today: &str, now_hm: &str, h24: bool) -> Option<(String, Tone)> {
    let date = date?;
    let (d, t) = (day_number(date)?, day_number(today)?);
    if d < t {
        let label = if t - d == 1 {
            "Ayer".to_string()
        } else {
            let (_, m, day) = civil_from_days(d);
            format!("{day} {}", MONTHS[(m as usize).saturating_sub(1).min(11)])
        };
        return Some((label, Tone::Late));
    }
    if d > t {
        return None;
    }
    let time = time?;
    Some((time_label(time, h24), if time < now_hm { Tone::Late } else { Tone::Dim }))
}

/// Today's part of Atrio's list, in the page's order: late and today's tasks
/// by day and time (those with a time first), then the ones without a day in
/// Atrio's order; then the ones done today, newest first. Later tasks wait
/// for their day.
pub fn pick<'a>(tasks: &'a [AtrioTask], today: &str, day_start_ms: i64) -> Vec<&'a AtrioTask> {
    let Some(t) = day_number(today) else { return Vec::new() };
    let mut dated = Vec::new();
    let mut undated = Vec::new();
    let mut done = Vec::new();
    for task in tasks {
        if task.done {
            if task.done_at.is_some_and(|at| at >= day_start_ms) {
                done.push(task);
            }
            continue;
        }
        match task.due_date.as_deref().map(day_number) {
            None => undated.push(task),
            Some(Some(d)) if d <= t => dated.push((d, task)),
            // A later day, or one that doesn't read.
            Some(_) => {}
        }
    }
    dated.sort_by(|(da, a), (db, b)| da.cmp(db).then_with(|| a.due_time.is_none().cmp(&b.due_time.is_none())).then_with(|| a.due_time.cmp(&b.due_time)));
    undated.sort_by(|a, b| a.position.total_cmp(&b.position));
    done.sort_by_key(|t| std::cmp::Reverse(t.done_at));
    dated.into_iter().map(|(_, t)| t).chain(undated).chain(done).take(MAX_TASKS).collect()
}

/// A row's place in Atrio.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    /// None while a task typed here is on its way.
    pub atrio: Option<String>,
    pub due_date: Option<String>,
    pub due_time: Option<String>,
}

/// Atrio's list kept as the page's `TaskList`. Local ids stay the same for a
/// task across answers, so its row glides instead of jumping.
#[derive(Clone, Debug, Default)]
pub struct Mirror {
    pub list: TaskList,
    rows: HashMap<u64, Row>,
    /// Atrio id → local id.
    local: HashMap<String, u64>,
    next_id: u64,
    /// The last answer.
    last: Vec<AtrioTask>,
    /// Ticks on their way: Atrio id → (done, unix time).
    sending: HashMap<String, (bool, i64)>,
    /// Tasks typed here on their way: (local id, title, unix time).
    adding: Vec<(u64, String, i64)>,
    today: String,
    day_start: i64,
    /// An answer came since signing in.
    pub loaded: bool,
}

impl Mirror {
    fn id_for(&mut self, atrio: &str) -> u64 {
        if let Some(&id) = self.local.get(atrio) {
            return id;
        }
        self.next_id = self.next_id.max(1);
        let id = self.next_id;
        self.next_id += 1;
        self.local.insert(atrio.to_string(), id);
        id
    }

    fn new_local(&mut self) -> u64 {
        self.next_id = self.next_id.max(1);
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Atrio's latest list.
    pub fn set(&mut self, tasks: Vec<AtrioTask>) {
        self.last = tasks;
        self.loaded = true;
        self.rebuild();
    }

    /// The day the page shows (rebuilt only when it changed, so every frame
    /// can call it).
    pub fn day(&mut self, today: &str, day_start_unix: i64) {
        if self.today != today || self.day_start != day_start_unix {
            self.today = today.to_string();
            self.day_start = day_start_unix;
            self.rebuild();
        }
    }

    fn rebuild(&mut self) {
        let mut view = self.last.clone();
        for t in &mut view {
            if let Some(&(done, at)) = self.sending.get(&t.id) {
                t.done = done;
                t.done_at = done.then_some(at * 1000);
            }
        }
        let picked: Vec<AtrioTask> = pick(&view, &self.today, self.day_start * 1000).into_iter().cloned().collect();
        let mut tasks = Vec::with_capacity(picked.len() + self.adding.len());
        let mut rows = HashMap::with_capacity(picked.len() + self.adding.len());
        for (rank, t) in picked.iter().enumerate() {
            let id = self.id_for(&t.id);
            tasks.push(Task { id, text: clean(&t.title, MAX_TASK_LEN), done: t.done, created_unix: rank as i64, done_unix: t.done_at.map(|ms| ms / 1000) });
            rows.insert(id, Row { atrio: Some(t.id.clone()), due_date: t.due_date.clone(), due_time: t.due_time.clone() });
        }
        let base = picked.len() as i64;
        for (k, (id, title, _)) in self.adding.iter().enumerate() {
            tasks.push(Task { id: *id, text: title.clone(), done: false, created_unix: base + k as i64, done_unix: None });
            rows.insert(*id, Row { atrio: None, due_date: Some(self.today.clone()), due_time: None });
        }
        // Ids of tasks gone from the list are forgotten.
        let shown: std::collections::HashSet<&str> = self.last.iter().map(|t| t.id.as_str()).collect();
        self.local.retain(|k, _| shown.contains(k.as_str()));
        self.list = TaskList { tasks, next_id: self.next_id };
        self.rows = rows;
    }

    pub fn row(&self, id: u64) -> Option<&Row> {
        self.rows.get(&id)
    }

    /// Tick or untick a row; the Atrio id and the new state to send. A task
    /// still on its way can't be ticked yet.
    pub fn toggle(&mut self, id: u64, now_unix: i64) -> Option<(String, bool)> {
        let atrio = self.rows.get(&id)?.atrio.clone()?;
        let done = !self.list.tasks.iter().find(|t| t.id == id)?.done;
        self.sending.insert(atrio.clone(), (done, now_unix));
        self.rebuild();
        Some((atrio, done))
    }

    /// Atrio saved a tick.
    pub fn saved(&mut self, atrio: &str) {
        if let Some((done, at)) = self.sending.remove(atrio) {
            if let Some(t) = self.last.iter_mut().find(|t| t.id == atrio) {
                t.done = done;
                t.done_at = done.then_some(at * 1000);
            }
        }
        self.rebuild();
    }

    /// A tick didn't reach Atrio: the row goes back.
    pub fn save_failed(&mut self, atrio: &str) {
        self.sending.remove(atrio);
        self.rebuild();
    }

    /// A task typed here: shown at once (local id), on its way to Atrio.
    pub fn add(&mut self, title: &str, now_unix: i64) -> Option<u64> {
        let title = clean(title, MAX_TASK_LEN);
        if title.is_empty() || self.list.tasks.len() >= MAX_TASKS {
            return None;
        }
        let id = self.new_local();
        self.adding.push((id, title, now_unix));
        self.rebuild();
        Some(id)
    }

    /// Atrio has the new task: it keeps its row (same local id).
    pub fn added(&mut self, local: u64, task: AtrioTask) {
        self.adding.retain(|(id, _, _)| *id != local);
        self.local.insert(task.id.clone(), local);
        self.last.retain(|t| t.id != task.id);
        self.last.push(task);
        self.rebuild();
    }

    /// A new task didn't reach Atrio: its row goes, and its title comes back
    /// for the person to try again.
    pub fn add_failed(&mut self, local: u64) -> Option<String> {
        let i = self.adding.iter().position(|(id, _, _)| *id == local)?;
        let (_, title, _) = self.adding.remove(i);
        self.rebuild();
        Some(title)
    }

    /// Signed out: nothing of the account stays.
    pub fn clear(&mut self) {
        *self = Self { next_id: self.next_id, ..Self::default() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: &str, title: &str, done_at: Option<i64>, date: Option<&str>, time: Option<&str>, pos: f64) -> AtrioTask {
        AtrioTask { id: id.into(), title: title.into(), done: done_at.is_some(), done_at, due_date: date.map(Into::into), due_time: time.map(Into::into), position: pos }
    }

    #[test]
    fn addresses_and_bodies() {
        assert_eq!(list_url(), "https://atrio.rastudio.com.mx/api/tasks");
        assert_eq!(task_url("task_ab-1").as_deref(), Some("https://atrio.rastudio.com.mx/api/tasks/task_ab-1"));
        assert_eq!(task_url("task_../x"), None);
        assert_eq!(task_url("note_1"), None);
        assert_eq!(task_url("task_"), None);
        assert_eq!(done_body(true), r#"{"done":true}"#);
        assert_eq!(add_body("  Llamar   a Ana ", "2026-12-04"), r#"{"dueDate":"2026-12-04","title":"Llamar a Ana"}"#);
        assert_eq!(note_body(" Idea  corta "), r#"{"tags":["isla"],"title":"Idea corta"}"#);
        let long = "Revisar la fachada norte con el cliente antes del viernes y mandar las vistas nuevas del render de la sala";
        let v: serde_json::Value = serde_json::from_str(&note_body(long)).unwrap();
        let title = v["title"].as_str().unwrap();
        assert!(title.ends_with('…') && title.chars().count() <= TITLE_MAX, "{title}");
        assert!(long.starts_with(title.trim_end_matches('…')));
        assert_eq!(v["content"]["content"][0]["content"][0]["text"], long);
        assert_eq!(parse_note_id(r#"{"id":"note_x1","title":"a"}"#).as_deref(), Some("note_x1"));
        assert_eq!(parse_note_id(r#"{"id":"../x"}"#), None);
        assert_eq!(note_path(Some("note_x1")), "/notas/note_x1");
    }

    #[test]
    fn reads_the_list() {
        let l = parse_list(r#"{"tasks":[{"id":"task_1","title":"A","done":false,"doneAt":null,"dueDate":"2026-12-04","dueTime":"09:30","priority":2,"position":1,"mine":true},{"id":"bad","title":"B"},{"id":"task_2","title":"  "}],"now":1}"#).unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].due_time.as_deref(), Some("09:30"));
        assert!(parse_list("<html>").is_none());
        assert_eq!(parse_task(r#"{"id":"task_9","title":"N"}"#).map(|t| t.id), Some("task_9".into()));
    }

    #[test]
    fn picks_today_in_order() {
        let start = 1_000_000;
        let tasks = vec![
            task("task_u2", "sin día 2", None, None, None, 2.0),
            task("task_u1", "sin día 1", None, None, None, 1.0),
            task("task_late", "tarde", None, Some("2026-12-01"), None, 0.0),
            task("task_t0", "hoy sin hora", None, Some("2026-12-04"), None, 0.0),
            task("task_t2", "hoy 16", None, Some("2026-12-04"), Some("16:00"), 0.0),
            task("task_t1", "hoy 9", None, Some("2026-12-04"), Some("09:00"), 0.0),
            task("task_later", "mañana", None, Some("2026-12-05"), None, 0.0),
            task("task_d1", "hecha hoy", Some(start + 5), None, None, 0.0),
            task("task_d2", "hecha antes", Some(start + 9), None, None, 0.0),
            task("task_old", "hecha ayer", Some(start - 1), None, None, 0.0),
        ];
        let ids: Vec<&str> = pick(&tasks, "2026-12-04", start).iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["task_late", "task_t1", "task_t2", "task_t0", "task_u1", "task_u2", "task_d2", "task_d1"]);
    }

    #[test]
    fn due_labels() {
        assert_eq!(due_label(Some("2026-12-03"), None, "2026-12-04", "10:00", true), Some(("Ayer".into(), Tone::Late)));
        assert_eq!(due_label(Some("2026-11-28"), Some("08:00"), "2026-12-04", "10:00", true), Some(("28 nov".into(), Tone::Late)));
        assert_eq!(due_label(Some("2026-12-04"), Some("09:30"), "2026-12-04", "10:00", true), Some(("09:30".into(), Tone::Late)));
        assert_eq!(due_label(Some("2026-12-04"), Some("16:30"), "2026-12-04", "10:00", false), Some(("4:30 pm".into(), Tone::Dim)));
        assert_eq!(due_label(Some("2026-12-04"), Some("00:15"), "2026-12-04", "00:00", false), Some(("12:15 am".into(), Tone::Dim)));
        assert_eq!(due_label(Some("2026-12-04"), None, "2026-12-04", "10:00", true), None);
        assert_eq!(due_label(None, None, "2026-12-04", "10:00", true), None);
        assert_eq!(due_label(Some("2026-12-31"), None, "2027-01-01", "10:00", true), Some(("Ayer".into(), Tone::Late)));
    }

    #[test]
    fn mirror_ticks_adds_and_keeps_ids() {
        let mut m = Mirror::default();
        m.day("2026-12-04", 1_000);
        m.set(vec![task("task_a", "A", None, None, None, 1.0), task("task_b", "B", None, Some("2026-12-04"), None, 0.0)]);
        assert!(m.loaded);
        let id_a = m.list.tasks.iter().find(|t| t.text == "A").unwrap().id;
        // Tick A: shown done at once, and an answer from before the tick doesn't undo it.
        assert_eq!(m.toggle(id_a, 2_000), Some(("task_a".into(), true)));
        m.set(vec![task("task_a", "A", None, None, None, 1.0), task("task_b", "B", None, Some("2026-12-04"), None, 0.0)]);
        assert!(m.list.tasks.iter().find(|t| t.id == id_a).unwrap().done);
        m.saved("task_a");
        assert!(m.list.tasks.iter().find(|t| t.id == id_a).unwrap().done);
        // A failed tick goes back.
        let id_b = m.list.tasks.iter().find(|t| t.text == "B").unwrap().id;
        m.toggle(id_b, 2_000);
        m.save_failed("task_b");
        assert!(!m.list.tasks.iter().find(|t| t.id == id_b).unwrap().done);
        // A new task shows at once, keeps its id once Atrio has it, and can't be ticked before.
        let n = m.add("  Nueva  ", 3_000).unwrap();
        assert_eq!(m.row(n).unwrap().atrio, None);
        assert_eq!(m.toggle(n, 3_000), None);
        m.added(n, task("task_n", "Nueva", None, Some("2026-12-04"), None, 0.0));
        assert_eq!(m.row(n).unwrap().atrio.as_deref(), Some("task_n"));
        m.set(vec![task("task_n", "Nueva", None, Some("2026-12-04"), None, 0.0)]);
        assert_eq!(m.list.tasks.len(), 1);
        assert_eq!(m.list.tasks[0].id, n);
        // A failed add gives its title back.
        let f = m.add("Otra", 4_000).unwrap();
        assert_eq!(m.add_failed(f).as_deref(), Some("Otra"));
        assert_eq!(m.list.tasks.len(), 1);
        assert_eq!(m.add("   ", 4_000), None);
        // Signing out forgets the tasks but never reuses an id.
        m.clear();
        assert!(m.list.tasks.is_empty() && !m.loaded);
        assert!(m.add("x", 5_000).unwrap() > f);
    }
}
