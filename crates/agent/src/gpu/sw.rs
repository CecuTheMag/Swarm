//! Sequence alignment (spec 0024, phase 2) on the GPU: one invocation per database
//! sequence, `templates/sw/sw.wgsl`, giving exactly the CPU kernel's scores and ends.

use super::{Gpu, check_stop, words};
use anyhow::bail;
use kernels::sw::{Alphabet, Hit};
use std::sync::atomic::AtomicBool;

/// The kernel, byte for byte as the browser runs it.
pub const SW_WGSL: &str = include_str!("../../../../templates/sw/sw.wgsl");
/// Known answers (Biopython's) the GPU must reproduce before it computes any unit.
const VECTORS: &str = include_str!("../../../../templates/sw/vectors.json");

/// Query rows per dispatch: the workgroup's threads, one row each.
const ROWS_PER_DISPATCH: u32 = 64;
/// Sequences per dispatch: one workgroup each, within WebGPU's limit on a dimension.
const MAX_WORKGROUPS: usize = 65_535;
/// Columns of a batch's edge buffer (16 bytes each: H and F, two halves).
const EDGE_LETTERS: u64 = 4 << 20;

pub(super) struct Sw {
    pipeline: wgpu::ComputePipeline,
    params: wgpu::Buffer,
}

impl Sw {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sw"),
            source: wgpu::ShaderSource::Wgsl(SW_WGSL.into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("sw"),
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sw params"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { pipeline, params }
    }
}

impl Gpu {
    /// One alignment unit on the GPU: the query against `targets` (letter codes; the
    /// first is database sequence `first`), the best `top` hits as
    /// `kernels::sw::search` keeps them. None when alignment does not run on this GPU.
    pub fn search_alignment(
        &self,
        alphabet: Alphabet,
        query: &[u8],
        first: u32,
        targets: &[&[u8]],
        top: usize,
        stop: &AtomicBool,
    ) -> Option<anyhow::Result<Vec<Hit>>> {
        let k = self.sw.as_ref()?;
        Some(
            self.best_per_sequence(k, alphabet, query, targets, stop)
                .map(|bests| {
                    kernels::sw::select(
                        bests
                            .into_iter()
                            .enumerate()
                            .map(|(n, (score, qe, te))| Hit {
                                target: first + n as u32,
                                score,
                                query_end: qe,
                                target_end: te,
                            }),
                        top,
                    )
                }),
        )
    }

    /// For each target, the best score and where it ends, as `kernels::sw::align` finds
    /// them.
    fn best_per_sequence(
        &self,
        k: &Sw,
        alphabet: Alphabet,
        query: &[u8],
        targets: &[&[u8]],
        stop: &AtomicBool,
    ) -> anyhow::Result<Vec<(i32, u32, u32)>> {
        let n = query.len() as u32;
        anyhow::ensure!(n > 0, "an empty query");
        let storage = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST;
        let matrix = self.upload("sw matrix", &words_i32(&alphabet.matrix()), storage);
        let query_words = self.upload("sw query", &words(&kernels::sw::pack(query)), storage);
        let open = alphabet.gap_open() + alphabet.gap_extend();
        let mut bests = Vec::with_capacity(targets.len());
        let mut rest = targets;
        while !rest.is_empty() {
            // A batch: at most one workgroup row of sequences, and an edge buffer of at
            // most EDGE_LETTERS columns (16 bytes each); a longer sequence goes alone.
            let mut count = 0;
            let mut letters = 0u64;
            for t in rest {
                if count > 0 && (count == MAX_WORKGROUPS || letters + t.len() as u64 > EDGE_LETTERS)
                {
                    break;
                }
                count += 1;
                letters += t.len() as u64;
            }
            let (chunk, later) = rest.split_at(count);
            rest = later;
            // Each sequence starts at a word boundary; its edge after the ones before it.
            let mut codes = Vec::new();
            let mut spans = Vec::with_capacity(chunk.len() * 4);
            let mut edge_at = 0u32;
            for t in chunk {
                spans.extend([codes.len() as u32, t.len() as u32, edge_at, 0]);
                codes.extend(kernels::sw::pack(t));
                edge_at += t.len() as u32;
            }
            let codes = self.upload("sw codes", &words(&codes), storage);
            let spans = self.upload("sw spans", &words(&spans), storage);
            let edge = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("sw edge"),
                size: (u64::from(edge_at) * 16).max(16),
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            });
            let state = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("sw state"),
                size: (chunk.len() as u64 * 12).max(16),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            });
            let entries = [
                &k.params,
                &matrix,
                &query_words,
                &codes,
                &spans,
                &edge,
                &state,
            ];
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("sw"),
                layout: &k.pipeline.get_bind_group_layout(0),
                entries: &entries
                    .iter()
                    .enumerate()
                    .map(|(i, b)| wgpu::BindGroupEntry {
                        binding: i as u32,
                        resource: b.as_entire_binding(),
                    })
                    .collect::<Vec<_>>(),
            });
            let mut row_start = 0;
            let mut flip = 0u32;
            while row_start < n {
                check_stop(stop)?;
                let params = [
                    n,
                    row_start,
                    open as u32,
                    alphabet.gap_extend() as u32,
                    alphabet.letters() as u32,
                    flip,
                    0,
                    0,
                ];
                // The queue runs in submission order: each dispatch sees its own params.
                self.queue.write_buffer(&k.params, 0, &words(&params));
                let mut encoder = self.device.create_command_encoder(&Default::default());
                {
                    let mut pass = encoder.begin_compute_pass(&Default::default());
                    pass.set_pipeline(&k.pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.dispatch_workgroups(chunk.len() as u32, 1, 1);
                }
                self.queue.submit([encoder.finish()]);
                // One block at a time keeps the GPU available to the rest of the system.
                self.wait()?;
                row_start += ROWS_PER_DISPATCH;
                flip = 1 - flip;
            }
            let bytes = self.read_back(&state, chunk.len() as u64 * 12)?;
            for s in bytes.chunks_exact(12) {
                let word = |i: usize| u32::from_le_bytes([s[i], s[i + 1], s[i + 2], s[i + 3]]);
                bests.push((word(0) as i32, word(4), word(8)));
            }
        }
        Ok(bests)
    }

    /// Every known answer, exactly.
    pub(super) fn check_sw(&self) -> anyhow::Result<()> {
        #[derive(serde::Deserialize)]
        struct Vectors {
            cases: Vec<Case>,
        }
        #[derive(serde::Deserialize)]
        struct Case {
            alphabet: String,
            note: String,
            query: String,
            target: String,
            score: i32,
            query_end: Option<u32>,
            target_end: Option<u32>,
        }
        let Some(k) = &self.sw else { return Ok(()) };
        for c in serde_json::from_str::<Vectors>(VECTORS)?.cases {
            let a = Alphabet::parse(&c.alphabet).ok_or_else(|| anyhow::anyhow!("alphabet"))?;
            let (q, t) = (a.encode(c.query.as_bytes()), a.encode(c.target.as_bytes()));
            let got = self.best_per_sequence(k, a, &q, &[&t], &AtomicBool::new(false))?[0];
            let ends_ok = match (c.query_end, c.target_end) {
                (Some(qe), Some(te)) => (got.1, got.2) == (qe, te),
                _ => true,
            };
            if got.0 != c.score || !ends_ok {
                bail!("{}: got {got:?}, not score {}", c.note, c.score);
            }
        }
        Ok(())
    }
}

fn words_i32(values: &[i32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}
