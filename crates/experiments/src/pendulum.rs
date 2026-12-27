//! A pendulum let go from an angle, of any size, slowed by the air (Runge and Kutta's method).

use crate::{Experiment, Outcome, real, rng::Rng};
use std::f64::consts::TAU;

pub const PENDULUM: Experiment = Experiment {
    id: "pendulum",
    settings: &[
        real("length", 0.05, 100.0),
        real("angle", 1.0, 179.0),
        real("gravity", 0.1, 30.0),
        real("damping", 0.0, 5.0),
        real("seconds", 1.0, 300.0),
    ],
    outputs: &["period", "smallPeriod", "difference", "angleLeft"],
    work: &[4],
    max_work: 300.0,
    run,
};

const POINTS: usize = 300;

fn run(v: &[f64], _: &mut Rng) -> Outcome {
    let (pull, drag, seconds) = (v[2] / v[0], v[3], v[4]);
    let small = TAU / pull.sqrt();
    let start = v[1].to_radians();
    let steps = ((seconds / (small / 1_000.0)).ceil() as usize).max(POINTS);
    let dt = seconds / steps as f64;
    let turn = |a: f64, w: f64| -pull * a.sin() - drag * w;
    let (mut a, mut w) = (start, 0.0);
    let mut curve = vec![(0.0, v[1])];
    // Times the pendulum turned back at the side it was let go from.
    let mut period = None;
    let mut left = start;
    for step in 1..=steps {
        let (k1a, k1w) = (w, turn(a, w));
        let (k2a, k2w) = (
            w + dt / 2.0 * k1w,
            turn(a + dt / 2.0 * k1a, w + dt / 2.0 * k1w),
        );
        let (k3a, k3w) = (
            w + dt / 2.0 * k2w,
            turn(a + dt / 2.0 * k2a, w + dt / 2.0 * k2w),
        );
        let (k4a, k4w) = (w + dt * k3w, turn(a + dt * k3a, w + dt * k3w));
        let next = w + dt / 6.0 * (k1w + 2.0 * k2w + 2.0 * k3w + k4w);
        a += dt / 6.0 * (k1a + 2.0 * k2a + 2.0 * k3a + k4a);
        if w > 0.0 && next <= 0.0 {
            let at = (step as f64 - 1.0 + w / (w - next)) * dt;
            period = period.or(Some(at));
            // The top of the swing was a moment ago, at the speed it has now.
            left = a - next * next / (2.0 * turn(a, 0.0));
        }
        w = next;
        if step * POINTS / steps > (step - 1) * POINTS / steps {
            curve.push((step as f64 * dt, a.to_degrees()));
        }
    }
    // Slowed so much that it never swings back, it has no period and no swing left.
    if period.is_none() && drag * drag >= 4.0 * pull {
        left = a;
    }
    Outcome {
        out: vec![
            period,
            Some(small),
            period.map(|p| 100.0 * (p / small - 1.0)),
            Some(left.to_degrees()),
        ],
        curve,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The exact period, by the arithmetic-geometric mean.
    fn exact(length: f64, angle: f64, gravity: f64) -> f64 {
        let (mut x, mut y) = (1.0, (angle.to_radians() / 2.0).cos());
        for _ in 0..20 {
            (x, y) = ((x + y) / 2.0, (x * y).sqrt());
        }
        TAU * (length / gravity).sqrt() / x
    }

    #[test]
    fn the_period_is_the_exact_one_at_every_angle() {
        for angle in [1.0, 30.0, 90.0, 150.0, 175.0] {
            let o = run(&[1.0, angle, 9.81, 0.0, 20.0], &mut Rng::of(""));
            let (got, exact) = (o.out[0].unwrap(), exact(1.0, angle, 9.81));
            assert!((got / exact - 1.0).abs() < 1e-6, "{angle}: {got} {exact}");
            // Nothing slows it: it comes back to where it was let go.
            assert!((o.out[3].unwrap() - angle).abs() < 1e-4, "{angle}");
            assert_eq!(o.curve.len(), POINTS + 1);
        }
    }

    #[test]
    fn air_takes_the_swing_away() {
        // Small swings shrink as exp(−damping t / 2).
        let o = run(&[1.0, 5.0, 9.81, 0.2, 20.1], &mut Rng::of(""));
        let left = o.out[3].unwrap();
        assert!(
            (left / (5.0 * (-2.0f64).exp()) - 1.0).abs() < 0.05,
            "{left}"
        );
        // In honey it only sinks.
        let slow = run(&[10.0, 30.0, 1.0, 5.0, 100.0], &mut Rng::of(""));
        assert_eq!(slow.out[0], None);
        assert!(slow.out[3].unwrap().abs() < 5.0);
    }
}
