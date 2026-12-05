//! The Hidden look's home bar (Dynamic Atrio): the thin line at the top edge
//! that marks where the hidden island waits.
//!
//! It belongs to the island: as the island hides, the bar is the island
//! squeezing into a line (it starts at the island's width and height and
//! narrows with it); under the pointer it stretches and lights up; when the
//! island opens, it widens with it and melts into the body.
//!
//! OLED screens keep the ghost of a bright line that stays in one place, so the
//! bar is bright only while something happens (it just appeared, the pointer is
//! near) and dims after [`DIM_AFTER`]; and each time it appears it rests a few
//! pixels to one side or the other of the last time ([`SPOTS`]), so no single
//! row of pixels carries it all day.
//!
//! Nothing runs at rest: the springs move only after a change, and the one
//! timed step (dimming) asks for a single wake ([`HomeBar::next_wake`]).

use crate::geom::{lerp, Rect};
use crate::spring::Spring;

/// The bar at rest, in DIPs: width and height.
pub const SIZE: (f32, f32) = (64.0, 3.5);
/// Its distance below the top edge.
pub const TOP: f32 = 1.0;
/// How much wider it gets under the pointer.
pub const STRETCH: f32 = 26.0;
/// Seconds it stays bright after appearing or after the pointer leaves.
pub const DIM_AFTER: f64 = 6.0;
/// Brightness once dimmed (1 = lit).
pub const DIM: f32 = 0.32;
/// Where it rests, in DIPs from the island's centre: a new place each time it
/// appears, so the light is spread over 16 DIPs of the edge.
pub const SPOTS: [f32; 5] = [0.0, -5.0, 5.0, -8.0, 8.0];

/// Opacity springs: critically damped, like the island's content fade.
const SHOW: (f32, f32) = (420.0, 41.0);
/// The pointer's stretch: a little bounce, like the island's outline.
const HOT: (f32, f32) = (420.0, 30.0);
/// Dimming is slow and soft; lighting up is quick.
const DIM_TUNE: (f32, f32) = (18.0, 8.5);
const LIGHT_TUNE: (f32, f32) = (380.0, 39.0);

/// The bar as the frame draws it: where, how lit (0..1, opacity times
/// brightness) and how round.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drawn {
    pub rect: Rect,
    pub alpha: f32,
    pub radius: f32,
}

#[derive(Clone, Debug)]
pub struct HomeBar {
    /// 0 = not there (it is the island, or nothing), 1 = the resting line.
    show: Spring,
    /// 0..1: how far it is stretched under the pointer.
    hot: Spring,
    /// Brightness, [`DIM`]..1.
    glow: Spring,
    on: bool,
    near: bool,
    /// When it last lit up (appeared, or the pointer left it).
    lit_at: f64,
    /// Index into [`SPOTS`] of where it rests now.
    spot: usize,
}

impl Default for HomeBar {
    fn default() -> Self {
        Self::new()
    }
}

impl HomeBar {
    pub fn new() -> Self {
        Self {
            show: Spring::new(0.0, SHOW.0, SHOW.1),
            hot: Spring::new(0.0, HOT.0, HOT.1),
            glow: Spring::new(1.0, LIGHT_TUNE.0, LIGHT_TUNE.1),
            on: false,
            near: false,
            lit_at: f64::NEG_INFINITY,
            spot: 0,
        }
    }

    /// Every frame: `on` while the island rests hidden with the bar switched
    /// on, `near` while the pointer is over the hidden island's strip.
    pub fn step(&mut self, on: bool, near: bool, now: f64, dt: f32) {
        let near = on && near;
        if on && !self.on {
            // A new place each time it appears, lit.
            if self.show.value < 0.05 {
                self.spot = (self.spot + 1) % SPOTS.len();
            }
            self.light(now);
        }
        if self.near && !near {
            // The pointer left: lit a moment longer, then it dims again.
            self.light(now);
        }
        self.on = on;
        self.near = near;
        self.show.set_target(if on { 1.0 } else { 0.0 });
        self.hot.set_target(if near { 1.0 } else { 0.0 });
        let bright = near || now < self.lit_at + DIM_AFTER;
        if bright {
            self.glow.retune(LIGHT_TUNE.0, LIGHT_TUNE.1);
            self.glow.set_target(1.0);
        } else {
            self.glow.retune(DIM_TUNE.0, DIM_TUNE.1);
            self.glow.set_target(DIM);
        }
        self.show.step(dt);
        self.hot.step(dt);
        self.glow.step(dt);
        if !on && self.show.value < 0.01 {
            // Gone: it lights up afresh next time.
            self.show.snap(0.0);
            self.hot.snap(0.0);
            self.glow.snap(1.0);
        }
    }

    fn light(&mut self, now: f64) {
        self.lit_at = now;
    }

    /// Whether a frame should follow this one.
    pub fn moving(&self) -> bool {
        !(self.show.is_settled_eps(0.002) && self.hot.is_settled_eps(0.002) && self.glow.is_settled_eps(0.002))
    }

    /// When it should start to dim, while it waits lit (one wake).
    pub fn next_wake(&self, now: f64) -> Option<f64> {
        let at = self.lit_at + DIM_AFTER;
        (self.on && !self.near && at > now).then_some(at + 0.005)
    }

    /// Where it rests now, in DIPs from the island's centre.
    pub fn offset(&self) -> f32 {
        SPOTS[self.spot]
    }

