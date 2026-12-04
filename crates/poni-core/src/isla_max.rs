//! Dynamic Atrio: 3ds Max renders and time worked in 3ds Max. A MaxScript the
//! island installs into 3ds Max (`crates/poni/res/max/atrio-max.ms`) writes
//! JSON files and thumbnails to `%LOCALAPPDATA%\DynamicAtrio\max\`; the
//! island reads them (`services::max`), watches whether 3ds Max is still
//! working, shows the render and sends it all to Atrio (Social-manage
//! `worker/routes/max.ts`, docs/isla.md "3ds Max").
//!
//! Pure: reading the files, the health of a job (stuck, slow, closed), what
//! changed for the island's notices, the bodies for Atrio and the words.

use crate::datetime::{civil_from_days, days_from_civil};
use crate::oyenza::ATRIO;
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};

/// The script version this island installs; an older one in 3ds Max is
/// replaced by the install button.
pub const SCRIPT_VERSION: u32 = 1;
/// While a job renders, the island reads 3ds Max's CPU time this often.
pub const SAMPLE_S: u64 = 60;
/// While a job renders, Atrio hears from the island at least this often
/// (it says "sin señal" after 20 minutes without).
pub const BEAT_S: u64 = 300;
/// 3ds Max below this share of one core for [`STALL_S`] while rendering:
/// stuck (a dialog waiting, out of memory, a hung plugin).
pub const STALL_SHARE: f64 = 0.02;
pub const STALL_S: u64 = 5 * 60;
/// A frame running this many times longer than the mean, and at least
/// [`SLOW_MIN_S`], is slow.
pub const SLOW_FACTOR: f64 = 3.0;
pub const SLOW_MIN_S: i64 = 10 * 60;
/// Days of time the island sends at once (Atrio takes 8).
pub const WORK_DAYS: usize = 8;

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct FrameRow {
    pub f: i64,
    pub s: i64,
    #[serde(default)]
    pub at: String,
    #[serde(default)]
    pub thumb: String,
}

/// `render-<pid>.json`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct RenderFile {
    pub sv: u32,
    pub pid: u32,
    pub job: String,
    pub state: String,
    pub scene: String,
    pub path: String,
    pub camera: String,
    pub renderer: String,
    pub output: String,
    pub w: i64,
    pub h: i64,
    pub start: i64,
    pub end: i64,
    pub nth: i64,
    pub total: i64,
    pub done: i64,
    pub frame: Option<i64>,
    #[serde(rename = "frameAt")]
    pub frame_at: String,
    pub started: String,
    pub updated: String,
    pub ended: Option<String>,
    pub frames: Vec<FrameRow>,
}

impl RenderFile {
    pub fn rendering(&self) -> bool {
        self.state == "rendering"
    }

    /// Mean seconds of the finished frames (0 with none).
    pub fn mean_s(&self) -> f64 {
        if self.frames.is_empty() {
            return 0.0;
        }
        self.frames.iter().map(|f| f.s as f64).sum::<f64>() / self.frames.len() as f64
    }

    /// Finished frames out of all (0..1).
    pub fn progress(&self) -> f32 {
        if self.total <= 0 {
            return 0.0;
        }
        (self.done as f32 / self.total as f32).clamp(0.0, 1.0)
    }

    /// Seconds the frame under way has run, at `now` (unix seconds).
    pub fn frame_running_s(&self, now: i64) -> i64 {
        parse_iso(&self.frame_at).map_or(0, |t| (now - t).max(0))
    }

    /// Seconds left at the pace so far, while a sequence renders.
    pub fn eta_s(&self, now: i64) -> Option<i64> {
        let mean = self.mean_s();
        let left = self.total - self.done;
        if !self.rendering() || mean <= 0.0 || left <= 0 {
            return None;
        }
        let running = (self.frame_running_s(now) as f64).min(mean);
        Some(((left as f64) * mean - running).max(0.0).round() as i64)
    }

    /// The scene without ".max".
    pub fn scene_name(&self) -> String {
        scene_name(&self.scene)
    }
}

pub fn scene_name(s: &str) -> String {
    let t = s.trim();
    let t = t.strip_suffix(".max").or_else(|| t.strip_suffix(".MAX")).unwrap_or(t);
    if t.is_empty() {
        "Sin guardar".into()
    } else {
        t.to_string()
    }
}

