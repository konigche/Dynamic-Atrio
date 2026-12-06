//! Dynamic Atrio: signing in to Atrio with a code (`oyenza::ATRIO_API`), and
//! the Today page's day from Atrio. Oyenza's own feeds below stay in the code
//! but never run (`oyenza::EXTRAS` is false): the Atrio key never goes to
//! Oyenza.
//!
//! Upstream: Oyenza (oyenza.app), optional: signing in with a code, then asking for
//! money that arrived or went out by itself, the last 7 days of transactions
//! while the Oyenza page is open, bills due soon, and the steps the phone
//! sent, and saving the spends typed in the island. Words, URLs and parsing
//! live in `poni_core::oyenza`; this file does the HTTP on one worker thread
//! and keeps the key with `services::secret` at `paths::oyenza_link_path()`:
//! sealed with DPAPI on Windows, a file only the Mac account can read on a
//! Mac (which shares this file as is).
//!
//! Nothing runs until the person signs in (Settings or the tray). Then:
//! - money every minute while the PC is in use on mains power, every 3
//!   minutes on battery or battery saver, and not at all while the session is
//!   locked or the display is off (one call as soon as it's back);
//! - the day list every 15 seconds while the Oyenza page is on screen, and
//!   never otherwise; an answer with nothing new is a few bytes;
//! - bills every half hour, and all three again when the Oyenza tab opens;
//! - the steps, only while the Health add-on is on: every 15 minutes while
//!   the PC is in use and battery saver is off, and when the Health tab opens
//!   (at most once in 30 seconds, battery saver or not); a server from before
//!   steps (404) counts as none to show. They go to the island only, never to
//!   disk or the log;
//! - the day for the Today page (`poni_core::agenda`) when it opens (at most
//!   once in 30 seconds) and every 5 minutes while it stays on screen, and
//!   never otherwise; a server without it (404) or with it paused (503) is
//!   asked again only after half an hour. It goes to the island only;
//! - Dynamic Atrio: Atrio's tasks when the Tasks page opens (at most every
//!   `isla_tasks::OPEN_GAP_S`) and every `isla_tasks::POLL_S` while it stays
//!   on screen, and never otherwise; ticks, new tasks and quick notes go
//!   when typed;
//! - Dynamic Atrio: 3ds Max's jobs and hours (`services::max`) as they
//!   change, whether or not the PC is in use (renders run overnight): a job
//!   at most every `MAX_GAP` when something in it changed and every
//!   `isla_max::BEAT_S` otherwise; the hours at most every `WORK_GAP`;
//! - failures back off to 1, 2, 4 … 15 minutes, honouring `Retry-After`;
//! - a 401 means the key was disconnected in oyenza.app (or ran out): the key
//!   is deleted and the island says so once.
//!
//! The thread sleeps on a condition variable between calls, so the island's
//! idle stays at zero CPU. Calls block this thread only (8 s budget; a note,
//! which the server reads with AI, 30 s).

use crate::commands::OyenzaCmd;
use crate::events::{AppEvent, EventSink, OyenzaEvent};
use crate::services::http::{Client, FetchError, Method, MtaGuard, Response};
use poni_core::agenda;
use poni_core::health::HealthSnapshot;
use poni_core::isla_focus::{self, Block, Live, Sent};
use poni_core::isla_max::{self, Health, RenderFile};
use poni_core::isla_notices;
use poni_core::isla_tasks;
use poni_core::oyenza::{self, Claim, Link};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const USER_AGENT: &str = concat!("DynamicAtrio/", env!("CARGO_PKG_VERSION"));
const TIMEOUT: Duration = Duration::from_secs(8);
const NOTE_TIMEOUT: Duration = Duration::from_secs(30);
/// Opening the tab again within this time asks for nothing new.
const REFRESH_GAP: Duration = Duration::from_secs(30);
/// A disconnect that couldn't reach the server is retried this often.
const REVOKE_EVERY: Duration = Duration::from_secs(3600);
/// A 3ds Max job goes to Atrio at most this often while it changes (a quick
/// sequence finishes a frame every few seconds).
const MAX_GAP: Duration = Duration::from_secs(30);
/// 3ds Max's hours: the script writes them every minute of work.
const WORK_GAP: Duration = Duration::from_secs(5 * 60);
/// A thumbnail bigger than Atrio takes isn't sent.
const MAX_THUMB_BYTES: u64 = 512 * 1024;

/// What oyenza.app lists this computer as: the PC's name, or the Mac's as
/// System Settings › General › About shows it.
#[cfg(windows)]
fn computer_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

#[cfg(not(windows))]
fn computer_name() -> String {
    crate::services::phonedrop::computer_name().unwrap_or_default()
}

pub struct OyenzaService {
    shared: Arc<Shared>,
}

impl OyenzaService {
    pub fn start(sink: EventSink, activity: Activity) -> std::io::Result<Self> {
        let shared = Arc::new(Shared { q: Mutex::new(Queue { activity, ..Default::default() }), cv: Condvar::new() });
        let worker = shared.clone();
        std::thread::Builder::new()
            .name("poni-oyenza".into())
            .spawn(move || worker_main(worker, sink))
            .map_err(|e| std::io::Error::other(format!("could not start the Oyenza thread: {e}")))?;
        Ok(Self { shared })
    }

    /// Queue a command and return at once (UI thread safe).
    pub fn send(&self, cmd: OyenzaCmd) {
        self.shared.lock().cmds.push_back(cmd);
        self.shared.cv.notify_all();
    }

    /// The PC's use and power changed: the worker paces itself by them.
    pub fn set_activity(&self, a: Activity) {
        let mut q = self.shared.lock();
        if q.activity != a {
            q.activity = a;
            drop(q);
            self.shared.cv.notify_all();
        }
    }
}

impl Drop for OyenzaService {
    fn drop(&mut self) {
        // The worker exits at its next wait; a call in flight ends on its own
        // timeout. Never join from the UI thread.
        self.shared.lock().shutdown = true;
        self.shared.cv.notify_all();
    }
}

/// What paces the calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Activity {
    /// Unlocked with the display on.
    pub in_use: bool,
    pub on_ac: bool,
    pub saver: bool,
    /// The Oyenza page is on screen: its day list stays live.
    pub watching: bool,
    /// The Today page is on screen: the day is asked for.
    pub today: bool,
    /// The Health add-on is on: the steps are asked for.
    pub health: bool,
    /// Dynamic Atrio: the Focus page is on screen: Diseños' shared session is
    /// asked for every `isla_focus::LIVE_POLL_S`.
    pub focus: bool,
    /// Dynamic Atrio: the "Avisos de Atrio" switch is on: Atrio's notices are
    /// asked for every `isla_notices::POLL_S` while the PC is in use.
    pub notices: bool,
    /// Dynamic Atrio: the Tasks page shows Atrio's tasks and is on screen.
    pub tasks: bool,
    /// Dynamic Atrio: PhoneBox is on and shows Atrio's tasks: they are asked
    /// for every `isla_tasks::PHONEBOX_POLL_S` while the PC is in use, so the
    /// phone's list stays current with the page closed.
    pub phonebox: bool,
    /// Dynamic Atrio: "Apagar desde Atrio" is on: the line to Atrio
    /// (`services::pc_power`) stays open, locked or not.
    pub pc_power: bool,
}

#[derive(Default)]
struct Queue {
    cmds: VecDeque<OyenzaCmd>,
    activity: Activity,
    shutdown: bool,
}

struct Shared {
    q: Mutex<Queue>,
    cv: Condvar,
}

impl Shared {
    /// The queue holds plain data, so a panic elsewhere can't leave it
    /// inconsistent: recover from poisoning instead of panicking.
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.q.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn wait_for<'a>(&self, g: MutexGuard<'a, Queue>, timeout: Option<Duration>) -> MutexGuard<'a, Queue> {
        match timeout {
            Some(d) => match self.cv.wait_timeout(g, d) {
                Ok((g, _)) => g,
                Err(p) => p.into_inner().0,
            },
            None => self.cv.wait(g).unwrap_or_else(|p| p.into_inner()),
        }
    }
}

