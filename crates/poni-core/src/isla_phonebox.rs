//! Dynamic Atrio → PhoneBox (github.com/ersinkoc/phonebox, MIT): an old
//! Android phone as a desk panel. PhoneBox's own agent runs on this PC and
//! takes values and notices on `127.0.0.1:8765` without a key, from this PC
//! only (its "webhooks", `docs/GUIDE.md#webhooks` upstream). The island sends
//! there what it already knows from Atrio and 3ds Max; PhoneBox itself is not
//! changed, so it keeps updating on its own.
//!
//! Each value goes to one key, shown by a "Pushed value" widget with that key;
//! `atrio-renderizando` is "on" while a render runs, for a PhoneBox rule that
//! shows the Render page only while it lasts. Notices go to `/api/notify`.
//! What the keys hold, and a page and rules to start from: `docs/phonebox.md`.
//!
//! Everything here is pure: the words and the JSON. `services::phonebox`
//! sends them.

use crate::datetime::{civil_from_days, days_from_civil, LocalDateTime, MONTH_SHORT, WEEKDAY_SHORT};
use crate::isla_max::{self, Health, MaxJob, WorkDay};
use crate::isla_notices::NextPost;
use crate::isla_tasks::{self, AtrioTask};
use serde_json::{json, Value};

/// PhoneBox's agent on this PC.
pub const AGENT: &str = "http://127.0.0.1:8765";

/// The render under way, or the last one: progress, frames and time left.
pub const KEY_RENDER: &str = "atrio-render";
/// "on" while 3ds Max renders, "off" otherwise (for a PhoneBox rule).
pub const KEY_RENDERING: &str = "atrio-renderizando";
/// Today's tasks in Atrio, as a list.
pub const KEY_TASKS: &str = "atrio-tareas";
/// The next scheduled post; it goes away by itself once it is out.
pub const KEY_POST: &str = "atrio-publicacion";
/// Time in 3ds Max today, and the scenes.
pub const KEY_HOURS: &str = "atrio-horas";
/// Every key the island fills (cleared when the switch goes off).
pub const KEYS: [&str; 5] = [KEY_RENDER, KEY_RENDERING, KEY_TASKS, KEY_POST, KEY_HOURS];

/// Rows a list widget gets.
const LIST_ROWS: usize = 8;

/// What the phone asks of the island: `poni.exe --accion <name>` (a PhoneBox
/// shortcut runs it) posts it to the running island, which does it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// The Render page.
    Render,
    /// The Tasks page.
    Tasks,
    /// A quick note for Atrio's Notas (as Ctrl+Alt+N).
    Note,
    /// The Focus page, its timer started.
    Focus,
}

/// The argument that carries an action.
pub const ACTION_ARG: &str = "--accion";

impl Action {
    pub const ALL: [Action; 4] = [Action::Render, Action::Tasks, Action::Note, Action::Focus];

    pub fn name(self) -> &'static str {
        match self {
            Action::Render => "render",
            Action::Tasks => "tareas",
            Action::Note => "nota",
            Action::Focus => "enfoque",
        }
    }

    pub fn parse(s: &str) -> Option<Action> {
        let s = s.trim().to_lowercase();
        Action::ALL.into_iter().find(|a| a.name() == s)
    }

    /// The number that travels in the window message (never 0).
    pub fn code(self) -> usize {
        Action::ALL.iter().position(|a| *a == self).unwrap_or(0) + 1
    }

    pub fn from_code(code: usize) -> Option<Action> {
        code.checked_sub(1).and_then(|i| Action::ALL.get(i).copied())
    }
}

// ---------------------------------------------------------------- Encender la PC

/// Atrio's "Encender la PC" (Social-manage docs/despertador.md): once after
/// Windows starts, the island tells Atrio the PC is on, so a turn-on from the
/// phone shows as done. Only within this long of Windows starting (a later
/// start of the island is not the PC turning on).
pub const BOOT_WINDOW_S: u64 = 15 * 60;
/// Tries while the network comes up after boot, every `BOOT_RETRY_S`.
pub const BOOT_TRIES: u32 = 20;
pub const BOOT_RETRY_S: u64 = 30;

pub fn pc_on_url() -> String {
    format!("{}/api/despertar/pc-encendida", crate::oyenza::ATRIO)
}

pub fn push_url(key: &str) -> String {
    format!("{AGENT}/api/push/{key}")
}

pub fn notify_url() -> String {
    format!("{AGENT}/api/notify")
}

