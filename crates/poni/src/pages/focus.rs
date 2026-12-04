//! Focus page: a Pomodoro timer.
//!
//! Left: a large progress ring in the phase colour with the countdown inside
//! (and the wall-clock end time while running). Right: a neutral segmented
//! control to pick the phase while idle (a plain status line while a session
//! runs), Start/Pause/Resume as the page's one primary action plus Reset and
//! Skip, and today's completed sessions with the long-break cycle as dots.
//!
//! Dynamic Atrio: signed in to Atrio, a last line names the Diseños project
//! the focus blocks go to; a click on it lists Diseños' projects in place of
//! the timer. Every finished focus block is sent to Atrio (`isla_focus`), which
//! adds it to that project's hours and to Diseños' Pomodoro history.
//!
//! The countdown repaints once per second through the app's wake timer; the
//! only continuous animations here are a short ring "rewind" when the phase is
//! reset, skipped or switched, and the segmented control's selection gliding.

use crate::gfx::{ts, TextStyle, Weight};
use crate::icons::Icon;
use crate::commands::{Command, OyenzaCmd};
use crate::state::{AgendaState, AppState, InlineAction, NoticeAction, OyenzaLink};
use crate::ui::{wid, wid_n, PillStyle, Ui, PILL_GAP, PILL_REGULAR, PILL_SMALL};
use poni_core::datetime::{fmt_clock, fmt_countdown, LocalDateTime};
use poni_core::geom::{lerp, palette, Color, Point, Rect};
use poni_core::isla_focus::{self, Block, Chosen, Live, LiveStatus, Mode, Remote};
use poni_core::pomodoro::{Phase, PhaseEnded, RunState};
use std::cell::Cell;

const HEIGHT: f32 = 144.0;
const RING_R: f32 = 54.0;
const RING_W: f32 = 7.0;
/// The neutral track under every progress ring.
const RING_TRACK: Color = Color::white(0.14);
/// Gap between the ring and the controls column.
const COLUMN_GAP: f32 = 30.0;
/// Phase picker / status line, then the buttons, then the stats line.
const CHIP_H: f32 = PILL_SMALL;
const BUTTON_H: f32 = PILL_REGULAR;
const STATS_H: f32 = 16.0;
/// Vertical gap between the rows of the controls column.
const ROW_GAP: f32 = 14.0;
/// The primary capsule never gets narrower than this (it doesn't resize between Start/Pause/Resume).
const TOGGLE_MIN_W: f32 = 112.0;
/// Segmented control: selection inset inside the track, label padding, name→minutes gap.
const SEG_INSET: f32 = 2.0;
const SEG_PAD: f32 = 12.0;
const SEG_NUM_GAP: f32 = 5.0;
/// Duration of the selection glide in the segmented control.
const SEG_GLIDE_S: f64 = 0.22;
/// Duration of the ring's rewind / colour change after a reset, skip or phase switch.
const RING_TWEEN_S: f64 = 0.45;
/// When the page hasn't been drawn for this long, show the current state without tweening.
const STALE_S: f64 = 1.0;
/// The Diseños project line under the stats, and the gap above it.
const PROJECT_H: f32 = 18.0;
const PROJECT_GAP: f32 = 8.0;
/// The project list: header height, row height, how far a wheel notch scrolls.
const PICK_HEAD_H: f32 = 28.0;
const PICK_ROW_H: f32 = 26.0;
const PICK_WHEEL: f32 = 52.0;
/// Keep this many days of focus statistics.
const KEEP_STATS_DAYS: i64 = 366;

pub fn phase_color(p: Phase) -> Color {
    match p {
        Phase::Focus => palette::ORANGE,
        Phase::ShortBreak | Phase::LongBreak => palette::GREEN,
    }
}

/// What the ring showed last frame, so a backwards jump (reset, skip, a
/// finished phase) or a colour change can be tweened instead of snapping.
#[derive(Clone, Copy)]
struct RingTween {
    last_draw: f64,
    last_target: f32,
    last_color: Color,
    shown: f32,
    shown_color: Color,
    from: f32,
    from_color: Color,
    start: f64,
}

impl RingTween {
    const fn new() -> Self {
        Self {
            last_draw: f64::NEG_INFINITY,
            last_target: 0.0,
            last_color: palette::ORANGE,
            shown: 0.0,
            shown_color: palette::ORANGE,
            from: 0.0,
            from_color: palette::ORANGE,
            start: f64::NEG_INFINITY,
        }
    }
}

/// The segmented control's selection (x, width), gliding between segments.
#[derive(Clone, Copy)]
struct SegTween {
    last_draw: f64,
    target: (f32, f32),
    from: (f32, f32),
    shown: (f32, f32),
    start: f64,
}

impl SegTween {
    const fn new() -> Self {
        Self { last_draw: f64::NEG_INFINITY, target: (0.0, 0.0), from: (0.0, 0.0), shown: (0.0, 0.0), start: f64::NEG_INFINITY }
    }
}

thread_local! {
    static RING: Cell<RingTween> = const { Cell::new(RingTween::new()) };
    static SEG: Cell<SegTween> = const { Cell::new(SegTween::new()) };
    /// (end of the running phase, its wall-clock minute of the day) for "until HH:MM".
    static END_MINUTE: Cell<(f64, i64)> = const { Cell::new((f64::NAN, 0)) };
    /// The Diseños project list: open, how far it is scrolled, and when the
    /// page was last drawn (a page opened again starts on the timer).
    static PICK: Cell<(bool, f32, f64)> = const { Cell::new((false, 0.0, f64::NEG_INFINITY)) };
}

/// Signed in to Atrio, and Diseños didn't say no: the project line shows and
/// finished blocks are sent.
fn disenos_on(st: &AppState) -> bool {
    !crate::state::upstream_features()
        && matches!(st.oyenza.link, OyenzaLink::Connected { .. })
        && st.oyenza.focus_state != AgendaState::Unavailable
}

