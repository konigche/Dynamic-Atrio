//! Dynamic Atrio: 3ds Max's renders and work time, from the files the
//! island's script (`res/max/atrio-max.ms`) writes in
//! `%LOCALAPPDATA%\DynamicAtrio\max\` (`poni_core::isla_max`).
//!
//! Runs only while "Monitor de 3ds Max" is on. One thread waits on Windows'
//! change notice for that folder and a stop event, so at rest it costs
//! nothing: it reads the folder when the script writes there. While a job
//! renders it also wakes every `isla_max::SAMPLE_S` to read 3ds Max's CPU
//! time (one `GetProcessTimes`), to tell a render that works from one that
//! waits on a dialog, and to notice 3ds Max closing mid render. That reading
//! goes on while the session is locked or the display is off: renders run
//! overnight, and the phone notice of a stuck one is the point.
//!
//! What it finds goes to the app (`AppEvent::Max`); the app shows it and
//! hands it to `services::oyenza` for Atrio.

use crate::events::{AppEvent, EventSink};
use crate::gfx::Image;
use poni_core::isla_max::{self, CpuWatch, Event, Health, MaxJob, RenderFile, WorkDay};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
};
use windows::Win32::System::Threading::{
    CreateEventW, GetExitCodeProcess, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, SetEvent, WaitForMultipleObjects, INFINITE, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};

/// A file written now is read once the script's burst of writes settles.
const SETTLE_MS: u32 = 400;
/// Files older than this when the island starts are history: they are shown
/// but never told again or sent to Atrio.
const STALE_S: i64 = 10 * 60;
/// The longest side of the page's picture.
const THUMB_PX: u32 = 480;
/// Ended jobs the page keeps, newest first.
const KEEP_JOBS: usize = 6;
const STILL_ACTIVE: u32 = 259;

/// The folder the script writes to (inside `PONI_HOME` in the self-test).
pub fn folder() -> PathBuf {
    crate::paths::cache_dir().join("max")
}


#[derive(Clone, Debug)]
pub enum MaxEvent {
    /// Every job, rendering first, then the newest ended ones.
    Jobs(Vec<MaxJob>),
    /// Something worth a notice happened to a job.
    Said { ev: Event, file: Box<RenderFile> },
    /// The newest frame's picture (job, frame, image).
    Picture { job: String, frame: i64, image: Image },
    /// The time in 3ds Max on the PC's days, today first.
    Work { today: String, days: Vec<WorkDay> },
    /// A drive the render writes to (or F:) is nearly full, once per job.
    DiskLow { drive: String, free: u64, scene: String },
}

pub struct MaxWatcher {
    stop: HANDLE,
}

// The event handle is only signalled across threads.
unsafe impl Send for MaxWatcher {}

impl MaxWatcher {
    pub fn start(sink: EventSink) -> std::io::Result<Self> {
        let stop = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.map_err(|e| std::io::Error::other(format!("no stop event: {e}")))?;
        let theirs = stop.0 as usize;
        std::thread::Builder::new()
            .name("poni-max".into())
            .spawn(move || watch(HANDLE(theirs as *mut _), sink))
            .map_err(|e| std::io::Error::other(format!("could not start the 3ds Max thread: {e}")))?;
        Ok(Self { stop })
    }
}

impl Drop for MaxWatcher {
    fn drop(&mut self) {
        // The thread closes the handle as it leaves.
        unsafe {
            let _ = SetEvent(self.stop);
        }
    }
}

struct Seen {
    /// Drives already checked for this job.
    disk_checked: bool,
    state: String,
    health: Health,
    updated: String,
    cpu: CpuWatch,
    fresh: bool,
    picture: Option<(i64, PathBuf)>,
}

fn watch(stop: HANDLE, sink: EventSink) {
    let dir = folder();
    let _ = std::fs::create_dir_all(dir.join("thumbs"));
    let change = unsafe { FindFirstChangeNotificationW(&HSTRING::from(dir.as_os_str()), false, FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME) };
    let change = match change {
        Ok(h) if !h.is_invalid() => h,
        _ => {
            crate::pwarn!("max: can't watch the folder");
            unsafe {
                let _ = CloseHandle(stop);
            }
            return;
        }
    };
    crate::pinfo!("max: watching");
    let started = Instant::now();
    let mut seen: HashMap<String, Seen> = HashMap::new();
    let mut work_said = String::new();
    let mut first = true;
    loop {
        let rendering = scan(&dir, &sink, &mut seen, first, started);
        scan_work(&dir, &sink, &mut work_said);
        first = false;
        // While a job renders: a CPU reading each minute. Otherwise only the
        // folder or the stop wakes the thread.
        let wait = if rendering { (isla_max::SAMPLE_S * 1000) as u32 } else { INFINITE };
        let got = unsafe { WaitForMultipleObjects(&[change, stop], false, wait) };
        if got == WAIT_OBJECT_0 {
            // Let the script finish its writes (a .tmp, then the move).
            loop {
                let _ = unsafe { FindNextChangeNotification(change) };
                let again = unsafe { WaitForMultipleObjects(&[change, stop], false, SETTLE_MS) };
                if again != WAIT_OBJECT_0 {
                    if again.0 == WAIT_OBJECT_0.0 + 1 {
                        return close(change, stop);
                    }
                    break;
                }
            }
        } else if got == WAIT_TIMEOUT {
            continue;
        } else {
            return close(change, stop);
        }
    }
}

