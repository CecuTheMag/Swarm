//! Spoils JSON that was right, for the tests that send rubbish (spec 0056).

use base64::{Engine, engine::general_purpose::STANDARD};
use coordinator::templates;
use protocol::templates as kinds;
use serde_json::{Value, json};

pub fn number(name: &str, otherwise: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(otherwise)
}

pub fn rng() -> fastrand::Rng {
    let seed = number("SWARM_RUBBISH_SEED", 56);
    println!("SWARM_RUBBISH_SEED={seed}");
    fastrand::Rng::with_seed(seed)
}

fn any_number(rng: &mut fastrand::Rng) -> Value {
    let edges = [
        json!(0),
        json!(-1),
        json!(1),
        json!(255),
        json!(65_535),
        json!(65_536),
        json!(i32::MAX),
        json!(u32::MAX),
        json!(u64::from(u32::MAX) + 1),
        json!(1_u64 << 53),
        json!(i64::MIN),
        json!(i64::MAX),
        json!(u64::MAX),
        json!(0.5),
        json!(-0.0),
        json!(1e-320),
        json!(3.5e38),
        json!(-1.7e308),
    ];
    rng.choice(edges).unwrap()
}

fn any_text(rng: &mut fastrand::Rng, old: &str) -> String {
    match rng.u8(..12) {
        0 => String::new(),
        1 => format!("\0{old}"),
        2 => "🐝".repeat(rng.usize(1..2_000)),
        3 => "x".repeat(rng.usize(1..200_000)),
        4 => "../../etc/passwd".into(),
        5 => STANDARD.encode(vec![0xFF; rng.usize(0..4_000)]),
        // Not-a-numbers, for whoever reads four bytes as a float.
        6 => STANDARD.encode([0x00, 0x00, 0xC0, 0x7F].repeat(rng.usize(1..2_000))),
        7 => old.chars().take(old.chars().count() / 2).collect(),
        8 => format!("{old}{old}"),
        9 => old.chars().rev().collect(),
        10 => format!("{old}="),
        _ => {
            let mut bytes = old.as_bytes().to_vec();
            if let Some(b) = rng.choice(&mut bytes) {
                *b = rng.u8(32..127);
            }
            String::from_utf8_lossy(&bytes).into_owned()
        }
    }
}

/// Spoils one place in `v`, chosen on a walk from its root.
fn spoil(v: &mut Value, rng: &mut fastrand::Rng) {
    if rng.u8(..12) == 0 {
        *v = match rng.u8(..6) {
            0 => Value::Null,
            1 => json!(rng.bool()),
            2 => json!([]),
            3 => json!({}),
            4 => (0..100).fold(json!(1), |inner, _| json!([inner])),
            _ => any_number(rng),
        };
        return;
    }
    match v {
        Value::Object(fields) => {
            let keys: Vec<String> = fields.keys().cloned().collect();
            let Some(key) = rng.choice(keys) else {
                fields.insert("extra".into(), json!(1));
                return;
            };
            match rng.u8(..10) {
                0 => {
                    fields.remove(&key);
                }
                1 => {
                    let value = fields[&key].clone();
                    fields.insert(format!("{key}x"), value);
                }
                _ => spoil(&mut fields[&key], rng),
            }
        }
        Value::Array(items) => match rng.u8(..8) {
            0 => {
                items.pop();
            }
            1 if !items.is_empty() => {
                let again = items[rng.usize(..items.len())].clone();
                items.extend(vec![again; rng.usize(1..300)]);
            }
            2 => rng.shuffle(items),
            _ => match rng.choice(items.iter_mut()) {
                Some(item) => spoil(item, rng),
                None => items.push(any_number(rng)),
            },
        },
        Value::String(s) => *s = any_text(rng, s),
        other => *other = any_number(rng),
    }
}

/// A copy of `v` with one to three places spoiled.
pub fn spoiled(v: &Value, rng: &mut fastrand::Rng) -> Value {
    let mut v = v.clone();
    for _ in 0..rng.u8(1..4) {
        spoil(&mut v, rng);
    }
    v
}
fn picture() -> String {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, 256, 256);
    e.set_color(png::ColorType::Rgb);
    let mut w = e.write_header().unwrap();
    w.write_image_data(&vec![90; 256 * 256 * 3]).unwrap();
    w.finish().unwrap();
    STANDARD.encode(out)
}

/// A small job of each kind and what an honest device answers to its first unit. None
/// computes it from the reference kernel.
pub fn jobs() -> Vec<(&'static str, Value, Option<Value>)> {
    let dna = "ACGTTGCA".repeat(20);
    let words = json!({ "text": "да", "tokens": [5, 6], "margins": [1.5, 2.0] });
    let code = templates::chat::models().next().unwrap();
    let test = "def test_a():\n    assert add(1, 2) == 3\n";
    let solution = "def add(a, b):\n    return a + b\n";
    let passed = json!({ "name": "test_a", "outcome": "pass", "message": "" });
    vec![
        (
            "pi",
            json!({ "units": 2, "samples_per_unit": 1024, "seed": 7 }),
            None,
        ),
        (
            "pt",
            sim_worker::pt_job(64, 64, 32, 1, 1, 7)["params"].clone(),
            None,
        ),
        (
            "nn",
            json!({ "dataset": "glyphs", "steps": 60, "hidden": [8], "layers": [1],
                "learning_rate": [0.05], "batch": [16], "seeds": 1, "seed": 9 }),
            None,
        ),
        (
            "tt",
            json!({ "school": timetable::sample::school(3, 4), "iterations": 10_000,
                "searches": 2, "seed": 1 }),
            None,
        ),
        (
            "sw",
            json!({ "alphabet": "dna", "database": format!(">x\n{dna}\n"), "top": 1,
                "queries": [{ "name": "q", "sequence": dna }] }),
            None,
        ),
        (
            "ai",
            json!({ "model": kinds::ai::catalog().models[0].id, "prompts": ["Здравей"],
                "max_new_tokens": 32 }),
            Some(words.clone()),
        ),
        (
            "asr",
            json!({ "model": kinds::asr::catalog().models[0].id, "language": "bg",
                "chunks": [{ "sha256": "a".repeat(64), "start_ms": 0, "ms": 9_000 }] }),
            Some(words),
        ),
        (
            "img",
            json!({ "model": "test-sketch", "prompts": ["къща"], "seed": 5 }),
            Some(json!({ "png": picture() })),
        ),
        (
            "chat",
            json!({ "model": code, "messages": [{ "role": "user", "content": "hi" }] }),
            Some(json!({ "choices": [{ "message": { "content": "x" } }],
                "usage": { "prompt_tokens": 3, "completion_tokens": 1 } })),
        ),
        (
            "code",
            json!({ "model": code, "tasks": [{ "id": "add", "statement": "Write add(a, b).",
                "visible": test, "hidden": "def test_b():\n    assert add(0, 0) == 0\n" }] }),
            Some(json!({ "solution": solution, "rounds": 1, "visible": [passed], "tokens": 9 })),
        ),
        (
            "pytest",
            json!({ "tasks": [{ "id": "add", "solution": solution, "tests": test }] }),
            Some(json!({ "results": [passed], "ended": "exited" })),
        ),
    ]
}
