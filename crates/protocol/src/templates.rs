//! Per-template parameter, output and result types.

pub mod pi {
    use serde::{Deserialize, Serialize};
    use ts_rs::TS;

    pub const ID: &str = "pi";
    pub const VERSION: u32 = 1;

    /// Upper bounds keep the WGSL loop counter far from u32 overflow and jobs
    /// within a sane size.
    pub const MAX_UNITS: u32 = 10_000;
    pub const MAX_SAMPLES_PER_UNIT: u32 = 1 << 30;

    /// Parameters supplied when submitting a job.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "PiJobParams")]
    pub struct JobParams {
        pub units: u32,
        pub samples_per_unit: u32,
        pub seed: u32,
    }

    /// Parameters of one work unit, sent to the worker.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "PiUnitParams")]
    pub struct UnitParams {
        pub seed: u32,
        pub unit_index: u32,
        pub samples: u32,
    }

    /// What a worker returns for one unit.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "PiUnitOutput")]
    pub struct UnitOutput {
        pub inside: u32,
    }

    /// Aggregated job result.
    #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "PiResult")]
    pub struct JobResult {
        #[ts(type = "number")]
        pub inside: u64,
        #[ts(type = "number")]
        pub total: u64,
        pub pi: f64,
    }
}

pub mod pt {
    //! Path tracer (spec 0003).

    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde::{Deserialize, Serialize};
    use ts_rs::TS;

    pub const ID: &str = "pt";
    pub const VERSION: u32 = 1;

    /// Whether two tiles are the same render. CPU backends agree bit for bit; GPUs may fuse
    /// or approximate floating-point operations, so now and then one sample takes another
    /// branch. Same rule as the browser self-test: at least 90 % of values within 0.1 % (or
    /// 0.001), and the totals within 5 %.
    pub fn tiles_agree(a: &[f32], b: &[f32]) -> bool {
        if a.len() != b.len() || a.is_empty() {
            return false;
        }
        if a == b {
            return true;
        }
        let close = a
            .iter()
            .zip(b)
            .filter(|(x, y)| (*x - *y).abs() <= 1e-3f32.max(1e-3 * y.abs()))
            .count();
        let (sum_a, sum_b): (f64, f64) = a.iter().zip(b).fold((0.0, 0.0), |(sa, sb), (x, y)| {
            (sa + f64::from(*x), sb + f64::from(*y))
        });
        let sum_error = if sum_b == 0.0 {
            sum_a.abs()
        } else {
            (sum_a - sum_b).abs() / sum_b
        };
        close * 10 >= a.len() * 9 && sum_error <= 0.05
    }

    pub const MIN_SIZE: u32 = 16;
    pub const MAX_SIZE: u32 = 2048;
    pub const MIN_TILE: u32 = 8;
    pub const MAX_TILE: u32 = 128;
    pub const MAX_SPP: u32 = 1024;
    pub const MAX_PASSES: u32 = 256;
    pub const MAX_UNITS: u32 = 20_000;

    /// Parameters supplied when submitting a job.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "PtJobParams")]
    pub struct JobParams {
        pub width: u32,
        pub height: u32,
        /// Tile edge in pixels; edge tiles may be smaller.
        pub tile: u32,
        /// Samples per pixel added by each pass.
        pub spp: u32,
        pub passes: u32,
        pub seed: u32,
    }

    /// One tile × one pass.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "PtUnitParams")]
    pub struct UnitParams {
        pub width: u32,
        pub height: u32,
        pub x: u32,
        pub y: u32,
        pub w: u32,
        pub h: u32,
        pub spp: u32,
        pub pass: u32,
        pub seed: u32,
    }

    /// What a worker returns for one unit.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "PtUnitOutput")]
    pub struct UnitOutput {
        /// Base64 of little-endian `f32` radiance sums, `w × h × 3`, row-major RGB.
        pub rgb: String,
    }

    /// Aggregated job result; the image itself is served by
    /// `GET /api/jobs/{id}/image.png`.
    #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "PtResult")]
    pub struct JobResult {
        pub width: u32,
        pub height: u32,
        pub samples_per_pixel: u32,
        /// Mean radiance per channel over the image.
        pub mean: [f32; 3],
    }

    pub fn encode_rgb(values: &[f32]) -> String {
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        STANDARD.encode(bytes)
    }