// ----------------------------------------------------------------- worker

/// A sign-in code on screen, waiting for the person's approval.
struct Pending {
    device_code: String,
    until: Instant,
    next_ask: Instant,
    every: Duration,
    /// Dynamic Atrio: from the installer (no code on screen): a refusal is
    /// only logged, and the island offers its own Conectar as usual.
    quiet: bool,
}

struct Worker {
    sink: EventSink,
    client: Option<Client>,
    link: Option<Link>,
    pending: Option<Pending>,
    cursor: Option<String>,
    next_money: Instant,
    next_bills: Instant,
    /// The day list's change number, and the server's today it was read on.
    activity_cursor: Option<String>,
    activity_today: String,
    next_activity: Instant,
    was_watching: bool,
    last_refresh: Option<Instant>,
    next_health: Instant,
    /// When the steps were last asked for: the Health tab opening asks again only after `REFRESH_GAP`.
    health_asked: Option<Instant>,
    /// The Health tab asked: the next look goes ahead even in battery saver, where the timer rests.
    health_page: bool,
    /// What the steps check last answered, so the log says each change once (never the numbers).
    health_said: Option<&'static str>,
    /// The Today page's day: next ask while it's open, when it was last asked
    /// (opening asks again only after `agenda::OPEN_GAP_S`), and whether it
    /// was open at the last look.
    next_day: Instant,
    day_asked: Option<Instant>,
    was_today: bool,
    /// Studio Pro: asked when a Pro add-on's page or Add-ons opens (never
    /// on a timer), and when it was last asked.
    next_pro: Option<Instant>,
    pro_asked: Option<Instant>,
    fails: u32,
    /// A key whose disconnect couldn't reach the server yet.
    revoke: Option<String>,
    next_revoke: Instant,
    was_in_use: bool,
    /// Dynamic Atrio: focus blocks waiting to reach Diseños (in memory only),
    /// the next try, and how many tries failed in a row.
    focus_queue: VecDeque<FocusOut>,
    next_focus_send: Instant,
    focus_fails: u32,
    /// The shared session, asked while the Focus page is open.
    next_live: Instant,
    was_focus: bool,
    /// Atrio's notices: the next ask, and Atrio's clock at the last answer
    /// (the next ask's `since`; none after signing in).
    next_notices: Instant,
    notices_since: Option<i64>,
    /// Atrio's tasks: the next ask while the Tasks page is open, and the last.
    next_tasks: Instant,
    tasks_asked: Option<Instant>,
    was_tasks: bool,
    /// Dynamic Atrio: "PC on" still to tell Atrio after Windows started
    /// (`isla_phonebox::pc_on_url`), when, and tries left.
    boot_pending: bool,
    /// "Apagar desde Atrio": the line to Atrio, while the switch is on.
    pc_power: Option<crate::services::pc_power::PcPower>,
    next_boot: Instant,
    boot_tries: u32,
    /// 3ds Max's jobs on their way to Atrio, and failures in a row.
    max_jobs: HashMap<String, MaxSend>,
    max_fails: u32,
    /// The hours not sent yet, when they last went, and the next try.
    max_work: Option<String>,
    work_at: Option<Instant>,
    next_work: Option<Instant>,
}

/// A job's state for Atrio: the file, its health, closed mid render, and
/// the newest frame's thumbnail on disk.
type MaxOut = (RenderFile, Health, bool, Option<(i64, std::path::PathBuf)>);

/// A 3ds Max job on its way to Atrio.
#[derive(Default)]
struct MaxSend {
    /// The latest state not sent yet.
    out: Option<MaxOut>,
    /// Frames whose thumbnail Atrio has.
    sent: HashSet<i64>,
    /// What the last sent state said (frames done, health…), and when it went.
    said: String,
    put_at: Option<Instant>,
    next_try: Option<Instant>,
}

impl MaxSend {
    /// When its latest state may go.
    fn due(&self) -> Option<Instant> {
        let (file, health, closed, _) = self.out.as_ref()?;
        let gap = if !file.rendering() || *closed {
            Duration::ZERO
        } else if max_said(file, *health) != self.said {
            MAX_GAP
        } else {
            Duration::from_secs(isla_max::BEAT_S)
        };
        let at = self.put_at.map_or_else(Instant::now, |t| t + gap);
        Some(self.next_try.map_or(at, |t| t.max(at)))
    }
}

/// What makes a job's state worth sending before its heartbeat.
fn max_said(f: &RenderFile, h: Health) -> String {
    format!("{}|{}|{}|{:?}|{}|{}", f.state, h.key(), f.done, f.frame, f.camera, f.total)
}

/// What waits to reach Atrio, in order (a block goes before its session's end).
enum FocusOut {
    Log(Block),
    Live(Live),
}

fn worker_main(shared: Arc<Shared>, sink: EventSink) {
    let _com = MtaGuard::new();
    let now = Instant::now();
    let mut w = Worker {
        sink,
        client: None,
        link: None,
        pending: None,
        cursor: None,
        next_money: now,
        next_bills: now,
        activity_cursor: None,
        activity_today: String::new(),
        next_activity: now,
        was_watching: false,
        last_refresh: None,
        next_health: now,
        health_asked: None,
        health_page: false,
        health_said: None,
        next_day: now,
        day_asked: None,
        was_today: false,
        next_pro: None,
        pro_asked: None,
        fails: 0,
        revoke: None,
        next_revoke: now,
        was_in_use: true,
        focus_queue: VecDeque::new(),
        next_focus_send: now,
        focus_fails: 0,
        next_live: now,
        was_focus: false,
        next_notices: now,
        notices_since: None,
        next_tasks: now,
        tasks_asked: None,
        was_tasks: false,
        boot_pending: crate::services::phonebox::windows_just_started(),
        pc_power: None,
        next_boot: now,
        boot_tries: poni_core::isla_phonebox::BOOT_TRIES,
        max_jobs: HashMap::new(),
        max_fails: 0,
        max_work: None,
        work_at: None,
        next_work: None,
    };
    w.restore();
    loop {
        let (cmds, activity) = {
            let mut q = shared.lock();
            loop {
                if q.shutdown {
                    return;
                }
                if !q.cmds.is_empty() {
                    break;
                }
                let now = Instant::now();
                match w.next_due(q.activity) {
                    Some(t) if t <= now => break,
                    Some(t) => q = shared.wait_for(q, Some(t - now)),
                    None => q = shared.wait_for(q, None),
                }
            }
            (q.cmds.drain(..).collect::<Vec<_>>(), q.activity)
        };
        for c in cmds {
            w.run(c);
        }
        w.due(activity);
    }
}

impl Worker {
    fn send(&self, ev: OyenzaEvent) {
        self.sink.send(AppEvent::Oyenza(ev));
    }

    fn client(&mut self) -> Result<&Client, FetchError> {
        if self.client.is_none() {
            self.client = Some(Client::new(USER_AGENT)?);
        }
        Ok(self.client.as_ref().expect("client was just made"))
    }

    fn call(&mut self, method: Method, url: &str, key: Option<&str>, json: Option<&str>, timeout: Duration) -> Result<Response, FetchError> {
        let auth = key.map(|k| format!("Bearer {k}"));
        let headers: Vec<(&str, &str)> = auth.as_deref().map(|a| vec![("Authorization", a)]).unwrap_or_default();
        self.client()?.send(method, url, &headers, json, timeout)
    }

    /// The sign-in saved on this PC, and a disconnect still to tell the server.
    fn restore(&mut self) {
        self.link = crate::services::secret::load(&crate::paths::oyenza_link_path()).and_then(|s| oyenza::parse_link(&s));
        if let Some(l) = &self.link {
            crate::pinfo!("oyenza: signed in (this PC is {})", l.device_name);
            self.send(OyenzaEvent::Restored { account: l.account.clone() });
        }
        self.revoke = crate::services::secret::load(&crate::paths::oyenza_revoke_path()).filter(|k| oyenza::key_ok(k));
        self.take_installer_sign_in();
    }

