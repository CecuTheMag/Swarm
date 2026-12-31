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

struct Buffers {
    pixels: wgpu::Buffer,
    labels: wgpu::Buffer,
    weights: wgpu::Buffer,
    acts: wgpu::Buffer,
    deltas: wgpu::Buffer,
    state: wgpu::Buffer,
    run: wgpu::Buffer,
    slots: wgpu::Buffer,
}

/// The dispatches of one part of the validation images.
struct Evaluation {
    forward: Vec<u32>,
    evaluate: u32,
    samples: u32,
}

/// Where a network's numbers lie in the buffers, and every dispatch's parameters.
struct Plan {
    /// Neurons of each layer, the input first.
    sizes: Vec<u32>,
    batch: u32,
    /// Offsets of each layer's weights, and of its output activations and errors.
    w_off: Vec<u32>,
    act_off: Vec<u32>,
    weight_words: u32,
    acts: u32,
    /// Every dispatch's parameters, one slot each, chosen with a dynamic offset.
    passes: Vec<Pass>,
    /// Slots of training, by layer, and of the evaluation after it.
    train: Vec<u32>,
    evaluations: Vec<Evaluation>,
}

impl Plan {
    fn new(sizes: Vec<u32>, batch: u32, val_len: u32) -> Self {
        let mut plan = Self {
            sizes,
            batch,
            w_off: Vec::new(),
            act_off: Vec::new(),
            weight_words: 0,
            acts: 0,
            passes: Vec::new(),
            train: Vec::new(),
            evaluations: Vec::new(),
        };
        let layers = plan.layers();
        for l in 0..layers {
            plan.w_off.push(plan.weight_words);
            plan.weight_words += plan.weights_of(l);
            plan.act_off.push(plan.acts);
            plan.acts += SLOTS * plan.sizes[l + 1];
        }
        plan.train = (0..layers)
            .map(|l| {
                let pass = plan.layer_pass(l);
                plan.slot(pass)
            })
            .collect();
        let mut chunk = 0;
        while chunk < val_len {
            let samples = SLOTS.min(val_len - chunk);
            let eval_pass = |plan: &Self, l| Pass {
                samples,
                eval: 1,
                chunk,
                ..plan.layer_pass(l)
            };
            let forward = (0..layers)
                .map(|l| {
                    let pass = eval_pass(&plan, l);
                    plan.slot(pass)
                })
                .collect();
            let last = eval_pass(&plan, layers - 1);
            let evaluate = plan.slot(last);
            plan.evaluations.push(Evaluation {
                forward,
                evaluate,
                samples,
            });
            chunk += SLOTS;
        }
        plan
    }

    fn layers(&self) -> usize {
        self.sizes.len() - 1
    }

    fn weights_of(&self, l: usize) -> u32 {
        self.sizes[l] * self.sizes[l + 1] + self.sizes[l + 1]
    }

    fn slot(&mut self, pass: Pass) -> u32 {
        self.passes.push(pass);
        (self.passes.len() - 1) as u32
    }

    fn layer_pass(&self, l: usize) -> Pass {
        Pass {
            fan_in: self.sizes[l],
            fan_out: self.sizes[l + 1],
            w_off: self.w_off[l],
            in_off: if l == 0 { NO_ACTS } else { self.act_off[l - 1] },
            out_off: self.act_off[l],
            delta_off: self.act_off[l],
            delta_in_off: if l == 0 { 0 } else { self.act_off[l - 1] },
            hidden: u32::from(l + 1 < self.layers()),
            samples: self.batch,
            eval: 0,
            chunk: 0,
        }
    }