    pub fn decode_rgb(text: &str) -> Result<Vec<f32>, String> {
        let bytes = STANDARD
            .decode(text)
            .map_err(|e| format!("rgb is not base64: {e}"))?;
        if bytes.len() % 4 != 0 {
            return Err("rgb length is not a whole number of f32".into());
        }
        Ok(bytes
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn rgb_round_trip() {
            let values = [0.0, 1.5, -2.25, f32::MAX, 1e-30];
            assert_eq!(decode_rgb(&encode_rgb(&values)).unwrap(), values);
            assert!(decode_rgb("not base64!").is_err());
            assert!(decode_rgb(&STANDARD.encode([1u8, 2, 3])).is_err());
        }
    }
}

pub mod nn {
    //! Neural network sweep (spec 0011).

    use serde::{Deserialize, Serialize};
    use ts_rs::TS;

    pub const ID: &str = "nn";
    pub const VERSION: u32 = 1;

    pub const DATASETS: [&str; 2] = ["glyphs", "mnist"];
    /// Values per setting in one sweep.
    pub const MAX_VALUES: usize = 8;
    pub const MAX_SEEDS: u32 = 5;
    pub const MAX_UNITS: usize = 2000;
    pub const CURVE_POINTS: usize = 16;

    /// A sweep: every combination of the lists, each trained with `seeds` seeds.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "NnJobParams")]
    pub struct JobParams {
        pub dataset: String,
        /// Training steps of every configuration.
        pub steps: u32,
        /// Units per hidden layer.
        pub hidden: Vec<u32>,
        /// Hidden layers: 1 or 2.
        pub layers: Vec<u32>,
        /// Learning rates, each above 0 and below 0.5.
        pub learning_rate: Vec<f64>,
        /// Batch sizes, each a power of two up to 128.
        pub batch: Vec<u32>,
        /// Runs of each configuration with different initial weights and batches.
        pub seeds: u32,
        pub seed: u32,
    }

    /// One configuration × one seed. Devices only ever see integers.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "NnUnitParams")]
    pub struct UnitParams {
        pub dataset: String,
        /// Index of the configuration in the sweep, for the leaderboard.
        pub config: u32,
        pub hidden: u32,
        pub layers: u32,
        /// Learning rate × 2¹⁶.
        pub lr_q16: u32,
        /// Batch size is `2^batch_log2`.
        pub batch_log2: u32,
        pub steps: u32,
        pub seed: u32,
    }

    /// What a device returns for one unit.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "NnUnitOutput")]
    pub struct UnitOutput {
        /// Validation images classified correctly.
        pub correct: u32,
        /// Mean training loss × 2¹⁶ over each sixteenth of the steps.
        pub curve: Vec<u32>,
        /// SHA-256 (hex) of the final weights.
        pub digest: String,
    }

    /// One configuration on the leaderboard.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "NnRow")]
    pub struct Row {
        pub config: u32,
        pub hidden: u32,
        pub layers: u32,
        pub learning_rate: f64,
        pub batch: u32,
        /// Runs decided so far.
        pub runs: u32,
        /// Mean, lowest and highest validation accuracy over the runs (0..1).
        pub accuracy: f64,
        pub min: f64,
        pub max: f64,
        /// Mean training loss per curve point.
        pub curve: Vec<f64>,
    }

    /// The leaderboard, best first.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "NnResult")]
    pub struct JobResult {
        pub dataset: String,
        /// Validation images per run.
        pub validation: u32,
        pub rows: Vec<Row>,
    }
}
pub mod ai {
    //! Language models on the swarm (spec 0017): every capable device runs a whole small
    //! model in its browser, and one unit is one prompt.

    use serde::{Deserialize, Serialize};
    use std::sync::LazyLock;
    use ts_rs::TS;

    pub const ID: &str = "ai";
    pub const VERSION: u32 = 1;

    pub const MAX_PROMPTS: usize = 10_000;
    /// One prompt or the system prompt, as UTF-8.
    pub const MAX_PROMPT_BYTES: usize = 8 * 1024;
    /// All prompts of one job together.
    pub const MAX_JOB_BYTES: usize = 16 << 20;
    pub const MAX_NEW_TOKENS: u32 = 512;
    /// Generated text per unit: far more than `MAX_NEW_TOKENS` tokens can decode to.
    pub const MAX_TEXT_BYTES: usize = 64 * 1024;
    /// Two answers that part at a token both devices chose by less than this (logit of the
    /// chosen token minus the runner-up's) are the same answer: an honest near-tie, which
    /// GPUs that round differently decide differently. Measured on the M1 Max: Chrome and
    /// WebKit gave the same 64-token answer to 34 of 50 prompts, and every other answer
    /// parted at a token both chose by at most 0.31 (docs/measurements.md).
    pub const NEAR_TIE: f32 = 0.5;

