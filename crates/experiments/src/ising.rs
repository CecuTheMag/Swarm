//! The Ising model of a magnet: a square of small magnets, each pulled by its four neighbours and
//! shaken by the heat (the Metropolis algorithm). Temperature and energy in units of the pull.

use crate::{Experiment, Outcome, real, rng::Rng, whole};

pub const ISING: Experiment = Experiment {
    id: "ising",
    settings: &[
        real("temperature", 0.1, 10.0),
        real("field", -5.0, 5.0),
        whole("side", 4.0, 200.0),
        whole("rounds", 10.0, 100_000.0),
        whole("draw", 1.0, 1_000_000.0),
    ],
    outputs: &["magnetisation", "energy", "heat"],
    work: &[2, 2, 3],
    max_work: 200_000_000.0,
    run,
};

const POINTS: usize = 200;

fn run(v: &[f64], rng: &mut Rng) -> Outcome {
    let (temperature, field) = (v[0], v[1]);
    let (side, rounds) = (v[2] as usize, v[3] as usize);
    let n = side * side;
    let up = if field < 0.0 { -1i32 } else { 1 };
    let mut spins = vec![up; n];
    // The chance to turn a magnet: by itself up or down, and by its neighbours' sum.
    let turn = |s: i32, around: i32| 2.0 * f64::from(s) * (f64::from(around) + field);
    let chance: Vec<f64> = (0..18)
        .map(|k| (-turn(k / 9 * 2 - 1, k % 9 - 4) / temperature).exp())
        .collect();
    let mut total = i64::from(up) * n as i64;
    let mut energy = -2.0 * n as f64 - field * total as f64;
    // The first fifth lets the magnet forget how it began.
    let settled = rounds / 5;
    let (mut m_sum, mut e_sum, mut e2_sum) = (0.0, 0.0, 0.0);
    let mut curve = Vec::with_capacity(POINTS);
    for round in 0..rounds {
        for _ in 0..n {
            let at = rng.below(n);
            let (row, col) = (at / side, at % side);
            let around = spins[row * side + (col + 1) % side]
                + spins[row * side + (col + side - 1) % side]
                + spins[(row + 1) % side * side + col]
                + spins[(row + side - 1) % side * side + col];
            let s = spins[at];
            let p = chance[((s + 1) / 2 * 9 + around + 4) as usize];
            if p >= 1.0 || rng.uniform() < p {
                spins[at] = -s;
                total -= 2 * i64::from(s);
                energy += turn(s, around);
            }
        }
        let m = total as f64 / n as f64;
        if round >= settled {
            m_sum += m.abs();
            e_sum += energy;
            e2_sum += energy * energy;
        }
        if (round + 1) * POINTS / rounds > round * POINTS / rounds {
            curve.push(((round + 1) as f64, m));
        }
    }
    let count = (rounds - settled) as f64;
    let mean = e_sum / count;
    let spread = (e2_sum / count - mean * mean).max(0.0);
    Outcome {
        out: vec![
            Some(m_sum / count),
            Some(mean / n as f64),
            Some(spread / (temperature * temperature * n as f64)),
        ],
        curve,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cold_magnet_is_as_strong_as_onsager_found() {
        // M = (1 − sinh(2/T)⁻⁴)^(1/8); the energy at T = 2 is −1.7456 for each magnet.
        let o = run(&[2.0, 0.0, 32.0, 3_000.0, 1.0], &mut Rng::of("a"));
        let exact = (1.0 - 1.0f64.sinh().powi(-4)).powf(0.125);
        assert!(
            (o.out[0].unwrap() - exact).abs() < 0.01,
            "{:?} {exact}",
            o.out
        );
        assert!((o.out[1].unwrap() + 1.7456).abs() < 0.01, "{:?}", o.out);
    }

    #[test]
    fn a_hot_one_is_none_and_a_field_makes_one_of_it() {
        let hot = run(&[5.0, 0.0, 32.0, 1_000.0, 1.0], &mut Rng::of("b"));
        assert!(hot.out[0].unwrap() < 0.1, "{:?}", hot.out);
        let down = run(&[5.0, -2.0, 32.0, 200.0, 1.0], &mut Rng::of("b"));
        assert!(down.curve.last().unwrap().1 < -0.4);
        // Magnets that do not feel each other would follow tanh(H/T); these help each other.
        assert!(down.out[0].unwrap() > 0.4f64.tanh());
    }

    #[test]
    fn the_energy_kept_turn_by_turn_is_the_energy() {
        // Alone in the field at a very low temperature nothing turns: −2 − H each.
        let o = run(&[0.1, 1.0, 10.0, 50.0, 1.0], &mut Rng::of("c"));
        assert_eq!(o.out, vec![Some(1.0), Some(-3.0), Some(0.0)]);
    }
}
