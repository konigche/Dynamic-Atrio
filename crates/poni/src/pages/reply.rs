//! Dynamic Atrio: answer a comment from the island. A notice of one new
//! comment offers Responder (`isla_notices::Act::Reply`); the island opens
//! here with the comment, a field for the answer and Enter to send it
//! (`POST /api/comments/:id/reply` through the Oyenza worker). Once it is out
//! the page says so; Listo closes the island. The page lasts one answer: it
//! is never in the tab row, and closing the island leaves it.
//!
//! Nothing moves here and nothing is asked for while it is open: only the
//! answer goes out, once, when typed.

use crate::commands::{Command, OyenzaCmd};
use crate::gfx::{TextStyle, Weight};
use crate::icons::Icon;
use crate::state::{AppState, ReplyState};
use crate::ui::{wid, PillStyle, Ui, PILL_GAP, PILL_SMALL};
use poni_core::geom::{palette, Point, Rect};
use poni_core::isla_notices::MAX_REPLY;

const HEIGHT: f32 = 168.0;
const HEAD_H: f32 = 22.0;
const QUOTE_H: f32 = 40.0;
const INPUT_H: f32 = 34.0;

pub fn height(_st: &AppState) -> f32 {
    HEIGHT
}

pub fn next_wake(_st: &AppState) -> Option<f64> {
    None
}

pub fn draw(ui: &mut Ui, st: &mut AppState, area: Rect) {
    let Some(mut r) = st.oyenza.reply.take() else { return };
    let accent = st.accent;

    // Where it came from ("Nuevo comentario en YouTube"), then the comment.
    let head = Rect::new(area.x, area.y, area.w, HEAD_H);
    ui.c.icon(Icon::Message, Rect::from_center(Point::new(head.x + 9.0, head.center().y), 16.0, 16.0), accent);
    ui.c.text(&r.title, Rect::new(head.x + 26.0, head.y, head.w - 26.0, head.h), &TextStyle::headline());
    let quote = Rect::new(area.x + 26.0, head.bottom() + 4.0, area.w - 26.0, QUOTE_H);
    ui.c.text(&r.text, quote, &TextStyle::body().color(palette::TEXT_DIM).wrap().top());

    let input_r = Rect::new(area.x, quote.bottom() + 8.0, area.w, INPUT_H);
    let footer = Rect::new(area.x, area.y + HEIGHT - PILL_SMALL, area.w, PILL_SMALL);

    match r.state.clone() {
        ReplyState::Sent => {
            let c = Point::new(input_r.x + 18.0, input_r.center().y);
            ui.c.fill_circle(c, 9.0, palette::GREEN.with_alpha(0.18));
            ui.c.icon(Icon::CheckCircle, Rect::from_center(c, 18.0, 18.0), palette::GREEN);
            ui.c.text("Respuesta publicada", Rect::new(input_r.x + 36.0, input_r.y, input_r.w - 36.0, input_r.h), &TextStyle::body().weight(Weight::Semibold).color(palette::GREEN));
            let w = ui.pill_width("Listo", true, true);
            let done_r = Rect::new(footer.right() - w, footer.y, w, footer.h);
            if ui.pill(wid("reply.done"), done_r, "Listo", Some(Icon::Check), PillStyle::UtilityAccent(accent)).clicked {
                st.cmd(Command::Collapse);
            }
        }
        state => {
            let sending = state == ReplyState::Sending;
            let placeholder = if sending { "Enviando…" } else { "Tu respuesta, Enter para enviar" };
            let resp = ui.text_input_row(wid("reply.input"), input_r, &mut r.input, placeholder, MAX_REPLY, accent, Some(Icon::Message));
            if resp.submitted && !sending && !r.input.trim().is_empty() {
                r.state = ReplyState::Sending;
                st.cmd(Command::Oyenza(OyenzaCmd::CommentReply { comment: r.comment.clone(), text: r.input.trim().to_string(), ids: r.ids.clone() }));
            }
            // Abrir: the comment in Atrio, to answer there instead.
            let w = ui.pill_width("Abrir en Atrio", true, true);
            let open_r = Rect::new(footer.right() - w, footer.y, w, footer.h);
            if ui.pill(wid("reply.open"), open_r, "Abrir en Atrio", Some(Icon::Open), PillStyle::Utility).clicked {
                st.cmd(Command::OpenUrl(r.url.clone()));
            }
            let (line, color) = match &r.state {
                ReplyState::Sending => ("Enviando a la red…".to_string(), palette::TEXT_DIM),
                ReplyState::Failed(words) => (words.clone(), palette::ORANGE),
                _ => ("Se publica con tu cuenta, como en Atrio".to_string(), palette::TEXT_FAINT),
            };
            let tr = Rect::new(footer.x + 4.0, footer.y, (open_r.x - PILL_GAP - footer.x - 4.0).max(0.0), footer.h);
            ui.c.text(&line, tr, &TextStyle::footnote().color(color));
        }
    }
    st.oyenza.reply = Some(r);
}
