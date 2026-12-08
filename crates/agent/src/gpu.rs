//! The GPU path (spec 0022): the **same WGSL** the browser runs, through `wgpu` on
//! Vulkan, Metal or DX12. π first; the path tracer and the neural sweep follow.

use anyhow::{Context, bail};
use std::sync::mpsc;

/// The browser's π kernel, byte for byte: its SHA-256 is the template's pin.
pub const PI_WGSL: &str = include_str!("../../../templates/pi/pi.wgsl");
/// Known answers the GPU must reproduce before it computes anything.
const PI_VECTORS: &str = include_str!("../../../templates/pi/vectors.json");

const WORKGROUP_SIZE: u32 = 256;
/// Samples per dispatch, as in the browser (web/src/lib/gpu/pi.ts): short enough that
/// a slow GPU finishes well within the driver's watchdog.
const CHUNK_SAMPLES: u32 = 1 << 22;
const SAMPLES_PER_INVOCATION: u32 = 64;

/// What the agent reports about its GPU.
#[derive(Debug, Clone)]
pub struct GpuInfo {
    pub name: String,
    pub vendor: String,
    pub backend: String,
}

/// The π kernel compiled once on one GPU.
pub struct GpuPi {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    bind_group: wgpu::BindGroup,
    params: wgpu::Buffer,
    count: wgpu::Buffer,
    read: wgpu::Buffer,
    pub info: GpuInfo,
}

impl GpuPi {
    /// The best GPU there is (`WGPU_BACKEND` and the like may choose another), with the
    /// kernel compiled and its known answers checked. An error means: use the CPU.
    pub fn new() -> anyhow::Result<Self> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .context("no GPU")?;
        let adapter_info = adapter.get_info();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .context("opening the GPU")?;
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
        let read = buffer(
            "pi read",
            4,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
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
        let gpu = Self {
            device,
            queue,
            pipeline,
            bind_group,
            params,
            count,
            read,
            info: GpuInfo {
                vendor: vendor_name(adapter_info.vendor, &adapter_info.name),
                name: adapter_info.name,
                backend: format!("{:?}", adapter_info.backend).to_lowercase(),
            },
        };
        gpu.self_check()?;
        Ok(gpu)
    }

    /// Every known answer of `templates/pi/vectors.json`, exactly: a GPU or driver that
    /// computes one wrongly takes no units.
    fn self_check(&self) -> anyhow::Result<()> {
        #[derive(serde::Deserialize)]
        struct Vector {
            seed: u32,
            unit_index: u32,
            samples: u32,
            inside: u32,
        }
        let vectors: Vec<Vector> = serde_json::from_str(PI_VECTORS)?;
        for v in vectors {
            let got = self.count_inside(v.seed, v.unit_index, v.samples)?;
            if got != v.inside {
                bail!(
                    "{} computes π wrongly (seed {}, unit {}, {} samples: {got}, not {})",
                    self.info.name,
                    v.seed,
                    v.unit_index,
                    v.samples,
                    v.inside
                );
            }
        }
        Ok(())
    }

    /// Points of the unit inside the circle, as `kernels::pi::count_inside` counts them.
    pub fn count_inside(&self, seed: u32, unit_index: u32, samples: u32) -> anyhow::Result<u32> {
        self.queue.write_buffer(&self.count, 0, &0u32.to_le_bytes());
        let mut start = 0u32;
        while start < samples {
            let end = start.saturating_add(CHUNK_SAMPLES).min(samples);
            let invocations = (end - start).div_ceil(SAMPLES_PER_INVOCATION);
            let workgroups = invocations.div_ceil(WORKGROUP_SIZE).max(1);
            let params: Vec<u8> = [seed, unit_index, start, end]
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect();
            // The queue runs in submission order: each dispatch sees its own params.
            self.queue.write_buffer(&self.params, 0, &params);
            let mut encoder = self.device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_compute_pass(&Default::default());
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &self.bind_group, &[]);
                pass.dispatch_workgroups(workgroups, 1, 1);
            }
            self.queue.submit([encoder.finish()]);
            // One chunk at a time keeps the GPU available to the rest of the system.
            self.device
                .poll(wgpu::PollType::wait_indefinitely())
                .context("waiting for the GPU")?;
            start = end;
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&self.count, 0, &self.read, 0, 4);
        self.queue.submit([encoder.finish()]);
        let (tx, rx) = mpsc::channel();
        self.read.map_async(wgpu::MapMode::Read, .., move |r| {
            let _ = tx.send(r);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .context("waiting for the GPU")?;
        rx.recv()
            .context("the GPU did not answer")?
            .context("reading the GPU's answer")?;
        let inside = {
            let bytes = self
                .read
                .get_mapped_range(..)
                .map_err(|e| anyhow::anyhow!("reading the GPU's answer: {e:?}"))?;
            u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
        };
        self.read.unmap();
        Ok(inside)
    }
}

/// The vendor, as the browser reports it (`GPUAdapterInfo.vendor`), from its PCI id;
/// Metal gives none, so then from the adapter's name ("Apple M1 Max" → "apple").
fn vendor_name(id: u32, name: &str) -> String {
    match id {
        0 => name
            .split_whitespace()
            .next()
            .unwrap_or("unknown")
            .to_lowercase(),
        0x10de => "nvidia".into(),
        0x1002 | 0x1022 => "amd".into(),
        0x8086 => "intel".into(),
        0x106b => "apple".into(),
        0x13b5 => "arm".into(),
        0x5143 => "qualcomm".into(),
        0x10005 => "mesa".into(),
        other => format!("{other:#06x}"),
    }
}
