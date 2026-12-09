//! The path tracer (spec 0003) on the GPU, as `web/src/lib/gpu/pt.ts` runs it. Floats:
//! a GPU may fuse or approximate operations, so its tiles agree with the reference within
//! the coordinator's tolerance (`protocol::templates::pt::tiles_agree`), not to the bit.

use super::{Gpu, check_stop, words};
use anyhow::{bail, ensure};
use protocol::templates::pt::{UnitParams, tiles_agree};
use std::sync::atomic::AtomicBool;

/// The browser's path tracer, byte for byte: its SHA-256 is the template's pin.
pub const PT_WGSL: &str = include_str!("../../../../templates/pt/pt.wgsl");
const VECTORS: &str = include_str!("../../../../templates/pt/vectors.json");

const MAX_TILE: u32 = 128;
/// Paths per dispatch: short enough that a slow GPU finishes well within the driver's
/// watchdog.
const PATHS_PER_DISPATCH: u32 = 1 << 16;

pub(super) struct Pt {
    pipeline: wgpu::ComputePipeline,
    bind_group: wgpu::BindGroup,
    params: wgpu::Buffer,
    sums: wgpu::Buffer,
}

impl Pt {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("pt"),
            source: wgpu::ShaderSource::Wgsl(PT_WGSL.into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("pt"),
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pt params"),
            size: 48,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sums = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pt sums"),
            size: u64::from(MAX_TILE * MAX_TILE * 3 * 4),
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pt"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: sums.as_entire_binding(),
                },
            ],
        });
        Self {
            pipeline,
            bind_group,
            params,
            sums,
        }
    }
}

impl Gpu {
    /// The tile's radiance sums (`w × h × 3`, row by row), as `kernels::pt::render_tile`
    /// computes them within GPU rounding; None when the path tracer does not run here.
    pub fn render_tile(
        &self,
        p: &UnitParams,
        stop: &AtomicBool,
    ) -> Option<anyhow::Result<Vec<f32>>> {
        let k = self.pt.as_ref()?;
        Some(self.run_pt(k, p, stop))
    }

    fn run_pt(&self, k: &Pt, p: &UnitParams, stop: &AtomicBool) -> anyhow::Result<Vec<f32>> {
        ensure!(
            (1..=MAX_TILE).contains(&p.w) && (1..=MAX_TILE).contains(&p.h),
            "tile {}×{} outside 1..={MAX_TILE}",
            p.w,
            p.h
        );
        let bytes = u64::from(p.w * p.h * 3 * 4);
        self.queue
            .write_buffer(&k.sums, 0, &vec![0u8; bytes as usize]);
        // Each dispatch adds the next samples to the running sums, in order, as the
        // reference does.
        let chunk = (PATHS_PER_DISPATCH / (p.w * p.h)).max(1);
        let mut done = 0u32;
        while done < p.spp {
            check_stop(stop)?;
            let count = chunk.min(p.spp - done);
            let first = p.pass.wrapping_mul(p.spp).wrapping_add(done);
            self.queue.write_buffer(
                &k.params,
                0,
                &words(&[p.width, p.height, p.x, p.y, p.w, p.h, first, count, p.seed]),
            );
            let mut encoder = self.device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_compute_pass(&Default::default());
                pass.set_pipeline(&k.pipeline);
                pass.set_bind_group(0, &k.bind_group, &[]);
                pass.dispatch_workgroups(p.w.div_ceil(8), p.h.div_ceil(8), 1);
            }
            self.queue.submit([encoder.finish()]);
            self.wait()?;
            done += count;
        }
        let raw = self.read_back(&k.sums, bytes)?;
        Ok(raw
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect())
    }

    /// Every known answer, within the coordinator's tolerance.
    pub(super) fn check_pt(&self) -> anyhow::Result<()> {
        #[derive(serde::Deserialize)]
        struct Vector {
            #[serde(flatten)]
            params: UnitParams,
            rgb: Vec<f32>,
        }
        let Some(k) = &self.pt else { return Ok(()) };
        for v in serde_json::from_str::<Vec<Vector>>(VECTORS)? {
            let got = self.run_pt(k, &v.params, &AtomicBool::new(false))?;
            if !tiles_agree(&got, &v.rgb) {
                bail!(
                    "tile {}×{} at ({}, {}) differs from the reference",
                    v.params.w,
                    v.params.h,
                    v.params.x,
                    v.params.y
                );
            }
        }
        Ok(())
    }
}