    /// Dynamic Atrio: an installer downloaded from Atrio carries a one-time
    /// sign-in in its file name (installer/poni.nsi writes the name down):
    /// taken once, right away, unless this PC is signed in already.
    fn take_installer_sign_in(&mut self) {
        let file = crate::paths::installer_name_path();
        let Ok(name) = std::fs::read_to_string(&file) else { return };
        let _ = std::fs::remove_file(&file);
        let Some(device_code) = oyenza::installer_code(&name) else { return };
        if self.link.is_some() {
            crate::pinfo!("oyenza: signed in already; the installer's sign-in stays unused");
            return;
        }
        crate::pinfo!("oyenza: taking the installer's sign-in");
        let now = Instant::now();
        // Atrio answers at once: it was approved when it was downloaded.
        self.pending = Some(Pending { device_code, until: now + Duration::from_secs(120), next_ask: now, every: Duration::from_secs(5), quiet: true });
    }

    /// When the worker next has something to do on its own.
    fn next_due(&mut self, a: Activity) -> Option<Instant> {
        let now = Instant::now();
        if a.in_use && !self.was_in_use {
            // Back from a lock or a dark display: one look at once (notices
            // that came meanwhile show now).
            self.next_money = now;
            self.next_notices = now;
        }
        self.was_in_use = a.in_use;
        if a.watching && !self.was_watching {
            // The page just opened: its list now.
            self.next_activity = now;
        }
        self.was_watching = a.watching;
        if a.today && !self.was_today {
            // The page just opened: the day now, unless it was just asked for.
            let gap = Duration::from_secs(agenda::OPEN_GAP_S);
            self.next_day = self.next_day.min(self.day_asked.map_or(now, |t| (t + gap).max(now)));
        }
        self.was_today = a.today;
        if a.focus && !self.was_focus {
            self.next_live = now;
        }
        self.was_focus = a.focus;
        if a.tasks && !self.was_tasks {
            // The page just opened: the tasks now, unless they were just asked for.
            let gap = Duration::from_secs(isla_tasks::OPEN_GAP_S);
            self.next_tasks = self.next_tasks.min(self.tasks_asked.map_or(now, |t| (t + gap).max(now)));
        }
        self.was_tasks = a.tasks;
        let mut next: Option<Instant> = None;
        let mut consider = |t: Instant| next = Some(next.map_or(t, |n| n.min(t)));
        if let Some(p) = &self.pending {
            consider(p.next_ask.min(p.until));
        }
        if self.link.is_some() && a.in_use {
            // Dynamic Atrio: Oyenza's money, bills, day list, steps and Pro are
            // never asked for (`oyenza::EXTRAS`): only the day, from Atrio.
            if oyenza::EXTRAS {
                consider(self.next_money);
                consider(self.next_bills);
                // The steps change only when the phone sends them: every 15 minutes is
                // enough, and battery saver stops the timer (the Health tab still asks).
                // With the Health add-on off, never.
                if a.health && (!a.saver || self.health_page) {
                    consider(self.next_health);
                }
                if a.watching {
                    consider(self.next_activity);
                }
                if let Some(t) = self.next_pro {
                    consider(t);
                }
            }
            if a.today {
                consider(self.next_day);
            }
            // Focus blocks waiting for Atrio: only while some wait.
            if !self.focus_queue.is_empty() {
                consider(self.next_focus_send);
            }
            if a.focus {
                consider(self.next_live);
            }
            if a.notices {
                consider(self.next_notices);
            }
            if a.tasks || a.phonebox {
                consider(self.next_tasks);
            }
        }
        if self.revoke.is_some() && a.in_use {
            consider(self.next_revoke);
        }
        // The PC just turned on: told once, locked or not (it may have woken from Atrio).
        if self.link.is_some() && self.boot_pending {
            consider(self.next_boot);
        }
        // 3ds Max: only while something waits for Atrio (in use or not).
        if self.link.is_some() {
            for j in self.max_jobs.values() {
                if let Some(t) = j.due() {
                    consider(t);
                }
            }
            if let Some(t) = self.work_due() {
                consider(t);
            }
        }
        next
    }

    fn run(&mut self, cmd: OyenzaCmd) {
        match cmd {
            OyenzaCmd::SignIn => self.sign_in(),
            OyenzaCmd::Cancel => {
                if self.pending.take().is_some() {
                    crate::pinfo!("oyenza: sign-in cancelled");
                    self.send(OyenzaEvent::ConnectCancelled);
                }
            }
            OyenzaCmd::Disconnect => self.disconnect(),
            OyenzaCmd::Note(text) => self.note(text),
            OyenzaCmd::Undo(id) => self.undo(id),
            OyenzaCmd::Refresh => {
                let now = Instant::now();
                if self.link.is_some() && self.last_refresh.is_none_or(|t| now - t >= REFRESH_GAP) {
                    self.last_refresh = Some(now);
                    self.next_money = now;
                    self.next_bills = now;
                }
                self.next_activity = now;
            }
            OyenzaCmd::RefreshDay => {
                let now = Instant::now();
                if self.link.is_some() && self.day_asked.is_none_or(|t| now - t >= REFRESH_GAP) {
                    self.next_day = now;
                }
            }
            OyenzaCmd::RefreshHealth => {
                let now = Instant::now();
                if self.link.is_some() && self.health_asked.is_none_or(|t| now - t >= REFRESH_GAP) {
                    self.next_health = now;
                    self.health_page = true;
                }
            }
            OyenzaCmd::FocusProjects => self.get_focus(),
            OyenzaCmd::FocusLog(block) => self.queue_focus(FocusOut::Log(block)),
            OyenzaCmd::FocusLive(live) => {
                // Only the latest state of a session matters.
                self.focus_queue.retain(|o| !matches!(o, FocusOut::Live(l) if l.id == live.id));
                self.queue_focus(FocusOut::Live(live));
            }
            OyenzaCmd::FocusTake(id) => self.take_live(&id),
            OyenzaCmd::NoticeRead(ids) => self.notice_read(&ids),
            OyenzaCmd::TaskDone { id, done } => self.task_done(id, done),
            OyenzaCmd::TaskAdd { local, title } => self.task_add(local, title),
            OyenzaCmd::AtrioNote(text) => self.atrio_note(text),
            OyenzaCmd::NoticeAct { act, ids } => self.notice_act(act, ids),
            OyenzaCmd::CommentReply { comment, text, ids } => self.comment_reply(comment, text, ids),
            OyenzaCmd::MaxJob { file, health, closed, thumb } => {
                if self.link.is_some() && isla_max::valid_job(&file.job) {
                    let job = file.job.clone();
                    self.max_jobs.entry(job).or_default().out = Some((*file, health, closed, thumb));
                }
            }
            OyenzaCmd::Upload(path) => {
                // On a thread of its own: a big file takes minutes, and the
                // notices and 3ds Max keep going meanwhile.
                #[cfg(windows)]
                match self.link.as_ref() {
                    Some(l) => crate::services::upload::start(self.sink.clone(), l.key.clone(), path),
                    None => {
                        let why = poni_core::isla_upload::failure_words(Some(401), None);
                        self.sink.send(crate::events::AppEvent::Upload(crate::services::upload::UploadEvent::Failed(path, why)));
                    }
                }
                #[cfg(not(windows))]
                let _ = path;
            }
            OyenzaCmd::MaxWork { today, days } => {
                if self.link.is_some() {
                    self.max_work = Some(isla_max::work_body(&today, &days));
                }
            }
            OyenzaCmd::CheckPro => {
                let now = Instant::now();
                if self.link.is_some() && self.pro_asked.is_none_or(|t| now - t >= REFRESH_GAP) {
                    self.next_pro = Some(now);
                }
            }
        }
    }