pub fn parse_render(text: &str) -> Option<RenderFile> {
    let r: RenderFile = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    if !valid_job(&r.job) || parse_iso(&r.started).is_none() {
        return None;
    }
    Some(r)
}

/// The script's job id: "mx" and 12 to 32 lowercase hex digits.
pub fn valid_job(id: &str) -> bool {
    id.len() >= 14 && id.len() <= 34 && id.starts_with("mx") && id[2..].bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct WorkScene {
    pub path: String,
    pub name: String,
    pub secs: i64,
    pub first: String,
    pub last: String,
}

/// `work-<day>-<pid>.json`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct WorkFile {
    pub day: String,
    pub pid: u32,
    pub scenes: Vec<WorkScene>,
}

pub fn parse_work(text: &str) -> Option<WorkFile> {
    let w: WorkFile = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    valid_day(&w.day).then_some(w)
}

pub fn valid_day(d: &str) -> bool {
    let b = d.as_bytes();
    b.len() == 10 && b[4] == b'-' && b[7] == b'-' && d.bytes().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// "2026-12-04T07:30:00Z" → unix seconds.
pub fn parse_iso(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() != 20 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' || b[19] != b'Z' {
        return None;
    }
    let n = |a: usize, z: usize| s.get(a..z)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, se) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || se > 60 {
        return None;
    }
    Some(days_from_civil(y as i32, mo as u8, d as u8) * 86_400 + h * 3600 + mi * 60 + se)
}

/// The local day `days` before `day` ("2026-12-04", 1 → "2026-12-03").
pub fn day_minus(day: &str, days: i64) -> Option<String> {
    if !valid_day(day) {
        return None;
    }
    let (y, m, d) = (day[0..4].parse().ok()?, day[5..7].parse().ok()?, day[8..10].parse().ok()?);
    let (y, m, d) = civil_from_days(days_from_civil(y, m, d) - days);
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

/// One day of time, all 3ds Max windows together (a scene in two windows
/// adds up).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkDay {
    pub day: String,
    pub scenes: Vec<WorkScene>,
}

impl WorkDay {
    pub fn secs(&self) -> i64 {
        self.scenes.iter().map(|s| s.secs).sum()
    }
}

