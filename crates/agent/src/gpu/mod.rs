//! The GPU path (spec 0022): the **same WGSL** the browser runs, through `wgpu` on
//! Vulkan, Metal or DX12, dispatched the way the browser dispatches it
//! (`web/src/lib/gpu`). Each kernel takes units only after it reproduces its template's
//! known answers (`templates/*/vectors.json`); one that does not leaves its template to
//! the CPU.

mod nn;
mod pi;
mod pt;
mod sw;

pub use nn::NN_WGSL;
pub use pi::PI_WGSL;
pub use pt::PT_WGSL;
pub use sw::SW_WGSL;

use anyhow::Context;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

/// What the agent reports about its GPU.
#[derive(Debug, Clone)]
pub struct GpuInfo {
    pub name: String,
    pub vendor: String,
    pub backend: String,
    /// A renderer in software on the CPU (Windows' Basic Render Driver, llvmpipe,
    /// lavapipe), not a graphics card.
    pub software: bool,
}

/// One GPU with the kernels that passed their checks.
pub struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pub info: GpuInfo,
    pi: Option<pi::Pi>,
    pt: Option<pt::Pt>,
    nn: Option<nn::Nn>,
    sw: Option<sw::Sw>,
}

impl Gpu {
    /// The best GPU there is (`WGPU_BACKEND` and the like may choose another), with
    /// every kernel compiled and checked. An error means no kernel passed: use the CPU.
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
        // An error outside the scopes the kernels open must not end the process: log it.
        // The kernels check their own work inside an error scope.
        device.on_uncaptured_error(Arc::new(|e: wgpu::Error| {
            tracing::error!("GPU error: {e}");
        }));
        let pi = pi::Pi::new(&device);
        let pt = pt::Pt::new(&device);
        let nn = nn::Nn::new(&device);
        let sw = sw::Sw::new(&device);
        let mut gpu = Self {
            device,
            queue,
            info: GpuInfo {
                vendor: vendor_name(adapter_info.vendor, &adapter_info.name),
                name: adapter_info.name,
                backend: format!("{:?}", adapter_info.backend).to_lowercase(),
                software: adapter_info.device_type == wgpu::DeviceType::Cpu,
            },
            pi: Some(pi),
            pt: Some(pt),
            nn: Some(nn),
            sw: Some(sw),
        };
        if let Err(e) = gpu.check_pi() {
            tracing::warn!("π stays on the CPU: {e:#}");
            gpu.pi = None;
        }
        if let Err(e) = gpu.check_pt() {
            tracing::warn!("the path tracer stays on the CPU: {e:#}");
            gpu.pt = None;
        }
        if let Err(e) = gpu.check_nn() {
            tracing::warn!("the neural sweep stays on the CPU: {e:#}");
            gpu.nn = None;
        }
        if let Err(e) = gpu.check_sw() {
            tracing::warn!("sequence alignment stays on the CPU: {e:#}");
            gpu.sw = None;
        }
        anyhow::ensure!(
            gpu.pi.is_some() || gpu.pt.is_some() || gpu.nn.is_some() || gpu.sw.is_some(),
            "{} passed none of its checks",
            gpu.info.name
        );
        Ok(gpu)
    }

    /// The templates this GPU computes, e.g. `["pi", "pt", "nn"]`.
    pub fn templates(&self) -> Vec<&'static str> {
        [
            (self.pi.is_some(), protocol::templates::pi::ID),
            (self.pt.is_some(), protocol::templates::pt::ID),
            (self.nn.is_some(), protocol::templates::nn::ID),
            (self.sw.is_some(), protocol::templates::sw::ID),
        ]
        .into_iter()
        .filter_map(|(on, id)| on.then_some(id))
        .collect()
    }

    /// Waits until the GPU has done everything submitted so far.
    fn wait(&self) -> anyhow::Result<()> {
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .context("waiting for the GPU")?;
        Ok(())
    }

    /// The first `size` bytes of `src`, copied out through a staging buffer.
    fn read_back(&self, src: &wgpu::Buffer, size: u64) -> anyhow::Result<Vec<u8>> {
        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("read back"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(src, 0, &staging, 0, size);
        self.queue.submit([encoder.finish()]);
        let (tx, rx) = mpsc::channel();
        staging.map_async(wgpu::MapMode::Read, .., move |r| {
            let _ = tx.send(r);
        });
        self.wait()?;
        rx.recv()
            .context("the GPU did not answer")?
            .context("reading the GPU's answer")?;
        let bytes = staging
            .get_mapped_range(..)
            .map_err(|e| anyhow::anyhow!("reading the GPU's answer: {e:?}"))?
            .to_vec();
        staging.unmap();
        Ok(bytes)
    }

    /// A storage buffer filled with `bytes` (padded to whole 32-bit words).
    fn upload(&self, label: &str, bytes: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
        let mut padded = bytes.to_vec();
        padded.resize((bytes.len().div_ceil(4) * 4).max(16), 0);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: padded.len() as u64,
            usage,
            mapped_at_creation: true,
        });
        buffer
            .get_mapped_range_mut(..)
            .expect("mapped at creation")
            .copy_from_slice(&padded);
        buffer.unmap();
        buffer
    }
}

/// An error once the unit's session has ended: nobody wants the answer any more.
fn check_stop(stop: &AtomicBool) -> anyhow::Result<()> {
    anyhow::ensure!(!stop.load(Ordering::Relaxed), "stopped");
    Ok(())
}

fn words(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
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
