//! Motion shared by both apps (handoff §4 "Motion"): one easing curve, time-based tweens, a stagger rule, and the
//! reduced-motion switch every animation checks.
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static REDUCED: AtomicBool = AtomicBool::new(false);

/// Turn all motion off (the desktop asked for reduced motion; [`crate::system::System::reduced_motion`]).
pub fn set_reduced(on: bool) {
    REDUCED.store(on, Ordering::Relaxed);
}

pub fn reduced() -> bool {
    REDUCED.load(Ordering::Relaxed)
}

/// CSS `cubic-bezier(x1, y1, x2, y2)` at progress `t` (0..1).
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t == 0.0 || t == 1.0 {
        return t;
    }
    let bx = |s: f32| 3.0 * (1.0 - s) * (1.0 - s) * s * x1 + 3.0 * (1.0 - s) * s * s * x2 + s * s * s;
    let by = |s: f32| 3.0 * (1.0 - s) * (1.0 - s) * s * y1 + 3.0 * (1.0 - s) * s * s * y2 + s * s * s;
    // solve bx(s) = t by bisection (monotonic for 0 <= x1, x2 <= 1)
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if bx(mid) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    by((lo + hi) / 2.0)
}

/// The easing used everywhere: `cubic-bezier(.2, .8, .2, 1)`.
pub fn ease(t: f32) -> f32 {
    cubic_bezier(0.2, 0.8, 0.2, 1.0, t)
}

/// Hovers fade over this long.
pub const HOVER: Duration = Duration::from_millis(160);

/// Progress 0..1 of an animation that started at `start` and lasts `dur`, eased; 1 at once with reduced motion.
/// `MINICE_SLOW_MOTION=N` makes every animation N times slower (to look at one frame by frame in a test session).
pub fn progress(start: Instant, dur: Duration, now: Instant) -> f32 {
    if reduced() || dur.is_zero() {
        return 1.0;
    }
    ease(now.saturating_duration_since(start).as_secs_f32() / (dur.as_secs_f32() * slow_motion()))
}

fn slow_motion() -> f32 {
    static SLOW: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *SLOW.get_or_init(|| std::env::var("MINICE_SLOW_MOTION").ok().and_then(|v| v.parse::<f32>().ok()).filter(|v| *v >= 1.0).unwrap_or(1.0))
}

/// A value easing from one number to another over a fixed time.
#[derive(Clone, Copy, Debug)]
pub struct Tween {
    from: f32,
    to: f32,
    start: Instant,
    dur: Duration,
}

impl Tween {
    pub fn new(value: f32, dur: Duration) -> Tween {
        Tween { from: value, to: value, start: Instant::now() - dur, dur }
    }
    /// Head for `to` from wherever the value is now.
    pub fn set(&mut self, to: f32, now: Instant) {
        if (to - self.to).abs() < f32::EPSILON {
            return;
        }
        self.from = self.value(now);
        self.to = to;
        self.start = now;
    }
    pub fn snap(&mut self, to: f32) {
        self.from = to;
        self.to = to;
        self.start = Instant::now() - self.dur;
    }
    pub fn value(&self, now: Instant) -> f32 {
        let p = progress(self.start, self.dur, now);
        self.from + (self.to - self.from) * p
    }
    pub fn target(&self) -> f32 {
        self.to
    }
    pub fn running(&self, now: Instant) -> bool {
        !reduced() && now.saturating_duration_since(self.start).as_secs_f32() < self.dur.as_secs_f32() * slow_motion()
    }
}

/// Items entering a folder: each starts `step` after the previous one, never later than `cap` (22 ms and 330 ms in
/// Files, so big folders do not crawl).
pub fn stagger(index: usize, step: Duration, cap: Duration) -> Duration {
    (step * index.min(u32::MAX as usize) as u32).min(cap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_curve() {
        assert_eq!(ease(0.0), 0.0);
        assert_eq!(ease(1.0), 1.0);
        // strongly front-loaded: most of the way after a third of the time
        assert!(ease(0.33) > 0.75, "{}", ease(0.33));
        assert!(ease(0.1) < ease(0.2) && ease(0.2) < ease(0.5));
        // a linear bezier is the identity
        assert!((cubic_bezier(0.0, 0.0, 1.0, 1.0, 0.37) - 0.37).abs() < 1e-3);
    }

    #[test]
    fn stagger_caps() {
        let s = |i| stagger(i, Duration::from_millis(22), Duration::from_millis(330)).as_millis();
        assert_eq!((s(0), s(1), s(10), s(15), s(1000)), (0, 22, 220, 330, 330));
    }

    #[test]
    fn tween_moves_and_reduced_motion_jumps() {
        let t0 = Instant::now();
        let mut t = Tween::new(0.0, Duration::from_millis(300));
        t.set(1.0, t0);
        let mid = t.value(t0 + Duration::from_millis(100));
        assert!(mid > 0.0 && mid < 1.0);
        assert!(t.running(t0 + Duration::from_millis(100)));
        assert_eq!(t.value(t0 + Duration::from_millis(400)), 1.0);
        set_reduced(true);
        assert_eq!(t.value(t0 + Duration::from_millis(1)), 1.0);
        set_reduced(false);
    }
}
