//! The neural network sweep (spec 0011) on the GPU, as `web/src/lib/gpu/nn.ts` runs it:
//! integer training, bit-identical to `kernels::nn::train`, so the digest of the final
//! weights is exact.

use super::{Gpu, check_stop, words};
use anyhow::{Context, bail};
use protocol::templates::nn::{UnitOutput, UnitParams};
use sha2::{Digest, Sha256};
use std::sync::atomic::AtomicBool;
use std::{collections::HashMap, num::NonZeroU64, sync::Mutex};

/// The browser's network kernel, byte for byte: its SHA-256 is the template's pin.
pub const NN_WGSL: &str = include_str!("../../../../templates/nn/nn.wgsl");
const VECTORS: &str = include_str!("../../../../templates/nn/vectors.json");

const WORKGROUP_SIZE: u32 = 64;
/// Images per evaluation dispatch; also the largest batch.
const SLOTS: u32 = 128;
/// Dynamic uniform offsets must be multiples of this.
const SLOT_BYTES: u64 = 256;
/// Training steps per submission.
const STEPS_PER_SUBMIT: u32 = 20;
const NO_ACTS: u32 = u32::MAX;
const CURVE_POINTS: usize = 16;
/// `State` in nn.wgsl: step, correct, curve sums and counts, batch images and losses.
const STATE_WORDS: usize = 2 + 16 + 16 + 128 + 128;

pub(super) struct Nn {
    layout: wgpu::BindGroupLayout,
    pick: wgpu::ComputePipeline,
    forward: wgpu::ComputePipeline,
    softmax: wgpu::ComputePipeline,
    backward: wgpu::ComputePipeline,
    update: wgpu::ComputePipeline,
    finish: wgpu::ComputePipeline,
    evaluate: wgpu::ComputePipeline,
    /// Each dataset's images and labels, uploaded once.
    datasets: Mutex<HashMap<String, (wgpu::Buffer, wgpu::Buffer)>>,
}

impl Nn {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nn"),
            source: wgpu::ShaderSource::Wgsl(NN_WGSL.into()),
        });
        let entry = |binding, ty, has_dynamic_offset| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty,
                has_dynamic_offset,
                min_binding_size: None,
            },
            count: None,
        };
        let storage = |read_only| wgpu::BufferBindingType::Storage { read_only };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nn"),
            entries: &[
                entry(0, wgpu::BufferBindingType::Uniform, false),
                entry(1, wgpu::BufferBindingType::Uniform, true),
                entry(2, storage(true), false),
                entry(3, storage(true), false),
                entry(4, storage(false), false),
                entry(5, storage(false), false),
                entry(6, storage(false), false),
                entry(7, storage(false), false),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("nn"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |entry_point: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry_point),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(entry_point),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        Self {
            pick: pipeline("pick"),
            forward: pipeline("forward"),
            softmax: pipeline("softmax_loss"),
            backward: pipeline("backward"),
            update: pipeline("update"),
            finish: pipeline("finish_step"),
            evaluate: pipeline("evaluate"),
            layout,
            datasets: Mutex::new(HashMap::new()),
        }
    }
}

/// The parameters of one dispatch, one 256-byte slot each.
#[derive(Clone, Copy, Default)]
struct Pass {
    fan_in: u32,
    fan_out: u32,
    w_off: u32,
    in_off: u32,
    out_off: u32,
    delta_off: u32,
    delta_in_off: u32,
    hidden: u32,
    samples: u32,
    eval: u32,
    chunk: u32,
}

impl Gpu {
    /// Trains the unit's network as `kernels::nn::train` does, to the bit; None when the
    /// neural sweep does not run here.
    pub fn train(&self, p: &UnitParams, stop: &AtomicBool) -> Option<anyhow::Result<UnitOutput>> {
        let k = self.nn.as_ref()?;
        Some(self.run_nn(k, p, stop))
    }

    fn dataset_buffers(&self, k: &Nn, name: &str) -> anyhow::Result<(wgpu::Buffer, wgpu::Buffer)> {
        let mut cache = k
            .datasets
            .lock()
            .map_err(|_| anyhow::anyhow!("dataset cache poisoned"))?;
        if let Some(buffers) = cache.get(name) {
            return Ok(buffers.clone());
        }
        let data = worker_core::network::dataset(name).map_err(anyhow::Error::msg)?;
        // Training images, then validation images; their labels in the same order.
        let pixels: Vec<u8> = data.train_x.iter().chain(&data.val_x).copied().collect();
        let labels: Vec<u8> = data.train_y.iter().chain(&data.val_y).copied().collect();
        let buffers = (
            self.upload("nn pixels", &pixels, wgpu::BufferUsages::STORAGE),
            self.upload("nn labels", &labels, wgpu::BufferUsages::STORAGE),
        );
        cache.insert(name.to_owned(), buffers.clone());
        Ok(buffers)
    }