fn close(change: HANDLE, stop: HANDLE) {
    crate::pinfo!("max: stopped");
    unsafe {
        let _ = FindCloseChangeNotification(change);
        let _ = CloseHandle(stop);
    }
}

fn unix_now() -> i64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Reads every job, tells what changed; true while one renders.
fn scan(dir: &Path, sink: &EventSink, seen: &mut HashMap<String, Seen>, first: bool, started: Instant) -> bool {
    let now = unix_now();
    let mono = started.elapsed().as_secs_f64();
    let mut jobs = Vec::new();
    for path in files(dir, "render-", ".json") {
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let Some(file) = isla_max::parse_render(&text) else { continue };
        jobs.push(file);
    }
    // One job per 3ds Max (the file is per process): the newest first.
    jobs.sort_by(|a, b| b.updated.cmp(&a.updated));
    let mut out = Vec::new();
    let mut rendering = false;
    for file in jobs {
        let rendering_now = file.rendering();
        let proc = if rendering_now { Max::open(file.pid) } else { None };
        let alive = proc.is_some();
        let s = seen.entry(file.job.clone()).or_insert_with(|| Seen {
            disk_checked: false,
            state: file.state.clone(),
            health: Health::Ok,
            updated: String::new(),
            cpu: CpuWatch::default(),
            // An old file at start is history; one written since is news.
            fresh: !first || isla_max::parse_iso(&file.updated).is_some_and(|t| now - t < STALE_S),
            picture: None,
        });
        if let Some(p) = &proc {
            if let Some(cpu) = p.cpu_s() {
                s.cpu.push(mono, cpu);
            }
        } else {
            s.cpu.clear();
        }
        let health = isla_max::health(&file, alive, s.cpu.stalled(), now);
        // Written again since the island first saw it: news, whatever its age.
        if !s.updated.is_empty() && s.updated != file.updated {
            s.fresh = true;
        }
        // A render starting (or a job seen for the first time while it renders):
        // the drives it writes to, once.
        if s.fresh && rendering_now && alive && !s.disk_checked {
            s.disk_checked = true;
            for drive in render_drives(&file.output) {
                if let Some(free) = free_bytes(&drive).filter(|f| *f < isla_max::DISK_LOW_BYTES) {
                    sink.send(AppEvent::Max(MaxEvent::DiskLow { drive, free, scene: file.scene_name() }));
                }
            }
        }
        if s.fresh {
            for ev in isla_max::events(Some((&s.state, s.health)), &file.state, health, file.done) {
                sink.send(AppEvent::Max(MaxEvent::Said { ev, file: Box::new(file.clone()) }));
            }
        }
        s.state = file.state.clone();
        s.health = health;
        s.updated = file.updated.clone();
        let thumb = file
            .frames
            .iter()
            .rev()
            .find(|f| !f.thumb.is_empty())
            .map(|f| (f.f, dir.join("thumbs").join(&f.thumb)))
            .filter(|(_, p)| p.starts_with(dir) && p.is_file());
        if thumb.is_some() && thumb != s.picture {
            if let Some((frame, p)) = &thumb {
                if let Some(image) = std::fs::read(p).ok().and_then(|b| crate::services::imaging::decode_bytes(&b, THUMB_PX).ok()) {
                    sink.send(AppEvent::Max(MaxEvent::Picture { job: file.job.clone(), frame: *frame, image }));
                }
            }
            s.picture = thumb.clone();
        }
        rendering |= rendering_now && alive;
        let fresh = s.fresh;
        out.push(MaxJob { file, health, alive, fresh, thumb });
    }
    // Rendering first; then the newest ended ones.
    out.sort_by_key(|j| !(j.file.rendering() && j.alive));
    let live = out.iter().filter(|j| j.file.rendering() && j.alive).count();
    out.truncate(live + KEEP_JOBS);
    seen.retain(|k, _| out.iter().any(|j| &j.file.job == k));
    sink.send(AppEvent::Max(MaxEvent::Jobs(out)));
    rendering
}

