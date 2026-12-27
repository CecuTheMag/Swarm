//! One small job of every kind, in a network made for the check.

use crate::{Found, Options, Report, Visitor, parsed};
use base64::{Engine, engine::general_purpose::STANDARD};
use kernels::pi::{UnitParams as PiUnit, count_inside};
use programs::fixtures::{fnv, fnv_of};
use protocol::{
    JobOutputs, JobStatus, JobSummary, ProgramSummary,
    api::{CreatedApiKey, NetworkView, Role},
    templates::{ai, asr, chat, code, img, nn, pi, program, pt, pytest, sw, tt},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sim_worker::{Options as Device, Writer, stand_in_answer};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use timetable::Problem;
use uuid::Uuid;

/// The check's own network. One left by a run that was cut off is deleted by the next.
pub const NETWORK: &str = "Нощна проверка";

/// The kinds of job checked here. A test compares them with the coordinator's, so a new
/// kind cannot be forgotten.
pub const KINDS: [&str; 12] = [
    pi::ID,
    pt::ID,
    nn::ID,
    program::ID,
    tt::ID,
    ai::ID,
    sw::ID,
    pytest::ID,
    code::ID,
    chat::ID,
    img::ID,
    asr::ID,
];

/// Two must agree; the third steps in when a connection breaks.
const DEVICES: usize = 3;

const ADD: &str = "def add(a, b):\n    return a + b\n";
const TEST_ADD: &str = "def test_add():\n    assert add(2, 3) == 5\n";

struct Lab<'a> {
    owner: &'a Visitor,
    id: Uuid,
    patience: Duration,
}

