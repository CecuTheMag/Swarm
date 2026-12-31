//! Images made by the swarm (spec 0028): one unit is one prompt, drawn whole by a device
//! that holds the image model. Pictures of one unit from two graphics cards differ in
//! their last bits; they agree when their 64×64 grey copies differ by at most the model's
//! measured tolerance on average.

use super::Template;
use base64::{Engine, engine::general_purpose::STANDARD};
use protocol::templates::img::{
    CATALOG, COMPARE_SIDE, ID, Image, JobParams, JobResult, MAX_PNG_BYTES, MAX_PROMPT_BYTES,
    MAX_PROMPTS, MAX_SIDE, MAX_STEPS, MIN_SIDE, Model, UnitOutput, UnitParams, VERSION, model,
    needs,
};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub struct Img;

fn parse<T: serde::de::DeserializeOwned>(v: &Value, what: &str) -> Result<T, String> {
    serde_json::from_value(v.clone()).map_err(|e| format!("invalid {what}: {e}"))
}

fn to_value<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).expect("plain structs always serialize")
}

/// The catalog model a job or unit names.
pub fn job_model(params: &Value) -> Option<&'static Model> {
    params.get("model")?.as_str().and_then(model)
}

const EXTRA_ARGS: &str = "<sd_cpp_extra_args>";

fn check_side(what: &str, side: u32) -> Result<(), String> {
    if !(MIN_SIDE..=MAX_SIDE).contains(&side) || !side.is_multiple_of(64) {
        return Err(format!(
            "{what} must be a multiple of 64 from {MIN_SIDE} to {MAX_SIDE}"
        ));
    }
    Ok(())
}

/// The picture's PNG bytes from an output.
pub fn png_of(output: &Value) -> Result<Vec<u8>, String> {
    let o: UnitOutput = parse(output, "output")?;
    if o.png.len() > MAX_PNG_BYTES.div_ceil(3) * 4 {
        return Err(format!("the image is over {MAX_PNG_BYTES} bytes"));
    }
    STANDARD
        .decode(o.png.as_bytes())
        .map_err(|e| format!("the image is not base64: {e}"))
}

/// A PNG's size and its grey copy, `COMPARE_SIDE` square, each cell the mean luminance
/// of its block. The decoder's memory is bounded by the largest picture a unit may ask.
pub fn grey(png: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let limits = png::Limits {
        bytes: (MAX_SIDE * MAX_SIDE * 8) as usize,
    };
    let mut decoder = png::Decoder::new_with_limits(std::io::Cursor::new(png), limits);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| format!("not a PNG: {e}"))?;
    let (width, height) = {
        let info = reader.info();
        (info.width, info.height)
    };
    if width > MAX_SIDE || height > MAX_SIDE || width < COMPARE_SIDE || height < COMPARE_SIDE {
        return Err(format!("the image is {width}×{height}"));
    }
    let mut buf = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or("the image is too large")?
    ];
    let frame = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("a broken PNG: {e}"))?;
    let channels = match frame.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return Err("an indexed PNG was not expanded".into()),
    };
    let side = COMPARE_SIDE as usize;
    let (w, h) = (width as usize, height as usize);
    let mut sums = vec![0u64; side * side];
    let mut counts = vec![0u64; side * side];
    for y in 0..h {
        let row = &buf[y * frame.line_size..];
        let cy = y * side / h;
        for x in 0..w {
            let p = &row[x * channels..x * channels + channels];
            let luma = if channels >= 3 {
                (299 * u64::from(p[0]) + 587 * u64::from(p[1]) + 114 * u64::from(p[2])) / 1000
            } else {
                u64::from(p[0])
            };
            let cell = cy * side + x * side / w;
            sums[cell] += luma;
            counts[cell] += 1;
        }
    }
    let cells = sums
        .iter()
        .zip(&counts)
        .map(|(s, c)| (s / (*c).max(1)) as u8)
        .collect();
    Ok((width, height, cells))
}

/// The mean absolute difference of two grey copies, from 0 (the same) to 1.
pub fn difference(a: &[u8], b: &[u8]) -> f64 {
    let total: u64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| u64::from(x.abs_diff(*y)))
        .sum();
    total as f64 / (a.len().max(1) as f64 * 255.0)
}