    /// The model catalog the site ships; its SHA-256 is the template's, so a device runs
    /// only the models, and the exact files, it lists.
    pub const CATALOG: &str = include_str!("../../../templates/ai/catalog.json");

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "AiCatalog")]
    pub struct Catalog {
        pub version: u32,
        pub models: Vec<Model>,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "AiModel")]
    pub struct Model {
        /// The model's repository on Hugging Face; its files are served at
        /// `/models/{id}/{path}`.
        pub id: String,
        pub name: String,
        pub licence: String,
        pub source: String,
        /// The pinned revision the files come from.
        pub revision: String,
        /// Weights' precision, as transformers.js names it.
        pub dtype: String,
        /// Whether prompts go through the model's chat template.
        pub chat: bool,
        /// Only for tests: served and accepted only where test models are enabled.
        pub test: bool,
        /// Largest GPU buffer a device must offer, or none for a model any device can run.
        #[ts(type = "number | null")]
        pub min_gpu_buffer: Option<u64>,
        pub files: Vec<ModelFile>,
        /// A question with its known answer, asked of the model whenever a device loads it.
        pub check: ModelCheck,
    }

    /// A device whose answer parts from `tokens` other than at a near-tie computes the
    /// model wrongly and takes none of the job's units: the same rule as two devices'
    /// answers to one unit, against a device known to be right (spec 0017).
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "AiModelCheck")]
    pub struct ModelCheck {
        pub prompt: String,
        pub max_new_tokens: u32,
        pub tokens: Vec<u32>,
        /// For each token, its logit minus the runner-up's on the reference device.
        pub margins: Vec<f32>,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "AiModelFile")]
    pub struct ModelFile {
        pub path: String,
        #[ts(type = "number")]
        pub size: u64,
        pub sha256: String,
    }

    static PARSED: LazyLock<Catalog> =
        LazyLock::new(|| serde_json::from_str(CATALOG).expect("the model catalog is valid JSON"));

    pub fn catalog() -> &'static Catalog {
        &PARSED
    }

    pub fn model(id: &str) -> Option<&'static Model> {
        catalog().models.iter().find(|m| m.id == id)
    }

    /// Parameters supplied when submitting a job.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "AiJobParams")]
    pub struct JobParams {
        /// A model of the catalog.
        pub model: String,
        /// One unit each, answered in this order.
        pub prompts: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pub system: Option<String>,
        pub max_new_tokens: u32,
    }

    /// One prompt. Decoding is greedy, so two honest devices compute the same thing.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "AiUnitParams")]
    pub struct UnitParams {
        pub model: String,
        pub prompt: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pub system: Option<String>,
        pub max_new_tokens: u32,
    }

    /// What a device returns for one prompt.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "AiUnitOutput")]
    pub struct UnitOutput {
        /// The generated text, special tokens left out.
        pub text: String,
        /// The generated token ids, the end-of-text token included when there is one.
        pub tokens: Vec<u32>,
        /// For each token, the chosen token's logit minus the runner-up's: how close the
        /// choice was (spec 0017, the near-tie rule).
        pub margins: Vec<f32>,
    }

    /// One prompt's answer in the job's result.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "AiAnswer")]
    pub struct Answer {
        pub text: String,
        pub tokens: u32,
    }

    /// The answers, in prompt order.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "AiResult")]
    pub struct JobResult {
        pub model: String,
        pub answers: Vec<Answer>,
    }
}

pub mod program {
    //! A group's own WebAssembly program (spec 0008).

    use serde::{Deserialize, Serialize};
    use ts_rs::TS;
    use uuid::Uuid;

    pub const ID: &str = "program";
    pub const VERSION: u32 = 1;

    pub const MAX_UNITS: u32 = 20_000;
    /// Inputs of all units together, decoded.
    pub const MAX_JOB_INPUT_BYTES: usize = 16 << 20;

    /// Parameters supplied when submitting a job: either `inputs`, one per unit, or
    /// `count` units that each receive their index (4 bytes, little-endian) followed by
    /// `args`. Bytes are base64.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "ProgramJobParams")]
    pub struct JobParams {
        pub program: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pub inputs: Option<Vec<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pub count: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pub args: Option<String>,
    }

    /// What a job shows as its params: the inputs stay with the units.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "ProgramJobInfo")]
    pub struct JobInfo {
        pub program: Uuid,
        pub name: String,
        pub units: u32,
    }

