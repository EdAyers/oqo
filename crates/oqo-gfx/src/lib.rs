//! oqo's screen: a wgpu character-grid renderer (braille dots, glow) that
//! draws a [`scene::Scene`]. Lifted from the gfx spike / gesture lab. Knows
//! nothing about windows: `oqo-edge` drives it from a surface, tests and
//! `oqo replay` drive it offscreen and write PNGs.

pub mod renderer;
pub mod scene;

pub use renderer::Renderer;
use std::path::Path;

/// Offscreen device for headless rendering (no window or surface).
/// `None` when there is no GPU adapter (CI): callers skip.
pub fn headless_device() -> Option<(wgpu::Device, wgpu::Queue, String)> {
    std::panic::catch_unwind(|| {
        let inst = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let adapter =
            pollster::block_on(inst.request_adapter(&wgpu::RequestAdapterOptions::default()))?;
        let name = adapter.get_info().name;
        let (d, q) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default(), None))
                .ok()?;
        Some((d, q, name))
    })
    .ok()
    .flatten()
}

pub fn write_png(path: &Path, w: u32, h: u32, rgba: &[u8]) -> std::io::Result<()> {
    let f = std::fs::File::create(path)?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(rgba)?;
    Ok(())
}