impl Template for Img {
    fn id(&self) -> &'static str {
        ID
    }

    fn version(&self) -> u32 {
        VERSION
    }

    /// The catalog: the models by their files' hashes and the pinned sd-server build.
    fn kernel_source(&self) -> Option<&'static str> {
        Some(CATALOG)
    }

    fn split(&self, params: &Value) -> Result<Vec<Value>, String> {
        let p: JobParams = parse(params, "params")?;
        let m = model(&p.model).ok_or_else(|| format!("unknown model {:?}", p.model))?;
        if p.prompts.is_empty() || p.prompts.len() > MAX_PROMPTS {
            return Err(format!("a job needs 1 to {MAX_PROMPTS} prompts"));
        }
        for (i, prompt) in p.prompts.iter().enumerate() {
            if prompt.trim().is_empty() || prompt.len() > MAX_PROMPT_BYTES {
                return Err(format!("prompt {} is 1 to {MAX_PROMPT_BYTES} bytes", i + 1));
            }
        }
        if p.negative
            .as_ref()
            .is_some_and(|n| n.len() > MAX_PROMPT_BYTES)
        {
            return Err(format!(
                "the negative prompt is over {MAX_PROMPT_BYTES} bytes"
            ));
        }
        // The image server reads settings written into a prompt under this tag, which
        // would pass the limits below (and MAX_STEPS).
        if p.prompts
            .iter()
            .chain(p.negative.iter())
            .any(|t| t.contains(EXTRA_ARGS))
        {
            return Err(format!("a prompt may not hold {EXTRA_ARGS:?}"));
        }
        let (width, height) = (p.width.unwrap_or(m.width), p.height.unwrap_or(m.height));
        check_side("the width", width)?;
        check_side("the height", height)?;
        let steps = p.steps.unwrap_or(m.steps);
        if !(1..=MAX_STEPS).contains(&steps) {
            return Err(format!("steps from 1 to {MAX_STEPS}"));
        }
        Ok(p.prompts
            .into_iter()
            .enumerate()
            .map(|(i, prompt)| {
                to_value(&UnitParams {
                    model: p.model.clone(),
                    index: i as u32,
                    prompt,
                    negative: p.negative.clone(),
                    width,
                    height,
                    steps,
                    cfg_scale: m.cfg_scale,
                    sampler: m.sampler.clone(),
                    seed: u64::from(p.seed) + i as u64,
                })
            })
            .collect())
    }

    fn needs(&self, params: &Value) -> Option<String> {
        params.get("model")?.as_str().map(needs)
    }

    fn test_only(&self, params: &Value) -> bool {
        job_model(params).is_some_and(|m| m.test)
    }

    fn validate_output(&self, unit_params: &Value, output: &Value) -> Result<(), String> {
        let u: UnitParams = parse(unit_params, "unit params")?;
        let png = png_of(output)?;
        if png.len() > MAX_PNG_BYTES {
            return Err(format!("the image is over {MAX_PNG_BYTES} bytes"));
        }
        let (w, h, _) = grey(&png)?;
        if (w, h) != (u.width, u.height) {
            return Err(format!(
                "the image is {w}×{h}, not the {}×{} asked",
                u.width, u.height
            ));
        }
        Ok(())
    }

    fn agree(&self, unit_params: &Value, a: &Value, b: &Value) -> bool {
        let Some(m) = job_model(unit_params) else {
            return false;
        };
        let copy = |o: &Value| png_of(o).and_then(|p| grey(&p)).ok();
        match (copy(a), copy(b)) {
            (Some((wa, ha, ga)), Some((wb, hb, gb))) => {
                (wa, ha) == (wb, hb) && difference(&ga, &gb) <= m.tolerance
            }
            _ => false,
        }
    }

    fn aggregate(&self, job_params: &Value, outputs: &[Value]) -> Result<Value, String> {
        let p: JobParams = parse(job_params, "params")?;
        let images = outputs
            .iter()
            .zip(p.prompts)
            .enumerate()
            .map(|(i, (o, prompt))| {
                let png = png_of(o)?;
                Ok(Image {
                    index: i as u32,
                    prompt,
                    sha256: hex::encode(Sha256::digest(&png)),
                    bytes: png.len() as u32,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(to_value(&JobResult { images }))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;

    /// A PNG of `w`×`h` drawn by `f(x, y) -> rgb`.
    pub fn png(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut e = png::Encoder::new(&mut out, w, h);
            e.set_color(png::ColorType::Rgb);
            e.set_depth(png::BitDepth::Eight);
            let mut writer = e.write_header().unwrap();
            let mut data = Vec::with_capacity((w * h * 3) as usize);
            for y in 0..h {
                for x in 0..w {
                    data.extend_from_slice(&f(x, y));
                }
            }
            writer.write_image_data(&data).unwrap();
        }
        out
    }

    fn output(png: &[u8]) -> Value {
        json!({ "png": STANDARD.encode(png) })
    }

    fn unit(w: u32, h: u32) -> Value {
        json!({"model": "test-sketch", "index": 0, "prompt": "a cat", "width": w, "height": h,
               "steps": 4, "cfg_scale": 1.0, "sampler": "euler", "seed": 7})
    }

    fn scene(x: u32, y: u32) -> [u8; 3] {
        [(x % 256) as u8, (y % 256) as u8, ((x + y) / 4 % 256) as u8]
    }

    #[test]
    fn a_job_becomes_one_unit_per_prompt_with_its_own_seed() {
        let units = Img
            .split(&json!({"model": "test-sketch", "prompts": ["a cat", "a dog"], "seed": 10}))
            .unwrap();
        assert_eq!(units.len(), 2);
        assert_eq!(units[1]["seed"], 11);
        assert_eq!(units[1]["index"], 1);
        assert_eq!(
            (units[0]["width"].as_u64(), units[0]["steps"].as_u64()),
            (Some(256), Some(4))
        );
        assert_eq!(Img.needs(&units[0]).as_deref(), Some("img:test-sketch"));
        assert!(Img.test_only(&units[0]));
        for bad in [
            json!({"model": "nope", "prompts": ["x"]}),
            json!({"model": "test-sketch", "prompts": []}),
            json!({"model": "test-sketch", "prompts": [" "]}),
            json!({"model": "test-sketch", "prompts": ["x"], "width": 300}),
            json!({"model": "test-sketch", "prompts": ["x"], "height": 2048}),
            json!({"model": "test-sketch", "prompts": ["x"], "steps": 0}),
            json!({"model": "test-sketch", "prompts": ["x"], "extra": 1}),
        ] {
            assert!(Img.split(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_prompt_cannot_carry_the_servers_own_settings() {
        let hidden = "a cat <sd_cpp_extra_args>{\"steps\": 9999}</sd_cpp_extra_args>";
        for params in [
            json!({"model": "test-sketch", "prompts": [hidden]}),
            json!({"model": "test-sketch", "prompts": ["a cat"], "negative": hidden}),
        ] {
            assert!(Img.split(&params).is_err());
        }
    }

    #[test]
    fn an_image_must_be_a_png_of_the_size_asked() {
        let good = png(256, 256, scene);
        assert!(Img.validate_output(&unit(256, 256), &output(&good)).is_ok());
        let e = Img
            .validate_output(&unit(512, 256), &output(&good))
            .unwrap_err();
        assert!(e.contains("not the 512×256"), "{e}");
        assert!(
            Img.validate_output(&unit(256, 256), &json!({"png": "!!"}))
                .is_err()
        );
        assert!(
            Img.validate_output(&unit(256, 256), &output(b"not a png"))
                .is_err()
        );
        assert!(
            Img.validate_output(&unit(256, 256), &json!({"png": "", "x": 1}))
                .is_err()
        );
        // A picture larger than any unit may ask is refused from its header.
        let huge = png(2048, 64, |_, _| [0, 0, 0]);
        assert!(grey(&huge).is_err());
    }

    #[test]
    fn close_pictures_agree_and_other_pictures_do_not() {
        let u = unit(256, 256);
        let a = output(&png(256, 256, scene));
        // The last bits differ, as between two graphics cards.
        let near = output(&png(256, 256, |x, y| {
            let [r, g, b] = scene(x, y);
            let d = ((x * 7 + y * 13) % 5) as u8;
            [r.saturating_add(d), g.saturating_sub(d), b ^ (d & 1)]
        }));
        let other = output(&png(256, 256, |x, y| scene(y + 40, x)));
        let small = output(&png(128, 128, |x, y| scene(x * 2, y * 2)));
        assert!(Img.agree(&u, &a, &a));
        assert!(Img.agree(&u, &a, &near));
        assert!(!Img.agree(&u, &a, &other));
        assert!(!Img.agree(&u, &a, &small));
        assert!(!Img.agree(&u, &a, &json!({"png": "garbage"})));
        let (_, _, ga) = grey(&png(256, 256, scene)).unwrap();
        let (_, _, gb) = grey(&png(256, 256, |x, y| scene(y + 40, x))).unwrap();
        assert_eq!(ga.len(), 64 * 64);
        assert_eq!(difference(&ga, &ga), 0.0);
        assert!(difference(&ga, &gb) > 0.1);
    }

    #[test]
    fn the_result_lists_each_image_by_hash_in_prompt_order() {
        let p = json!({"model": "test-sketch", "prompts": ["a", "b"]});
        let (i0, i1) = (png(256, 256, scene), png(256, 256, |x, y| scene(y, x)));
        let r: JobResult =
            serde_json::from_value(Img.aggregate(&p, &[output(&i0), output(&i1)]).unwrap())
                .unwrap();
        assert_eq!(r.images.len(), 2);
        assert_eq!(r.images[1].prompt, "b");
        assert_eq!(r.images[0].sha256, hex::encode(Sha256::digest(&i0)));
        assert_eq!(r.images[1].bytes as usize, i1.len());
    }
}
