//! Dynamic Atrio: the Render page, while "Monitor de 3ds Max" is on
//! (`services::max`). The job 3ds Max renders (or the last one): the newest
//! frame's picture, the scene, camera and size, how far it is, the frame
//! under way, the mean frame and what is left; then the time in 3ds Max
//! today and the way to Atrio's Renders page, where the whole history and
//! every frame live.
//!
//! Nothing here asks for anything: the page shows what the folder watcher
//! already read. While a job renders it redraws once a minute, for the
//! times.

use crate::commands::Command;
use crate::gfx::{TextStyle, Weight};
use crate::icons::Icon;
use crate::state::AppState;
use crate::ui::{wid, PillStyle, Ui, PILL_GAP, PILL_SMALL};
use poni_core::geom::{palette, Color, Point, Rect};
use poni_core::isla_max::{self, Health, MaxJob};

const HEIGHT: f32 = 172.0;
const EMPTY_H: f32 = 132.0;
/// One line per other job (up to two).
const OTHER_H: f32 = 22.0;
const THUMB_W: f32 = 208.0;
const THUMB_H: f32 = 117.0;
const THUMB_R: f32 = 12.0;
const BAR_H: f32 = 6.0;

fn others(st: &AppState) -> Vec<&MaxJob> {
    let shown = st.max.shown().map(|j| j.file.job.as_str());
    st.max.jobs.iter().filter(|j| Some(j.file.job.as_str()) != shown).take(2).collect()
}

pub fn height(st: &AppState) -> f32 {
    if st.max.shown().is_none() {
        return EMPTY_H;
    }
    let n = others(st).len() as f32;
    HEIGHT + if n > 0.0 { 6.0 + n * OTHER_H } else { 0.0 }
}

/// While a job renders, the next minute (its times move by minutes).
pub fn next_wake(st: &AppState) -> Option<f64> {
    st.max.live()?;
    Some(st.now + (60 - st.unix.rem_euclid(60)) as f64 + 0.05)
}

/// What a job is doing, in a word, and its colour.
pub fn status(j: &MaxJob, accent: Color) -> (&'static str, Color) {
    match (j.file.state.as_str(), j.health) {
        ("rendering", Health::Crashed) => ("3ds Max se cerró", palette::RED),
        ("rendering", _) if !j.alive => ("3ds Max se cerró", palette::RED),
        ("rendering", Health::Stalled) => ("Parece detenido", palette::RED),
        ("rendering", Health::Slow) => ("Frame lento", palette::ORANGE),
        ("rendering", _) => ("Renderizando", accent),
        ("done", _) => ("Terminado", palette::GREEN),
        _ => ("Cancelado", palette::TEXT_DIM),
    }
}