    fn due(&mut self, a: Activity) {
        let now = Instant::now();
        // "Apagar desde Atrio": a line while signed in and switched on; a new
        // sign-in gets a new line, and the switch off closes it.
        let key = self.link.as_ref().filter(|_| a.pc_power).map(|l| l.key.clone());
        if self.pc_power.as_ref().map(|p| p.key()) != key.as_deref() {
            self.pc_power = key.and_then(crate::services::pc_power::PcPower::start);
        }
        if self.pending.as_ref().is_some_and(|p| now >= p.until) {
            if !self.pending.take().is_some_and(|p| p.quiet) {
                self.send(OyenzaEvent::ConnectFailed("expired".into()));
            }
        } else if self.pending.as_ref().is_some_and(|p| now >= p.next_ask) {
            self.ask_for_key();
        }
        if self.link.is_some() && a.in_use && oyenza::EXTRAS {
            if Instant::now() >= self.next_money {
                self.poll_money(a);
            }
            if self.link.is_some() && Instant::now() >= self.next_bills {
                self.poll_bills();
            }
            if self.link.is_some() && a.watching && Instant::now() >= self.next_activity {
                self.poll_activity();
            }
            if self.link.is_some() && a.health && (!a.saver || self.health_page) && Instant::now() >= self.next_health {
                self.poll_health();
            }
            if self.link.is_some() && self.next_pro.is_some_and(|t| Instant::now() >= t) {
                self.poll_pro();
            }
        }
        if self.link.is_some() && a.in_use && a.today && Instant::now() >= self.next_day {
            self.poll_day();
        }
        if self.link.is_some() && a.in_use && !self.focus_queue.is_empty() && Instant::now() >= self.next_focus_send {
            self.send_focus();
        }
        if self.link.is_some() && a.in_use && a.focus && Instant::now() >= self.next_live {
            self.next_live = Instant::now() + Duration::from_secs(isla_focus::LIVE_POLL_S);
            self.get_live();
        }
        if self.link.is_some() && a.in_use && a.notices && Instant::now() >= self.next_notices {
            // Battery saver: every 5 minutes instead of every minute.
            let every = if a.saver { isla_notices::SAVER_POLL_S } else { isla_notices::POLL_S };
            self.next_notices = Instant::now() + Duration::from_secs(every);
            self.get_notices();
        }
        if self.link.is_some() && a.in_use && (a.tasks || a.phonebox) && Instant::now() >= self.next_tasks {
            self.get_tasks();
            // Only the phone wants them: much less often than the open page.
            if !a.tasks {
                self.next_tasks = self.next_tasks.max(Instant::now() + Duration::from_secs(isla_tasks::PHONEBOX_POLL_S));
            }
        }
        if self.revoke.is_some() && a.in_use && Instant::now() >= self.next_revoke {
            self.retry_revoke();
        }
        if self.link.is_some() && self.boot_pending && Instant::now() >= self.next_boot {
            self.say_pc_on();
        }
        if self.link.is_some() {
            self.send_max();
        }
    }

    // ------------------------------------------------------------ 3ds Max

    fn work_due(&self) -> Option<Instant> {
        self.max_work.as_ref()?;
        let at = self.work_at.map_or_else(Instant::now, |t| t + WORK_GAP);
        Some(self.next_work.map_or(at, |t| t.max(at)))
    }

    /// The jobs and hours whose time came.
    fn send_max(&mut self) {
        let now = Instant::now();
        let due: Vec<String> = self.max_jobs.iter().filter(|(_, j)| j.due().is_some_and(|t| t <= now)).map(|(k, _)| k.clone()).collect();
        for job in due {
            if self.link.is_none() || !self.send_job(&job) {
                return;
            }
        }
        // Ended and sent: nothing more to say about them.
        self.max_jobs.retain(|_, j| j.out.is_some() || j.said.split('|').next() == Some("rendering"));
        if self.link.is_some() && self.work_due().is_some_and(|t| t <= Instant::now()) {
            self.send_work();
        }
    }

    /// One job's latest state, then its newest thumbnail. False when Atrio
    /// can't be reached (the rest waits too).
    fn send_job(&mut self, job: &str) -> bool {
        let Some(key) = self.link.as_ref().map(|l| l.key.clone()) else { return false };
        let Some(entry) = self.max_jobs.get(job) else { return true };
        let Some((file, health, closed, thumb)) = entry.out.clone() else { return true };
        let Some(url) = isla_max::job_url(job) else {
            self.max_jobs.remove(job);
            return true;
        };
        let body = isla_max::job_body(&file, health, &computer_name(), &entry.sent, closed);
        match self.call(Method::Put, &url, Some(&key), Some(&body), TIMEOUT) {
            Ok(r) if r.status == 401 => {
                self.signed_out_by_server();
                return false;
            }
            Ok(r) if (200..300).contains(&r.status) => {
                self.max_fails = 0;
                let e = self.max_jobs.entry(job.to_string()).or_default();
                // Closed mid render, it went as stopped: nothing more to say.
                e.said = if closed { "stopped".into() } else { max_said(&file, health) };
                e.put_at = Some(Instant::now());
                e.next_try = None;
                // Only if nothing newer came meanwhile (commands run between calls, never during).
                e.out = None;
            }
            Ok(r) if r.status == 429 || r.status >= 500 => return self.max_failed(job, &format!("HTTP {}", r.status)),
            Ok(r) => {
                // Refused (Diseños off, no permission): it won't go later either.
                crate::pwarn!("atrio: a 3ds Max job was refused (HTTP {})", r.status);
                self.max_jobs.remove(job);
                return true;
            }
            Err(e) => return self.max_failed(job, &e.to_string()),
        }
        let Some((frame, path)) = thumb else { return true };
        if self.max_jobs.get(job).is_some_and(|e| e.sent.contains(&frame)) {
            return true;
        }
        let bytes = match std::fs::metadata(&path) {
            Ok(m) if m.len() > 0 && m.len() <= MAX_THUMB_BYTES => std::fs::read(&path).ok(),
            _ => None,
        };
        let (Some(bytes), Some(url)) = (bytes, isla_max::thumb_url(job, frame)) else { return true };
        let auth = format!("Bearer {key}");
        let res = self.client().and_then(|c| c.post_bytes(&url, &[("Authorization", auth.as_str())], &bytes, "image/jpeg", TIMEOUT));
        match res {
            Ok(r) if r.status == 401 => {
                self.signed_out_by_server();
                false
            }
            Ok(r) if (200..300).contains(&r.status) => {
                if let Some(e) = self.max_jobs.get_mut(job) {
                    e.sent.insert(frame);
                }
                true
            }
            Ok(r) => {
                // The next frame's picture will try again.
                crate::pwarn!("atrio: a render thumbnail didn't go (HTTP {})", r.status);
                true
            }
            Err(e) => {
                crate::pwarn!("atrio: a render thumbnail didn't go ({e})");
                true
            }
        }
    }

    fn max_failed(&mut self, job: &str, why: &str) -> bool {
        let wait = isla_focus::retry_after_s(self.max_fails);
        self.max_fails = self.max_fails.saturating_add(1);
        if let Some(e) = self.max_jobs.get_mut(job) {
            e.next_try = Some(Instant::now() + Duration::from_secs(wait));
        }
        crate::pwarn!("atrio: 3ds Max job kept ({why}); next try in {wait} s");
        false
    }

    fn send_work(&mut self) {
        let Some(key) = self.link.as_ref().map(|l| l.key.clone()) else { return };
        let Some(body) = self.max_work.clone() else { return };
        match self.call(Method::Post, &isla_max::work_url(), Some(&key), Some(&body), TIMEOUT) {
            Ok(r) if r.status == 401 => self.signed_out_by_server(),
            Ok(r) if (200..300).contains(&r.status) => {
                if self.max_work.as_deref() == Some(body.as_str()) {
                    self.max_work = None;
                }
                self.work_at = Some(Instant::now());
                self.next_work = None;
                self.max_fails = 0;
            }
            Ok(r) if r.status == 429 || r.status >= 500 => self.work_failed(&format!("HTTP {}", r.status)),
            Ok(r) => {
                crate::pwarn!("atrio: 3ds Max hours were refused (HTTP {})", r.status);
                self.max_work = None;
                self.work_at = Some(Instant::now());
            }
            Err(e) => self.work_failed(&e.to_string()),
        }
    }

    fn work_failed(&mut self, why: &str) {
        let wait = isla_focus::retry_after_s(self.max_fails);
        self.max_fails = self.max_fails.saturating_add(1);
        self.next_work = Some(Instant::now() + Duration::from_secs(wait));
        crate::pwarn!("atrio: 3ds Max hours kept ({why}); next try in {wait} s");
    }

