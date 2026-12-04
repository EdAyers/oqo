//! wgpu character-grid renderer (from the gfx spike), as a lib so other labs can reuse it.

pub mod renderer;
pub use renderer::Renderer;

/// Offscreen device for headless rendering (no window or surface).
pub fn headless_device() -> (wgpu::Device, wgpu::Queue, String) {
    let inst = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
    let adapter = pollster::block_on(inst.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("no adapter");
    let name = adapter.get_info().name;
    let (d, q) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default(), None))
            .unwrap();
    (d, q, name)
}