/// Ask Atrio for Diseños' projects unless it was asked within `LIST_GAP_S`
/// (or `force`: the list was opened after a failure). Only when the page opens
/// or the list does, never while it just stays on screen.
fn ask_projects(st: &mut AppState, force: bool) {
    let fresh = st.oyenza.focus_asked.is_some_and(|t| st.now - t < isla_focus::LIST_GAP_S);
    if fresh && !force {
        return;
    }
    st.oyenza.focus_asked = Some(st.now);
    if st.oyenza.focus.is_none() {
        st.oyenza.focus_state = AgendaState::Waiting;
    }
    st.cmd(Command::Oyenza(OyenzaCmd::FocusProjects));
}

fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

/// Progress and colour to draw this frame, plus whether a tween is running.
fn ring_state(now: f64, target: f32, color: Color) -> (f32, Color, bool) {
    let mut a = RING.with(Cell::get);
    if now - a.last_draw > STALE_S {
        a.start = f64::NEG_INFINITY;
    } else if target + 0.01 < a.last_target || color != a.last_color {
        a.from = a.shown;
        a.from_color = a.shown_color;
        a.start = now;
    }
    let t = ((now - a.start) / RING_TWEEN_S).clamp(0.0, 1.0) as f32;
    let (p, c, moving) = if t < 1.0 {
        let e = ease_out_cubic(t);
        (lerp(a.from, target, e), Color::lerp(a.from_color, color, e), true)
    } else {
        (target, color, false)
    };
    a.last_draw = now;
    a.last_target = target;
    a.last_color = color;
    a.shown = p;
    a.shown_color = c;
    RING.with(|r| r.set(a));
    (p, c, moving)
}

/// Selection (x, width) to draw this frame, plus whether it is still gliding.
fn seg_state(now: f64, target: (f32, f32)) -> ((f32, f32), bool) {
    let mut s = SEG.with(Cell::get);
    if now - s.last_draw > STALE_S {
        s.start = f64::NEG_INFINITY;
    } else if target != s.target {
        s.from = s.shown;
        s.start = now;
    }
    let t = ((now - s.start) / SEG_GLIDE_S).clamp(0.0, 1.0) as f32;
    let (shown, moving) = if t < 1.0 {
        let e = ease_out_cubic(t);
        ((lerp(s.from.0, target.0, e), lerp(s.from.1, target.1, e)), true)
    } else {
        (target, false)
    };
    s.last_draw = now;
    s.target = target;
    s.shown = shown;
    SEG.with(|c| c.set(s));
    (shown, moving)
}

pub fn height(_st: &AppState) -> f32 {
    HEIGHT
}

pub fn draw(ui: &mut Ui, st: &mut AppState, area: Rect) {
    draw_page(ui, st, area);
    // A click here (start, pause, skip, a project) reaches Diseños now, not at the next tick.
    sync_live(st);
}

fn draw_page(ui: &mut Ui, st: &mut AppState, area: Rect) {
    let now = st.now;
    let linked = !crate::state::upstream_features() && matches!(st.oyenza.link, OyenzaLink::Connected { .. });
    let (mut picking, scroll, last) = PICK.with(Cell::get);
    let opened = now - last > STALE_S;
    if opened {
        picking = false;
        if linked {
            ask_projects(st, false);
        }
    }
    PICK.with(|c| c.set((picking && linked, if picking { scroll } else { 0.0 }, now)));
    if picking && linked {
        draw_picker(ui, st, area);
        return;
    }
    if let Some((r, left)) = shown_remote(st) {
        draw_remote(ui, st, area, &r, left);
        return;
    }

    let phase = st.pomodoro.phase;
    let color = phase_color(phase);
    let running = st.pomodoro.is_running();
    let active = st.pomodoro.is_active();
    let paused = active && !running;

    // ---- Ring with the countdown (its outer edge sits on the page's left edge).
    let rc = Point::new(area.x + RING_R + RING_W / 2.0, area.y + HEIGHT / 2.0);
    let (progress, ring_color, tweening) = ring_state(now, st.pomodoro.progress(now), color);
    if tweening {
        ui.request_anim();
    }
    let arc_color = if paused { ring_color.mul_alpha(0.55) } else { ring_color };
    ui.c.ring(rc, RING_R, RING_W, progress, RING_TRACK, arc_color);

    let remaining = st.pomodoro.remaining(now);
    let countdown = fmt_countdown(remaining);
    // Over 99 minutes the countdown gets a third digit; step down so it fits
    // the ring. Both sizes keep the digits' baseline about 2 DIP below the centre.
    let (size, digits_cy) = if countdown.len() > 5 { (24.0, rc.y - 8.0) } else { (ts::DISPLAY, rc.y - 10.0) };
    let digits = TextStyle::new(size).weight(Weight::Semibold).tabular().center().color(if paused { palette::TEXT_DIM } else { palette::TEXT });
    ui.c.text(&countdown, Rect::new(rc.x - 50.0, digits_cy - 20.0, 100.0, 40.0), &digits);
    let (label, label_color) = if paused {
        ("En pausa".to_string(), ring_color)
    } else if running {
        (format!("hasta {}", end_clock(st, remaining)), palette::TEXT_DIM)
    } else {
        (phase.label().to_string(), palette::TEXT_DIM)
    };
    ui.c.text(&label, Rect::new(rc.x - 48.0, rc.y + 6.0, 96.0, 16.0), &TextStyle::footnote().color(label_color).center());

    // ---- Controls column, centred on the ring.
    let x0 = rc.x + RING_R + RING_W / 2.0 + COLUMN_GAP;
    let col_w = (area.right() - x0).max(0.0);
    let project_line = disenos_on(st);
    let col_h = CHIP_H + ROW_GAP + BUTTON_H + ROW_GAP + STATS_H + if project_line { PROJECT_GAP + PROJECT_H } else { 0.0 };
    let chips_y = (rc.y - col_h / 2.0).round();
    let buttons_y = chips_y + CHIP_H + ROW_GAP;
    let stats_y = buttons_y + BUTTON_H + ROW_GAP;

    if active {
        // Switching is only possible while idle, so a running session shows
        // what it is instead of a row of dead chips.
        let minutes = (st.pomodoro.phase_duration(phase) / 60.0).round() as u32;
        let status = format!("{} · {minutes} min", phase.label());
        let style = TextStyle::body().weight(Weight::Semibold).color(palette::TEXT_DIM);
        ui.c.text(&status, Rect::new(x0, chips_y, col_w, CHIP_H), &style);
    } else {
        draw_segments(ui, st, x0, chips_y);
    }

    let (toggle_label, toggle_icon) = if running {
        ("Pausar", Icon::Pause)
    } else if paused {
        ("Seguir", Icon::Play)
    } else {
        ("Iniciar", Icon::Play)
    };
    // The primary keeps one width for all three labels; squeeze everything on narrow islands.
    let mut toggle_w = ["Iniciar", "Pausar", "Seguir"].iter().map(|l| ui.pill_width(l, true, false)).fold(TOGGLE_MIN_W, f32::max);
    let mut reset_w = ui.pill_width("Reiniciar", true, false);
    let mut skip_w = ui.pill_width("Saltar", true, false);
    let need = toggle_w + reset_w + skip_w + 2.0 * PILL_GAP;
    if need > col_w && need > 0.0 {
        let k = ((col_w - 2.0 * PILL_GAP) / (need - 2.0 * PILL_GAP)).clamp(0.6, 1.0);
        toggle_w = (toggle_w * k).floor();
        reset_w = (reset_w * k).floor();
        skip_w = (skip_w * k).floor();
    }
    let toggle_r = Rect::new(x0, buttons_y, toggle_w, BUTTON_H);
    if ui.pill(wid("focus.toggle"), toggle_r, toggle_label, Some(toggle_icon), PillStyle::Primary(color)).clicked {
        st.pomodoro.toggle(now);
    }
    let reset_r = Rect::new(toggle_r.right() + PILL_GAP, buttons_y, reset_w, BUTTON_H);
    if active {
        if ui.pill(wid("focus.reset"), reset_r, "Reiniciar", Some(Icon::Reset), PillStyle::Neutral).clicked {
            st.pomodoro.reset();
        }
    } else {
        disabled_pill(ui, reset_r, "Reiniciar", Icon::Reset);
    }
    let skip_r = Rect::new(reset_r.right() + PILL_GAP, buttons_y, skip_w, BUTTON_H);
    if ui.pill(wid("focus.skip"), skip_r, "Saltar", Some(Icon::Next), PillStyle::Neutral).clicked {
        // A skipped phase is not a completed session, so no stats or notice.
        let _ = st.pomodoro.skip(now);
    }

    draw_stats(ui, st, Rect::new(x0, stats_y, col_w, STATS_H));
    if project_line {
        draw_project_line(ui, st, Rect::new(x0, stats_y + STATS_H + PROJECT_GAP, col_w, PROJECT_H));
    }
}

