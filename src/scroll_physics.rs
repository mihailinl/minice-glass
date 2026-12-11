//! Scroll physics, pure and testable (no iced): the model behind `scroll::SmoothScroll`.
//!
//! - **Wheel notches** move a critically damped spring (about 170 ms to settle); the next notch retargets it and keeps
//!   its velocity, so quick notches accumulate smoothly.
//! - **Touchpad (finger)** deltas move the offset 1:1, fractional. When the deltas stop (axis_stop, or 50 ms of
//!   silence, since the toolkit does not forward the stop) the fling velocity continues with iOS-style exponential
//!   deceleration, 0.998 per millisecond.
//! - **Edges** rubber-band: past an edge the shown offset is the iOS resistance curve of the raw overshoot, and a
//!   spring brings it back.
//! - The offset is fractional while moving and rounded to a whole pixel at rest.
use crate::spring::Spring;
use std::time::Duration;

pub const LINE_PX: f32 = 48.0;
pub const WHEEL_STIFFNESS: f32 = 1100.0;
pub const BOUNCE_STIFFNESS: f32 = 260.0;
/// iOS `UIScrollView.DecelerationRate.normal`.
pub const DECAY_PER_MS: f32 = 0.998;
pub const RUBBER_C: f32 = 0.55;
/// A finger scroll with no delta for this long counts as lifted.
pub const FINGER_IDLE_S: f64 = 0.05;
pub const STOP_SPEED: f32 = 8.0;
const FLING_WINDOW_S: f64 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Idle,
    Wheel,
    Drag,
    Momentum,
    Bounce,
}

#[derive(Clone, Debug)]
pub struct Physics {
    /// Raw position in px; may be outside `0..=max` while rubber-banding.
    pos: f32,
    vel: f32,
    spring: Spring,
    pub mode: Mode,
    samples: Vec<(f64, f32)>,
    last_input: f64,
    last_tick: Option<f64>,
    max: f32,
    view: f32,
}

/// The iOS rubber band: shown overshoot for a raw overshoot `x` with viewport size `d`.
pub fn rubber(x: f32, d: f32) -> f32 {
    if x <= 0.0 || d <= 0.0 {
        return 0.0;
    }
    (1.0 - 1.0 / (x * RUBBER_C / d + 1.0)) * d
}

impl Physics {
    pub fn new() -> Self {
        Physics { pos: 0.0, vel: 0.0, spring: Spring::new(0.0, WHEEL_STIFFNESS), mode: Mode::Idle, samples: vec![], last_input: 0.0, last_tick: None, max: 0.0, view: 1.0 }
    }

    /// Content and viewport sizes (px): the scroll range is `0..=content - view`.
    pub fn set_bounds(&mut self, content: f32, view: f32) {
        self.max = (content - view).max(0.0);
        self.view = view.max(1.0);
        if self.mode == Mode::Idle {
            self.pos = self.pos.clamp(0.0, self.max);
        }
    }

    pub fn moving(&self) -> bool {
        self.mode != Mode::Idle
    }

    /// The offset to draw: fractional while moving, whole pixel at rest, rubber-banded past the edges.
    pub fn offset(&self) -> f32 {
        if self.mode == Mode::Idle {
            return self.pos.clamp(0.0, self.max).round();
        }
        if self.pos < 0.0 {
            -rubber(-self.pos, self.view)
        } else if self.pos > self.max {
            self.max + rubber(self.pos - self.max, self.view)
        } else {
            self.pos
        }
    }

    /// One wheel movement of `dy` px (positive = content moves up, offset grows).
    pub fn wheel(&mut self, dy: f32) {
        let base = if self.mode == Mode::Wheel {
            self.spring.target
        } else {
            self.spring = Spring::new(self.pos, WHEEL_STIFFNESS);
            self.spring.velocity = if matches!(self.mode, Mode::Momentum | Mode::Bounce) { self.vel } else { 0.0 };
            self.pos.clamp(0.0, self.max)
        };
        self.mode = Mode::Wheel;
        self.spring.set_target((base + dy).clamp(0.0, self.max));
    }

    /// A finger / pixel-delta movement of `dy` px at time `now` (seconds).
    pub fn finger(&mut self, dy: f32, now: f64) {
        self.mode = Mode::Drag;
        self.vel = 0.0;
        // dragging inside the range is 1:1; past an edge the raw position keeps moving 1:1 and `offset` resists
        self.pos += dy;
        self.last_input = now;
        self.samples.push((now, dy));
        self.samples.retain(|(t, _)| now - t <= FLING_WINDOW_S);
    }