    // ------------------------------------------------------------ signing in

    fn sign_in(&mut self) {
        if let Some(l) = &self.link {
            // Already signed in: say so again.
            self.send(OyenzaEvent::Restored { account: l.account.clone() });
            return;
        }
        let name = oyenza::pc_name(&computer_name());
        let body = oyenza::start_body(&name, env!("CARGO_PKG_VERSION"), oyenza::PLATFORM);
        match self.call(Method::Post, &oyenza::start_url(), None, Some(&body), TIMEOUT) {
            Ok(r) if r.status == 200 => match oyenza::parse_started(&r.body) {
                Some(s) => {
                    let now = Instant::now();
                    let every = Duration::from_secs(s.interval.clamp(2, 30));
                    self.pending =
                        Some(Pending {
                        device_code: s.device_code,
                        until: now + Duration::from_secs(s.expires_in.clamp(30, 1800)),
                        next_ask: now + every,
                        every,
                        quiet: false,
                    });
                    crate::pinfo!("oyenza: showing a sign-in code");
                    self.send(OyenzaEvent::Connecting { code: s.user_code, url: s.verify_url_complete, expires_in_s: s.expires_in });
                }
                None => self.sign_in_failed("other", "unreadable answer"),
            },
            Ok(r) => self.sign_in_failed("other", &format!("HTTP {}", r.status)),
            Err(e) => self.sign_in_failed("offline", &e.to_string()),
        }
    }

    fn sign_in_failed(&mut self, code: &str, detail: &str) {
        crate::pwarn!("oyenza: sign-in didn't start ({detail})");
        self.send(OyenzaEvent::ConnectFailed(code.into()));
    }

    fn ask_for_key(&mut self) {
        let Some((device_code, quiet)) = self.pending.as_ref().map(|p| (p.device_code.clone(), p.quiet)) else { return };
        let body = oyenza::token_body(&device_code, &oyenza::pc_name(&computer_name()));
        let answer = self.call(Method::Post, &oyenza::token_url(), None, Some(&body), TIMEOUT);
        let now = Instant::now();
        let claim = match &answer {
            Ok(r) => oyenza::parse_claim(r.status, &r.body),
            Err(_) => None,
        };
        match claim {
            Some(Claim::Connected(link)) => {
                self.pending = None;
                if let Err(e) = crate::services::secret::save(&crate::paths::oyenza_link_path(), &oyenza::link_json(&link)) {
                    // Still signed in for this run; it just won't survive a restart.
                    crate::pwarn!("oyenza: cannot save the sign-in ({e})");
                }
                crate::pinfo!("oyenza: signed in (this PC is {})", link.device_name);
                self.send(OyenzaEvent::Connected { account: link.account.clone() });
                self.link = Some(link);
                self.cursor = None;
                self.activity_cursor = None;
                self.notices_since = None;
                self.next_notices = now;
                self.fails = 0;
                self.next_money = now;
                self.next_bills = now;
                self.next_activity = now;
                self.next_health = now;
                self.next_day = now;
                self.day_asked = None;
            }
            Some(Claim::Waiting) => self.ask_again(now, false),
            Some(Claim::SlowDown) => self.ask_again(now, true),
            Some(Claim::Expired | Claim::Invalid | Claim::Denied) if quiet => {
                self.pending = None;
                crate::pinfo!("oyenza: the installer's sign-in was used already or ran out");
            }
            Some(Claim::Expired | Claim::Invalid) => {
                self.pending = None;
                self.send(OyenzaEvent::ConnectFailed("expired".into()));
            }
            Some(Claim::Denied) => {
                self.pending = None;
                crate::pinfo!("oyenza: the sign-in code was refused in oyenza.app");
                self.send(OyenzaEvent::ConnectFailed("denied".into()));
            }
            // A network hiccup or a server error: keep asking until the code runs out.
            None => self.ask_again(now, false),
        }
    }

    fn ask_again(&mut self, now: Instant, slower: bool) {
        if let Some(p) = self.pending.as_mut() {
            if slower {
                p.every += Duration::from_secs(5);
            }
            p.next_ask = now + p.every;
        }
    }

    fn disconnect(&mut self) {
        self.pending = None;
        let Some(link) = self.link.take() else {
            self.send(OyenzaEvent::Disconnected { by_server: false });
            return;
        };
        let told = matches!(self.call(Method::Post, &oyenza::disconnect_url(), Some(&link.key), Some("{}"), TIMEOUT), Ok(r) if r.status == 200 || r.status == 401);
        if !told {
            // Keep the key only to tell the server later; it's no longer used for anything else.
            crate::pwarn!("oyenza: couldn't reach Oyenza to disconnect; will retry");
            let _ = crate::services::secret::save(&crate::paths::oyenza_revoke_path(), &link.key);
            self.revoke = Some(link.key.clone());
            self.next_revoke = Instant::now() + REVOKE_EVERY;
        }
        self.forget();
        crate::pinfo!("oyenza: disconnected from this PC");
        self.send(OyenzaEvent::Disconnected { by_server: false });
    }

    fn retry_revoke(&mut self) {
        let Some(key) = self.revoke.clone() else { return };
        let done = matches!(self.call(Method::Post, &oyenza::disconnect_url(), Some(&key), Some("{}"), TIMEOUT), Ok(r) if r.status == 200 || r.status == 401);
        if done {
            let _ = crate::services::secret::delete(&crate::paths::oyenza_revoke_path());
            self.revoke = None;
            crate::pinfo!("oyenza: the earlier disconnect reached Oyenza");
        } else {
            self.next_revoke = Instant::now() + REVOKE_EVERY;
        }
    }

    /// Drop the sign-in and everything kept from Oyenza.
    fn forget(&mut self) {
        self.link = None;
        self.cursor = None;
        self.notices_since = None;
        self.tasks_asked = None;
        self.next_tasks = Instant::now();
        self.activity_cursor = None;
        self.activity_today.clear();
        self.health_asked = None;
        self.health_page = false;
        self.health_said = None;
        self.day_asked = None;
        self.fails = 0;
        self.focus_queue.clear();
        self.focus_fails = 0;
        self.max_jobs.clear();
        self.max_work = None;
        self.max_fails = 0;
        if let Err(e) = crate::services::secret::delete(&crate::paths::oyenza_link_path()) {
            crate::pwarn!("oyenza: cannot remove the saved sign-in ({e})");
        }
    }

    /// The server no longer takes the key (disconnected in oyenza.app, a
    /// password reset, 90 days unused).
    fn signed_out_by_server(&mut self) {
        if self.link.is_none() {
            return;
        }
        crate::pinfo!("oyenza: the key was disconnected in Oyenza");
        self.forget();
        self.send(OyenzaEvent::Disconnected { by_server: true });
    }

    // ------------------------------------------------------------ reading

    fn failed(&mut self, what: &str, detail: String, retry_after_s: Option<u64>) -> Instant {
        self.fails = self.fails.saturating_add(1);
        let wait = oyenza::backoff_s(self.fails, retry_after_s);
        crate::pwarn!("oyenza: {what} failed ({detail}); next try in {wait} s");
        Instant::now() + Duration::from_secs(wait)
    }

    fn poll_money(&mut self, a: Activity) {
        let Some(key) = self.link.as_ref().map(|l| l.key.clone()) else { return };
        let url = oyenza::money_url(self.cursor.as_deref(), &tz_now());
        match self.call(Method::Get, &url, Some(&key), None, TIMEOUT) {
            Ok(r) if r.status == 200 => match oyenza::parse_money(&r.body) {
                Some(feed) => {
                    self.fails = 0;
                    self.cursor = Some(feed.cursor);
                    self.next_money = Instant::now() + Duration::from_secs(oyenza::money_every_s(a.on_ac, a.saver));
                    self.send(OyenzaEvent::Money { arrived: feed.arrived });
                }
                None => self.next_money = self.failed("money check", "unreadable answer".into(), None),
            },
            Ok(r) if r.status == 401 => self.signed_out_by_server(),
            Ok(r) => self.next_money = self.failed("money check", format!("HTTP {}", r.status), r.retry_after_s),
            Err(e) => self.next_money = self.failed("money check", e.to_string(), None),
        }
    }