    fn slot_words(&self) -> Vec<u32> {
        let mut slot_words = vec![0u32; self.passes.len() * (SLOT_BYTES as usize / 4)];
        for (i, pass) in self.passes.iter().enumerate() {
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
        slot_words
    }

    fn train_step(&self, k: &Nn, group: &wgpu::BindGroup, cp: &mut wgpu::ComputePass<'_>) {
        let last = self.layers() - 1;
        dispatch(cp, group, &k.pick, self.train[0], self.batch);
        for (l, &slot) in self.train.iter().enumerate() {
            let n = self.batch * self.sizes[l + 1];
            dispatch(cp, group, &k.forward, slot, n);
        }
        dispatch(cp, group, &k.softmax, self.train[last], self.batch);
        for (l, &slot) in self.train.iter().enumerate().skip(1).rev() {
            dispatch(cp, group, &k.backward, slot, self.batch * self.sizes[l]);
        }
        for (l, &slot) in self.train.iter().enumerate() {
            dispatch(cp, group, &k.update, slot, self.weights_of(l));
        }
        dispatch(cp, group, &k.finish, 0, 1);
    }

    fn evaluate(&self, k: &Nn, group: &wgpu::BindGroup, cp: &mut wgpu::ComputePass<'_>) {
        for e in &self.evaluations {
            for (l, &slot) in e.forward.iter().enumerate() {
                let n = e.samples * self.sizes[l + 1];
                dispatch(cp, group, &k.forward, slot, n);
            }
            dispatch(cp, group, &k.evaluate, e.evaluate, e.samples);
        }
    }
}

/// Runs `pipeline` with the parameters of `slot`, for at least `invocations` elements.
fn dispatch(
    cp: &mut wgpu::ComputePass<'_>,
    group: &wgpu::BindGroup,
    pipeline: &wgpu::ComputePipeline,
    slot: u32,
    invocations: u32,
) {
    cp.set_pipeline(pipeline);
    cp.set_bind_group(0, group, &[(u64::from(slot) * SLOT_BYTES) as u32]);
    cp.dispatch_workgroups(invocations.div_ceil(WORKGROUP_SIZE).max(1), 1, 1);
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
        let sizes: Vec<u32> = cfg.sizes(data.dim).iter().map(|&s| s as u32).collect();
        let plan = Plan::new(sizes, 1 << p.batch_log2, data.val_y.len() as u32);

        // Every device starts from the same bytes: the reference's initial weights.
        let initial: Vec<u8> = kernels::nn::init_layers(&cfg, data.dim)
            .iter()
            .flat_map(|l| l.w.iter().chain(&l.b))
            .flat_map(|v| v.to_le_bytes())
            .collect();
        anyhow::ensure!(
            initial.len() == plan.weight_words as usize * 4,
            "weights of the wrong size"
        );
        let (pixels, labels) = self.dataset_buffers(k, &p.dataset)?;
        let rw = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC;
        let zeros = vec![0; plan.acts as usize * 4];
        let buffers = Buffers {
            pixels,
            labels,
            weights: self.upload("nn weights", &initial, rw),
            acts: self.upload("nn acts", &zeros, wgpu::BufferUsages::STORAGE),
            deltas: self.upload("nn deltas", &zeros, wgpu::BufferUsages::STORAGE),
            state: self.upload("nn state", &[0; STATE_WORDS * 4], rw),
            run: self.upload(
                "nn run",
                &words(&[
                    p.steps,
                    plan.batch,
                    p.batch_log2,
                    p.lr_q16,
                    p.seed,
                    data.train_y.len() as u32,
                    data.dim as u32,
                    plan.layers() as u32,
                ]),
                wgpu::BufferUsages::UNIFORM,
            ),
            slots: self.upload(
                "nn slots",
                &words(&plan.slot_words()),
                wgpu::BufferUsages::UNIFORM,
            ),
        };
        let bind_group = self.bind_nn(k, &buffers);

        // A rejected command buffer runs nothing and would hand back the initial
        // weights: fail the unit instead of reporting a wrong answer.
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut step = 0;
        while step < p.steps {
            check_stop(stop)?;
            let steps = step..(step + STEPS_PER_SUBMIT).min(p.steps);
            // One submission in flight keeps the GPU available to the rest of the system.
            self.submit(|cp| {
                for _ in steps {
                    plan.train_step(k, &bind_group, cp);
                }
            })?;
            step += STEPS_PER_SUBMIT;
        }
        self.submit(|cp| plan.evaluate(k, &bind_group, cp))?;
        if let Some(error) = pollster::block_on(scope.pop()) {
            bail!("network kernel rejected: {error}");
        }
        self.nn_output(&buffers, plan.weight_words)
    }

    /// Runs one compute pass and waits for it.
    fn submit(&self, record: impl FnOnce(&mut wgpu::ComputePass<'_>)) -> anyhow::Result<()> {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        record(&mut encoder.begin_compute_pass(&Default::default()));
        self.queue.submit([encoder.finish()]);
        self.wait()?;
        Ok(())
    }

    fn bind_nn(&self, k: &Nn, buffers: &Buffers) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nn"),
            layout: &k.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffers.run.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &buffers.slots,
                        offset: 0,
                        size: NonZeroU64::new(SLOT_BYTES),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: buffers.pixels.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: buffers.labels.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: buffers.weights.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: buffers.acts.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: buffers.deltas.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: buffers.state.as_entire_binding(),
                },
            ],
        })
    }

    fn nn_output(&self, buffers: &Buffers, weight_words: u32) -> anyhow::Result<UnitOutput> {
        let final_weights = self.read_back(&buffers.weights, u64::from(weight_words) * 4)?;
        let s: Vec<u32> = self
            .read_back(&buffers.state, (STATE_WORDS * 4) as u64)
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
