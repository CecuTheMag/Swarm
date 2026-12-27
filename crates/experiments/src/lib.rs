//! Ready experiments for a class (spec 0063): the same calculation with many settings, a row
//! of settings to a unit.
//!
//! A row goes in as text, `ising;2.27;0;40;5000;1`: the experiment, then its settings in
//! order. JSON comes out, with the row in it: `{"experiment", "in", "out", "curve": [xs, ys]}`,
//! or `{"error"}`. The input `?` answers with every experiment's settings and limits.
//!
//! Chance is drawn from the row's own text, so a row gives the same result on every device.

mod epidemic;
mod ising;
mod particles;
mod pendulum;
mod rng;
mod savings;

use rng::Rng;
use std::fmt::Write;

/// A setting of an experiment and the values it may have.
pub struct Setting {
    pub key: &'static str,
    pub min: f64,
    pub max: f64,
    pub whole: bool,
}

const fn real(key: &'static str, min: f64, max: f64) -> Setting {
    Setting {
        key,
        min,
        max,
        whole: false,
    }
}

const fn whole(key: &'static str, min: f64, max: f64) -> Setting {
    Setting {
        key,
        min,
        max,
        whole: true,
    }
}

/// What a run gives: a number for each of the experiment's outputs (none if it has no
/// meaning there) and a curve.
pub struct Outcome {
    pub out: Vec<Option<f64>>,
    pub curve: Vec<(f64, f64)>,
}

pub struct Experiment {
    pub id: &'static str,
    pub settings: &'static [Setting],
    pub outputs: &'static [&'static str],
    /// Settings whose product says how long a run takes, and the most it may be.
    pub work: &'static [usize],
    pub max_work: f64,
    pub run: fn(&[f64], &mut Rng) -> Outcome,
}

pub const EXPERIMENTS: [&Experiment; 5] = [
    &epidemic::EPIDEMIC,
    &pendulum::PENDULUM,
    &particles::PARTICLES,
    &ising::ISING,
    &savings::SAVINGS,
];

/// The result of the row `text`, or why it has none.
pub fn result(text: &str) -> Result<(&'static Experiment, Vec<f64>, Outcome), String> {
    let mut parts = text.trim().split(';');
    let id = parts.next().unwrap_or_default();
    let e = EXPERIMENTS
        .into_iter()
        .find(|e| e.id == id)
        .ok_or_else(|| format!("no experiment {id:?}"))?;
    let values = parts
        .map(|p| p.parse::<f64>().map_err(|_| format!("{p:?} is no number")))
        .collect::<Result<Vec<_>, _>>()?;
    if values.len() != e.settings.len() {
        return Err(format!(
            "{} settings, {id} has {}",
            values.len(),
            e.settings.len()
        ));
    }
    for (s, &v) in e.settings.iter().zip(&values) {
        // Written so that a NaN is refused too.
        if !(s.min..=s.max).contains(&v) {
            return Err(format!("{} must be from {} to {}", s.key, s.min, s.max));
        }
        if s.whole && v.fract() != 0.0 {
            return Err(format!("{} must be a whole number", s.key));
        }
    }
    if e.work.iter().map(|&i| values[i]).product::<f64>() > e.max_work {
        let names: Vec<_> = e.work.iter().map(|&i| e.settings[i].key).collect();
        return Err(format!(
            "{} may be at most {}",
            names.join(" × "),
            e.max_work
        ));
    }
    let outcome = (e.run)(&values, &mut Rng::of(text.trim()));
    Ok((e, values, outcome))
}

/// Six significant digits: more would be noise, and a chart of 200 points stays small.
fn number(out: &mut String, v: f64) {
    if !v.is_finite() {
        out.push_str("null");
        return;
    }
    let short: f64 = format!("{v:.5e}").parse().expect("a number just written");
    // Adding 0 makes −0 a plain 0.
    let _ = write!(out, "{}", short + 0.0);
}

fn list(out: &mut String, values: impl Iterator<Item = Option<f64>>) {
    out.push('[');
    for (i, v) in values.enumerate() {
        if i > 0 {
            out.push(',');
        }
        number(out, v.unwrap_or(f64::NAN));
    }
    out.push(']');
}

