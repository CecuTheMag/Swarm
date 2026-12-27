//! An epidemic in a town (the stochastic SIR model, by Gillespie's algorithm): everyone meets
//! everyone; each infection and each recovery is one event, at a random time.

use crate::{Experiment, Outcome, real, rng::Rng, whole};

pub const EPIDEMIC: Experiment = Experiment {
    id: "epidemic",
    settings: &[
        whole("people", 100.0, 100_000.0),
        real("contagion", 0.1, 20.0),
        real("sickDays", 1.0, 60.0),
        real("vaccinated", 0.0, 100.0),
        whole("firstSick", 1.0, 100.0),
        whole("repeats", 1.0, 1_000.0),
        whole("draw", 1.0, 1_000_000.0),
    ],
    outputs: &["everSick", "peak", "peakDay", "diedOut"],
    work: &[0, 5],
    max_work: 20_000_000.0,
    run,
};

/// Days drawn in the curve.
const DAYS: usize = 200;

fn run(v: &[f64], rng: &mut Rng) -> Outcome {
    let (people, recovery) = (v[0], 1.0 / v[2]);
    let infection = v[1] * recovery;
    let first = v[4].min(people);
    let healthy = ((people - first) * (1.0 - v[3] / 100.0)).round();
    let repeats = v[5];
    let (mut ever, mut peak, mut peak_day, mut died_out) = (0.0, 0.0, 0.0, 0.0);
    let mut sick_on = [0.0; DAYS + 1];
    for _ in 0..v[5] as usize {
        let (mut s, mut i, mut t) = (healthy, first, 0.0);
        let (mut most, mut most_at, mut day) = (first, 0.0, 0);
        while i > 0.0 {
            let (catch, recover) = (infection * s * i / people, recovery * i);
            let until = t - (1.0 - rng.uniform()).ln() / (catch + recover);
            // The days that end before the next event end with as many sick as now.
            while day <= DAYS && day as f64 <= until {
                sick_on[day] += i;
                day += 1;
            }
            t = until;
            if rng.uniform() * (catch + recover) < catch {
                s -= 1.0;
                i += 1.0;
                if i > most {
                    (most, most_at) = (i, t);
                }
            } else {
                i -= 1.0;
            }
        }
        let caught = healthy - s;
        ever += caught + first;
        peak += most;
        peak_day += most_at;
        // Fewer than one in twenty of those who could: the disease found no way.
        died_out += f64::from(caught < 0.05 * healthy || healthy == 0.0);
    }
    let share = 100.0 / (people * repeats);
    Outcome {
        out: vec![
            Some(ever * share),
            Some(peak * share),
            Some(peak_day / repeats),
            Some(died_out * 100.0 / repeats),
        ],
        curve: (0..=DAYS).map(|d| (d as f64, sick_on[d] * share)).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_epidemic_ends_at_the_final_size_of_the_equations() {
        // z = 1 − exp(−R₀ z) has the root 0.7968 for R₀ = 2.
        let o = run(
            &[20_000.0, 2.0, 7.0, 0.0, 100.0, 5.0, 1.0],
            &mut Rng::of("a"),
        );
        let ever = o.out[0].unwrap();
        assert!((ever - 79.7).abs() < 1.5, "{ever}");
        // The peak of the equations: 1 − (1 + ln R₀)/R₀ = 15.3 %.
        let peak = o.out[1].unwrap();
        assert!((peak - 15.3).abs() < 1.5, "{peak}");
        assert_eq!(o.out[3], Some(0.0));
    }

    #[test]
    fn enough_vaccinated_people_stop_it() {
        // R₀ = 3 needs two thirds; 80 % leaves 0.6 new cases for each.
        let o = run(
            &[10_000.0, 3.0, 7.0, 80.0, 1.0, 50.0, 1.0],
            &mut Rng::of("b"),
        );
        assert_eq!(o.out[3], Some(100.0));
        assert!(o.out[0].unwrap() < 1.0);
    }

    #[test]
    fn one_sick_person_starts_it_only_sometimes() {
        // With R₀ = 2 the chain of the first sick person ends by itself in half the towns.
        let o = run(
            &[2_000.0, 2.0, 7.0, 0.0, 1.0, 600.0, 1.0],
            &mut Rng::of("c"),
        );
        let died = o.out[3].unwrap();
        assert!((died - 50.0).abs() < 7.0, "{died}");
    }
}