/// "Proyecto: <name>" (or "Elegir proyecto de Diseños"); a click opens the list.
fn draw_project_line(ui: &mut Ui, st: &mut AppState, r: Rect) {
    let (text, chosen) = match &st.store.focus_project {
        Some(p) => (format!("Proyecto: {}", p.name), true),
        None => ("Elegir proyecto de Diseños".to_string(), false),
    };
    let style = TextStyle::footnote().weight(Weight::Semibold);
    let isz = 13.0;
    let tw = ui.c.measure(&text, &style, (r.w - isz - 6.0).max(1.0)).0;
    let hit = Rect::new(r.x - 4.0, r.y - 2.0, (isz + 6.0 + tw + 8.0).min(r.w + 4.0), r.h + 4.0);
    let resp = ui.button(wid("focus.project"), hit);
    if resp.hovered || resp.pressed {
        ui.c.fill_rrect(hit, hit.h / 2.0, Color::white(if resp.pressed { 0.10 } else { 0.06 }));
    }
    let c = if resp.hovered || chosen { palette::TEXT } else { palette::TEXT_DIM };
    ui.c.icon(Icon::Folder, Rect::new(r.x, r.center().y - isz / 2.0, isz, isz), if chosen { palette::ORANGE } else { palette::TEXT_DIM });
    ui.c.text(&text, Rect::new(r.x + isz + 6.0, r.y, (r.w - isz - 6.0).max(0.0), r.h), &style.color(c));
    if resp.clicked {
        let failed = st.oyenza.focus_state == AgendaState::Failed;
        ask_projects(st, failed);
        PICK.with(|p| p.set((true, 0.0, st.now)));
    }
}