    fn run_nn(&self, k: &Nn, p: &UnitParams, stop: &AtomicBool) -> anyhow::Result<UnitOutput> {
        let cfg = worker_core::network::config(p);
        cfg.validate().map_err(anyhow::Error::msg)?;
        let data = worker_core::network::dataset(&p.dataset).map_err(anyhow::Error::msg)?;
        let (pixels, labels) = self.dataset_buffers(k, &p.dataset)?;
        let sizes: Vec<u32> = cfg.sizes(data.dim).iter().map(|&s| s as u32).collect();
        let layers = sizes.len() - 1;
        let batch = 1u32 << p.batch_log2;
        let train_len = data.train_y.len() as u32;
        let val_len = data.val_y.len() as u32;

        // Offsets of each layer's weights, and of its output activations and errors.
        let (mut w_off, mut act_off) = (Vec::new(), Vec::new());
        let (mut weight_words, mut acts) = (0u32, 0u32);
        for l in 0..layers {
            w_off.push(weight_words);
            weight_words += sizes[l] * sizes[l + 1] + sizes[l + 1];
            act_off.push(acts);
            acts += SLOTS * sizes[l + 1];
        }

        // Every device starts from the same bytes: the reference's initial weights.
        let initial: Vec<u8> = kernels::nn::init_layers(&cfg, data.dim)
            .iter()
            .flat_map(|l| l.w.iter().chain(&l.b))
            .flat_map(|v| v.to_le_bytes())
            .collect();
        anyhow::ensure!(
            initial.len() == weight_words as usize * 4,
            "weights of the wrong size"
        );
        let rw = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC;
        let weights = self.upload("nn weights", &initial, rw);
        let act_buffer = self.upload(
            "nn acts",
            &vec![0; acts as usize * 4],
            wgpu::BufferUsages::STORAGE,
        );
        let delta_buffer = self.upload(
            "nn deltas",
            &vec![0; acts as usize * 4],
            wgpu::BufferUsages::STORAGE,
        );
        let state = self.upload("nn state", &[0; STATE_WORDS * 4], rw);
        let run = self.upload(
            "nn run",
            &words(&[
                p.steps,
                batch,
                p.batch_log2,
                p.lr_q16,
                p.seed,
                train_len,
                data.dim as u32,
                layers as u32,
            ]),
            wgpu::BufferUsages::UNIFORM,
        );

        // Every dispatch's parameters, one slot each, chosen with a dynamic offset.
        let mut passes: Vec<Pass> = Vec::new();
        let mut slot = |pass: Pass| {
            passes.push(pass);
            (passes.len() - 1) as u32
        };
        let layer_pass = |l: usize| Pass {
            fan_in: sizes[l],
            fan_out: sizes[l + 1],
            w_off: w_off[l],
            in_off: if l == 0 { NO_ACTS } else { act_off[l - 1] },
            out_off: act_off[l],
            delta_off: act_off[l],
            delta_in_off: if l == 0 { 0 } else { act_off[l - 1] },
            hidden: u32::from(l + 1 < layers),
            samples: batch,
            eval: 0,
            chunk: 0,
        };
        let train: Vec<u32> = (0..layers).map(|l| slot(layer_pass(l))).collect();
        let mut eval_chunks = Vec::new();
        let mut chunk = 0;
        while chunk < val_len {
            let samples = SLOTS.min(val_len - chunk);
            let eval_pass = |l| Pass {
                samples,
                eval: 1,
                chunk,
                ..layer_pass(l)
            };
            let forward: Vec<u32> = (0..layers).map(|l| slot(eval_pass(l))).collect();
            let evaluate = slot(eval_pass(layers - 1));
            eval_chunks.push((forward, evaluate, samples));
            chunk += SLOTS;
        }
        let mut slot_words = vec![0u32; passes.len() * (SLOT_BYTES as usize / 4)];
        for (i, pass) in passes.iter().enumerate() {
            let at = i * (SLOT_BYTES as usize / 4);
            slot_words[at..at + 11].copy_from_slice(&[
                pass.fan_in,
                pass.fan_out,
                pass.w_off,
                pass.in_off,
                pass.out_off,
                pass.delta_off,
                pass.delta_in_off,
                pass.hidden,
                pass.samples,
                pass.eval,
                pass.chunk,
            ]);
        }
        let slots = self.upload("nn slots", &words(&slot_words), wgpu::BufferUsages::UNIFORM);

        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nn"),
            layout: &k.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: run.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &slots,
                        offset: 0,
                        size: NonZeroU64::new(SLOT_BYTES),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: pixels.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: labels.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: weights.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: act_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: delta_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: state.as_entire_binding(),
                },
            ],
        });
        let groups = |n: u32| n.div_ceil(WORKGROUP_SIZE).max(1);
        let dispatch = |cp: &mut wgpu::ComputePass<'_>,
                        pipeline: &wgpu::ComputePipeline,
                        slot: u32,
                        invocations: u32| {
            cp.set_pipeline(pipeline);
            cp.set_bind_group(0, &bind_group, &[(u64::from(slot) * SLOT_BYTES) as u32]);
            cp.dispatch_workgroups(groups(invocations), 1, 1);
        };

        // A rejected command buffer runs nothing and would hand back the initial
        // weights: fail the unit instead of reporting a wrong answer.
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut step = 0;
        while step < p.steps {
            check_stop(stop)?;
            let mut encoder = self.device.create_command_encoder(&Default::default());
            {
                let mut cp = encoder.begin_compute_pass(&Default::default());
                for _ in step..(step + STEPS_PER_SUBMIT).min(p.steps) {
                    dispatch(&mut cp, &k.pick, train[0], batch);
                    for l in 0..layers {
                        dispatch(&mut cp, &k.forward, train[l], batch * sizes[l + 1]);
                    }
                    dispatch(&mut cp, &k.softmax, train[layers - 1], batch);
                    for l in (1..layers).rev() {
                        dispatch(&mut cp, &k.backward, train[l], batch * sizes[l]);
                    }
                    for l in 0..layers {
                        dispatch(
                            &mut cp,
                            &k.update,
                            train[l],
                            sizes[l] * sizes[l + 1] + sizes[l + 1],
                        );
                    }
                    cp.set_pipeline(&k.finish);
                    cp.set_bind_group(0, &bind_group, &[0]);
                    cp.dispatch_workgroups(1, 1, 1);
                }
            }
            self.queue.submit([encoder.finish()]);
            // One submission in flight keeps the GPU available to the rest of the system.
            self.wait()?;
            step += STEPS_PER_SUBMIT;
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut cp = encoder.begin_compute_pass(&Default::default());
            for (forward, evaluate, samples) in &eval_chunks {
                for l in 0..layers {
                    dispatch(&mut cp, &k.forward, forward[l], samples * sizes[l + 1]);
                }
                dispatch(&mut cp, &k.evaluate, *evaluate, *samples);
            }
        }
        self.queue.submit([encoder.finish()]);
        self.wait()?;
        if let Some(error) = pollster::block_on(scope.pop()) {
            bail!("network kernel rejected: {error}");
        }
        let final_weights = self.read_back(&weights, u64::from(weight_words) * 4)?;
        let s: Vec<u32> = self
            .read_back(&state, (STATE_WORDS * 4) as u64)
            .context("reading the training state")?
            .chunks_exact(4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect();
        let curve = (0..CURVE_POINTS)
            .map(|i| s[2 + i].checked_div(s[2 + 16 + i]).unwrap_or(0))
            .collect();
        Ok(UnitOutput {
            correct: s[1],
            curve,
            digest: hex::encode(Sha256::digest(&final_weights)),
        })
    }

    /// Every known answer, to the bit: the score, the loss curve and the weights' digest.
    pub(super) fn check_nn(&self) -> anyhow::Result<()> {
        #[derive(serde::Deserialize)]
        struct Vector {
            #[serde(flatten)]
            params: UnitParams,
            correct: u32,
            curve: Vec<u32>,
            digest: String,
        }
        let Some(k) = &self.nn else { return Ok(()) };
        for v in serde_json::from_str::<Vec<Vector>>(VECTORS)? {
            let got = self.run_nn(k, &v.params, &AtomicBool::new(false))?;
            if got.correct != v.correct || got.curve != v.curve || got.digest != v.digest {
                bail!(
                    "{} hidden {}×{}, {} steps: a different network than the reference",
                    v.params.dataset,
                    v.params.layers,
                    v.params.hidden,
                    v.params.steps
                );
            }
        }
        Ok(())
    }
}