    /// The page's day list: in full the first time and whenever the space
    /// changed, else only "nothing new". A new day (the PC's midnight) asks
    /// in full again.
    fn poll_activity(&mut self) {
        let Some(key) = self.link.as_ref().map(|l| l.key.clone()) else { return };
        let today = local_day_now();
        let since = if self.activity_today == today { self.activity_cursor.clone() } else { None };
        let every = Duration::from_secs(oyenza::ACTIVITY_EVERY_S);
        match self.call(Method::Get, &oyenza::activity_url(&tz_now(), since.as_deref()), Some(&key), None, TIMEOUT) {
            Ok(r) if r.status == 200 => match oyenza::parse_activity(&r.body) {
                Some(oyenza::ActivityAnswer::Unchanged { cursor, today }) => {
                    self.fails = 0;
                    self.activity_cursor = Some(cursor);
                    if today != self.activity_today {
                        // The server's day moved on: the list needs its new day.
                        self.activity_cursor = None;
                        self.next_activity = Instant::now();
                    } else {
                        self.next_activity = Instant::now() + every;
                    }
                    self.send(OyenzaEvent::ActivityChecked);
                }
                Some(oyenza::ActivityAnswer::Full(a)) => {
                    self.fails = 0;
                    self.activity_cursor = Some(a.cursor.clone());
                    self.activity_today = a.today.clone();
                    self.next_activity = Instant::now() + every;
                    self.send(OyenzaEvent::Activity(a));
                }
                None => self.next_activity = self.failed("day list", "unreadable answer".into(), None),
            },
            Ok(r) if r.status == 401 => self.signed_out_by_server(),
            Ok(r) => self.next_activity = self.failed("day list", format!("HTTP {}", r.status), r.retry_after_s),
            Err(e) => self.next_activity = self.failed("day list", e.to_string(), None),
        }
    }

    fn poll_bills(&mut self) {
        let Some(key) = self.link.as_ref().map(|l| l.key.clone()) else { return };
        match self.call(Method::Get, &oyenza::bills_url(&tz_now()), Some(&key), None, TIMEOUT) {
            Ok(r) if r.status == 200 => match oyenza::parse_bills(&r.body) {
                Some(feed) => {
                    self.next_bills = Instant::now() + Duration::from_secs(oyenza::BILLS_EVERY_S);
                    self.send(OyenzaEvent::Bills { today: feed.today, bills: feed.bills });
                }
                None => self.next_bills = self.failed("bills check", "unreadable answer".into(), None),
            },
            Ok(r) if r.status == 401 => self.signed_out_by_server(),
            Ok(r) => self.next_bills = self.failed("bills check", format!("HTTP {}", r.status), r.retry_after_s),
            Err(e) => self.next_bills = self.failed("bills check", e.to_string(), None),
        }
    }

    /// The steps the phone sent, for the Health page (None: none to show).
    fn poll_health(&mut self) {
        let Some(key) = self.link.as_ref().map(|l| l.key.clone()) else { return };
        self.health_asked = Some(Instant::now());
        self.health_page = false;
        match self.call(Method::Get, &oyenza::health_url(), Some(&key), None, TIMEOUT) {
            Ok(r) if r.status == 200 => match oyenza::parse_health(&r.body) {
                Some(Some(h)) => self.got_health(Some(h), "steps from the phone came in"),
                Some(None) => self.got_health(None, "no steps to show (off in Oyenza, or none sent yet)"),
                None => self.next_health = self.failed("steps check", "unreadable answer".into(), None),
            },
            // A server from before steps came to the PC: none to show, and nothing wrong.
            Ok(r) if r.status == 404 => self.got_health(None, "this server doesn't send steps yet"),
            Ok(r) if r.status == 401 => self.signed_out_by_server(),
            Ok(r) => self.next_health = self.failed("steps check", format!("HTTP {}", r.status), r.retry_after_s),
            Err(e) => self.next_health = self.failed("steps check", e.to_string(), None),
        }
    }

    /// An answer (`said` goes to the log when it changes): the island gets it, and the next look is in 15 minutes.
    fn got_health(&mut self, health: Option<HealthSnapshot>, said: &'static str) {
        self.fails = 0;
        self.next_health = Instant::now() + Duration::from_secs(oyenza::HEALTH_EVERY_S);
        if self.health_said != Some(said) {
            self.health_said = Some(said);
            crate::pinfo!("oyenza: {said}");
        }
        self.send(OyenzaEvent::Health(health));
    }

    /// Whether the account has Studio Pro: asked once a page needs it.
    fn poll_pro(&mut self) {
        self.next_pro = None;
        let Some(key) = self.link.as_ref().map(|l| l.key.clone()) else { return };
        self.pro_asked = Some(Instant::now());
        match self.call(Method::Get, &oyenza::pro_url(), Some(&key), None, TIMEOUT) {
            Ok(r) if r.status == 200 => match oyenza::parse_pro(&r.body) {
                Some(pro) => self.send(OyenzaEvent::Pro(pro)),
                None => crate::pwarn!("oyenza: Pro check: unreadable answer"),
            },
            // A server from before Studio Pro: nobody has it there.
            Ok(r) if r.status == 404 => self.send(OyenzaEvent::Pro(false)),
            Ok(r) if r.status == 401 => self.signed_out_by_server(),
            Ok(r) => crate::pwarn!("oyenza: Pro check: HTTP {}", r.status),
            Err(e) => crate::pwarn!("oyenza: Pro check: {e}"),
        }
    }

    /// The Today page's day, from the apps switched on in oyenza.app.
    fn poll_day(&mut self) {
        let Some(key) = self.link.as_ref().map(|l| l.key.clone()) else { return };
        self.day_asked = Some(Instant::now());
        match self.call(Method::Get, &agenda::url(&tz_now(), &local_day_now()), Some(&key), None, TIMEOUT) {
            Ok(r) if r.status == 200 => match agenda::parse(&r.body) {
                Some(day) => {
                    self.fails = 0;
                    self.next_day = Instant::now() + Duration::from_secs(agenda::EVERY_S);
                    self.send(OyenzaEvent::Day(day));
                }
                None => {
                    self.next_day = self.failed("day for Today", "unreadable answer".into(), None);
                    self.send(OyenzaEvent::DayFailed);
                }
            },
            // A server from before the Today page, or with it switched off: the page
            // stays as it was, and asks again later rather than every 5 minutes.
            Ok(r) if r.status == 404 || r.status == 503 => {
                self.next_day = Instant::now() + Duration::from_secs(agenda::UNAVAILABLE_S);
                self.send(OyenzaEvent::DayUnavailable);
            }
            Ok(r) if r.status == 401 => self.signed_out_by_server(),
            Ok(r) => {
                self.next_day = self.failed("day for Today", format!("HTTP {}", r.status), r.retry_after_s);
                self.send(OyenzaEvent::DayFailed);
            }
            Err(e) => {
                self.next_day = self.failed("day for Today", e.to_string(), None);
                self.send(OyenzaEvent::DayFailed);
            }
        }
    }

    // ------------------------------------------------------------ Focus with Diseños

    /// Diseños' projects for the Focus page (asked when it opens).
    fn get_focus(&mut self) {
        let Some(key) = self.link.as_ref().map(|l| l.key.clone()) else { return };
        match self.call(Method::Get, &isla_focus::list_url(), Some(&key), None, TIMEOUT) {
            Ok(r) if r.status == 200 => match isla_focus::parse(&r.body) {
                Some(info) => self.send(OyenzaEvent::Focus(info)),
                None => self.send(OyenzaEvent::FocusFailed),
            },
            Ok(r) if r.status == 401 => self.signed_out_by_server(),
            Ok(r) if r.status == 403 || r.status == 404 => self.send(OyenzaEvent::FocusUnavailable),
            Ok(r) => {
                crate::pwarn!("atrio: Diseños projects not read (HTTP {})", r.status);
                self.send(OyenzaEvent::FocusFailed);
            }
            Err(e) => {
                crate::pwarn!("atrio: Diseños projects not read ({e})");
                self.send(OyenzaEvent::FocusFailed);
            }
        }
    }