/// Diseños' projects in place of the timer: "Sin proyecto" first, the chosen
/// one ticked; a click picks and goes back to the timer.
fn draw_picker(ui: &mut Ui, st: &mut AppState, area: Rect) {
    let head = Rect::new(area.x, area.y, area.w, PICK_HEAD_H);
    let done_w = ui.pill_width("Listo", false, true);
    let done_r = Rect::new(head.right() - done_w, head.y + (PICK_HEAD_H - PILL_SMALL) / 2.0, done_w, PILL_SMALL);
    let title = TextStyle::body().weight(Weight::Semibold).color(palette::TEXT);
    ui.c.text("Proyecto de Diseños", Rect::new(head.x, head.y, (done_r.x - head.x - 8.0).max(0.0), head.h), &title);
    let mut close = ui.pill(wid("focus.pick.done"), done_r, "Listo", None, PillStyle::Neutral).clicked;

    let list = Rect::new(area.x, head.bottom() + 4.0, area.w, (area.bottom() - head.bottom() - 4.0).max(0.0));
    let projects: Vec<isla_focus::Project> = st.oyenza.focus.as_ref().map(|f| f.projects.clone()).unwrap_or_default();
    let dim = TextStyle::footnote().color(palette::TEXT_DIM);
    if projects.is_empty() {
        let line = match st.oyenza.focus_state {
            AgendaState::Waiting => "Leyendo los proyectos de Diseños",
            AgendaState::Failed => "No se pudieron leer los proyectos. Revisa la conexión",
            _ => "Diseños no tiene proyectos activos",
        };
        ui.c.text(line, Rect::new(list.x, list.y, list.w, PICK_ROW_H), &dim);
    }

    // "Sin proyecto", then each project; a chosen one Diseños no longer lists stays as a row.
    let chosen = st.store.focus_project.clone();
    let mut rows: Vec<(Option<Chosen>, String, Option<String>)> = Vec::with_capacity(projects.len() + 2);
    if !projects.is_empty() || chosen.is_some() {
        rows.push((None, "Sin proyecto".to_string(), Some("tiempo libre".to_string())));
    }
    if let Some(c) = &chosen {
        if !projects.iter().any(|p| p.id == c.id) {
            rows.push((Some(c.clone()), c.name.clone(), Some("ya no está en Diseños".to_string())));
        }
    }
    for p in &projects {
        rows.push((Some(Chosen { id: p.id.clone(), name: p.name.clone() }), p.name.clone(), p.client.clone()));
    }

    let top_y = if projects.is_empty() { list.y + PICK_ROW_H } else { list.y };
    let view = Rect::new(list.x, top_y, list.w, (list.bottom() - top_y).max(0.0));
    let total = rows.len() as f32 * PICK_ROW_H;
    let max = (total - view.h).max(0.0);
    let (open, mut scroll, last) = PICK.with(Cell::get);
    scroll = (scroll - ui.wheel_in(view) * PICK_WHEEL).clamp(0.0, max);
    PICK.with(|c| c.set((open, scroll, last)));

    let name_st = TextStyle::body();
    let isz = 14.0;
    let mut picked: Option<Option<Chosen>> = None;
    ui.c.clip(view);
    for (i, (value, name, note)) in rows.iter().enumerate() {
        let y = view.y + i as f32 * PICK_ROW_H - scroll;
        if y + PICK_ROW_H < view.y || y > view.bottom() {
            continue;
        }
        let r = Rect::new(view.x, y, view.w, PICK_ROW_H);
        let selected = match (value, &chosen) {
            (None, None) => true,
            (Some(v), Some(c)) => v.id == c.id,
            _ => false,
        };
        // Rows half outside the list don't take clicks (the list's edge cuts them).
        let resp = if y >= view.y - 1.0 && y + PICK_ROW_H <= view.bottom() + 1.0 { Some(ui.button(wid_n("focus.pick.row", i as u64), r)) } else { None };
        if let Some(resp) = &resp {
            if resp.hovered || resp.pressed {
                ui.c.fill_rrect(r, 8.0, Color::white(if resp.pressed { 0.10 } else { 0.06 }));
            }
            if resp.clicked {
                picked = Some(value.clone());
            }
        }
        let x = r.x + 8.0;
        if selected {
            ui.c.icon(Icon::Check, Rect::new(x, r.center().y - isz / 2.0, isz, isz), palette::ORANGE);
        }
        let tx = x + isz + 8.0;
        let room = (r.right() - tx - 8.0).max(0.0);
        let nw = ui.c.measure(name, &name_st, room).0.min(room);
        ui.c.text(name, Rect::new(tx, r.y, nw + 2.0, r.h), &name_st.color(if selected { palette::TEXT } else { palette::TEXT_DIM }));
        if let Some(note) = note {
            let nx = tx + nw + 10.0;
            if nx + 24.0 < r.right() {
                ui.c.text(note, Rect::new(nx, r.y, r.right() - nx - 8.0, r.h), &dim);
            }
        }
    }
    ui.c.unclip();

    if let Some(value) = picked {
        st.store.focus_project = value;
        st.save();
        close = true;
    }
    if close {
        PICK.with(|c| c.set((false, 0.0, st.now)));
        ui.request_anim();
    }
}

/// Wall-clock time when the running phase ends ("13:20" / "1:20 PM"). The
/// minute is worked out once per run (keyed on its monotonic end), so a
/// whole-second wall clock can't make it flicker near a minute boundary.
fn end_clock(st: &AppState, remaining: f64) -> String {
    let key = match st.pomodoro.run {
        RunState::Running { ends_at } => ends_at,
        _ => f64::NAN,
    };
    let (cached_key, cached_min) = END_MINUTE.with(Cell::get);
    let m = if cached_key == key {
        cached_min
    } else {
        let l = &st.local;
        let secs = l.hour as f64 * 3600.0 + l.minute as f64 * 60.0 + l.second as f64 + remaining.max(0.0);
        let m = ((secs / 60.0).floor() as i64).rem_euclid(24 * 60);
        END_MINUTE.with(|c| c.set((key, m)));
        m
    };
    let t = LocalDateTime { hour: (m / 60) as u8, minute: (m % 60) as u8, second: 0, ..st.local };
    fmt_clock(&t, st.settings.use_24h)
}