    /// One unit's input, sent to the worker.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "ProgramUnitParams")]
    pub struct UnitParams {
        pub input: String,
    }

    /// What a worker returns for one unit.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "ProgramUnitOutput")]
    pub struct UnitOutput {
        pub output: String,
    }

    /// Aggregated job result. The outputs themselves are downloaded from
    /// `GET /api/jobs/{id}/outputs`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "ProgramResult")]
    pub struct JobResult {
        pub outputs: u32,
        #[ts(type = "number")]
        pub bytes: u64,
    }
}

pub mod tt {
    //! School timetables (spec 0013).

    use serde::{Deserialize, Serialize};
    use ts_rs::TS;

    pub use timetable::{Breakdown, Cost, School};

    pub const ID: &str = "tt";
    pub const VERSION: u32 = 1;
    /// The capability of a device whose solver knows the rules of spec 0062: one from
    /// before refuses a school that has them. The template's hash stays, so that every
    /// device goes on with the schools it knows.
    pub const SHIFTS: &str = "tt:shifts";

    pub const MAX_SEARCHES: u32 = 500;
    pub const MIN_ITERATIONS: u32 = 10_000;
    pub const MAX_ITERATIONS: u32 = 20_000_000;

    /// Parameters supplied when submitting a job.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "TtJobParams")]
    pub struct JobParams {
        pub school: School,
        /// Independent searches: one unit each.
        pub searches: u32,
        /// Steps of each search.
        pub iterations: u32,
        pub seed: u32,
    }

    /// One search. The school is fetched by its hash (`GET /api/blobs/{school}.json`),
    /// once per device, instead of travelling with every unit.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "TtUnitParams")]
    pub struct UnitParams {
        /// Hex SHA-256 of the school's JSON.
        pub school: String,
        pub index: u32,
        pub iterations: u32,
        pub seed: u32,
    }

    /// What a worker returns for one unit: the best timetable its search found.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "TtUnitOutput")]
    pub struct UnitOutput {
        /// Base64 of one little-endian `u16` slot per lesson hour, in lesson order.
        pub slots: String,
        /// Its cost, as the worker computed it; the coordinator computes it again.
        #[ts(type = "number")]
        pub cost: u64,
    }

    /// Aggregated job result: the best timetable found by any search.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "TtResult")]
    pub struct JobResult {
        /// The unit whose search found it.
        pub best: u32,
        pub cost: Cost,
        pub slots: String,
        /// Every search's cost, in unit order.
        #[ts(type = "Array<number>")]
        pub costs: Vec<u64>,
    }

    /// The bytes units refer to: the school's JSON, as stored and hashed.
    pub fn school_bytes(school: &School) -> Vec<u8> {
        serde_json::to_vec(school).expect("a school always serializes")
    }
}

pub mod sw {
    //! Sequence alignment (spec 0024): one query against a range of database sequences
    //! per unit, Smith-Waterman, exact.

    use serde::{Deserialize, Serialize};
    use ts_rs::TS;

    pub const ID: &str = "sw";
    pub const VERSION: u32 = 1;

    pub const MAX_QUERIES: usize = 100;
    pub const MAX_QUERY_LETTERS: usize = 10_000;
    pub const MAX_DATABASE_BYTES: usize = 16 << 20;
    pub const MAX_SEQUENCES: usize = 200_000;
    pub const MAX_SEQUENCE_LETTERS: usize = 100_000;
    pub const MAX_TOP: u32 = 50;
    pub const DEFAULT_TOP: u32 = 10;
    /// Cells (query letters × database letters) a unit aims at: a second or two on one
    /// core.
    pub const UNIT_CELLS: u64 = 200_000_000;

