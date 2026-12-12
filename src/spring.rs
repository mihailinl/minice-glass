//! Spring animation helper. Critically damped by default; `bouncy` gives an overshoot.
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
    stiffness: f32,
    damping: f32,
}

impl Spring {
    /// Critically damped spring; `stiffness` ~ 200 settles in about 0.4 s.
    pub fn new(value: f32, stiffness: f32) -> Self {
        Self { value, target: value, velocity: 0.0, stiffness, damping: 2.0 * stiffness.sqrt() }
    }
    /// Damping ratio < 1 overshoots (bounce).
    pub fn bouncy(value: f32, stiffness: f32, ratio: f32) -> Self {
        Self { damping: 2.0 * ratio * stiffness.sqrt(), ..Self::new(value, stiffness) }
    }
    pub fn set_target(&mut self, t: f32) {
        self.target = t;
    }
    pub fn snap(&mut self, v: f32) {
        self.value = v;
        self.target = v;
        self.velocity = 0.0;
    }
    /// Kick the spring (adds velocity), used for bounce animations.
    pub fn impulse(&mut self, v: f32) {
        self.velocity += v;
    }
    /// Advance by `dt`; sub-steps keep it stable for long frames.
    pub fn step(&mut self, dt: Duration) {
        let mut left = dt.as_secs_f32().min(0.1);
        while left > 0.0 {
            let h = left.min(1.0 / 240.0);
            let a = self.stiffness * (self.target - self.value) - self.damping * self.velocity;
            self.velocity += a * h;
            self.value += self.velocity * h;
            left -= h;
        }
        if self.settled() {
            self.value = self.target;
            self.velocity = 0.0;
        }
    }
    pub fn settled(&self) -> bool {
        (self.target - self.value).abs() < 0.002 && self.velocity.abs() < 0.01
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn critically_damped_converges_without_overshoot() {
        let mut s = Spring::new(0.0, 200.0);
        s.set_target(1.0);
        let mut max = 0.0f32;
        for _ in 0..600 {
            s.step(Duration::from_millis(16));
            max = max.max(s.value);
        }
        assert!(s.settled());
        assert!(max <= 1.001, "overshoot {max}");
    }
    #[test]
    fn bouncy_overshoots() {
        let mut s = Spring::bouncy(0.0, 300.0, 0.4);
        s.set_target(1.0);
        let mut max = 0.0f32;
        for _ in 0..300 {
            s.step(Duration::from_millis(16));
            max = max.max(s.value);
        }
        assert!(max > 1.05);
    }

    #[test]
    fn the_same_motion_at_any_frame_rate() {
        // 150 ms of a hover spring stepped by a 260 Hz, a 60 Hz and a 25 Hz screen's frames lands in the same place
        let at = |hz: f64| {
            let mut s = Spring::new(0.0, 300.0);
            s.set_target(1.0);
            let dt = Duration::from_secs_f64(1.0 / hz);
            let mut t = Duration::ZERO;
            while t + dt <= Duration::from_millis(150) {
                s.step(dt);
                t += dt;
            }
            s.step(Duration::from_millis(150) - t);
            s.value
        };
        let fast = at(260.0);
        assert!(fast > 0.3 && fast < 0.999, "still moving at 150 ms: {fast}");
        for hz in [60.0, 25.0] {
            assert!((at(hz) - fast).abs() < 0.01, "{hz} Hz: {} against {fast} at 260 Hz", at(hz));
        }
    }
}
