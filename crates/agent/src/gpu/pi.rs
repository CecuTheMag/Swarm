//! Monte Carlo π (spec 0001) on the GPU, as `web/src/lib/gpu/pi.ts` runs it.

use super::{Gpu, check_stop, words};
use anyhow::bail;
use std::sync::atomic::AtomicBool;

/// The browser's π kernel, byte for byte: its SHA-256 is the template's pin.
pub const PI_WGSL: &str = include_str!("../../../../templates/pi/pi.wgsl");
/// Known answers the GPU must reproduce exactly before it computes any unit.
const VECTORS: &str = include_str!("../../../../templates/pi/vectors.json");

const WORKGROUP_SIZE: u32 = 256;
/// Samples per dispatch: short enough that a slow GPU finishes well within the driver's
/// watchdog.
const CHUNK_SAMPLES: u32 = 1 << 22;
const SAMPLES_PER_INVOCATION: u32 = 64;

pub(super) struct Pi {
    pipeline: wgpu::ComputePipeline,
    bind_group: wgpu::BindGroup,
    params: wgpu::Buffer,
    count: wgpu::Buffer,
}

impl Pi {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("pi"),
            source: wgpu::ShaderSource::Wgsl(PI_WGSL.into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("pi"),
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let buffer = |label, size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let params = buffer(
            "pi params",
            16,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        let count = buffer(
            "pi count",
            4,
            wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
        );
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pi"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: count.as_entire_binding(),
                },
            ],
        });
        Self {
            pipeline,
            bind_group,
            params,
            count,
        }
    }
}

impl Gpu {
    /// Points of the unit inside the circle, as `kernels::pi::count_inside` counts them;
    /// None when π does not run on this GPU.
    pub fn count_inside(
        &self,
        seed: u32,
        unit_index: u32,
        samples: u32,
        stop: &AtomicBool,
    ) -> Option<anyhow::Result<u32>> {
        let k = self.pi.as_ref()?;
        Some(self.run_pi(k, seed, unit_index, samples, stop))
    }

    fn run_pi(
        &self,
        k: &Pi,
        seed: u32,
        unit_index: u32,
        samples: u32,
        stop: &AtomicBool,
    ) -> anyhow::Result<u32> {
        self.queue.write_buffer(&k.count, 0, &0u32.to_le_bytes());
        let mut start = 0u32;
        while start < samples {
            check_stop(stop)?;
            let end = start.saturating_add(CHUNK_SAMPLES).min(samples);
            let invocations = (end - start).div_ceil(SAMPLES_PER_INVOCATION);
            let workgroups = invocations.div_ceil(WORKGROUP_SIZE).max(1);
            // The queue runs in submission order: each dispatch sees its own params.
            self.queue
                .write_buffer(&k.params, 0, &words(&[seed, unit_index, start, end]));
            let mut encoder = self.device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_compute_pass(&Default::default());
                pass.set_pipeline(&k.pipeline);
                pass.set_bind_group(0, &k.bind_group, &[]);
                pass.dispatch_workgroups(workgroups, 1, 1);
            }
            self.queue.submit([encoder.finish()]);
            // One chunk at a time keeps the GPU available to the rest of the system.
            self.wait()?;
            start = end;
        }
        let bytes = self.read_back(&k.count, 4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    /// Every known answer, exactly.
    pub(super) fn check_pi(&self) -> anyhow::Result<()> {
        #[derive(serde::Deserialize)]
        struct Vector {
            seed: u32,
            unit_index: u32,
            samples: u32,
            inside: u32,
        }
        let Some(k) = &self.pi else { return Ok(()) };
        for v in serde_json::from_str::<Vec<Vector>>(VECTORS)? {
            let got = self.run_pi(k, v.seed, v.unit_index, v.samples, &AtomicBool::new(false))?;
            if got != v.inside {
                bail!(
                    "seed {}, unit {}, {} samples: {got} inside, not {}",
                    v.seed,
                    v.unit_index,
                    v.samples,
                    v.inside
                );
            }
        }
        Ok(())
    }
}