/// The days of the files, newest first, at most [`WORK_DAYS`] up to `today`.
pub fn merge_days(files: &[WorkFile], today: &str) -> Vec<WorkDay> {
    let mut days: BTreeMap<String, BTreeMap<String, WorkScene>> = BTreeMap::new();
    for f in files.iter().filter(|f| f.day.as_str() <= today) {
        let day = days.entry(f.day.clone()).or_default();
        for s in &f.scenes {
            let key = s.path.to_lowercase();
            let e = day.entry(key).or_insert_with(|| WorkScene { path: s.path.clone(), name: s.name.clone(), ..Default::default() });
            e.secs = (e.secs + s.secs.max(0)).min(86_400);
            if e.first.is_empty() || (!s.first.is_empty() && s.first < e.first) {
                e.first = s.first.clone();
            }
            if s.last > e.last {
                e.last = s.last.clone();
                e.name = s.name.clone();
            }
        }
    }
    days.into_iter()
        .rev()
        .take(WORK_DAYS)
        .map(|(day, scenes)| {
            let mut scenes: Vec<WorkScene> = scenes.into_values().collect();
            scenes.sort_by_key(|s| std::cmp::Reverse(s.secs));
            WorkDay { day, scenes }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Health

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Health {
    #[default]
    Ok,
    Slow,
    Stalled,
    Crashed,
}

impl Health {
    pub fn key(self) -> &'static str {
        match self {
            Health::Ok => "ok",
            Health::Slow => "slow",
            Health::Stalled => "stalled",
            Health::Crashed => "crashed",
        }
    }
}

/// 3ds Max's CPU time while a job renders (one reading a minute), to tell a
/// render that works from one that waits.
#[derive(Clone, Debug, Default)]
pub struct CpuWatch {
    /// (mono seconds, CPU seconds of the process).
    samples: Vec<(f64, f64)>,
}

impl CpuWatch {
    pub fn clear(&mut self) {
        self.samples.clear();
    }

    pub fn push(&mut self, at: f64, cpu_s: f64) {
        self.samples.push((at, cpu_s));
        // Keep a little over the stall window.
        let keep_from = at - STALL_S as f64 - SAMPLE_S as f64 * 2.0;
        self.samples.retain(|&(t, _)| t >= keep_from);
    }

    /// True when, over the last [`STALL_S`], 3ds Max used under
    /// [`STALL_SHARE`] of one core. Needs readings covering the whole window.
    pub fn stalled(&self) -> bool {
        let Some(&(t1, c1)) = self.samples.last() else { return false };
        let Some(&(t0, c0)) = self.samples.iter().rev().find(|&&(t, _)| t1 - t >= STALL_S as f64) else { return false };
        let span = t1 - t0;
        span > 0.0 && (c1 - c0).max(0.0) / span < STALL_SHARE
    }
}

/// One job as the island sees it (`services::max` reads it).
#[derive(Clone, Debug, PartialEq)]
pub struct MaxJob {
    pub file: RenderFile,
    pub health: Health,
    /// 3ds Max is still open.
    pub alive: bool,
    /// Written since the island started (an older file is only shown).
    pub fresh: bool,
    /// The newest frame's thumbnail on disk, and its frame.
    pub thumb: Option<(i64, std::path::PathBuf)>,
}

impl MaxJob {
    /// Renders now, in a 3ds Max that is open.
    pub fn live(&self) -> bool {
        self.file.rendering() && self.alive
    }

    /// Stuck, closed mid render or a frame far slower than the rest.
    pub fn trouble(&self) -> bool {
        self.health != Health::Ok
    }
}

/// Free space under this on a drive renders go to is worth a notice.
pub const DISK_LOW_BYTES: u64 = 20 * 1024 * 1024 * 1024;

/// The drive root of a Windows path ("F:\\Renders\\a.png" → "F:\\"); none for a
/// network share or a relative path.
pub fn drive_root(path: &str) -> Option<String> {
    let b = path.trim().as_bytes();
    (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':').then(|| format!("{}:\\", (b[0] as char).to_ascii_uppercase()))
}

/// "12 GB" / "850 MB".
pub fn gb(bytes: u64) -> String {
    let g = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    if g >= 10.0 {
        format!("{:.0} GB", g)
    } else if g >= 1.0 {
        format!("{:.1} GB", g)
    } else {
        format!("{:.0} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// The time in 3ds Max today (all scenes).
pub fn today_secs(days: &[WorkDay], today: &str) -> i64 {
    days.iter().find(|d| d.day == today).map_or(0, WorkDay::secs)
}

/// How a job is doing from what the island sees: closed mid render, stuck,
/// a frame far slower than the rest, or fine.
pub fn health(r: &RenderFile, alive: bool, cpu_stalled: bool, now: i64) -> Health {
    if !r.rendering() {
        return Health::Ok;
    }
    if !alive {
        return Health::Crashed;
    }
    if cpu_stalled {
        return Health::Stalled;
    }
    let mean = r.mean_s();
    let running = r.frame_running_s(now);
    if mean > 0.0 && running >= SLOW_MIN_S && running as f64 > mean * SLOW_FACTOR {
        return Health::Slow;
    }
    Health::Ok
}

/// What the island tells (its own notice; Atrio tells the phone).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Done,
    Stalled,
    Crashed,
    Slow,
}

/// Compared with the last state the island had of the job.
pub fn events(prev: Option<(&str, Health)>, state: &str, health: Health, done: i64) -> Vec<Event> {
    let mut out = Vec::new();
    let (was, was_h) = prev.unwrap_or(("rendering", Health::Ok));
    if was == "rendering" && state == "done" && done > 0 {
        out.push(Event::Done);
    }
    if health != was_h {
        match health {
            Health::Crashed => out.push(Event::Crashed),
            Health::Stalled if state == "rendering" => out.push(Event::Stalled),
            Health::Slow if state == "rendering" => out.push(Event::Slow),
            _ => {}
        }
    }
    out
}

/// "2 h 10 min", "42 min", "35 s".
pub fn span(secs: i64) -> String {
    let s = secs.max(0);
    if s < 60 {
        return format!("{s} s");
    }
    let m = (s + 30) / 60;
    if m < 60 {
        return format!("{m} min");
    }
    let (h, r) = (m / 60, m % 60);
    if r == 0 {
        format!("{h} h")
    } else {
        format!("{h} h {r} min")
    }
}

/// The notice's words.
pub fn event_words(ev: Event, r: &RenderFile, now: i64) -> (String, String) {
    let place = [r.scene_name(), r.camera.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
    let seq = r.total > 1;
    let took = parse_iso(&r.started).map_or(0, |t| r.ended.as_deref().and_then(parse_iso).unwrap_or(now) - t);
    match ev {
        Event::Done => ("Render terminado".into(), if seq { format!("{place} · {} frames en {}", r.done, span(took)) } else { format!("{place} · listo en {}", span(took)) }),
        Event::Stalled => ("El render parece detenido".into(), format!("{place}: 3ds Max dejó de trabajar. Revisa si hay un aviso abierto.")),
        Event::Crashed => ("3ds Max se cerró".into(), if seq { format!("{place} · iba en {} de {} frames", r.done, r.total) } else { format!("{place} · el render no terminó") }),
        Event::Slow => ("Un frame va lento".into(), format!("{place} · lleva {}; los demás, unos {}", span(r.frame_running_s(now)), span(r.mean_s().round() as i64))),
    }
}

// ---------------------------------------------------------------------------
// Atrio

/// A job's address; None for an id the script never gives.
pub fn job_url(job: &str) -> Option<String> {
    valid_job(job).then(|| format!("{ATRIO}/api/isla/max/jobs/{job}"))
}

pub fn thumb_url(job: &str, frame: i64) -> Option<String> {
    valid_job(job).then(|| format!("{ATRIO}/api/isla/max/jobs/{job}/thumbs/{frame}"))
}

pub fn work_url() -> String {
    format!("{ATRIO}/api/isla/max/work")
}

/// The Renders page in Atrio (a job's, or the page).
pub fn page_path(job_id: Option<&str>) -> String {
    match job_id {
        Some(id) => format!("/studio/renders?job={}", crate::urlenc::encode(id)),
        None => "/studio/renders".into(),
    }
}

fn ms(s: i64) -> i64 {
    s * 1000
}

fn ms_of(iso: &str) -> Option<i64> {
    parse_iso(iso).map(|s| s * 1000)
}

/// The job as Atrio takes it: the file in camelCase, unix ms, the frames
/// whose thumbnails Atrio has marked `t`.
pub fn job_body(r: &RenderFile, health: Health, pc: &str, sent: &HashSet<i64>, closed: bool) -> String {
    let frames: Vec<serde_json::Value> = r
        .frames
        .iter()
        .filter_map(|f| Some(serde_json::json!({ "f": f.f, "s": f.s, "at": ms_of(&f.at)?, "t": sent.contains(&f.f) })))
        .collect();
    // 3ds Max closed mid render: the job ends there, as stopped.
    let (state, ended) = if closed && r.rendering() { ("stopped", Some(ms(crate_now_hint(r)))) } else { (r.state.as_str(), r.ended.as_deref().and_then(ms_of)) };
    let thumb = r.frames.iter().rev().find(|f| sent.contains(&f.f)).map(|f| f.f);
    serde_json::json!({
        "state": state,
        "health": health.key(),
        "scene": r.scene,
        "path": r.path,
        "camera": r.camera,
        "renderer": r.renderer,
        "output": r.output,
        "width": r.w,
        "height": r.h,
        "rangeStart": r.start,
        "rangeEnd": r.end,
        "nth": r.nth.max(1),
        "total": r.total.max(1),
        "done": r.done,
        "frame": r.frame,
        "frameAt": ms_of(&r.frame_at),
        "startedAt": ms_of(&r.started),
        "endedAt": ended,
        "frames": frames,
        "thumbFrame": thumb,
        "pc": pc,
    })
    .to_string()
}

/// When a job that 3ds Max left mid render ended: its last word.
fn crate_now_hint(r: &RenderFile) -> i64 {
    parse_iso(&r.updated).or_else(|| parse_iso(&r.frame_at)).or_else(|| parse_iso(&r.started)).unwrap_or(0)
}

pub fn work_body(today: &str, days: &[WorkDay]) -> String {
    let days: Vec<serde_json::Value> = days
        .iter()
        .map(|d| {
            serde_json::json!({
                "day": d.day,
                "scenes": d.scenes.iter().map(|s| serde_json::json!({
                    "path": s.path, "name": s.name, "secs": s.secs, "first": ms_of(&s.first), "last": ms_of(&s.last),
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    serde_json::json!({ "today": today, "days": days }).to_string()
}

/// "3 h 20" or "45 min": hours in the island's small spaces.
pub fn hours(secs: i64) -> String {
    let m = secs.max(0) / 60;
    if m < 60 {
        format!("{m} min")
    } else if m % 60 == 0 {
        format!("{} h", m / 60)
    } else {
        format!("{} h {:02}", m / 60, m % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RENDER: &str = r#"{"v":1,"sv":1,"pid":4242,"job":"mx0123456789abcdef","state":"rendering","scene":"Casa Lomas - sala.max","path":"F:\\P\\Casa Lomas - sala.max","camera":"Cam Sala","renderer":"Corona","output":"","w":3000,"h":2000,"start":0,"end":9,"nth":1,"total":10,"done":2,"frame":2,"frameAt":"2026-12-04T10:20:00Z","started":"2026-12-04T10:00:00Z","updated":"2026-12-04T10:20:00Z","ended":null,"frames":[{"f":0,"s":600,"at":"2026-12-04T10:10:00Z","thumb":"mx0123456789abcdef-0.jpg"},{"f":1,"s":600,"at":"2026-12-04T10:20:00Z","thumb":""}]}"#;

    fn at(s: &str) -> i64 {
        parse_iso(s).unwrap()
    }

    #[test]
    fn reads_files() {
        let r = parse_render(RENDER).unwrap();
        assert_eq!(r.pid, 4242);
        assert_eq!(r.scene_name(), "Casa Lomas - sala");
        assert_eq!(r.frames.len(), 2);
        assert_eq!(r.mean_s(), 600.0);
        assert!((r.progress() - 0.2).abs() < 1e-6);
        assert!(parse_render(&RENDER.replace("mx0123456789abcdef", "nope")).is_none());
        assert!(parse_render("{").is_none());
        assert_eq!(parse_iso("2026-12-04T10:00:00Z"), Some(days_from_civil(2026, 12, 4) * 86_400 + 36_000));
        assert_eq!(parse_iso("2026-12-04 10:00:00"), None);
        assert_eq!(day_minus("2026-12-01", 1).as_deref(), Some("2026-11-30"));
        let w = parse_work(r#"{"v":1,"day":"2026-12-04","pid":1,"scenes":[{"path":"a.max","name":"a.max","secs":60,"first":"2026-12-04T10:00:00Z","last":"2026-12-04T10:01:00Z"}]}"#).unwrap();
        assert_eq!(w.scenes[0].secs, 60);
        assert!(parse_work(r#"{"day":"hoy"}"#).is_none());
    }

    #[test]
    fn eta_and_health() {
        let r = parse_render(RENDER).unwrap();
        // 8 frames left at 10 min, 5 min into the current one.
        assert_eq!(r.eta_s(at("2026-12-04T10:25:00Z")), Some(8 * 600 - 300));
        assert_eq!(health(&r, true, false, at("2026-12-04T10:25:00Z")), Health::Ok);
        assert_eq!(health(&r, false, false, at("2026-12-04T10:25:00Z")), Health::Crashed);
        assert_eq!(health(&r, true, true, at("2026-12-04T10:25:00Z")), Health::Stalled);
        // 31 minutes into a frame whose mates took 10: slow.
        assert_eq!(health(&r, true, false, at("2026-12-04T10:51:00Z")), Health::Slow);
        let mut done = r.clone();
        done.state = "done".into();
        assert_eq!(health(&done, false, true, 0), Health::Ok);
    }

    #[test]
    fn cpu_watch_needs_the_whole_window() {
        let mut w = CpuWatch::default();
        w.push(0.0, 100.0);
        w.push(120.0, 100.5);
        assert!(!w.stalled(), "two minutes are not enough");
        for i in 3..=6 {
            w.push(i as f64 * 60.0, 100.5 + i as f64 * 0.1);
        }
        assert!(w.stalled());
        w.push(420.0, 160.0);
        assert!(!w.stalled(), "a minute of work clears it");
    }

    #[test]
    fn tells_changes_once() {
        assert_eq!(events(None, "rendering", Health::Ok, 0), vec![]);
        assert_eq!(events(Some(("rendering", Health::Ok)), "done", Health::Ok, 10), vec![Event::Done]);
        assert_eq!(events(Some(("rendering", Health::Ok)), "stopped", Health::Ok, 3), vec![]);
        assert_eq!(events(Some(("rendering", Health::Ok)), "rendering", Health::Stalled, 3), vec![Event::Stalled]);
        assert_eq!(events(Some(("rendering", Health::Stalled)), "rendering", Health::Stalled, 3), vec![]);
        assert_eq!(events(Some(("rendering", Health::Ok)), "rendering", Health::Crashed, 3), vec![Event::Crashed]);
        let r = parse_render(RENDER).unwrap();
        let (t, b) = event_words(Event::Crashed, &r, 0);
        assert_eq!(t, "3ds Max se cerró");
        assert_eq!(b, "Casa Lomas - sala · Cam Sala · iba en 2 de 10 frames");
    }

    #[test]
    fn merges_days_and_builds_bodies() {
        let a = WorkFile { day: "2026-12-04".into(), pid: 1, scenes: vec![WorkScene { path: "A.max".into(), name: "A.max".into(), secs: 600, first: "2026-12-04T09:00:00Z".into(), last: "2026-12-04T10:00:00Z".into() }] };
        let b = WorkFile { day: "2026-12-04".into(), pid: 2, scenes: vec![WorkScene { path: "a.max".into(), name: "a.max".into(), secs: 300, first: "2026-12-04T08:00:00Z".into(), last: "2026-12-04T09:30:00Z".into() }] };
        let c = WorkFile { day: "2026-12-05".into(), pid: 3, scenes: vec![] };
        let days = merge_days(&[a, b, c], "2026-12-04");
        assert_eq!(days.len(), 1);
        assert_eq!(days[0].secs(), 900);
        assert_eq!(days[0].scenes[0].first, "2026-12-04T08:00:00Z");
        assert_eq!(days[0].scenes[0].last, "2026-12-04T10:00:00Z");
        let body: serde_json::Value = serde_json::from_str(&work_body("2026-12-04", &days)).unwrap();
        assert_eq!(body["days"][0]["scenes"][0]["secs"], 900);
        let r = parse_render(RENDER).unwrap();
        let sent: HashSet<i64> = [0].into_iter().collect();
        let j: serde_json::Value = serde_json::from_str(&job_body(&r, Health::Ok, "PC", &sent, false)).unwrap();
        assert_eq!(j["state"], "rendering");
        assert_eq!(j["frames"][0]["t"], true);
        assert_eq!(j["frames"][1]["t"], false);
        assert_eq!(j["thumbFrame"], 0);
        assert_eq!(j["startedAt"], at("2026-12-04T10:00:00Z") * 1000);
        let gone: serde_json::Value = serde_json::from_str(&job_body(&r, Health::Crashed, "PC", &sent, true)).unwrap();
        assert_eq!(gone["state"], "stopped");
        assert_eq!(gone["health"], "crashed");
        assert_eq!(span(42), "42 s");
        assert_eq!(span(130 * 60), "2 h 10 min");
        assert_eq!(hours(200 * 60), "3 h 20");
        assert!(job_url("mx0123456789ab").is_some());
        assert!(job_url("../x").is_none());
    }

    #[test]
    fn drives_and_sizes() {
        assert_eq!(drive_root("f:\\Renders\\sala.png").as_deref(), Some("F:\\"));
        assert_eq!(drive_root("\\\\nas\\renders\\a.png"), None);
        assert_eq!(drive_root("sala.png"), None);
        assert_eq!(gb(12 * 1024 * 1024 * 1024), "12 GB");
        assert_eq!(gb(3 * 1024 * 1024 * 1024 / 2), "1.5 GB");
        assert_eq!(gb(850 * 1024 * 1024), "850 MB");
    }
}
