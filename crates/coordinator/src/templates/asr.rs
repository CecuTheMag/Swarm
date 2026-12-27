//! Speech to text on the swarm (spec 0036): one unit is a piece of a recording, at most
//! 30 s, transcribed by a whole Whisper model in a device's browser. Decoding is greedy,
//! so two devices are compared by the near-tie rule of language models (spec 0017).

use super::{Template, ai};
use protocol::templates::asr::{
    CATALOG, ID, JobParams, JobResult, LANGUAGES, MAX_CHUNK_BYTES, MAX_CHUNKS, MAX_TERMS,
    MAX_TOKENS, Model, SAMPLE_RATE, Segment, UnitOutput, UnitParams, VERSION, model,
};
use serde_json::Value;

pub struct Asr;

const MAX_NAME_BYTES: usize = 200;

fn parse<T: serde::de::DeserializeOwned>(v: &Value, what: &str) -> Result<T, String> {
    serde_json::from_value(v.clone()).map_err(|e| format!("invalid {what}: {e}"))
}

fn to_value<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).expect("plain structs always serialize")
}

fn job_model(params: &Value) -> Option<&'static Model> {
    params.get("model")?.as_str().and_then(model)
}

impl Template for Asr {
    fn id(&self) -> &'static str {
        ID
    }

    fn version(&self) -> u32 {
        VERSION
    }

    fn kernel_source(&self) -> Option<&'static str> {
        Some(CATALOG)
    }

    fn split(&self, params: &Value) -> Result<Vec<Value>, String> {
        let p: JobParams = parse(params, "params")?;
        if model(&p.model).is_none() {
            return Err(format!("unknown model {:?}", p.model));
        }
        if !LANGUAGES.contains(&p.language.as_str()) {
            return Err(format!("the language is one of {}", LANGUAGES.join(", ")));
        }
        if p.name.as_ref().is_some_and(|n| n.len() > MAX_NAME_BYTES) {
            return Err(format!("the name is over {MAX_NAME_BYTES} bytes"));
        }
        if let Some(terms) = &p.terms {
            if terms.chars().count() > MAX_TERMS {
                return Err(format!("names and terms of at most {MAX_TERMS} characters"));
            }
            // Would be read as the model's own marks, not as words.
            if terms.contains("<|") {
                return Err("names and terms are plain words".into());
            }
        }
        if p.chunks.is_empty() || p.chunks.len() > MAX_CHUNKS {
            return Err(format!("a recording has 1 to {MAX_CHUNKS} pieces"));
        }
        let mut end = 0u64;
        for (i, c) in p.chunks.iter().enumerate() {
            if c.sha256.len() != 64 || !c.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(format!("piece {}: not a SHA-256", i + 1));
            }
            let longest = MAX_CHUNK_BYTES as u32 / (SAMPLE_RATE / 1000);
            if c.ms == 0 || c.ms > longest {
                return Err(format!("piece {} is 1 to {longest} ms long", i + 1));
            }
            if u64::from(c.start_ms) < end {
                return Err(format!("piece {} starts before the last one ends", i + 1));
            }
            end = u64::from(c.start_ms) + u64::from(c.ms);
        }
        Ok(p.chunks
            .into_iter()
            .map(|c| {
                to_value(&UnitParams {
                    model: p.model.clone(),
                    language: p.language.clone(),
                    audio: c.sha256,
                    ms: c.ms,
                    terms: p.terms.clone().filter(|t| !t.trim().is_empty()),
                })
            })
            .collect())
    }

    fn min_gpu_buffer(&self, params: &Value) -> Option<u64> {
        job_model(params)?.min_gpu_buffer
    }

    fn test_only(&self, params: &Value) -> bool {
        job_model(params).is_some_and(|m| m.test)
    }

    fn validate_output(&self, unit_params: &Value, output: &Value) -> Result<(), String> {
        let _: UnitParams = parse(unit_params, "unit params")?;
        ai::check_tokens(output, MAX_TOKENS)
    }

    fn agree(&self, _unit_params: &Value, a: &Value, b: &Value) -> bool {
        ai::same_answer(a, b)
    }

    fn aggregate(&self, job_params: &Value, outputs: &[Value]) -> Result<Value, String> {
        let p: JobParams = parse(job_params, "params")?;
        if outputs.len() != p.chunks.len() {
            return Err(format!(
                "expected {} outputs, got {}",
                p.chunks.len(),
                outputs.len()
            ));
        }
        let segments = p
            .chunks
            .iter()
            .zip(outputs)
            .map(|(c, o)| {
                let o: UnitOutput = parse(o, "output")?;
                Ok(Segment {
                    start_ms: c.start_ms,
                    ms: c.ms,
                    text: o.text.trim().to_owned(),
                })
            })
            .collect::<Result<_, String>>()?;
        Ok(to_value(&JobResult {
            model: p.model,
            language: p.language,
            segments,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::templates::{ai::NEAR_TIE, asr::catalog};
    use serde_json::json;

    fn chunk(start: u32, ms: u32) -> Value {
        json!({"sha256": "a".repeat(64), "start_ms": start, "ms": ms})
    }

    fn job(chunks: Vec<Value>) -> Value {
        json!({"model": catalog().models[0].id, "language": "bg", "chunks": chunks})
    }

    fn heard(text: &str, tokens: &[u32], margin: f32) -> Value {
        json!({"text": text, "tokens": tokens, "margins": vec![margin; tokens.len()]})
    }

    #[test]
    fn the_catalog_pins_every_file_and_knows_an_answer() {
        assert!(catalog().models.iter().any(|m| !m.test));
        assert!(catalog().models.iter().any(|m| m.test));
        for m in &catalog().models {
            assert_eq!(m.revision.len(), 40, "{}", m.id);
            assert!(!m.files.is_empty());
            for f in &m.files {
                assert_eq!(f.sha256.len(), 64, "{} {}", m.id, f.path);
                assert!(f.size > 0 && !f.path.contains(".."), "{}", f.path);
            }
            assert!(LANGUAGES.contains(&m.check.language.as_str()));
            let known = json!({"text": "", "tokens": m.check.tokens, "margins": m.check.margins});
            ai::check_tokens(&known, MAX_TOKENS).unwrap_or_else(|e| panic!("{}: {e}", m.id));
            assert!(m.test || m.check.margins.iter().any(|&x| x >= NEAR_TIE));
        }
    }

    #[test]
    fn a_recording_becomes_a_unit_per_piece_and_a_transcript_in_order() {
        let p = job(vec![chunk(0, 25_000), chunk(27_500, 20_000)]);
        let units = Asr.split(&p).unwrap();
        assert_eq!(units.len(), 2);
        assert_eq!(units[1]["ms"], 20_000);
        assert_eq!(units[0]["language"], "bg");
        assert!(units[0].get("terms").is_none());
        let mut named = p.clone();
        named["terms"] = json!("Хаити, Мендоса");
        assert_eq!(Asr.split(&named).unwrap()[1]["terms"], "Хаити, Мендоса");
        let r: JobResult = serde_json::from_value(
            Asr.aggregate(
                &p,
                &[
                    heard(" Добро утро.", &[1, 2], 3.0),
                    heard(" Начало.", &[3], 3.0),
                ],
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(r.segments[0].text, "Добро утро.");
        assert_eq!(
            (r.segments[1].start_ms, r.segments[1].text.as_str()),
            (27_500, "Начало.")
        );
    }

    #[test]
    fn bad_recordings_are_refused() {
        let good = || job(vec![chunk(0, 1000)]);
        let with = |k: &str, v: Value| {
            let mut p = good();
            p[k] = v;
            p
        };
        assert!(Asr.split(&good()).is_ok());
        for bad in [
            with("model", json!("someone/else")),
            with("language", json!("xx")),
            with("chunks", json!([])),
            with("chunks", json!([chunk(0, 0)])),
            with("chunks", json!([chunk(0, 30_001)])),
            with("chunks", json!([chunk(0, 5000), chunk(4000, 1000)])),
            with(
                "chunks",
                json!([{"sha256": "../x", "start_ms": 0, "ms": 10}]),
            ),
            with("name", json!("x".repeat(201))),
            with("terms", json!("я".repeat(301))),
            with("terms", json!("<|endoftext|>")),
            with("extra", json!(1)),
        ] {
            assert!(Asr.split(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn two_devices_may_part_only_at_a_near_tie() {
        let u = json!({});
        let a = heard("едно две", &[5, 6, 7], 2.0);
        assert!(Asr.agree(&u, &a, &a));
        assert!(!Asr.agree(&u, &a, &heard("едно три", &[5, 6, 8], 2.0)));
        let near = |t: &[u32]| heard("x", t, 0.1);
        assert!(Asr.agree(&u, &near(&[5, 6, 7]), &near(&[5, 6, 8])));
        assert!(!Asr.agree(&u, &near(&[5]), &near(&[6])));
    }
}