    fn default_top() -> u32 {
        DEFAULT_TOP
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "SwQuery")]
    pub struct Query {
        pub name: String,
        pub sequence: String,
    }

    /// Parameters supplied when submitting a job.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "SwJobParams")]
    pub struct JobParams {
        /// `dna` or `protein`.
        pub alphabet: String,
        pub queries: Vec<Query>,
        /// FASTA text. Stored as a blob; the job keeps its hash ([`StoredParams`]).
        pub database: String,
        #[serde(default = "default_top")]
        pub top: u32,
    }

    /// What the job keeps of its parameters: the database by its hash and counts, so a
    /// job summary, the dashboard and every result's check stay small.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "SwStoredParams")]
    pub struct StoredParams {
        pub alphabet: String,
        pub queries: Vec<Query>,
        /// Hex SHA-256 of the FASTA text, served at `/api/blobs/{database}.json`.
        pub database: String,
        pub sequences: u32,
        #[ts(type = "number")]
        pub letters: u64,
        pub top: u32,
    }

    /// One query against database sequences `first..last`.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "SwUnitParams")]
    pub struct UnitParams {
        pub alphabet: String,
        /// Hex SHA-256 of the database's FASTA text.
        pub database: String,
        /// Its index in the job's queries.
        pub query: u32,
        pub sequence: String,
        pub first: u32,
        pub last: u32,
        pub top: u32,
    }

    /// A database sequence that aligns with the query: its index, the best score and
    /// where that alignment ends (1-based, in the query and in the sequence).
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "SwHit")]
    pub struct Hit {
        pub target: u32,
        pub score: u32,
        pub query_end: u32,
        pub target_end: u32,
    }

    /// A unit's best hits, at most `top`: higher score first, then lower index.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "SwUnitOutput")]
    pub struct UnitOutput {
        pub hits: Vec<Hit>,
    }

    /// A hit in the job's result, with the sequence's name and length.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "SwResultHit")]
    pub struct ResultHit {
        pub target: u32,
        pub name: String,
        pub length: u32,
        pub score: u32,
        pub query_end: u32,
        pub target_end: u32,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "SwQueryResult")]
    pub struct QueryResult {
        pub name: String,
        pub length: u32,
        pub hits: Vec<ResultHit>,
    }

    /// The job's result: each query's best hits across the whole database.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "SwResult")]
    pub struct JobResult {
        pub queries: Vec<QueryResult>,
    }

    /// One hit's alignment, computed when asked for (spec 0024).
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "SwAlignment")]
    pub struct Alignment {
        pub query: String,
        pub target: String,
        pub score: u32,
        /// 1-based, inclusive.
        pub query_start: u32,
        pub query_end: u32,
        pub target_start: u32,
        pub target_end: u32,
        /// The aligned letters, `-` for gaps; empty when the pair is too large to trace.
        pub query_row: String,
        pub target_row: String,
        /// Between the rows: `|` identical, `+` positive score, space otherwise.
        pub middle: String,
        pub identities: u32,
        pub positives: u32,
        pub gaps: u32,
        pub columns: u32,
    }
}

pub mod pytest {
    //! Python tests on the swarm (spec 0025): each task's solution against its tests, in
    //! the sandbox of a native agent; two agents must give the same results.

    use serde::{Deserialize, Serialize};
    use ts_rs::TS;

    pub const ID: &str = "pytest";
    pub const VERSION: u32 = 1;
    /// The capability a device needs for these units.
    pub const NEEDS: &str = "python";

    pub const MAX_TASKS: usize = 500;
    pub const MAX_SOURCE_BYTES: usize = 64 << 10;
    pub const MAX_TESTS: usize = 1000;
    pub const MAX_MESSAGE_BYTES: usize = 2048;

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "PytestTask")]
    pub struct Task {
        pub id: String,
        /// Python source of `solution.py`.
        pub solution: String,
        /// Python source with `test_*` functions; it sees the solution's names.
        pub tests: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "PytestJobParams")]
    pub struct JobParams {
        pub tasks: Vec<Task>,
    }

    /// One task: a unit carries it whole.
    pub type UnitParams = Task;

    /// How one test went (as `sandbox::TestResult`).
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "PytestOutcome")]
    pub struct Outcome {
        pub name: String,
        /// `pass`, `fail`, `error` or `not_run`.
        pub outcome: String,
        pub message: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "PytestUnitOutput")]
    pub struct UnitOutput {
        pub results: Vec<Outcome>,
        /// How the run ended: `exited`, `out_of_time`, `out_of_memory` or `trapped`.
        pub ended: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "PytestTaskResult")]
    pub struct TaskResult {
        pub id: String,
        pub passed: u32,
        pub total: u32,
        /// Every test passed, and there was at least one.
        pub solved: bool,
        pub ended: String,
        pub results: Vec<Outcome>,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "PytestResult")]
    pub struct JobResult {
        pub solved: u32,
        pub tasks: Vec<TaskResult>,
    }
}

pub mod code {
    //! Code written by a language model and checked by tests (spec 0025): one write unit
    //! per task on a device that has the model; then a `pytest` job checks every
    //! solution against its visible and hidden tests.

    use super::pytest::Outcome;
    use serde::{Deserialize, Serialize};
    use ts_rs::TS;