fn described() -> String {
    let mut out = String::from("[");
    for (i, e) in EXPERIMENTS.into_iter().enumerate() {
        let comma = if i > 0 { "," } else { "" };
        let _ = write!(out, "{comma}{{\"id\":\"{}\",\"settings\":[", e.id);
        for (i, s) in e.settings.iter().enumerate() {
            let comma = if i > 0 { "," } else { "" };
            let _ = write!(
                out,
                "{comma}{{\"key\":\"{}\",\"min\":{},\"max\":{},\"whole\":{}}}",
                s.key, s.min, s.max, s.whole
            );
        }
        let _ = write!(
            out,
            "],\"outputs\":{:?},\"work\":{:?},\"maxWork\":{}}}",
            e.outputs, e.work, e.max_work
        );
    }
    out.push(']');
    out
}

pub fn run(input: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(input);
    if text.trim() == "?" {
        return described().into_bytes();
    }
    let mut out = String::new();
    match result(&text) {
        Ok((e, values, o)) => {
            let _ = write!(out, "{{\"experiment\":\"{}\",\"in\":[", e.id);
            for (i, v) in values.iter().enumerate() {
                let _ = write!(out, "{}{v}", if i > 0 { "," } else { "" });
            }
            out.push_str("],\"out\":");
            list(&mut out, o.out.into_iter());
            out.push_str(",\"curve\":[");
            list(&mut out, o.curve.iter().map(|p| Some(p.0)));
            out.push(',');
            list(&mut out, o.curve.iter().map(|p| Some(p.1)));
            out.push_str("]}");
        }
        Err(why) => {
            let _ = write!(out, "{{\"error\":{why:?}}}");
        }
    }
    out.into_bytes()
}

#[cfg(target_arch = "wasm32")]
#[allow(unsafe_code)]
mod exports {
    swarm_program::program!(super::run);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn json(input: &str) -> Value {
        serde_json::from_slice(&run(input.as_bytes())).expect("JSON")
    }

    #[test]
    fn a_row_comes_back_with_its_results_and_the_same_each_time() {
        let row = "ising;2.27;0;10;100;1";
        let r = json(row);
        assert_eq!(r["experiment"], "ising");
        assert_eq!(r["in"], serde_json::json!([2.27, 0, 10, 100, 1]));
        assert_eq!(
            r["out"].as_array().unwrap().len(),
            ising::ISING.outputs.len()
        );
        assert_eq!(r["curve"][0].as_array().unwrap().len(), 100);
        assert_eq!(run(row.as_bytes()), run(row.as_bytes()));
        assert_ne!(json("ising;2.27;0;10;100;2")["out"], r["out"]);
    }

    #[test]
    fn rows_out_of_limits_are_refused_with_a_reason() {
        for (row, why) in [
            ("", "no experiment"),
            ("volcano;1", "no experiment"),
            ("ising;2.27;0;40;5000", "4 settings, ising has 5"),
            ("ising;x;0;40;5000;1", "no number"),
            ("ising;NaN;0;40;5000;1", "temperature must be"),
            ("ising;2;0;40.5;5000;1", "side must be a whole"),
            ("ising;2;0;1000;5000;1", "side must be from"),
            ("ising;2;0;200;20000;1", "at most"),
            ("ising;2;\"\n;40;5000;1", "no number"),
        ] {
            let r = json(row);
            let error = r["error"].as_str().unwrap_or_else(|| panic!("{row}: {r}"));
            assert!(error.contains(why), "{row}: {error}");
        }
    }

    #[test]
    fn every_experiment_describes_itself_and_runs_at_its_limits() {
        let all = json("?");
        assert_eq!(all.as_array().unwrap().len(), EXPERIMENTS.len());
        for e in EXPERIMENTS {
            for pick in [|s: &Setting| s.min, |s: &Setting| s.max] {
                let mut values: Vec<f64> = e.settings.iter().map(pick).collect();
                // The longest run allowed would take a debug build minutes.
                let work: f64 = e.work.iter().map(|&i| values[i]).product();
                if work > e.max_work / 100.0 {
                    for &i in e.work {
                        values[i] = e.settings[i].min;
                    }
                }
                let row: Vec<_> = values.iter().map(f64::to_string).collect();
                let r = json(&format!("{};{}", e.id, row.join(";")));
                let out = r["out"]
                    .as_array()
                    .unwrap_or_else(|| panic!("{}: {r}", e.id));
                assert_eq!(out.len(), e.outputs.len(), "{}", e.id);
            }
        }
    }
}