/// Focus / Short / Long as a neutral segmented control (idle only): one
/// track, the selected segment lifted in white, no phase colour (the
/// Start capsule is the page's only tinted control).
fn draw_segments(ui: &mut Ui, st: &mut AppState, x0: f32, y: f32) {
    let cfg = &st.settings.pomodoro;
    let segs = [
        (Phase::Focus, "Focus", cfg.focus_min),
        (Phase::ShortBreak, "Corto", cfg.short_break_min),
        (Phase::LongBreak, "Largo", cfg.long_break_min),
    ];
    let name_st = TextStyle::body().weight(Weight::Semibold);
    let num_st = TextStyle::footnote().tabular();
    // Share the baseline: ascent is ~81 % of the line height for Segoe UI,
    // so a centred line's baseline sits 0.31 line-heights below the centre.
    let name_lh = ui.c.measure("F", &name_st, 100.0).1;
    let num_lh = ui.c.measure("2", &num_st, 100.0).1;
    let num_dy = 0.31 * (name_lh - num_lh);

    let inner_h = CHIP_H - 2.0 * SEG_INSET;
    let mut x = x0 + SEG_INSET;
    let mut cells: Vec<(Rect, f32, String)> = Vec::with_capacity(segs.len());
    for (_, name, minutes) in segs.iter() {
        let num = minutes.to_string();
        let nw = ui.c.measure(name, &name_st, 200.0).0;
        let mw = ui.c.measure(&num, &num_st, 100.0).0;
        let w = (SEG_PAD + nw + SEG_NUM_GAP + mw + SEG_PAD).ceil();
        cells.push((Rect::new(x, y + SEG_INSET, w, inner_h), nw, num));
        x += w;
    }
    let track = Rect::new(x0, y, x + SEG_INSET - x0, CHIP_H);
    ui.c.fill_rrect(track, CHIP_H / 2.0, palette::SURFACE);

    let sel = segs.iter().position(|(ph, _, _)| *ph == st.pomodoro.phase).unwrap_or(0);
    let ((sx, sw), gliding) = seg_state(st.now, (cells[sel].0.x, cells[sel].0.w));
    if gliding {
        ui.request_anim();
    }
    ui.c.fill_rrect(Rect::new(sx, y + SEG_INSET, sw, inner_h), inner_h / 2.0, Color::white(0.16));

    let mut picked = None;
    for (i, ((ph, name, _), (r, nw, num))) in segs.iter().zip(cells.iter()).enumerate() {
        let (name_c, num_c) = if i == sel {
            (palette::TEXT, palette::TEXT_DIM)
        } else {
            let resp = ui.button(wid_n("focus.chip", i as u64), Rect::new(r.x, y, r.w, CHIP_H));
            if resp.clicked {
                picked = Some(*ph);
            }
            if resp.pressed || resp.hovered {
                ui.c.fill_rrect(*r, inner_h / 2.0, Color::white(if resp.pressed { 0.10 } else { 0.06 }));
                (palette::TEXT, palette::TEXT_DIM)
            } else {
                (palette::TEXT_DIM, palette::TEXT_DIM)
            }
        };
        let tx = r.x + SEG_PAD;
        ui.c.text(name, Rect::new(tx, y, nw + 2.0, CHIP_H), &name_st.color(name_c));
        let nx = tx + nw + SEG_NUM_GAP;
        ui.c.text(num, Rect::new(nx, y + num_dy, (r.right() - nx).max(0.0), CHIP_H), &num_st.color(num_c));
    }
    if let Some(ph) = picked {
        // set_phase also closes a finished cycle (like ending a long break does).
        st.pomodoro.set_phase(ph);
    }
}

/// Cycle dots and "N focus sessions today".
fn draw_stats(ui: &mut Ui, st: &AppState, r: Rect) {
    let cy = r.center().y;
    let mut x = r.x + 1.0;
    let every = st.pomodoro.cfg.long_every;
    if (1..=12).contains(&every) {
        let done = st.pomodoro.cycle_done.min(every);
        let in_progress = st.pomodoro.phase == Phase::Focus && st.pomodoro.is_active();
        for i in 0..every {
            let c = if i < done {
                palette::ORANGE
            } else if i == done && in_progress {
                palette::ORANGE.mul_alpha(0.45)
            } else {
                palette::TRACK
            };
            ui.c.fill_circle(Point::new(x + 3.5, cy), 3.5, c);
            x += 12.0;
        }
        x += 6.0;
    }
    let n = st.store.focus_sessions.get(&st.day_key()).copied().unwrap_or(0);
    let text = match n {
        0 => "Aún no hay sesiones de enfoque hoy".to_string(),
        1 => "1 sesión de enfoque hoy".to_string(),
        n => format!("{n} sesiones de enfoque hoy"),
    };
    ui.c.text(&text, Rect::new(x, r.y, (r.right() - x).max(0.0), r.h), &TextStyle::footnote().color(palette::TEXT_DIM));
}

/// A Regular capsule drawn inert (same layout as [`Ui::pill`], no hit registered).
fn disabled_pill(ui: &mut Ui, r: Rect, label: &str, icon: Icon) {
    ui.c.fill_rrect(r, r.h / 2.0, palette::SURFACE.mul_alpha(0.6));
    let st = TextStyle::body().weight(Weight::Semibold).color(palette::DISABLED);
    let tw = ui.c.measure(label, &st, r.w).0;
    let (isz, gap) = (14.0, 6.0);
    let x = r.x + (r.w - isz - gap - tw) / 2.0;
    ui.c.icon(icon, Rect::new(x, r.center().y - isz / 2.0, isz, isz), palette::DISABLED);
    ui.c.text(label, Rect::new(x + isz + gap, r.y, tw + 2.0, r.h), &st);
}

fn sessions_text(n: u32) -> String {
    if n == 1 {
        "1 sesión".to_string()
    } else {
        format!("{n} sesiones")
    }
}