    /// Fling velocity (px/s) from the deltas of the last 100 ms before the finger stopped.
    fn fling_velocity(&self) -> f32 {
        let end = self.last_input;
        let sum: f32 = self.samples.iter().filter(|(t, _)| end - t <= FLING_WINDOW_S).map(|(_, d)| d).sum();
        sum / FLING_WINDOW_S as f32
    }

    /// The finger lifted (axis_stop).
    pub fn release(&mut self) {
        if self.mode != Mode::Drag {
            return;
        }
        let v = self.fling_velocity();
        self.samples.clear();
        if self.pos < 0.0 || self.pos > self.max {
            self.start_bounce(v);
        } else if v.abs() > STOP_SPEED * 4.0 {
            self.vel = v;
            self.mode = Mode::Momentum;
        } else {
            self.mode = Mode::Idle;
        }
    }

    fn start_bounce(&mut self, v: f32) {
        let target = self.pos.clamp(0.0, self.max);
        self.spring = Spring::new(self.pos, BOUNCE_STIFFNESS);
        self.spring.velocity = v;
        self.spring.set_target(target);
        self.mode = Mode::Bounce;
    }

    /// Advance to time `now` (seconds, the presentation clock). Returns true while still moving (keep redrawing).
    pub fn tick(&mut self, now: f64) -> bool {
        let dt = match self.last_tick {
            Some(t) if self.mode != Mode::Idle => (now - t).clamp(0.0, 0.05),
            _ => 1.0 / 60.0,
        } as f32;
        self.last_tick = if self.mode == Mode::Idle { None } else { Some(now) };
        if self.mode == Mode::Drag && now - self.last_input > FINGER_IDLE_S {
            self.release();
        }
        match self.mode {
            Mode::Idle | Mode::Drag => {}
            Mode::Wheel => {
                self.spring.step(Duration::from_secs_f32(dt));
                self.pos = self.spring.value;
                self.vel = self.spring.velocity;
                if (self.spring.target - self.spring.value).abs() < 0.3 && self.spring.velocity.abs() < 6.0 {
                    self.pos = self.spring.target;
                    self.vel = 0.0;
                    self.mode = Mode::Idle;
                }
            }
            Mode::Momentum => {
                self.vel *= DECAY_PER_MS.powf(dt * 1000.0);
                self.pos += self.vel * dt;
                if self.pos < 0.0 || self.pos > self.max {
                    // hit an edge: the remaining speed carries into the rubber band, softened
                    let v = self.vel * 0.5;
                    self.start_bounce(v);
                } else if self.vel.abs() < STOP_SPEED {
                    self.vel = 0.0;
                    self.mode = Mode::Idle;
                }
            }
            Mode::Bounce => {
                self.spring.step(Duration::from_secs_f32(dt));
                self.pos = self.spring.value;
                self.vel = self.spring.velocity;
                if (self.spring.target - self.spring.value).abs() < 0.3 && self.spring.velocity.abs() < 6.0 {
                    self.pos = self.spring.target;
                    self.vel = 0.0;
                    self.mode = Mode::Idle;
                }
            }
        }
        if self.mode == Mode::Idle {
            self.pos = self.pos.clamp(0.0, self.max).round();
        }
        self.moving()
    }

    /// Screen velocity of the content (px/s, positive = down): minus the offset's speed.
    pub fn content_velocity(&self) -> f32 {
        match self.mode {
            Mode::Idle => 0.0,
            Mode::Drag => 0.0, // measured by the widget from the shown offsets
            _ => -self.vel,
        }
    }
}

impl Default for Physics {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = 1.0 / 60.0;

    fn run(p: &mut Physics, t0: f64, secs: f64) -> (Vec<f32>, f64) {
        let mut t = t0;
        let mut v = vec![];
        while p.tick(t) && t - t0 < secs {
            v.push(p.offset());
            t += DT;
        }
        v.push(p.offset());
        (v, t)
    }

    #[test]
    fn one_notch_eases_monotonically_in_about_170ms_without_overshoot() {
        let mut p = Physics::new();
        p.set_bounds(5000.0, 500.0);
        p.wheel(LINE_PX);
        p.tick(0.0);
        let (v, t) = run(&mut p, DT, 1.0);
        assert!(v.windows(2).all(|w| w[1] >= w[0] - 1e-4), "monotonic");
        assert!(v.iter().all(|o| *o <= LINE_PX + 1e-3), "no overshoot");
        assert_eq!(p.offset(), LINE_PX);
        assert!(t > 0.1 && t < 0.35, "settles in {t}");
        assert!(!p.moving());
        assert!(v.iter().any(|o| o.fract() != 0.0), "fractional while moving");
        assert_eq!(p.offset().fract(), 0.0, "whole pixel at rest");
    }

