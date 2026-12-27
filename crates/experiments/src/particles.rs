//! Brownian motion: small balls in a liquid, pushed about by its molecules, seen from above.

use crate::{Experiment, Outcome, real, rng::Rng, whole};
use std::f64::consts::PI;

pub const PARTICLES: Experiment = Experiment {
    id: "particles",
    settings: &[
        real("radius", 1.0, 10_000.0),
        real("temperature", 0.0, 100.0),
        real("viscosity", 0.1, 10_000.0),
        real("seconds", 0.1, 3_600.0),
        whole("particles", 10.0, 100_000.0),
        whole("draw", 1.0, 1_000_000.0),
    ],
    outputs: &["distance", "measured", "expected", "difference"],
    work: &[4],
    max_work: 100_000.0,
    run,
};

/// Boltzmann's constant, J/K.
const BOLTZMANN: f64 = 1.380_649e-23;
const STEPS: usize = 100;

fn run(v: &[f64], rng: &mut Rng) -> Outcome {
    // Stokes and Einstein, in µm²/s: the radius comes in nm, the viscosity in mPa·s.
    let expected = BOLTZMANN * (v[1] + 273.15) / (6.0 * PI * v[2] * 1e-3 * v[0] * 1e-9) * 1e12;
    let dt = v[3] / STEPS as f64;
    let step = (2.0 * expected * dt).sqrt();
    let mut squares = [0.0; STEPS + 1];
    for _ in 0..v[4] as usize {
        let (mut x, mut y) = (0.0, 0.0);
        for square in &mut squares[1..] {
            let (dx, dy) = rng.normals();
            x += step * dx;
            y += step * dy;
            *square += x * x + y * y;
        }
    }
    let mean = squares.map(|s| s / v[4]);
    let measured = mean[STEPS] / (4.0 * v[3]);
    Outcome {
        out: vec![
            Some(mean[STEPS].sqrt()),
            Some(measured),
            Some(expected),
            Some(100.0 * (measured / expected - 1.0)),
        ],
        curve: mean
            .iter()
            .enumerate()
            .map(|(i, &m)| (i as f64 * dt, m))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_balls_spread_as_einstein_says() {
        // A ball of 0.5 µm in water at 20 °C: 0.429 µm²/s.
        let o = run(&[500.0, 20.0, 1.0, 10.0, 20_000.0, 1.0], &mut Rng::of("a"));
        assert!((o.out[2].unwrap() - 0.429).abs() < 0.001, "{:?}", o.out);
        // The mean of 20 000 squares of a plane walk is within 0.7 % one time in three.
        assert!(o.out[3].unwrap().abs() < 2.5, "{:?}", o.out);
    }
}