    fn queue_focus(&mut self, out: FocusOut) {
        if self.link.is_none() {
            return;
        }
        if self.focus_queue.len() >= isla_focus::MAX_WAITING {
            self.focus_queue.pop_front();
        }
        self.focus_queue.push_back(out);
        self.next_focus_send = Instant::now();
    }

    /// What waits for Atrio (blocks and session changes), oldest first, until
    /// one can't go now.
    fn send_focus(&mut self) {
        while let Some(out) = self.focus_queue.front() {
            let Some(key) = self.link.as_ref().map(|l| l.key.clone()) else { return };
            let (method, url, body) = match out {
                FocusOut::Log(b) => (Method::Post, isla_focus::log_url(), b.body()),
                FocusOut::Live(l) => (Method::Put, isla_focus::session_url(), l.body()),
            };
            let answer = match self.call(method, &url, Some(&key), Some(&body), TIMEOUT) {
                Ok(r) if r.status == 401 => return self.signed_out_by_server(),
                Ok(r) => Some(r),
                Err(_) => None,
            };
            match answer.as_ref().map(|r| (isla_focus::sent(r.status), r)) {
                Some((Sent::Done, r)) => {
                    if let Some(FocusOut::Live(l)) = self.focus_queue.front() {
                        if !isla_focus::owner(&r.body) {
                            self.send(OyenzaEvent::FocusLiveTaken(l.id.clone()));
                        }
                    }
                    self.focus_queue.pop_front();
                    self.focus_fails = 0;
                }
                Some((Sent::Refused, r)) => {
                    crate::pwarn!("atrio: Diseños refused a focus update (HTTP {})", r.status);
                    self.focus_queue.pop_front();
                }
                Some((Sent::Retry, _)) | None => {
                    let wait = isla_focus::retry_after_s(self.focus_fails);
                    self.focus_fails = self.focus_fails.saturating_add(1);
                    self.next_focus_send = Instant::now() + Duration::from_secs(wait);
                    crate::pwarn!("atrio: focus update kept; next try in {wait} s");
                    return;
                }
            }
        }
    }

    /// The person's active session on any device (the Focus page is open).
    fn get_live(&mut self) {
        let Some(key) = self.link.as_ref().map(|l| l.key.clone()) else { return };
        match self.call(Method::Get, &isla_focus::session_url(), Some(&key), None, TIMEOUT) {
            Ok(r) if r.status == 200 => {
                if let Some(s) = isla_focus::parse_session(&r.body) {
                    self.send(OyenzaEvent::FocusRemote(s));
                }
            }
            Ok(r) if r.status == 401 => self.signed_out_by_server(),
            // No Diseños, or a passing failure: the page keeps what it showed.
            _ => {}
        }
    }

    fn take_live(&mut self, id: &str) {
        let Some(key) = self.link.as_ref().map(|l| l.key.clone()) else { return };
        let body = serde_json::json!({ "id": id }).to_string();
        match self.call(Method::Post, &isla_focus::take_url(), Some(&key), Some(&body), TIMEOUT) {
            Ok(r) if r.status == 200 => match isla_focus::parse_session(&r.body) {
                Some(Some(s)) => self.send(OyenzaEvent::FocusTaken(s)),
                _ => self.send(OyenzaEvent::FocusTakeFailed),
            },
            Ok(r) if r.status == 401 => self.signed_out_by_server(),
            _ => self.send(OyenzaEvent::FocusTakeFailed),
        }
    }

    /// Atrio's unread notices that would interrupt the person now (Atrio
    /// applies their sections and No molestar), newer than the last answer.
    fn get_notices(&mut self) {
        let Some(key) = self.link.as_ref().map(|l| l.key.clone()) else { return };
        match self.call(Method::Get, &isla_notices::url(self.notices_since), Some(&key), None, TIMEOUT) {
            Ok(r) if r.status == 200 => {
                if let Some(a) = isla_notices::parse(&r.body) {
                    self.notices_since = Some(a.now);
                    self.send(OyenzaEvent::NextPost(a.next));
                    if !a.items.is_empty() {
                        self.send(OyenzaEvent::Notices(a.items));
                    }
                }
            }
            Ok(r) if r.status == 401 => self.signed_out_by_server(),
            // An Atrio from before the island's notices (404), or a passing
            // failure: the next ask covers the gap (`since` stays).
            _ => {}
        }
    }

    /// A notice was opened from the island: Atrio marks it read everywhere.
    fn notice_read(&mut self, ids: &[String]) {
        if ids.is_empty() {
            return;
        }
        let Some(key) = self.link.as_ref().map(|l| l.key.clone()) else { return };
        match self.call(Method::Post, &isla_notices::read_url(), Some(&key), Some(&isla_notices::read_body(ids)), TIMEOUT) {
            Ok(r) if r.status == 401 => self.signed_out_by_server(),
            _ => {}
        }
    }

    /// A notice's button: tick, snooze or retry in Atrio; read once it worked.
    fn notice_act(&mut self, act: isla_notices::Act, ids: Vec<String>) {
        let Some(key) = self.link.as_ref().map(|l| l.key.clone()) else {
            self.send(OyenzaEvent::NoticeActFailed(act.failed().into()));
            return;
        };
        let (put, url, body) = act.request();
        let method = if put { Method::Put } else { Method::Post };
        match self.call(method, &url, Some(&key), Some(&body), TIMEOUT) {
            Ok(r) if (200..300).contains(&r.status) => self.notice_read(&ids),
            Ok(r) if r.status == 401 => self.signed_out_by_server(),
            Ok(r) => {
                crate::pwarn!("atrio: notice action refused (HTTP {})", r.status);
                let words = isla_notices::error_words(&r.body).filter(|_| r.status == 409);
                self.send(OyenzaEvent::NoticeActFailed(words.unwrap_or_else(|| act.failed().into())));
            }
            Err(e) => {
                crate::pwarn!("atrio: notice action not sent ({e})");
                self.send(OyenzaEvent::NoticeActFailed(act.failed().into()));
            }
        }
    }

    /// An answer typed on the Reply page.
    fn comment_reply(&mut self, comment: String, text: String, ids: Vec<String>) {
        let Some(key) = self.link.as_ref().map(|l| l.key.clone()) else {
            self.send(OyenzaEvent::ReplyFailed("Sin conexión con Atrio".into()));
            return;
        };
        // The network posts it: a slow one gets the longer budget.
        match self.call(Method::Post, &isla_notices::reply_url(&comment), Some(&key), Some(&isla_notices::reply_body(&text)), NOTE_TIMEOUT) {
            Ok(r) if (200..300).contains(&r.status) => {
                self.send(OyenzaEvent::ReplySent);
                self.notice_read(&ids);
            }
            Ok(r) if r.status == 401 => {
                self.send(OyenzaEvent::ReplyFailed("Sin conexión con Atrio".into()));
                self.signed_out_by_server();
            }
            Ok(r) => {
                crate::pwarn!("atrio: reply refused (HTTP {})", r.status);
                // Atrio's own words for a refusal (already answered, too long); a network's error stays plain.
                let words = isla_notices::error_words(&r.body).filter(|_| r.status == 400 || r.status == 409);
                self.send(OyenzaEvent::ReplyFailed(words.unwrap_or_else(|| "La red no aceptó la respuesta, prueba desde Atrio".into())));
            }
            Err(e) => {
                crate::pwarn!("atrio: reply not sent ({e})");
                self.send(OyenzaEvent::ReplyFailed("Sin conexión con Atrio".into()));
            }
        }
    }

    // ------------------------------------------------------------ Encender la PC