    pub const ID: &str = "code";
    pub const VERSION: u32 = 1;
    /// The capability a device declares for a model of the catalog.
    pub fn needs(model: &str) -> String {
        format!("model:{model}")
    }
    /// Write units a device holds at once: llama-server's slots.
    pub const SLOTS: i64 = 2;
    pub const MAX_TASKS: usize = 500;
    pub const MAX_ROUNDS: u32 = 8;
    pub const DEFAULT_ROUNDS: u32 = 4;
    pub const MAX_STATEMENT_BYTES: usize = 16 << 10;

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "CodeTask")]
    pub struct Task {
        pub id: String,
        /// What to write, in words; it names the function the tests call.
        pub statement: String,
        /// Tests the writing device runs while it works (`test_*` functions).
        pub visible: String,
        /// Tests only the checkers see.
        pub hidden: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "CodeJobParams")]
    pub struct JobParams {
        /// A model of `templates/code/catalog.json`.
        pub model: String,
        pub tasks: Vec<Task>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pub rounds: Option<u32>,
    }

    /// What the writing device gets: no hidden tests.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "CodeUnitParams")]
    pub struct UnitParams {
        pub model: String,
        pub id: String,
        pub statement: String,
        pub visible: String,
        pub rounds: u32,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "CodeUnitOutput")]
    pub struct UnitOutput {
        /// The whole `solution.py`.
        pub solution: String,
        pub rounds: u32,
        /// The visible tests as the device saw them: shown, not trusted.
        pub visible: Vec<Outcome>,
        pub tokens: u32,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "CodeTaskResult")]
    pub struct TaskResult {
        pub id: String,
        pub solution: String,
        pub rounds: u32,
        pub visible_passed: u32,
        pub visible_total: u32,
        pub tokens: u32,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "CodeResult")]
    pub struct JobResult {
        pub tasks: Vec<TaskResult>,
        /// The `pytest` job checking these solutions, once created.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pub check_job: Option<uuid::Uuid>,
    }

    /// A model of the catalog: its GGUF files in order (the first is the one to load).
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "CodeModel")]
    pub struct Model {
        pub id: String,
        pub name: String,
        pub license: String,
        pub files: Vec<ModelFile>,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "CodeModelFile")]
    pub struct ModelFile {
        pub name: String,
        #[ts(type = "number")]
        pub size: u64,
        pub sha256: String,
    }

    /// `templates/code/catalog.json`: the models, and the prompt every writer uses.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "CodeCatalog")]
    pub struct Catalog {
        pub system: String,
        pub retry: String,
        pub temperature: f32,
        pub max_tokens: u32,
        /// Whether the model thinks before answering (a chat template's `enable_thinking`).
        pub thinking: bool,
        pub models: Vec<Model>,
        /// The llama.cpp build an agent fetches when it is given no `llama-server` of its
        /// own (spec 0025, phase 5).
        pub llama_server: LlamaServer,
    }

    /// One pinned llama.cpp build: an archive per platform, by size and SHA-256.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "CodeLlamaServer")]
    pub struct LlamaServer {
        /// llama.cpp's build tag, e.g. `b13171`.
        pub build: String,
        /// Where an archive is when the coordinator does not serve it: `{build}` and
        /// `{archive}` are filled in.
        pub url: String,
        pub platforms: Vec<LlamaPlatform>,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "CodeLlamaPlatform")]
    pub struct LlamaPlatform {
        /// As Rust names it: `macos`, `linux`, `windows`.
        pub os: String,
        /// As Rust names it: `aarch64`, `x86_64`.
        pub arch: String,
        /// The archive's file name: `.tar.gz` or `.zip`.
        pub archive: String,
        #[ts(type = "number")]
        pub size: u64,
        pub sha256: String,
    }

    impl LlamaServer {
        /// The build for `os` and `arch`, if llama.cpp makes one.
        pub fn for_platform(&self, os: &str, arch: &str) -> Option<&LlamaPlatform> {
            self.platforms.iter().find(|p| p.os == os && p.arch == arch)
        }

        /// The release address of `platform`'s archive.
        pub fn release_url(&self, platform: &LlamaPlatform) -> String {
            self.url
                .replace("{build}", &self.build)
                .replace("{archive}", &platform.archive)
        }
    }
}

pub mod chat {
    //! A chat request through Рояк (spec 0027): an OpenAI chat completion answered by a
    //! device of the network that holds the model. The unit's params are the request as
    //! the harness sent it, without `stream`; its output is llama-server's answer.