/// The work files of the last days, merged; sent when they changed.
fn scan_work(dir: &Path, sink: &EventSink, said: &mut String) {
    let l = crate::clock::local_now();
    let today = format!("{:04}-{:02}-{:02}", l.year, l.month, l.day);
    let files: Vec<_> = files(dir, "work-", ".json").into_iter().filter_map(|p| std::fs::read_to_string(p).ok()).filter_map(|t| isla_max::parse_work(&t)).collect();
    let days = isla_max::merge_days(&files, &today);
    let key = isla_max::work_body(&today, &days);
    if key != *said {
        *said = key;
        sink.send(AppEvent::Max(MaxEvent::Work { today, days }));
    }
}

/// The output's drive, and F: (where the studio keeps its work) when there is one.
fn render_drives(output: &str) -> Vec<String> {
    let mut out: Vec<String> = isla_max::drive_root(output).into_iter().collect();
    if !out.iter().any(|d| d == "F:\\") && Path::new("F:\\").is_dir() {
        out.push("F:\\".into());
    }
    out
}

/// Free bytes for this user on a drive root ("F:\\").
fn free_bytes(root: &str) -> Option<u64> {
    let mut free = 0u64;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(root), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

/// While 3ds Max renders: Windows doesn't sleep (the display may still turn
/// off). Per thread: the app calls it on its UI thread, which lives as long
/// as the island.
pub fn keep_awake(on: bool) {
    use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED};
    unsafe {
        SetThreadExecutionState(if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS });
    }
}

fn files(dir: &Path, prefix: &str, suffix: &str) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    rd.filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(prefix) && n.ends_with(suffix)))
        .collect()
}

/// 3ds Max's process, while it runs (a reused id of another program is not it).
struct Max(HANDLE);

impl Max {
    fn open(pid: u32) -> Option<Max> {
        if pid == 0 {
            return None;
        }
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
        let p = Max(h);
        let mut code = 0u32;
        if unsafe { GetExitCodeProcess(p.0, &mut code) }.is_err() || code != STILL_ACTIVE {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        unsafe { QueryFullProcessImageNameW(p.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }.ok()?;
        let path = String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase();
        path.ends_with("\\3dsmax.exe").then_some(p)
    }

    /// Kernel and user time so far, in seconds.
    fn cpu_s(&self) -> Option<f64> {
        let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        unsafe { GetProcessTimes(self.0, &mut c, &mut e, &mut k, &mut u) }.ok()?;
        let t = |f: FILETIME| ((u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime)) as f64 / 1e7;
        Some(t(k) + t(u))
    }
}

impl Drop for Max {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

// ------------------------------------------------------------- installing

/// What installing the script did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Installed {
    /// Copied into these versions' startup folders ("2025", "2026").
    Into(Vec<String>),
    /// No 3ds Max user folder on this PC (3ds Max never opened yet).
    NoMax,
    Failed(String),
}

/// The script, as the island ships it.
pub const SCRIPT: &str = include_str!("../../res/max/atrio-max.ms");
const SCRIPT_NAME: &str = "atrio-max.ms";

/// `%LOCALAPPDATA%\Autodesk\3dsMax\<ver> - 64bit\<LANG>\scripts\startup`, for
/// each version and language 3ds Max has opened in.
fn startup_folders() -> Vec<(String, PathBuf)> {
    let Some(local) = std::env::var_os("LOCALAPPDATA") else { return Vec::new() };
    let root = PathBuf::from(local).join("Autodesk").join("3dsMax");
    let mut out = Vec::new();
    let Ok(versions) = std::fs::read_dir(&root) else { return out };
    for v in versions.flatten() {
        let name = v.file_name().to_string_lossy().into_owned();
        let Some(ver) = name.split(" - ").next().filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())) else { continue };
        let Ok(langs) = std::fs::read_dir(v.path()) else { continue };
        for l in langs.flatten() {
            let scripts = l.path().join("scripts");
            if scripts.is_dir() {
                out.push((ver.to_string(), scripts.join("startup")));
            }
        }
    }
    out.sort();
    out
}

/// The versions whose startup folder has the island's script.
pub fn installed_versions() -> Vec<String> {
    let mut v: Vec<String> = startup_folders().into_iter().filter(|(_, d)| d.join(SCRIPT_NAME).is_file()).map(|(v, _)| v).collect();
    v.dedup();
    v
}

/// Copies the script into every startup folder (3ds Max runs it the next
/// time it opens).
pub fn install() -> Installed {
    let folders = startup_folders();
    if folders.is_empty() {
        return Installed::NoMax;
    }
    let mut done = Vec::new();
    let mut failed = None;
    for (ver, dir) in folders {
        let res = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(SCRIPT_NAME), SCRIPT.as_bytes()));
        match res {
            Ok(()) => done.push(ver),
            Err(e) => failed = Some(e.to_string()),
        }
    }
    done.dedup();
    match (done.is_empty(), failed) {
        (true, Some(e)) => Installed::Failed(e),
        (true, None) => Installed::NoMax,
        _ => Installed::Into(done),
    }
}