    /// Atrio's "Encender la PC": the PC is on. Retried while the network comes
    /// up after boot; any answer from Atrio ends it.
    fn say_pc_on(&mut self) {
        let Some(key) = self.link.as_ref().map(|l| l.key.clone()) else { return };
        self.boot_tries = self.boot_tries.saturating_sub(1);
        match self.call(Method::Post, &poni_core::isla_phonebox::pc_on_url(), Some(&key), Some("{}"), TIMEOUT) {
            Ok(r) if r.status < 500 => {
                self.boot_pending = false;
                crate::pinfo!("atrio: told the PC is on (HTTP {})", r.status);
            }
            other => {
                if let Err(e) = &other {
                    crate::pwarn!("atrio: PC on not told yet ({e})");
                }
                self.boot_pending = self.boot_tries > 0;
                self.next_boot = Instant::now() + Duration::from_secs(poni_core::isla_phonebox::BOOT_RETRY_S);
            }
        }
    }

    // ------------------------------------------------------------ Atrio's tasks

    /// Atrio's tasks for the Tasks page (it is open).
    fn get_tasks(&mut self) {
        let Some(key) = self.link.as_ref().map(|l| l.key.clone()) else { return };
        let now = Instant::now();
        self.tasks_asked = Some(now);
        self.next_tasks = now + Duration::from_secs(isla_tasks::POLL_S);
        match self.call(Method::Get, &isla_tasks::list_url(), Some(&key), None, TIMEOUT) {
            Ok(r) if r.status == 200 => match isla_tasks::parse_list(&r.body) {
                Some(tasks) => self.send(OyenzaEvent::Tasks(tasks)),
                None => self.send(OyenzaEvent::TasksFailed),
            },
            Ok(r) if r.status == 401 => self.signed_out_by_server(),
            // An Atrio without tasks for this key: asked again much later.
            Ok(r) if r.status == 403 || r.status == 404 => {
                self.next_tasks = Instant::now() + Duration::from_secs(isla_tasks::UNAVAILABLE_S);
                self.send(OyenzaEvent::TasksUnavailable);
            }
            Ok(r) => {
                crate::pwarn!("atrio: tasks not read (HTTP {})", r.status);
                self.send(OyenzaEvent::TasksFailed);
            }
            Err(e) => {
                crate::pwarn!("atrio: tasks not read ({e})");
                self.send(OyenzaEvent::TasksFailed);
            }
        }
    }

    fn task_done(&mut self, id: String, done: bool) {
        let (Some(key), Some(url)) = (self.link.as_ref().map(|l| l.key.clone()), isla_tasks::task_url(&id)) else {
            self.send(OyenzaEvent::TaskSaveFailed(id));
            return;
        };
        match self.call(Method::Put, &url, Some(&key), Some(&isla_tasks::done_body(done)), TIMEOUT) {
            Ok(r) if r.status == 200 => self.send(OyenzaEvent::TaskSaved(id)),
            Ok(r) if r.status == 401 => self.signed_out_by_server(),
            Ok(r) => {
                crate::pwarn!("atrio: task tick not saved (HTTP {})", r.status);
                self.send(OyenzaEvent::TaskSaveFailed(id));
            }
            Err(e) => {
                crate::pwarn!("atrio: task tick not sent ({e})");
                self.send(OyenzaEvent::TaskSaveFailed(id));
            }
        }
    }

    fn task_add(&mut self, local: u64, title: String) {
        let Some(key) = self.link.as_ref().map(|l| l.key.clone()) else {
            self.send(OyenzaEvent::TaskAddFailed(local));
            return;
        };
        let body = isla_tasks::add_body(&title, &local_day_now());
        match self.call(Method::Post, &isla_tasks::list_url(), Some(&key), Some(&body), TIMEOUT) {
            Ok(r) if r.status == 201 || r.status == 200 => match isla_tasks::parse_task(&r.body) {
                Some(task) => self.send(OyenzaEvent::TaskAdded { local, task }),
                None => {
                    // Saved, but the answer doesn't read: the next ask shows it.
                    self.send(OyenzaEvent::TaskAddFailed(local));
                    self.next_tasks = Instant::now();
                }
            },
            Ok(r) if r.status == 401 => {
                self.send(OyenzaEvent::TaskAddFailed(local));
                self.signed_out_by_server();
            }
            Ok(r) => {
                crate::pwarn!("atrio: task not added (HTTP {})", r.status);
                self.send(OyenzaEvent::TaskAddFailed(local));
            }
            Err(e) => {
                crate::pwarn!("atrio: task not sent ({e})");
                self.send(OyenzaEvent::TaskAddFailed(local));
            }
        }
    }

    fn atrio_note(&mut self, text: String) {
        let Some(key) = self.link.as_ref().map(|l| l.key.clone()) else {
            self.send(OyenzaEvent::AtrioNoteFailed(text));
            return;
        };
        match self.call(Method::Post, &isla_tasks::notes_url(), Some(&key), Some(&isla_tasks::note_body(&text)), TIMEOUT) {
            Ok(r) if r.status == 201 || r.status == 200 => self.send(OyenzaEvent::AtrioNoteSaved(isla_tasks::parse_note_id(&r.body))),
            Ok(r) if r.status == 401 => {
                self.send(OyenzaEvent::AtrioNoteFailed(text));
                self.signed_out_by_server();
            }
            Ok(r) => {
                crate::pwarn!("atrio: quick note not saved (HTTP {})", r.status);
                self.send(OyenzaEvent::AtrioNoteFailed(text));
            }
            Err(e) => {
                crate::pwarn!("atrio: quick note not sent ({e})");
                self.send(OyenzaEvent::AtrioNoteFailed(text));
            }
        }
    }

    // ------------------------------------------------------------ writing

    fn note(&mut self, text: String) {
        let Some(key) = self.link.as_ref().filter(|_| oyenza::EXTRAS).map(|l| l.key.clone()) else {
            self.send(OyenzaEvent::NoteFailed { text, code: "offline".into() });
            return;
        };
        let body = oyenza::note_body(&text, &tz_now());
        match self.call(Method::Post, &oyenza::note_url(), Some(&key), Some(&body), NOTE_TIMEOUT) {
            Ok(r) if r.status == 200 => match oyenza::parse_saved(&r.body) {
                Some(saved) => {
                    crate::pinfo!("oyenza: {} spend(s) saved", saved.len());
                    self.send(OyenzaEvent::NoteSaved(saved));
                    // The page's list shows it at once.
                    self.next_activity = Instant::now();
                }
                None => self.send(OyenzaEvent::NoteFailed { text, code: "other".into() }),
            },
            Ok(r) if r.status == 401 => {
                self.send(OyenzaEvent::NoteFailed { text, code: "offline".into() });
                self.signed_out_by_server();
            }
            Ok(r) => {
                let code = oyenza::error_code(&r.body).unwrap_or_else(|| "other".into());
                crate::pwarn!("oyenza: note not saved ({code})");
                self.send(OyenzaEvent::NoteFailed { text, code });
            }
            Err(e) => {
                crate::pwarn!("oyenza: note not sent ({e})");
                self.send(OyenzaEvent::NoteFailed { text, code: "offline".into() });
            }
        }
    }

    fn undo(&mut self, id: String) {
        let Some(key) = self.link.as_ref().filter(|_| oyenza::EXTRAS).map(|l| l.key.clone()) else { return };
        match self.call(Method::Delete, &oyenza::undo_url(&id), Some(&key), None, TIMEOUT) {
            Ok(r) if r.status == 200 => {
                self.send(OyenzaEvent::Undone);
                self.next_activity = Instant::now();
            }
            Ok(r) if r.status == 401 => self.signed_out_by_server(),
            Ok(r) => self.send(OyenzaEvent::UndoFailed(oyenza::error_code(&r.body).unwrap_or_else(|| "other".into()))),
            Err(_) => self.send(OyenzaEvent::UndoFailed("offline".into())),
        }
    }
}

/// The local zone as the server reads days in it ("+07:00").
fn tz_now() -> String {
    oyenza::tz_param(oyenza::offset_minutes(&crate::clock::local_now(), crate::clock::unix_now()))
}

/// The PC's date (YYYY-MM-DD), to notice midnight between two looks.
fn local_day_now() -> String {
    let l = crate::clock::local_now();
    format!("{:04}-{:02}-{:02}", l.year, l.month, l.day)
}