    pub const ID: &str = "chat";
    pub const VERSION: u32 = 1;
    /// The largest request a unit carries: messages, tools and all.
    pub const MAX_REQUEST_BYTES: usize = 2 << 20;
    /// The largest answer a device may return.
    pub const MAX_RESPONSE_BYTES: usize = 2 << 20;
    /// How long the coordinator waits for the answer.
    pub const WAIT_SECONDS: u64 = 600;
    /// The longest answer to one text of a job of many (spec 0067).
    pub const MAX_TEXT_TOKENS: u32 = 1024;
}

pub mod img {
    //! Images made by the swarm (spec 0028): one unit is one prompt, drawn whole by one
    //! device with an image model of `templates/img/catalog.json`. Two devices' pictures
    //! differ in their last bits, so they agree when close enough: a mean difference of
    //! their 64×64 grey copies at most the model's measured tolerance.

    use serde::{Deserialize, Serialize};
    use std::sync::LazyLock;
    use ts_rs::TS;

    pub const ID: &str = "img";
    pub const VERSION: u32 = 1;
    pub const CATALOG: &str = include_str!("../../../templates/img/catalog.json");

    pub const MAX_PROMPTS: usize = 500;
    pub const MAX_PROMPT_BYTES: usize = 2000;
    pub const MIN_SIDE: u32 = 256;
    pub const MAX_SIDE: u32 = 1024;
    pub const MAX_STEPS: u32 = 50;
    /// The largest image a device may return, PNG bytes.
    pub const MAX_PNG_BYTES: usize = 3 << 20;
    /// The side of the grey copies two images are compared by.
    pub const COMPARE_SIDE: u32 = 64;

    /// The capability a device declares for an image model.
    pub fn needs(model: &str) -> String {
        format!("img:{model}")
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "ImgModelFile")]
    pub struct ModelFile {
        /// Which of sd-server's model options it is: `diffusion_model`, `vae`, `llm`,
        /// `clip_l` or `t5xxl`.
        pub role: String,
        pub name: String,
        #[ts(type = "number")]
        pub size: u64,
        pub sha256: String,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "ImgModel")]
    pub struct Model {
        pub id: String,
        pub name: String,
        pub licence: String,
        pub source: String,
        /// Accepted only where test models are switched on (spec 0017).
        pub test: bool,
        pub files: Vec<ModelFile>,
        pub width: u32,
        pub height: u32,
        pub steps: u32,
        pub cfg_scale: f32,
        pub sampler: String,
        /// Largest mean difference (0 to 1) of two honest pictures of one unit, as
        /// measured across graphics cards before the model entered the catalog.
        pub tolerance: f64,
    }

    /// The pinned stable-diffusion.cpp build, an archive per platform.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "ImgSdServer")]
    pub struct SdServer {
        pub build: String,
        pub url: String,
        pub platforms: Vec<super::code::LlamaPlatform>,
    }

    impl SdServer {
        pub fn for_platform(&self, os: &str, arch: &str) -> Option<&super::code::LlamaPlatform> {
            self.platforms.iter().find(|p| p.os == os && p.arch == arch)
        }

        pub fn release_url(&self, platform: &super::code::LlamaPlatform) -> String {
            self.url
                .replace("{build}", &self.build)
                .replace("{archive}", &platform.archive)
        }
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "ImgCatalog")]
    pub struct Catalog {
        pub version: u32,
        pub sd_server: SdServer,
        pub models: Vec<Model>,
    }

    static PARSED: LazyLock<Catalog> = LazyLock::new(|| {
        serde_json::from_str(CATALOG).expect("templates/img/catalog.json is valid")
    });

    pub fn catalog() -> &'static Catalog {
        &PARSED
    }

    pub fn model(id: &str) -> Option<&'static Model> {
        catalog().models.iter().find(|m| m.id == id)
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "ImgJobParams")]
    pub struct JobParams {
        pub model: String,
        pub prompts: Vec<String>,
        /// What the pictures should not show.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pub negative: Option<String>,
        /// The model's size and steps when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pub width: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pub height: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pub steps: Option<u32>,
        /// The first prompt's seed; each next prompt's is one more.
        #[serde(default)]
        pub seed: u32,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "ImgUnitParams")]
    pub struct UnitParams {
        pub model: String,
        pub index: u32,
        pub prompt: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pub negative: Option<String>,
        pub width: u32,
        pub height: u32,
        pub steps: u32,
        pub cfg_scale: f32,
        pub sampler: String,
        #[ts(type = "number")]
        pub seed: u64,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "ImgUnitOutput")]
    pub struct UnitOutput {
        /// The picture, PNG, base64 (standard alphabet, padded).
        pub png: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "ImgImage")]
    pub struct Image {
        pub index: u32,
        pub prompt: String,
        /// SHA-256 of the accepted PNG.
        pub sha256: String,
        pub bytes: u32,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "ImgResult")]
    pub struct JobResult {
        pub images: Vec<Image>,
    }
}