/// Called by the app when a Pomodoro phase finishes on its own.
pub fn on_phase_ended(st: &mut AppState, e: PhaseEnded) {
    // Ran to its end: Diseños marks the session completed (`sync_live`).
    st.oyenza.live.completed = true;
    let key = st.day_key();
    if e.ended == Phase::Focus {
        let n = st.store.focus_sessions.entry(key.clone()).or_insert(0);
        *n = n.saturating_add(1);
        let cutoff = st.local.add_days(-KEEP_STATS_DAYS).day_key();
        st.store.focus_sessions.retain(|k, _| k.as_str() >= cutoff.as_str());
        st.save();
        // To Diseños: the block that just ended, under the chosen project (or as free time).
        if disenos_on(st) {
            let live = &st.oyenza.live;
            let secs = if live.id.is_some() && live.total_secs >= 60 { live.total_secs } else { st.pomodoro.cfg.focus_min.max(1).saturating_mul(60) };
            let salt = (st.now.fract() * 65536.0) as u32 ^ st.store.focus_sessions.values().sum::<u32>();
            let block = Block { session: live.id.clone(), ..Block::new(st.store.focus_project.clone(), st.unix * 1000, secs, salt) };
            st.cmd(Command::Oyenza(OyenzaCmd::FocusLog(block)));
        }
    }
    let today = st.store.focus_sessions.get(&key).copied().unwrap_or(0);
    let minutes = (st.pomodoro.phase_duration(e.next) / 60.0).round() as u32;
    let (icon, color, title, subtitle) = match e.next {
        Phase::Focus => (
            Icon::Timer,
            palette::ORANGE,
            "Se acabó el descanso".to_string(),
            if e.auto_started { format!("Empezó un enfoque de {minutes} min") } else { "Clic para empezar el siguiente enfoque".to_string() },
        ),
        Phase::ShortBreak | Phase::LongBreak => {
            let title = if e.next == Phase::LongBreak {
                format!("Ciclo completo: descanso largo de {minutes} min")
            } else {
                format!("Enfoque completo: descanso de {minutes} min")
            };
            let action = if e.auto_started { "empezó el descanso" } else { "clic para empezar tu descanso" };
            let logged = match (&st.store.focus_project, disenos_on(st)) {
                (Some(p), true) => format!(" · a {}", p.name),
                _ => String::new(),
            };
            (Icon::Coffee, palette::GREEN, title, format!("{} hoy{logged} · {action}", sessions_text(today)))
        }
    };
    // When the next phase didn't start by itself, clicking the notice (or its
    // Start pill, which doesn't expand the island) starts it.
    let action = if e.auto_started { NoticeAction::OpenPage(super::PageKind::Focus) } else { NoticeAction::StartFocus };
    st.notify(icon, color, title, subtitle, 6.0, Some(action));
    if !e.auto_started {
        st.set_notice_inline(InlineAction::StartFocus);
    }
    st.chime();
}

// ------------------------------------------------------------ Focus live (Diseños' shared session)

fn mode_of(p: Phase) -> Mode {
    match p {
        Phase::Focus => Mode::Work,
        Phase::ShortBreak => Mode::Short,
        Phase::LongBreak => Mode::Long,
    }
}

fn phase_of(m: Mode) -> Phase {
    match m {
        Mode::Work => Phase::Focus,
        Mode::Short => Phase::ShortBreak,
        Mode::Long => Phase::LongBreak,
    }
}

/// Whether the island takes part in Diseños' shared session (signed in to
/// Atrio, Diseños there): the app asks the worker to follow it only then.
pub fn live_on(st: &AppState) -> bool {
    disenos_on(st)
}

fn snapshot(st: &AppState) -> crate::state::LiveSnap {
    let p = &st.pomodoro;
    let (kind, at) = match p.run {
        RunState::Idle => (0, 0.0),
        RunState::Running { ends_at } => (1, ends_at),
        RunState::Paused { remaining } => (2, remaining),
    };
    crate::state::LiveSnap {
        phase: p.phase,
        kind,
        at,
        left: p.remaining(st.now).round().max(0.0) as u32,
        project: st.store.focus_project.as_ref().map(|c| c.id.clone()),
    }
}

/// Called every tick: when the timer changed (started, paused, resumed, a
/// phase ended or was skipped, reset, another project), Diseños hears it. A
/// cheap comparison when nothing changed.
pub fn sync_live(st: &mut AppState) {
    let snap = snapshot(st);
    if st.oyenza.live.last.as_ref().is_some_and(|l| l.same(&snap)) {
        return;
    }
    let before = st.oyenza.live.last.replace(snap.clone());
    if !disenos_on(st) {
        st.oyenza.live.id = None;
        return;
    }
    let project = st.store.focus_project.clone();
    let mut out = Vec::with_capacity(2);
    let live = &mut st.oyenza.live;
    // The session ends: the timer went idle, or moved to another phase.
    if let Some(id) = live.id.clone() {
        if snap.kind == 0 || before.as_ref().is_some_and(|b| b.phase != snap.phase) {
            let completed = std::mem::take(&mut live.completed);
            out.push(Live {
                id,
                status: if completed { LiveStatus::Completed } else { LiveStatus::Cancelled },
                mode: live.mode.unwrap_or(Mode::Work),
                total_secs: live.total_secs.max(60),
                remaining_secs: if completed { 0 } else { before.as_ref().map_or(0, |b| b.left) },
                running: false,
                project: project.clone(),
            });
            live.id = None;
        }
    }
    live.completed = false;
    if snap.kind != 0 {
        if live.id.is_none() {
            let salt = (st.now.fract() * 65536.0) as u32 ^ snap.left;
            live.id = Some(Live::new_id(st.unix * 1000, salt));
            live.mode = Some(mode_of(snap.phase));
            live.total_secs = st.pomodoro.phase_duration(snap.phase).round() as u32;
            live.started = st.now;
            live.remote = None;
        }
        out.push(Live {
            id: live.id.clone().unwrap_or_default(),
            status: LiveStatus::Active,
            mode: live.mode.unwrap_or(Mode::Work),
            total_secs: live.total_secs.max(60),
            remaining_secs: snap.left,
            running: snap.kind == 1,
            project,
        });
    }
    for l in out {
        st.cmd(Command::Oyenza(OyenzaCmd::FocusLive(l)));
    }
}

/// The session on any device, read while the Focus page is open.
pub fn on_remote(st: &mut AppState, remote: Option<Remote>) {
    if let (Some(r), Some(id)) = (&remote, st.oyenza.live.id.clone()) {
        // Ours, now run by another device; or a newer session started elsewhere
        // (not a list read before our first update reached Atrio).
        let taken = r.id == id && !r.mine;
        let newer = r.id != id && st.now - st.oyenza.live.started > 20.0;
        if taken || newer {
            on_taken_away(st, &id, Some(r.device.clone()));
        }
    }
    st.oyenza.live.remote = remote.map(|r| (r, st.now));
}