pub fn draw(ui: &mut Ui, st: &mut AppState, area: Rect) {
    let accent = st.accent;
    let today = isla_max::today_secs(&st.max.days, &st.max.today);
    let footer = Rect::new(area.x, area.bottom() - PILL_SMALL, area.w, PILL_SMALL);
    let Some(job) = st.max.shown().cloned() else {
        draw_empty(ui, st, area);
        draw_footer(ui, st, footer, today, None);
        return;
    };
    let f = &job.file;
    let now = st.unix;

    // The newest frame's picture, or the clapper where there is none yet.
    let thumb = Rect::new(area.x, area.y, THUMB_W, THUMB_H);
    match st.max.picture_of(&f.job) {
        Some(img) => {
            let img = img.clone();
            // Keep the frame's own shape inside the box.
            let (iw, ih) = (img.width as f32, img.height as f32);
            let fit = if iw > 0.0 && ih > 0.0 { (THUMB_W / iw).min(THUMB_H / ih) } else { 1.0 };
            let (w, h) = (iw * fit, ih * fit);
            ui.c.fill_rrect(thumb, THUMB_R, palette::SURFACE);
            ui.c.image(&img, Rect::from_center(thumb.center(), w, h), THUMB_R);
        }
        None => {
            ui.c.fill_rrect(thumb, THUMB_R, palette::SURFACE);
            ui.c.icon(Icon::Clapper, Rect::from_center(Point::new(thumb.center().x, thumb.center().y - 8.0), 26.0, 26.0), palette::TEXT_FAINT);
            let words = if f.rendering() { "La vista previa llega con el primer frame" } else { "Sin vista previa" };
            ui.c.text(words, Rect::new(thumb.x + 10.0, thumb.center().y + 10.0, thumb.w - 20.0, 18.0), &TextStyle::caption().color(palette::TEXT_FAINT).center());
        }
    }

    // The scene, then camera, renderer and size.
    let x = thumb.right() + 16.0;
    let w = (area.right() - x).max(0.0);
    let (word, color) = status(&job, accent);
    ui.c.fill_circle(Point::new(x + 4.0, area.y + 9.0), 4.0, color);
    ui.c.text(word, Rect::new(x + 14.0, area.y, w - 14.0, 18.0), &TextStyle::footnote().weight(Weight::Semibold).color(color));
    ui.c.text(&f.scene_name(), Rect::new(x, area.y + 20.0, w, 24.0), &TextStyle::headline());
    let what: Vec<String> = [f.camera.clone(), f.renderer.clone(), if f.w > 0 && f.h > 0 { format!("{} × {}", f.w, f.h) } else { String::new() }]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
    ui.c.text(&what.join(" · "), Rect::new(x, area.y + 44.0, w, 18.0), &TextStyle::footnote().color(palette::TEXT_DIM));

    // How far: frames done of all, and the bar.
    let seq = f.total > 1;
    let bar_y = area.y + 72.0;
    let line = if seq {
        format!("{} de {} frames · {}%", f.done, f.total, (f.progress() * 100.0).round() as i64)
    } else if f.rendering() {
        "Una imagen".to_string()
    } else {
        format!("Una imagen · {}", took(f, now))
    };
    ui.c.text(&line, Rect::new(x, bar_y, w, 18.0), &TextStyle::body().weight(Weight::Semibold).tabular());
    let bar = Rect::new(x, bar_y + 24.0, w, BAR_H);
    ui.c.fill_rrect(bar, BAR_H / 2.0, palette::TRACK);
    let p = if seq { f.progress() } else if f.state == "done" { 1.0 } else { 0.0 };
    if p > 0.0 {
        ui.c.fill_rrect(Rect::new(bar.x, bar.y, (bar.w * p).max(BAR_H), BAR_H), BAR_H / 2.0, color);
    }

    // The frame under way, the mean, what is left (or how long it took).
    let facts = facts(&job, now);
    ui.c.text(&facts, Rect::new(x, bar.bottom() + 8.0, w, 18.0), &TextStyle::footnote().color(palette::TEXT_DIM).tabular());

    // Other jobs, a line each.
    let mut y = area.y + 136.0;
    let list = others(st).into_iter().cloned().collect::<Vec<_>>();
    for o in &list {
        let (word, color) = status(o, accent);
        ui.c.fill_circle(Point::new(area.x + 4.0, y + OTHER_H / 2.0), 3.0, color);
        let when = o.file.ended.as_deref().and_then(isla_max::parse_iso).map(|t| format!("hace {}", isla_max::span(now - t))).unwrap_or_default();
        let text = [o.file.scene_name(), word.to_string(), when].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
        ui.c.text(&text, Rect::new(area.x + 14.0, y, area.w - 14.0, OTHER_H), &TextStyle::footnote().color(palette::TEXT_DIM));
        y += OTHER_H;
    }

    draw_footer(ui, st, footer, today, Some(&job));
}

/// "Frame 13 · lleva 4 min · promedio 3 min · faltan 1 h 50 min".
fn facts(j: &MaxJob, now: i64) -> String {
    let f = &j.file;
    let mut out = Vec::new();
    if f.rendering() && j.alive {
        if let Some(n) = f.frame.filter(|_| f.total > 1) {
            out.push(format!("Frame {n}"));
        }
        out.push(format!("lleva {}", isla_max::span(f.frame_running_s(now))));
        let mean = f.mean_s();
        if mean > 0.0 && f.total > 1 {
            out.push(format!("promedio {}", isla_max::span(mean.round() as i64)));
        }
        if let Some(eta) = f.eta_s(now) {
            out.push(format!("faltan {}", isla_max::span(eta)));
        }
    } else if f.rendering() {
        out.push(format!("Iba en {} de {}", f.done, f.total.max(1)));
    } else {
        out.push(format!("En {}", took(f, now)));
        let mean = f.mean_s();
        if mean > 0.0 && f.total > 1 {
            out.push(format!("promedio {}", isla_max::span(mean.round() as i64)));
        }
    }
    let joined = out.join(" · ");
    let mut c = joined.chars();
    match c.next() {
        Some(first) => first.to_uppercase().collect::<String>() + c.as_str(),
        None => joined,
    }
}