/// Seconds the local clock is ahead of UTC (from the wall clock and unix time).
pub fn offset_s(local: &LocalDateTime, unix: i64) -> i64 {
    let local_s = days_from_civil(local.year, local.month, local.day) * 86_400 + local.hour as i64 * 3600 + local.minute as i64 * 60 + local.second as i64;
    // Whole minutes: the two readings may straddle a second.
    ((local_s - unix) as f64 / 60.0).round() as i64 * 60
}

fn level(h: Health) -> &'static str {
    match h {
        Health::Ok => "ok",
        Health::Slow => "warn",
        Health::Stalled | Health::Crashed => "error",
    }
}

/// The render to show: the one under way, else the newest.
fn shown_job(jobs: &[MaxJob]) -> Option<&MaxJob> {
    jobs.iter().find(|j| j.live()).or_else(|| jobs.first())
}

/// `atrio-render`.
pub fn render(jobs: &[MaxJob], now: i64) -> Value {
    let Some(j) = shown_job(jobs) else {
        return json!({ "value": "Sin renders", "title": "Render", "sub": "Nada en 3ds Max por ahora" });
    };
    let r = &j.file;
    let title = [r.scene_name(), r.camera.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
    let title = if title.is_empty() { "Render".to_string() } else { title };
    if j.live() {
        let pct = (r.progress() * 100.0).round() as i64;
        let mut sub = if r.total > 1 { format!("Frame {} de {}", (r.done + 1).min(r.total), r.total) } else { "Un solo frame".to_string() };
        if let Some(eta) = r.eta_s(now) {
            sub.push_str(&format!(" · faltan {}", isla_max::span(eta)));
        }
        let value = match j.health {
            Health::Stalled => "Detenido".to_string(),
            _ if r.total > 1 => format!("{pct}%"),
            _ => "Renderizando".to_string(),
        };
        return json!({ "value": value, "title": title, "sub": sub, "progress": r.progress(), "level": level(j.health) });
    }
    let (value, lvl) = if r.rendering() {
        // Rendering on file, 3ds Max gone.
        ("Se cerró", "error")
    } else if r.total > 1 && r.done < r.total {
        ("Detenido", "warn")
    } else {
        ("Listo", "ok")
    };
    let sub = if r.total > 1 { format!("{} de {} frames", r.done, r.total) } else { "Un solo frame".to_string() };
    json!({ "value": value, "title": title, "sub": sub, "level": lvl })
}

/// `atrio-renderizando`.
pub fn rendering(jobs: &[MaxJob]) -> Value {
    json!({ "value": if jobs.iter().any(|j| j.live()) { "on" } else { "off" } })
}

/// `atrio-tareas`: late and today's tasks, then today's done ones.
pub fn tasks(list: &[AtrioTask], today: &str, day_start_ms: i64, now_hm: &str, h24: bool) -> Value {
    let picked = isla_tasks::pick(list, today, day_start_ms);
    let open = picked.iter().filter(|t| !t.done).count();
    let items: Vec<Value> = picked
        .iter()
        .take(LIST_ROWS)
        .map(|t| {
            let due = isla_tasks::due_label(t.due_date.as_deref(), t.due_time.as_deref(), today, now_hm, h24);
            let (value, lvl) = match (&due, t.done) {
                (_, true) => ("Hecha".to_string(), "ok"),
                (Some((label, isla_tasks::Tone::Late)), _) => (label.clone(), "error"),
                (Some((label, _)), _) => (label.clone(), ""),
                (None, _) => (String::new(), ""),
            };
            let mut row = json!({ "label": t.title, "value": value });
            if !lvl.is_empty() {
                row["level"] = json!(lvl);
            }
            row
        })
        .collect();
    let value = match open {
        0 => "Todo listo".to_string(),
        1 => "1 pendiente".to_string(),
        n => format!("{n} pendientes"),
    };
    json!({ "value": value, "title": "Tareas de hoy", "items": items })
}

/// When a post goes out, as people say it: "Hoy 18:30", "Mañana 9:00",
/// "Sáb 6 dic 19:30".
pub fn when(at_ms: i64, offset_s: i64, today: &LocalDateTime, h24: bool) -> String {
    let local = at_ms.div_euclid(1000) + offset_s;
    let (days, secs) = (local.div_euclid(86_400), local.rem_euclid(86_400));
    let t = today_days(today);
    let (h, m) = ((secs / 3600) as u8, ((secs % 3600) / 60) as u8);
    let clock = crate::datetime::fmt_clock(&LocalDateTime { hour: h, minute: m, ..Default::default() }, h24);
    match days - t {
        0 => format!("Hoy {clock}"),
        1 => format!("Mañana {clock}"),
        _ => {
            let (_, mo, d) = civil_from_days(days);
            let wd = crate::datetime::weekday_from_days(days) as usize;
            format!("{} {d} {} {clock}", WEEKDAY_SHORT[wd], MONTH_SHORT[(mo.clamp(1, 12) - 1) as usize])
        }
    }
}

fn today_days(t: &LocalDateTime) -> i64 {
    days_from_civil(t.year, t.month, t.day)
}

/// `atrio-publicacion`, and the seconds it should stay (it leaves a few
/// minutes after the post time). None when nothing is scheduled.
pub fn post(next: Option<&NextPost>, now_unix: i64, offset_s: i64, today: &LocalDateTime, h24: bool) -> Option<(Value, u64)> {
    let next = next?;
    let left = next.at / 1000 - now_unix;
    if left <= -60 {
        return None;
    }
    let network = network_name(&next.network);
    let sub = [network.to_string(), next.title.trim().to_string()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
    let body = json!({ "value": when(next.at, offset_s, today, h24), "title": "Próxima publicación", "sub": sub });
    Some((body, (left + 5 * 60).max(60) as u64))
}

fn network_name(id: &str) -> &str {
    match id {
        "youtube" => "YouTube",
        "tiktok" => "TikTok",
        "facebook" => "Facebook",
        "instagram" => "Instagram",
        "threads" => "Threads",
        "x" | "twitter" => "X",
        "linkedin" => "LinkedIn",
        "bluesky" => "Bluesky",
        "pinterest" => "Pinterest",
        other => other,
    }
}

/// `atrio-horas`: today's time in 3ds Max, by scene.
pub fn hours(days: &[WorkDay], today: &str) -> Value {
    let day = days.iter().find(|d| d.day == today);
    let secs = day.map_or(0, |d| d.secs());
    let mut scenes: Vec<_> = day.map(|d| d.scenes.iter().filter(|s| s.secs >= 60).collect()).unwrap_or_default();
    scenes.sort_by_key(|s| std::cmp::Reverse(s.secs));
    let items: Vec<Value> = scenes.iter().take(LIST_ROWS).map(|s| json!({ "label": isla_max::scene_name(&s.name), "value": isla_max::hours(s.secs) })).collect();
    json!({ "value": isla_max::hours(secs), "title": "Hoy en 3ds Max", "items": items })
}

/// A notice for `/api/notify`. `urgent` lights the phone's night screen.
pub fn notice(title: &str, text: &str, lvl: Option<&str>, urgent: bool) -> Value {
    let mut n = json!({ "title": title, "text": text });
    if let Some(l) = lvl {
        n["level"] = json!(l);
    }
    if urgent {
        n["wake"] = json!(true);
    }
    n
}

/// The level of a render notice.
pub fn render_level(ev: isla_max::Event) -> &'static str {
    match ev {
        isla_max::Event::Done => "ok",
        isla_max::Event::Slow => "warn",
        isla_max::Event::Stalled | isla_max::Event::Crashed => "error",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::isla_max::{RenderFile, WorkScene};

    fn job(state: &str, done: i64, total: i64, health: Health, alive: bool) -> MaxJob {
        MaxJob {
            file: RenderFile { state: state.into(), scene: "Casa Lomas.max".into(), camera: "Cam01".into(), done, total, ..Default::default() },
            health,
            alive,
            fresh: true,
            thumb: None,
        }
    }

    #[test]
    fn actions_travel_as_numbers() {
        for a in Action::ALL {
            assert_eq!(Action::from_code(a.code()), Some(a));
            assert_eq!(Action::parse(a.name()), Some(a));
        }
        assert_eq!(Action::from_code(0), None);
        assert_eq!(Action::parse(" Render "), Some(Action::Render));
        assert_eq!(Action::parse("borrar"), None);
    }

    #[test]
    fn a_live_sequence_shows_its_share() {
        let v = render(&[job("rendering", 3, 10, Health::Ok, true)], 0);
        assert_eq!(v["value"], "30%");
        assert_eq!(v["title"], "Casa Lomas · Cam01");
        assert!(v["sub"].as_str().unwrap().starts_with("Frame 4 de 10"));
        assert_eq!(v["level"], "ok");
        assert_eq!(rendering(&[job("rendering", 3, 10, Health::Ok, true)])["value"], "on");
    }

    #[test]
    fn trouble_and_endings_read_plainly() {
        assert_eq!(render(&[job("rendering", 3, 10, Health::Stalled, true)], 0)["value"], "Detenido");
        assert_eq!(render(&[job("rendering", 3, 10, Health::Ok, false)], 0)["value"], "Se cerró");
        assert_eq!(render(&[job("done", 10, 10, Health::Ok, true)], 0)["value"], "Listo");
        assert_eq!(render(&[], 0)["value"], "Sin renders");
        assert_eq!(rendering(&[job("done", 10, 10, Health::Ok, true)])["value"], "off");
    }

    #[test]
    fn the_live_job_wins_over_a_newer_ended_one() {
        let v = render(&[job("done", 1, 1, Health::Ok, true), job("rendering", 1, 4, Health::Ok, true)], 0);
        assert_eq!(v["value"], "25%");
    }

    fn task(id: &str, title: &str, date: Option<&str>, time: Option<&str>) -> AtrioTask {
        AtrioTask { id: id.into(), title: title.into(), done: false, done_at: None, due_date: date.map(Into::into), due_time: time.map(Into::into), position: 0.0 }
    }

    #[test]
    fn tasks_list_today_with_late_ones_marked() {
        let list = [task("a", "Planos", Some("2026-12-05"), Some("10:00")), task("b", "Render", Some("2026-12-04"), None), task("c", "Mañana", Some("2026-12-06"), None)];
        let v = tasks(&list, "2026-12-05", 0, "12:00", true);
        assert_eq!(v["value"], "2 pendientes");
        let items = v["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["label"], "Render");
        assert_eq!(items[0]["value"], "Ayer");
        assert_eq!(items[0]["level"], "error");
        assert_eq!(items[1]["value"], "10:00");
        assert_eq!(tasks(&[], "2026-12-05", 0, "12:00", true)["value"], "Todo listo");
    }

    #[test]
    fn post_times_read_as_people_say_them() {
        let today = LocalDateTime { year: 2026, month: 12, day: 5, hour: 12, minute: 0, second: 0 };
        let off = -6 * 3600;
        // 2026-12-05 18:30 in Mexico City is 2026-12-06 00:30 UTC.
        let at = (days_from_civil(2026, 12, 6) * 86_400 + 30 * 60) * 1000;
        assert_eq!(when(at, off, &today, true), "Hoy 18:30");
        assert_eq!(when(at + 86_400_000, off, &today, true), "Mañana 18:30");
        assert_eq!(when(at + 2 * 86_400_000, off, &today, false), "Lun 7 dic 6:30 PM");
        let now = at / 1000 - 3600;
        let (v, ttl) = post(Some(&NextPost { id: "p".into(), at, title: "Casa".into(), network: "youtube".into() }), now, off, &today, true).unwrap();
        assert_eq!(v["sub"], "YouTube · Casa");
        assert_eq!(ttl, 3600 + 300);
        assert!(post(None, now, off, &today, true).is_none());
        assert!(post(Some(&NextPost { id: "p".into(), at, title: String::new(), network: String::new() }), at / 1000 + 120, off, &today, true).is_none());
    }

    #[test]
    fn offset_follows_the_wall_clock() {
        let unix = days_from_civil(2026, 12, 5) * 86_400 + 18 * 3600;
        let local = LocalDateTime { year: 2026, month: 12, day: 5, hour: 12, minute: 0, second: 1 };
        assert_eq!(offset_s(&local, unix), -6 * 3600);
    }

    #[test]
    fn hours_add_up_today_by_scene() {
        let days = [WorkDay {
            day: "2026-12-05".into(),
            scenes: vec![WorkScene { name: "A.max".into(), secs: 3600, ..Default::default() }, WorkScene { name: "B.max".into(), secs: 7200, ..Default::default() }],
        }];
        let v = hours(&days, "2026-12-05");
        assert_eq!(v["value"], "3 h");
        assert_eq!(v["items"][0]["label"], "B");
        assert_eq!(hours(&days, "2026-12-06")["value"], "0 min");
    }

    #[test]
    fn notices_wake_the_phone_only_when_urgent() {
        let n = notice("Render terminado", "Casa", Some("ok"), false);
        assert!(n.get("wake").is_none());
        assert_eq!(notice("3ds Max se cerró", "", Some("error"), true)["wake"], true);
    }
}
