//! Saving an amount every month when the return is uncertain: many possible futures. A model
//! for a class, no advice about money.

use crate::{Experiment, Outcome, real, rng::Rng, whole};

pub const SAVINGS: Experiment = Experiment {
    id: "savings",
    settings: &[
        real("monthly", 1.0, 1_000_000.0),
        whole("years", 1.0, 60.0),
        real("yearly", -20.0, 50.0),
        real("swing", 0.0, 100.0),
        real("inflation", 0.0, 50.0),
        whole("futures", 100.0, 100_000.0),
        whole("draw", 1.0, 1_000_000.0),
    ],
    outputs: &["paid", "middle", "bad", "good", "below"],
    work: &[1, 5],
    max_work: 1_000_000.0,
    run,
};

fn run(v: &[f64], rng: &mut Rng) -> Outcome {
    let years = v[1] as usize;
    // Of the yearly mean and swing, those of the logarithm of a month's growth.
    let mean = 1.0 + v[2] / 100.0;
    let spread = (1.0 + (v[3] / 100.0 / mean).powi(2)).ln();
    let (drift, swing) = ((mean.ln() - spread / 2.0) / 12.0, (spread / 12.0).sqrt());
    // In money of today: prices grow too, and so does the amount put aside.
    let prices = (1.0 + v[4] / 100.0).ln() / 12.0;
    let mut ends = Vec::with_capacity(v[5] as usize);
    let mut by_year = vec![0.0; years + 1];
    for _ in 0..v[5] as usize {
        let mut money = 0.0;
        for year in &mut by_year[1..] {
            for _ in 0..6 {
                let (a, b) = rng.normals();
                for z in [a, b] {
                    money = (money + v[0]) * (drift - prices + swing * z).exp();
                }
            }
            *year += money;
        }
        ends.push(money);
    }
    ends.sort_by(f64::total_cmp);
    let at = |share: f64| ends[((ends.len() - 1) as f64 * share).round() as usize];
    let paid = v[0] * 12.0 * years as f64;
    let below = ends.partition_point(|&e| e < paid);
    Outcome {
        out: vec![
            Some(paid),
            Some(at(0.5)),
            Some(at(0.1)),
            Some(at(0.9)),
            Some(100.0 * below as f64 / ends.len() as f64),
        ],
        curve: by_year
            .iter()
            .enumerate()
            .map(|(y, &sum)| (y as f64, sum / v[5]))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_chance_it_is_the_sum_of_the_series() {
        let o = run(&[100.0, 10.0, 6.0, 0.0, 0.0, 100.0, 1.0], &mut Rng::of("a"));
        let month = 1.06f64.powf(1.0 / 12.0);
        let sum = 100.0 * month * (month.powi(120) - 1.0) / (month - 1.0);
        for k in 1..4 {
            assert!((o.out[k].unwrap() / sum - 1.0).abs() < 1e-9);
        }
        assert_eq!((o.out[0], o.out[4]), (Some(12_000.0), Some(0.0)));
    }

    #[test]
    fn chance_leaves_the_mean_and_spreads_the_ends() {
        let calm = run(&[100.0, 20.0, 6.0, 0.0, 2.0, 100.0, 1.0], &mut Rng::of("b"));
        let wild = run(
            &[100.0, 20.0, 6.0, 15.0, 2.0, 20_000.0, 1.0],
            &mut Rng::of("b"),
        );
        let last = |o: &Outcome| o.curve.last().unwrap().1;
        assert!((last(&wild) / last(&calm) - 1.0).abs() < 0.02);
        let [bad, middle, good] = [2, 1, 3].map(|k| wild.out[k].unwrap());
        assert!(bad < middle && middle < last(&calm) && last(&calm) < good);
    }
}