/// How long the job took (or has taken).
fn took(f: &isla_max::RenderFile, now: i64) -> String {
    let start = isla_max::parse_iso(&f.started).unwrap_or(now);
    let end = f.ended.as_deref().and_then(isla_max::parse_iso).unwrap_or(now);
    isla_max::span(end - start)
}

fn draw_empty(ui: &mut Ui, st: &AppState, area: Rect) {
    let c = Point::new(area.x + 18.0, area.y + 18.0);
    ui.c.fill_circle(c, 18.0, palette::SURFACE);
    ui.c.icon(Icon::Clapper, Rect::from_center(c, 20.0, 20.0), st.accent);
    let x = area.x + 48.0;
    ui.c.text("Sin renders todavía", Rect::new(x, area.y, area.w - 48.0, 20.0), &TextStyle::headline());
    let sub = if st.max.installed.is_empty() {
        "Instala el script en Ajustes > General > 3ds Max y abre 3ds Max."
    } else {
        "Cuando 3ds Max renderice verás aquí el avance, la vista previa y cuánto falta."
    };
    ui.c.text(sub, Rect::new(x, area.y + 22.0, area.w - 48.0, 40.0), &TextStyle::footnote().color(palette::TEXT_DIM).wrap().top());
}

/// Today's time in 3ds Max on the left; the output folder and Atrio on the right.
fn draw_footer(ui: &mut Ui, st: &mut AppState, footer: Rect, today: i64, job: Option<&MaxJob>) {
    let mut right = footer.right();
    let label = "Ver en Atrio";
    let w = ui.pill_width(label, true, true);
    right -= w;
    if ui.pill(wid("render.atrio"), Rect::new(right, footer.y, w, footer.h), label, Some(Icon::Open), PillStyle::Utility).clicked {
        st.cmd(Command::OpenUrl(poni_core::isla_notices::open_url(Some(&isla_max::page_path(None)))));
    }
    // The folder the frames go to, when 3ds Max saves them.
    if let Some(dir) = job.and_then(|j| output_dir(&j.file.output)) {
        let label = "Carpeta";
        let w = ui.pill_width(label, true, true);
        right -= w + PILL_GAP;
        if ui.pill(wid("render.folder"), Rect::new(right, footer.y, w, footer.h), label, Some(Icon::Folder), PillStyle::Utility).clicked {
            st.cmd(Command::OpenPath(dir));
        }
    }
    let text = if today > 0 { format!("Hoy en 3ds Max: {}", isla_max::hours(today)) } else { "Hoy aún sin tiempo en 3ds Max".to_string() };
    ui.c.icon(Icon::Clock, Rect::new(footer.x, footer.center().y - 7.0, 14.0, 14.0), palette::TEXT_FAINT);
    ui.c.text(&text, Rect::new(footer.x + 20.0, footer.y, (right - PILL_GAP - footer.x - 20.0).max(0.0), footer.h), &TextStyle::footnote().color(palette::TEXT_DIM).tabular());
}

/// The folder of the render's output file ("F:\Renders\sala_.png").
fn output_dir(output: &str) -> Option<String> {
    let o = output.trim();
    let cut = o.rfind(['\\', '/'])?;
    let dir = &o[..cut];
    (dir.len() >= 2 && !dir.starts_with("\\\\")).then(|| dir.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_folder() {
        assert_eq!(output_dir("F:\\Renders\\sala_.png").as_deref(), Some("F:\\Renders"));
        assert_eq!(output_dir("sala.png"), None);
        assert_eq!(output_dir(""), None);
        // Network shares open slowly or ask for a sign-in: not from the island.
        assert_eq!(output_dir("\\\\nas\\renders\\a.png"), None);
    }
}