pub(crate) async fn run(o: &Options, owner: &Visitor, ai_on: bool, report: &mut Report) {
    let mut network = None;
    let made = report
        .check("a network for the check", async {
            delete_old(owner).await?;
            let n: NetworkView = parsed(
                owner
                    .post("/api/networks", &json!({ "name": NETWORK }))
                    .await?,
            )
            .await?;
            // Stand-ins must never answer for another network's jobs.
            if n.lend_idle {
                return Err("new networks lend their devices to the public one".into());
            }
            network = Some(n);
            Ok(String::new())
        })
        .await;
    let Some(network) = network.filter(|_| made) else {
        return;
    };

    let code_model = code_model();
    let image_model = img::catalog().models.iter().find(|m| !m.test);
    let devices: Vec<_> = (0..DEVICES)
        .map(|_| {
            let device = device(o, &network, &code_model, image_model);
            // As a real one does: a lost connection is tried again.
            tokio::spawn(async move {
                while let Err(e) = sim_worker::run(device.clone()).await {
                    eprintln!("a device lost its connection: {e:#}");
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            })
        })
        .collect();
    let lab = Lab {
        owner,
        id: network.id,
        patience: o.patience,
    };
    report
        .check("devices join over WebSocket", lab.joined())
        .await;

    report.check("π", lab.pi()).await;
    report.check("a rendered picture", lab.render()).await;
    report.check("neural networks", lab.networks()).await;
    report.check("a timetable", lab.timetable()).await;
    report.check("a sequence search", lab.search()).await;
    report.check("a network's own program", lab.program()).await;
    if o.python.is_some() {
        report.check("Python tests", lab.python()).await;
    } else {
        report.skip("Python tests", "no CPython for WASI here");
    }
    const OFF: &str = "language-model jobs are switched off";
    for name in ["texts", "speech", "pictures by a model", "code", "chat"] {
        let label = format!("{name} (a stand-in for the model)");
        if !ai_on {
            report.skip(&label, OFF);
            continue;
        }
        match name {
            "texts" => report.check(&label, lab.texts()).await,
            "speech" => report.check(&label, lab.speech()).await,
            "pictures by a model" => match image_model {
                Some(m) => report.check(&label, lab.pictures(m)).await,
                None => {
                    report.skip(&label, "no such model is offered yet");
                    continue;
                }
            },
            "code" => {
                report
                    .check(&label, lab.code(&code_model, o.python.is_some()))
                    .await
            }
            _ => report.check(&label, lab.chat(&code_model)).await,
        };
    }

    for d in devices {
        d.abort();
    }
    // Also after failures; a site that is gone leaves it to the next run.
    report
        .check("the check's network is deleted", async {
            delete_old(owner).await?;
            Ok(String::new())
        })
        .await;
    let _ = owner.post("/api/auth/logout", &json!({})).await;
}

/// Deletes the networks of this check, and only those: its name, owned by its account.
async fn delete_old(owner: &Visitor) -> Result<(), String> {
    let networks: Vec<NetworkView> = owner.read("/api/networks").await?;
    for n in networks {
        if n.name == NETWORK && n.role == Role::Owner && !n.public {
            let path = format!("/api/networks/{}", n.id);
            let res = owner.send(reqwest::Method::DELETE, &path, None).await?;
            if !res.status().is_success() {
                return Err(format!("deleting it answered {}", res.status().as_u16()));
            }
        }
    }
    Ok(())
}

fn code_model() -> String {
    let catalog: code::Catalog =
        serde_json::from_str(include_str!("../../../templates/code/catalog.json"))
            .expect("the code catalog is valid");
    catalog.models[0].id.clone()
}

fn device(
    o: &Options,
    network: &NetworkView,
    code_model: &str,
    image_model: Option<&img::Model>,
) -> Device {
    let writer = Writer(Arc::new(|_: &code::UnitParams| code::UnitOutput {
        solution: ADD.into(),
        rounds: 1,
        visible: vec![pytest::Outcome {
            name: "test_add".into(),
            outcome: "pass".into(),
            message: String::new(),
        }],
        tokens: 1,
    }));
    Device {
        url: format!(
            "{}/ws/worker",
            o.base.trim_end_matches('/').replacen("http", "ws", 1)
        ),
        join_code: Some(network.join_code.clone()),
        in_flight: 2,
        parallel: 2,
        // Nothing of the community's, nothing after the check should have ended.
        community: false,
        deadline: Some(Instant::now() + o.patience * 6),
        gpu_buffer: Some(4 << 30),
        python: o.python.clone(),
        writer: Some((code_model.into(), writer)),
        image_model: image_model.map(|m| m.id.clone()),
        ..Default::default()
    }
}

/// The result, as its template describes it.
fn result<T: serde::de::DeserializeOwned>(job: JobSummary) -> Result<T, String> {
    serde_json::from_value(job.result.unwrap_or_default())
        .map_err(|_| "the result is not what this kind of job gives".into())
}

fn wrong(what: &str) -> Found {
    Err(format!("wrong answer: {what}"))
}

impl Lab<'_> {
    fn path(&self, rest: &str) -> String {
        format!("/api/networks/{}{rest}", self.id)
    }

    async fn joined(&self) -> Found {
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            let n: NetworkView = self.owner.read(&self.path("")).await?;
            if n.devices_online as usize >= DEVICES {
                return Ok(format!("{DEVICES} devices"));
            }
            if Instant::now() > until {
                return Err(format!("{} of {DEVICES} came", n.devices_online));
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    /// Starts a job as the site does and waits for its result.
    async fn job(&self, template: &str, params: Value) -> Result<JobSummary, String> {
        let mut body = json!({ "template": template, "params": params });
        if template != code::ID {
            body["quorum"] = json!(2);
        }
        let job: JobSummary = parsed(self.owner.post(&self.path("/jobs"), &body).await?).await?;
        self.wait(job.id).await
    }

    async fn wait(&self, id: Uuid) -> Result<JobSummary, String> {
        let until = Instant::now() + self.patience;
        loop {
            let job: JobSummary = self.owner.read(&self.path(&format!("/jobs/{id}"))).await?;
            match job.status {
                JobStatus::Done => return Ok(job),
                JobStatus::Failed => {
                    return Err(format!("failed: {}", job.error.unwrap_or_default()));
                }
                _ if Instant::now() > until => {
                    return Err(format!(
                        "not finished in {} s: {} of {} parts",
                        self.patience.as_secs(),
                        job.units_done,
                        job.units_total
                    ));
                }
                _ => tokio::time::sleep(Duration::from_millis(500)).await,
            }
        }
    }

    async fn pi(&self) -> Found {
        let (units, samples, seed) = (8, 1 << 20, 41);
        let params = json!({ "units": units, "samples_per_unit": samples, "seed": seed });
        let r: pi::JobResult = result(self.job(pi::ID, params).await?)?;
        let expected: u64 = (0..units)
            .map(|unit_index| {
                u64::from(count_inside(PiUnit {
                    seed,
                    unit_index,
                    samples,
                }))
            })
            .sum();
        if r.inside != expected {
            return wrong("another number of points");
        }
        Ok("the exact number of points".into())
    }

    async fn render(&self) -> Found {
        let params =
            json!({ "width": 64, "height": 64, "tile": 32, "spp": 2, "passes": 1, "seed": 7 });
        let job = self.job(pt::ID, params).await?;
        self.is_png(&format!("/jobs/{}/image.png", job.id)).await
    }

    async fn is_png(&self, path: &str) -> Found {
        let res = self.owner.get(&self.path(path)).await?;
        let status = res.status().as_u16();
        let bytes = res.bytes().await.map_err(crate::no_answer)?;
        if status != 200 || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(format!("the picture answered {status} and is no PNG"));
        }
        Ok(format!("{} KB", bytes.len().div_ceil(1000)))
    }

    async fn networks(&self) -> Found {
        let params = json!({ "dataset": "glyphs", "steps": 400, "hidden": [16], "layers": [1],
            "learning_rate": [0.05, 0.3], "batch": [16], "seeds": 1, "seed": 9 });
        let r: nn::JobResult = result(self.job(nn::ID, params).await?)?;
        let best = r.rows.iter().map(|r| r.accuracy).fold(0.0, f64::max);
        // Guessing among ten digits gets a tenth.
        if r.rows.len() != 2 || best < 0.5 {
            return wrong(&format!(
                "{} networks, the best right {:.0} % of the time",
                r.rows.len(),
                best * 100.0
            ));
        }
        Ok(format!(
            "the best is right {:.0} % of the time",
            best * 100.0
        ))
    }

    async fn timetable(&self) -> Found {
        let school: Value = self.owner.read("/api/timetables/example?classes=4").await?;
        let params = json!({ "school": school, "searches": 2, "iterations": 100_000, "seed": 3 });
        let r: tt::JobResult = result(self.job(tt::ID, params).await?)?;
        let school = serde_json::from_value(school).map_err(|_| "the example is no school")?;
        let slots: Vec<u16> = STANDARD
            .decode(&r.slots)
            .map_err(|_| "the timetable cannot be read")?
            .as_chunks()
            .0
            .iter()
            .map(|b| u16::from_le_bytes(*b))
            .collect();
        let cost = timetable::cost(&Problem::new(&school)?, &slots)?;
        if cost.hard != 0 {
            return wrong("the timetable has clashes");
        }
        Ok("without a clash".into())
    }

    async fn search(&self) -> Found {
        // Letters without a pattern, the same every night.
        let letters = |seed: u32, n: usize| -> String {
            (0u32..)
                .flat_map(|block| {
                    Sha256::digest([seed.to_le_bytes(), block.to_le_bytes()].concat())
                })
                .take(n)
                .map(|b| char::from(b"ACGT"[b as usize % 4]))
                .collect()
        };
        let gene = letters(99, 200);
        let database: String = (0..12)
            .map(|k| match k {
                7 => format!(">seq7\n{}{gene}{}\n", letters(7, 90), letters(70, 60)),
                _ => format!(">seq{k}\n{}\n", letters(k, 400)),
            })
            .collect();
        let params = json!({ "alphabet": "dna", "top": 3, "database": database,
            "queries": [{ "name": "gene", "sequence": gene }] });
        let r: sw::JobResult = result(self.job(sw::ID, params).await?)?;
        match r.queries.first().and_then(|q| q.hits.first()) {
            Some(hit) if hit.name == "seq7" => Ok("the gene is found".into()),
            hit => wrong(&format!(
                "the gene was put in seq7, found in {}",
                hit.map_or("none", |h| &h.name)
            )),
        }
    }

    async fn program(&self) -> Found {
        let body = json!({ "name": "FNV", "description": "", "module": STANDARD.encode(fnv()) });
        let p: ProgramSummary =
            parsed(self.owner.post(&self.path("/programs"), &body).await?).await?;
        let params = json!({ "program": p.id, "count": 4 });
        let job = self.job(program::ID, params).await?;
        let r: JobOutputs = self
            .owner
            .read(&self.path(&format!("/jobs/{}/outputs", job.id)))
            .await?;
        let expected: Vec<_> = (0..4u32)
            .map(|i| Some(STANDARD.encode(fnv_of(&i.to_le_bytes()))))
            .collect();
        if r.outputs != expected {
            return wrong("another output than the program's");
        }
        Ok("4 outputs, as the program gives".into())
    }

    async fn python(&self) -> Found {
        let params = json!({ "tasks": [
            { "id": "right", "solution": ADD, "tests": TEST_ADD },
            { "id": "wrong", "solution": "def add(a, b):\n    return a - b\n", "tests": TEST_ADD },
        ] });
        let r: pytest::JobResult = result(self.job(pytest::ID, params).await?)?;
        let solved: Vec<_> = r.tasks.iter().map(|t| (t.id.as_str(), t.solved)).collect();
        if solved != [("right", true), ("wrong", false)] {
            return wrong("the tests do not tell right from wrong");
        }
        Ok("the right solution passes, the wrong one does not".into())
    }

    async fn texts(&self) -> Found {
        let model = ai::catalog().models.iter().find(|m| !m.test);
        let model = model.ok_or("no model in the catalog")?;
        let prompts = ["Едно изречение за пчелите.", "Едно изречение за кошера."];
        let params = json!({ "model": model.id, "prompts": prompts, "max_new_tokens": 8 });
        let r: ai::JobResult = result(self.job(ai::ID, params).await?)?;
        let expected: Vec<String> = prompts
            .iter()
            .map(|p| {
                stand_in_answer(&ai::UnitParams {
                    model: model.id.clone(),
                    prompt: (*p).into(),
                    system: None,
                    max_new_tokens: 8,
                })
                .text
            })
            .collect();
        if r.answers.iter().map(|a| &a.text).ne(&expected) {
            return wrong("the answers are not the devices'");
        }
        Ok("2 answers, in order".into())
    }

    async fn speech(&self) -> Found {
        let model = asr::catalog().models.iter().find(|m| !m.test);
        let model = model.ok_or("no model in the catalog")?;
        // A second of a quiet hum, not the same as any real recording.
        let sound: Vec<u8> = (0..asr::SAMPLE_RATE)
            .map(|i| 0x7e - (i % 40 / 20) as u8)
            .collect();
        let res = self
            .owner
            .http
            .post(format!("{}{}", self.owner.base, self.path("/recordings")))
            .header("origin", &self.owner.base)
            .body(sound)
            .send()
            .await
            .map_err(crate::no_answer)?;
        let piece: Value = parsed(res).await?;
        let params = json!({ "model": model.id, "language": "bg",
            "chunks": [{ "sha256": piece["sha256"], "start_ms": 0, "ms": piece["ms"] }] });
        let r: asr::JobResult = result(self.job(asr::ID, params).await?)?;
        if r.segments.len() != 1 || r.segments[0].text.is_empty() {
            return wrong("the transcript is empty");
        }
        Ok("1 piece transcribed".into())
    }

    async fn pictures(&self, model: &img::Model) -> Found {
        let params = json!({ "model": model.id, "prompts": ["кошер на поляна"], "seed": 5 });
        let job = self.job(img::ID, params).await?;
        self.is_png(&format!("/jobs/{}/pictures/0", job.id)).await
    }

    async fn code(&self, model: &str, python: bool) -> Found {
        let params = json!({ "model": model, "tasks": [{ "id": "add",
            "statement": "Write add(a, b) that returns a + b.", "visible": TEST_ADD,
            "hidden": "def test_big():\n    assert add(10**20, 1) == 10**20 + 1\n" }] });
        let written: code::JobResult = result(self.job(code::ID, params).await?)?;
        let check = written
            .check_job
            .ok_or("no job to check the code was made")?;
        if !python {
            return Ok("written; not checked, there is no CPython for WASI here".into());
        }
        let r: pytest::JobResult = result(self.wait(check).await?)?;
        if r.solved != 1 {
            return wrong("right code did not pass the hidden tests");
        }
        Ok("written, then checked with the hidden tests".into())
    }

    async fn chat(&self, model: &str) -> Found {
        let body = json!({ "label": "live check" });
        let key: CreatedApiKey = parsed(self.owner.post(&self.path("/keys"), &body).await?).await?;
        // As another program would: the key alone, no session.
        let res = Visitor::new(&self.owner.base)
            .http
            .post(format!("{}/v1/chat/completions", self.owner.base))
            .bearer_auth(&key.key)
            .json(
                &json!({ "model": model, "messages": [{ "role": "user", "content": "Здравей" }] }),
            )
            .send()
            .await
            .map_err(crate::no_answer)?;
        let answer: Value = parsed(res).await?;
        match answer
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str)
        {
            Some(text) if !text.is_empty() => Ok("answered with an API key".into()),
            _ => wrong("the answer is empty"),
        }
    }
}