    #[test]
    fn consecutive_notches_retarget_and_accumulate_without_a_stop() {
        let mut p = Physics::new();
        p.set_bounds(5000.0, 500.0);
        let mut t = 0.0;
        let mut prev = 0.0;
        for n in 0..5 {
            p.wheel(LINE_PX);
            for _ in 0..3 {
                p.tick(t);
                t += DT;
                let o = p.offset();
                assert!(o >= prev - 1e-3, "never goes back (notch {n})");
                prev = o;
            }
        }
        // velocity was kept: still moving at the last notch, not restarted from rest
        assert!(p.vel > 100.0, "velocity {}", p.vel);
        let (_, _) = run(&mut p, t, 2.0);
        assert_eq!(p.offset(), 5.0 * LINE_PX);
    }

    #[test]
    fn finger_is_one_to_one_and_fractional() {
        let mut p = Physics::new();
        p.set_bounds(5000.0, 500.0);
        let mut t = 0.0;
        for _ in 0..10 {
            p.finger(3.3, t);
            p.tick(t);
            t += DT;
        }
        assert!((p.offset() - 33.0).abs() < 1e-3);
        assert_eq!(p.mode, Mode::Drag);
    }

    #[test]
    fn lift_starts_momentum_that_decays_like_ios() {
        let mut p = Physics::new();
        p.set_bounds(100_000.0, 500.0);
        let mut t = 0.0;
        for _ in 0..8 {
            p.finger(20.0, t); // 1200 px/s
            p.tick(t);
            t += DT;
        }
        let at_lift = p.offset();
        // 70 ms with no delta: lifted, fling begins
        let mut v0 = 0.0;
        let mut offsets = vec![];
        let t_end = t + 3.0;
        while t < t_end {
            let moving = p.tick(t);
            if p.mode == Mode::Momentum && v0 == 0.0 {
                v0 = p.vel;
            }
            offsets.push(p.offset());
            if !moving && t > 0.5 {
                break;
            }
            t += DT;
        }
        assert!(v0 > 800.0 && v0 < 1500.0, "fling speed {v0}");
        assert!(offsets.windows(2).all(|w| w[1] >= w[0]), "keeps moving one way");
        // the distance matches v0 / (-ln 0.998 * 1000) (the exponential's integral) within a frame's worth of error
        let travelled = *offsets.last().unwrap() - at_lift;
        let expected = v0 / (-(DECAY_PER_MS.ln()) * 1000.0);
        assert!((travelled - expected).abs() < expected * 0.12 + 30.0, "travelled {travelled}, expected {expected}");
        assert!(!p.moving());
    }

    #[test]
    fn rubber_band_resists_and_springs_back() {
        let mut p = Physics::new();
        p.set_bounds(1000.0, 500.0);
        let mut t = 0.0;
        for _ in 0..10 {
            p.finger(-30.0, t); // drag down past the top edge
            p.tick(t);
            t += DT;
        }
        let shown = p.offset();
        assert!(shown < 0.0 && shown > -300.0, "shown overshoot {shown}");
        assert!(-shown < 300.0 * RUBBER_C + 1.0, "resisted: raw 300, shown {shown}");
        // release: springs back to 0, never below the starting overshoot
        let mut min = shown;
        let t_end = t + 3.0;
        loop {
            let moving = p.tick(t);
            min = min.min(p.offset());
            if !moving || t > t_end {
                break;
            }
            t += DT;
        }
        assert_eq!(p.offset(), 0.0);
        assert!(min > -500.0, "the rubber band never shows more than the viewport");
    }

    #[test]
    fn rubber_curve_matches_ios_formula() {
        assert_eq!(rubber(0.0, 500.0), 0.0);
        let r = rubber(500.0, 500.0);
        assert!((r - 500.0 * (1.0 - 1.0 / 1.55)).abs() < 1e-3);
        assert!(rubber(10_000.0, 500.0) < 500.0, "never exceeds the viewport");
    }

    #[test]
    fn wheel_is_clamped_to_the_range() {
        let mut p = Physics::new();
        p.set_bounds(600.0, 500.0);
        for _ in 0..10 {
            p.wheel(LINE_PX);
        }
        let (v, _) = run(&mut p, 0.0, 2.0);
        assert!(v.iter().all(|o| *o <= 100.0 + 1e-3));
        assert_eq!(p.offset(), 100.0);
    }
}