pub mod asr {
    //! Speech to text on the swarm (spec 0036): a recording cut by the console into
    //! pieces of at most 30 s, each transcribed by a whole Whisper model in a device's
    //! browser. The sound is 16 kHz mono, one G.711 μ-law byte a sample, stored by hash
    //! and deleted once the job ends.

    use super::ai::ModelFile;
    pub use super::ai::UnitOutput;
    use serde::{Deserialize, Serialize};
    use std::sync::LazyLock;
    use ts_rs::TS;

    pub const ID: &str = "asr";
    pub const VERSION: u32 = 1;
    pub const SAMPLE_RATE: u32 = 16_000;
    /// What Whisper hears at once, in samples (and so in bytes).
    pub const MAX_CHUNK_BYTES: usize = 30 * SAMPLE_RATE as usize;
    /// Three hours of speech in pieces of 30 s; shorter pieces allow less.
    pub const MAX_CHUNKS: usize = 540;
    /// Whisper's decoder holds 448 tokens, the prompt included.
    pub const MAX_TOKENS: usize = 444;
    /// The longest list of names and terms, in characters: about 120 of those tokens.
    pub const MAX_TERMS: usize = 300;
    /// Languages the console offers; the model is told which one it hears.
    pub const LANGUAGES: [&str; 6] = ["bg", "en", "de", "fr", "es", "ru"];

    pub const CATALOG: &str = include_str!("../../../templates/asr/catalog.json");

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "AsrCatalog")]
    pub struct Catalog {
        pub version: u32,
        pub models: Vec<Model>,
    }

    /// As a language model of spec 0017's catalog, but its known answer is to a sound.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "AsrModel")]
    pub struct Model {
        pub id: String,
        pub name: String,
        pub licence: String,
        pub source: String,
        pub revision: String,
        /// Each part's precision, by its ONNX name, as transformers.js names it. The
        /// encoder computes in 32 bits: in 16 it overflows on NVIDIA (spec 0036).
        pub dtype: std::collections::BTreeMap<String, String>,
        pub test: bool,
        #[ts(type = "number | null")]
        pub min_gpu_buffer: Option<u64>,
        pub files: Vec<ModelFile>,
        pub check: ModelCheck,
    }

    /// What the model hears in `templates/asr/check.ulaw` on a device known to be right.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "AsrModelCheck")]
    pub struct ModelCheck {
        pub language: String,
        pub tokens: Vec<u32>,
        pub margins: Vec<f32>,
    }

    static PARSED: LazyLock<Catalog> = LazyLock::new(|| {
        serde_json::from_str(CATALOG).expect("templates/asr/catalog.json is valid")
    });

    pub fn catalog() -> &'static Catalog {
        &PARSED
    }

    pub fn model(id: &str) -> Option<&'static Model> {
        catalog().models.iter().find(|m| m.id == id)
    }

    /// A piece of the recording: its sound, uploaded before the job, and where it was.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "AsrChunk")]
    pub struct Chunk {
        pub sha256: String,
        pub start_ms: u32,
        pub ms: u32,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "AsrJobParams")]
    pub struct JobParams {
        pub model: String,
        pub language: String,
        /// In the recording's order.
        pub chunks: Vec<Chunk>,
        /// The recording's name, for the console.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pub name: Option<String>,
        /// Names and terms said in it, so that they are spelled right (spec 0060).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pub terms: Option<String>,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(deny_unknown_fields)]
    #[ts(export, rename = "AsrUnitParams")]
    pub struct UnitParams {
        pub model: String,
        pub language: String,
        /// SHA-256 of the piece's sound, served at `/api/blobs/{sha256}.json`.
        pub audio: String,
        pub ms: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pub terms: Option<String>,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "AsrSegment")]
    pub struct Segment {
        pub start_ms: u32,
        pub ms: u32,
        pub text: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[ts(export, rename = "AsrResult")]
    pub struct JobResult {
        pub model: String,
        pub language: String,
        pub segments: Vec<Segment>,
    }
}