/// Another device runs the island's session now: the island's timer stops
/// (that device logs the block).
pub fn on_taken_away(st: &mut AppState, id: &str, device: Option<String>) {
    if st.oyenza.live.id.as_deref() != Some(id) {
        return;
    }
    st.oyenza.live.id = None;
    st.pomodoro.reset();
    st.oyenza.live.last = Some(snapshot(st));
    let subtitle = match device {
        Some(d) if !d.is_empty() => format!("Ahora corre en {d}"),
        _ => "Ahora corre en Diseños".to_string(),
    };
    st.notify(Icon::Timer, palette::TEXT_DIM, "El Focus siguió en otro dispositivo", subtitle, 5.0, Some(NoticeAction::OpenPage(super::PageKind::Focus)));
}

/// Taking over answered: the island runs that session from where it is.
pub fn on_take(st: &mut AppState, taken: Option<Remote>) {
    st.oyenza.live.taking = false;
    let Some(r) = taken else {
        st.notify(Icon::Timer, palette::TEXT_DIM, "No se pudo tomar la sesión", "Quizá ya terminó", 4.0, None);
        return;
    };
    let now = st.now;
    st.pomodoro.set_phase(phase_of(r.mode));
    let left = f64::from(r.remaining_secs.max(1));
    st.pomodoro.run = if r.running { RunState::Running { ends_at: now + left } } else { RunState::Paused { remaining: left } };
    if let Some(pid) = r.project_id.clone() {
        let name = r.name.clone().unwrap_or_else(|| "Proyecto".to_string());
        st.store.focus_project = Some(Chosen { id: pid, name });
        st.save();
    }
    let live = &mut st.oyenza.live;
    live.id = Some(r.id);
    live.mode = Some(r.mode);
    live.total_secs = r.total_secs;
    live.started = now;
    live.remote = None;
    live.completed = false;
    st.oyenza.live.last = Some(snapshot(st));
}

/// Another device's session to show (the island's own timer idle), with its
/// seconds left now. A reading older than three polls isn't shown.
fn shown_remote(st: &AppState) -> Option<(Remote, f64)> {
    if st.pomodoro.is_active() || !disenos_on(st) {
        return None;
    }
    let (r, at) = st.oyenza.live.remote.as_ref()?;
    if st.now - at > 3.0 * isla_focus::LIVE_POLL_S as f64 || st.oyenza.live.id.as_deref() == Some(r.id.as_str()) {
        return None;
    }
    let left = if r.running { f64::from(r.remaining_secs) - (st.now - at) } else { f64::from(r.remaining_secs) };
    (left > 0.0).then(|| (r.clone(), left))
}

/// A frame for each new second while another device's running session shows.
pub fn next_wake(st: &AppState) -> Option<f64> {
    let (r, left) = shown_remote(st)?;
    if !r.running {
        return None;
    }
    let frac = left - left.floor();
    Some(st.now + if frac < 1e-3 { 1.0 } else { frac })
}