    /// The bar for this frame, `body` being the island's body as it moves
    /// (the strip once the island hides, the growing island when it opens),
    /// or None while there is nothing to draw.
    pub fn drawn(&self, body: Rect) -> Option<Drawn> {
        let t = self.show.value.clamp(0.0, 1.0);
        if t < 0.01 {
            return None;
        }
        let hot = self.hot.value;
        let rest_w = SIZE.0 + STRETCH * hot;
        // From the island to the line: as wide and tall as the island when it
        // starts, never wider than the island (the window is that wide).
        let w = lerp(body.w, rest_w, t).min(body.w).max(1.0);
        let h = lerp(body.h.min(14.0), SIZE.1 + 0.6 * hot, t).max(1.0);
        let cx = body.center().x + self.offset() * t;
        let y = lerp(body.y, TOP, t);
        // Fades in as it narrows; lit as the glow says.
        let alpha = (t * t) * self.glow.value.clamp(0.0, 1.0);
        Some(Drawn { rect: Rect::new(cx - w / 2.0, y, w, h), alpha, radius: h / 2.0 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 60.0;

    /// Runs frames until the bar stops moving (at most 10 s), returning the time.
    fn settle(b: &mut HomeBar, on: bool, near: bool, mut now: f64) -> f64 {
        for _ in 0..600 {
            b.step(on, near, now, FRAME);
            now += FRAME as f64;
            if !b.moving() {
                break;
            }
        }
        now
    }

    fn strip() -> Rect {
        Rect::new(-75.0, 0.0, 150.0, 5.0)
    }

    #[test]
    fn it_is_born_from_the_island_and_narrows_into_the_line() {
        let mut b = HomeBar::new();
        b.step(true, false, 0.0, FRAME);
        let island = Rect::new(-110.0, 0.0, 220.0, 37.0);
        let first = b.drawn(island).unwrap();
        // The first frame is (nearly) the island: as wide as it, faint.
        assert!(first.rect.w > 200.0, "{first:?}");
        assert!(first.alpha < 0.05, "{first:?}");
        settle(&mut b, true, false, 0.0);
        let rest = b.drawn(strip()).unwrap();
        assert!((rest.rect.w - SIZE.0).abs() < 0.5, "{rest:?}");
        assert!((rest.rect.h - SIZE.1).abs() < 0.1, "{rest:?}");
        assert!((rest.rect.y - TOP).abs() < 0.1, "{rest:?}");
        assert!(rest.alpha > 0.9, "lit when it appears: {rest:?}");
    }

    #[test]
    fn it_dims_after_a_few_seconds_and_then_rests() {
        let mut b = HomeBar::new();
        let now = settle(&mut b, true, false, 0.0);
        let wake = b.next_wake(now).expect("one wake to dim");
        assert!((wake - DIM_AFTER).abs() < 0.1, "{wake}");
        let now = settle(&mut b, true, false, wake);
        let dim = b.drawn(strip()).unwrap();
        assert!((dim.alpha - DIM).abs() < 0.01, "{dim:?}");
        // Dimmed, nothing is left to do: no frames, no wake.
        assert!(!b.moving());
        assert_eq!(b.next_wake(now), None);
    }

    #[test]
    fn the_pointer_stretches_and_lights_it_and_leaving_dims_it_again() {
        let mut b = HomeBar::new();
        let now = settle(&mut b, true, false, 0.0);
        let now = settle(&mut b, true, false, now + DIM_AFTER);
        let now = settle(&mut b, true, true, now);
        let hot = b.drawn(strip()).unwrap();
        assert!(hot.rect.w > SIZE.0 + STRETCH - 1.0, "{hot:?}");
        assert!(hot.alpha > 0.95, "{hot:?}");
        // While the pointer stays, it stays lit: no wake to dim.
        assert_eq!(b.next_wake(now), None);
        let now = settle(&mut b, true, false, now);
        let wake = b.next_wake(now).expect("dims again after the pointer leaves");
        assert!(wake > now);
    }

    #[test]
    fn it_rests_somewhere_else_each_time_it_appears() {
        let mut b = HomeBar::new();
        let mut places = Vec::new();
        let mut now = 0.0;
        for _ in 0..SPOTS.len() {
            now = settle(&mut b, true, false, now);
            places.push(b.offset());
            now = settle(&mut b, false, false, now);
            assert!(b.drawn(strip()).is_none(), "gone once the island shows");
        }
        let mut sorted = places.clone();
        sorted.sort_by(f32::total_cmp);
        sorted.dedup();
        assert_eq!(sorted.len(), SPOTS.len(), "{places:?}");
        assert!(places.iter().all(|p| p.abs() <= 8.0));
    }

    #[test]
    fn opening_widens_it_with_the_island_as_it_fades() {
        let mut b = HomeBar::new();
        let now = settle(&mut b, true, false, 0.0);
        b.step(false, false, now, FRAME);
        b.step(false, false, now + FRAME as f64, FRAME);
        let growing = Rect::new(-100.0, 0.0, 200.0, 30.0);
        let d = b.drawn(growing).unwrap();
        assert!(d.rect.w > SIZE.0 && d.rect.w <= 200.0, "{d:?}");
        let now = settle(&mut b, false, false, now);
        assert!(b.drawn(growing).is_none());
        assert!(!b.moving());
        assert_eq!(b.next_wake(now), None);
    }

    #[test]
    fn never_wider_than_the_island_it_sits_in() {
        let mut b = HomeBar::new();
        settle(&mut b, true, true, 0.0);
        let narrow = Rect::new(-30.0, 0.0, 60.0, 5.0);
        assert!(b.drawn(narrow).unwrap().rect.w <= 60.0);
    }
}