/// Another device's session in place of the timer: its ring and time left,
/// where it runs, and "Tomar aquí".
fn draw_remote(ui: &mut Ui, st: &mut AppState, area: Rect, r: &Remote, left: f64) {
    let now = st.now;
    let phase = phase_of(r.mode);
    let color = phase_color(phase);
    let total = f64::from(r.total_secs.max(1));
    let rc = Point::new(area.x + RING_R + RING_W / 2.0, area.y + HEIGHT / 2.0);
    let (progress, ring_color, tweening) = ring_state(now, (1.0 - left / total).clamp(0.0, 1.0) as f32, color);
    if tweening {
        ui.request_anim();
    }
    let arc = if r.running { ring_color.mul_alpha(0.8) } else { ring_color.mul_alpha(0.5) };
    ui.c.ring(rc, RING_R, RING_W, progress, RING_TRACK, arc);
    let countdown = fmt_countdown(left);
    let (size, digits_cy) = if countdown.len() > 5 { (24.0, rc.y - 8.0) } else { (ts::DISPLAY, rc.y - 10.0) };
    let digits = TextStyle::new(size).weight(Weight::Semibold).tabular().center().color(palette::TEXT_DIM);
    ui.c.text(&countdown, Rect::new(rc.x - 50.0, digits_cy - 20.0, 100.0, 40.0), &digits);
    let label = if r.running { phase.label() } else { "En pausa" };
    ui.c.text(label, Rect::new(rc.x - 48.0, rc.y + 6.0, 96.0, 16.0), &TextStyle::footnote().color(palette::TEXT_DIM).center());

    let x0 = rc.x + RING_R + RING_W / 2.0 + COLUMN_GAP;
    let col_w = (area.right() - x0).max(0.0);
    let col_h = CHIP_H + ROW_GAP + BUTTON_H + ROW_GAP + STATS_H + PROJECT_GAP + PROJECT_H;
    let top = (rc.y - col_h / 2.0).round();
    let device = if r.device.is_empty() { "otro dispositivo" } else { r.device.as_str() };
    let line = format!("Corre en {device}");
    ui.c.text(&line, Rect::new(x0, top, col_w, CHIP_H), &TextStyle::body().weight(Weight::Semibold).color(palette::TEXT));
    let buttons_y = top + CHIP_H + ROW_GAP;
    let taking = st.oyenza.live.taking;
    let label = if taking { "Tomando" } else if r.mine { "Seguir aquí" } else { "Tomar aquí" };
    let w = ["Tomar aquí", "Seguir aquí", "Tomando"].iter().map(|l| ui.pill_width(l, true, false)).fold(TOGGLE_MIN_W, f32::max).min(col_w);
    let br = Rect::new(x0, buttons_y, w, BUTTON_H);
    if taking {
        disabled_pill(ui, br, label, Icon::Play);
    } else if ui.pill(wid("focus.take"), br, label, Some(Icon::Play), PillStyle::Primary(color)).clicked {
        st.oyenza.live.taking = true;
        st.cmd(Command::Oyenza(OyenzaCmd::FocusTake(r.id.clone())));
    }
    let what = match (&r.name, r.mode) {
        (Some(n), Mode::Work) => format!("Proyecto: {n}"),
        (None, Mode::Work) => "Sin proyecto".to_string(),
        _ => "Descanso".to_string(),
    };
    let info_y = buttons_y + BUTTON_H + ROW_GAP;
    ui.c.text(&what, Rect::new(x0, info_y, col_w, STATS_H), &TextStyle::footnote().color(palette::TEXT_DIM));
    ui.c.text("Lo ves aquí mientras Focus está abierto", Rect::new(x0, info_y + STATS_H + PROJECT_GAP, col_w, PROJECT_H), &TextStyle::footnote().color(palette::TEXT_DIM.mul_alpha(0.7)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::OyenzaLink;
    use poni_core::settings::Settings;
    use poni_core::store::Store;

    fn signed_in() -> AppState {
        let mut st = AppState::new(Settings::default(), Store::default());
        st.oyenza.link = OyenzaLink::Connected { account: "r\u{2022}\u{2022}\u{2022}@example.com".into() };
        st.unix = 1_800_000_000;
        st
    }

    /// The session updates sent since the last look.
    fn sent(st: &mut AppState) -> Vec<Live> {
        st.cmds
            .drain(..)
            .filter_map(|c| match c {
                Command::Oyenza(OyenzaCmd::FocusLive(l)) => Some(l),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn diseños_hears_start_pause_resume_and_the_end() {
        let mut st = signed_in();
        sync_live(&mut st);
        assert!(sent(&mut st).is_empty(), "an idle timer says nothing");
        st.store.focus_project = Some(Chosen { id: "q1".into(), name: "Casa Lomas".into() });
        st.pomodoro.start(st.now);
        sync_live(&mut st);
        let start = sent(&mut st);
        assert_eq!(start.len(), 1);
        let id = start[0].id.clone();
        assert!(id.starts_with("isla_s_"));
        assert_eq!((start[0].status, start[0].mode, start[0].running, start[0].total_secs), (LiveStatus::Active, Mode::Work, true, 1500));
        assert_eq!(start[0].project.as_ref().map(|p| p.id.as_str()), Some("q1"));
        // A tick later with nothing new: nothing sent.
        st.now += 0.4;
        sync_live(&mut st);
        assert!(sent(&mut st).is_empty());

        st.now += 100.0;
        st.pomodoro.pause(st.now);
        sync_live(&mut st);
        let paused = sent(&mut st);
        assert_eq!((paused[0].id.as_str(), paused[0].running, paused[0].remaining_secs), (id.as_str(), false, 1400));
        st.pomodoro.start(st.now + 5.0);
        st.now += 5.0;
        sync_live(&mut st);
        assert!(sent(&mut st)[0].running);

        // It runs out: completed, and the break that starts by itself is a new session.
        st.now += 1400.0;
        let ended = st.pomodoro.tick(st.now).unwrap();
        on_phase_ended(&mut st, ended);
        let log = st.cmds.iter().find_map(|c| match c {
            Command::Oyenza(OyenzaCmd::FocusLog(b)) => Some(b.clone()),
            _ => None,
        });
        assert_eq!(log.and_then(|b| b.session), Some(id.clone()), "the block names its session");
        sync_live(&mut st);
        let end = sent(&mut st);
        assert_eq!(end.len(), 2);
        assert_eq!((end[0].id.as_str(), end[0].status, end[0].remaining_secs), (id.as_str(), LiveStatus::Completed, 0));
        assert_eq!((end[1].status, end[1].mode), (LiveStatus::Active, Mode::Short));
        assert_ne!(end[1].id, id);

        // Reset: the break is cancelled.
        st.pomodoro.reset();
        sync_live(&mut st);
        let reset = sent(&mut st);
        assert_eq!((reset.len(), reset[0].status), (1, LiveStatus::Cancelled));
    }

    #[test]
    fn another_device_takes_it_and_the_island_takes_one() {
        let mut st = signed_in();
        st.pomodoro.start(st.now);
        sync_live(&mut st);
        let id = sent(&mut st)[0].id.clone();
        let remote = |id: &str, mine: bool| Remote { id: id.into(), mine, device: "iPhone/iPad".into(), mode: Mode::Work, running: true, remaining_secs: 900, total_secs: 1500, project_id: Some("q1".into()), name: Some("Casa Lomas".into()) };
        // A reading of an older session right after starting doesn't stop it.
        on_remote(&mut st, Some(remote("phone-old", false)));
        assert!(st.pomodoro.is_active());
        // Taken over in Diseños: the island stops, and says nothing to Atrio.
        on_remote(&mut st, Some(remote(&id, false)));
        assert!(!st.pomodoro.is_active());
        assert!(st.oyenza.live.id.is_none());
        sync_live(&mut st);
        assert!(sent(&mut st).is_empty());
        assert!(shown_remote(&st).is_some(), "it shows where it runs now");

        // The island takes it back.
        on_take(&mut st, Some(Remote { mine: true, ..remote(&id, false) }));
        assert!(st.pomodoro.is_running());
        assert!((st.pomodoro.remaining(st.now) - 900.0).abs() < 1.0);
        assert_eq!(st.oyenza.live.id.as_deref(), Some(id.as_str()));
        assert_eq!(st.store.focus_project.as_ref().map(|p| p.id.as_str()), Some("q1"));
        sync_live(&mut st);
        assert!(sent(&mut st).is_empty(), "taking over is already Atrio's news");
        assert!(shown_remote(&st).is_none());
    }

    #[test]
    fn signed_out_nothing_is_sent() {
        let mut st = AppState::new(Settings::default(), Store::default());
        st.pomodoro.start(st.now);
        sync_live(&mut st);
        assert!(sent(&mut st).is_empty());
        assert!(st.oyenza.live.id.is_none());
    }
}
