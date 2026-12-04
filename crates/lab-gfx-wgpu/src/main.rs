//! Graphics spike: wgpu candidate. Throwaway.
//!
//! just try gfx-wgpu                      windowed (keys 1-5 mode, f fullscreen, esc quit)
//! just try gfx-wgpu -- --secs 5          windowed, auto-exit, print frame stats
//! just try gfx-wgpu -- --png out.png [--mode 0..4] [--t 1.3] [--size 1920x1080]
//! just try gfx-wgpu -- --bench 600       headless GPU frame time
mod renderer;

use lab_gfxscene as scene;
use renderer::Renderer;
use std::sync::Arc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Fullscreen, Window, WindowId};

fn arg(name: &str) -> Option<String> {
    let a: Vec<String> = std::env::args().collect();
    a.iter()
        .position(|x| x == name)
        .and_then(|i| a.get(i + 1).cloned())
}

fn headless_device() -> (wgpu::Device, wgpu::Queue, String) {
    let inst = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
    let adapter = pollster::block_on(inst.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("no adapter");
    let name = adapter.get_info().name;
    let (d, q) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default(), None))
            .unwrap();
    (d, q, name)
}

fn size_arg() -> (u32, u32) {
    arg("--size")
        .and_then(|s| {
            s.split_once('x')
                .map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap()))
        })
        .unwrap_or((1920, 1080))
}

fn main() {
    let mode: usize = arg("--mode").and_then(|m| m.parse().ok()).unwrap_or(0);
    if let Some(path) = arg("--png") {
        let (w, h) = size_arg();
        let (d, q, _) = headless_device();
        let mut r = Renderer::new(d, q, wgpu::TextureFormat::Rgba8Unorm, w, h);
        let t: f32 = arg("--t").and_then(|m| m.parse().ok()).unwrap_or(1.51);
        let rgba = r.render_to_rgba(&scene::build(t, mode), t);
        let f = std::fs::File::create(&path).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&rgba).unwrap();
        println!("wrote {path} ({w}x{h})");
        return;
    }
    if let Some(n) = arg("--bench") {
        let n: u32 = n.parse().unwrap_or(600);
        let (w, h) = size_arg();
        let (d, q, name) = headless_device();
        let mut r = Renderer::new(d, q, wgpu::TextureFormat::Rgba8Unorm, w, h);
        let tex = r.device().create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = tex.create_view(&Default::default());
        let mut times = vec![];
        for i in 0..n + 30 {
            let t = i as f32 / 120.0;
            let t0 = Instant::now();
            r.render(&scene::build(t, 0), t, &view);
            r.wait_idle(); // include GPU execution
            if i >= 30 {
                times.push(t0.elapsed().as_secs_f64() * 1000.0);
            }
        }
        report("headless build+encode+GPU", &name, w, h, &mut times);
        return;
    }
    let ev = EventLoop::new().unwrap();
    ev.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        secs: arg("--secs").and_then(|s| s.parse().ok()),
        mode,
        start: Instant::now(),
        gfx: None,
        last: Instant::now(),
        intervals: vec![],
        cpu: vec![],
    };
    ev.run_app(&mut app).unwrap();
}

fn report(what: &str, dev: &str, w: u32, h: u32, ms: &mut [f64]) {
    ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let avg = ms.iter().sum::<f64>() / ms.len() as f64;
    let p = |q: f64| ms[((ms.len() - 1) as f64 * q) as usize];
    println!(
        "{what} [{dev} {w}x{h}] n={} avg={avg:.3}ms p50={:.3} p99={:.3} max={:.3} -> {:.0} fps",
        ms.len(),
        p(0.5),
        p(0.99),
        ms[ms.len() - 1],
        1000.0 / avg
    );
}

struct Gfx {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    r: Renderer,
    name: String,
}

struct App {
    secs: Option<f32>,
    mode: usize,
    start: Instant,
    gfx: Option<Gfx>,
    last: Instant,
    intervals: Vec<f64>,
    cpu: Vec<f64>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        let window = Arc::new(
            el.create_window(
                Window::default_attributes()
                    .with_title("oqo gfx-wgpu")
                    .with_inner_size(winit::dpi::LogicalSize::new(1280, 800)),
            )
            .unwrap(),
        );
        let inst = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let surface = inst.create_surface(window.clone()).unwrap();
        let adapter = pollster::block_on(inst.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .unwrap();
        let name = adapter.get_info().name;
        let (d, q) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default(), None))
                .unwrap();
        let caps = surface.get_capabilities(&adapter);
        let format = *caps
            .formats
            .iter()
            .find(|f| !f.is_srgb())
            .unwrap_or(&caps.formats[0]);
        let sz = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: sz.width.max(1),
            height: sz.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 1,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
        };
        surface.configure(&d, &config);
        let r = Renderer::new(d, q, format, config.width, config.height);
        self.gfx = Some(Gfx {
            window,
            surface,
            config,
            r,
            name,
        });
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        let Some(g) = self.gfx.as_mut() else { return };
        match ev {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) if s.width > 0 && s.height > 0 => {
                g.config.width = s.width;
                g.config.height = s.height;
                g.surface.configure(g.r.device(), &g.config);
                g.r.resize(s.width, s.height);
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed && !event.repeat =>
            {
                match event.logical_key {
                    Key::Named(NamedKey::Escape) => el.exit(),
                    Key::Character(c) => match c.as_str() {
                        "f" => {
                            let fs = g
                                .window
                                .fullscreen()
                                .is_none()
                                .then_some(Fullscreen::Borderless(None));
                            g.window.set_fullscreen(fs);
                        }
                        d @ ("1" | "2" | "3" | "4" | "5") => {
                            self.mode = d.parse::<usize>().unwrap() - 1
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            WindowEvent::RedrawRequested => {
                let t0 = Instant::now();
                let t = self.start.elapsed().as_secs_f32();
                let frame = match g.surface.get_current_texture() {
                    Ok(f) => f,
                    Err(_) => {
                        g.surface.configure(g.r.device(), &g.config);
                        return;
                    }
                };
                let view = frame.texture.create_view(&Default::default());
                g.r.render(&scene::build(t, self.mode), t, &view);
                g.window.pre_present_notify();
                frame.present();
                self.cpu.push(t0.elapsed().as_secs_f64() * 1000.0);
                self.intervals
                    .push(self.last.elapsed().as_secs_f64() * 1000.0);
                self.last = Instant::now();
                if let Some(s) = self.secs
                    && t > s
                {
                    let n = self.intervals.len();
                    let mut iv = self.intervals[10.min(n)..].to_vec();
                    let mut cpu = self.cpu[10.min(n)..].to_vec();
                    report(
                        "windowed frame interval (Fifo)",
                        &g.name,
                        g.config.width,
                        g.config.height,
                        &mut iv,
                    );
                    report(
                        "windowed CPU per frame (build+encode+present)",
                        &g.name,
                        g.config.width,
                        g.config.height,
                        &mut cpu,
                    );
                    el.exit();
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _el: &ActiveEventLoop) {
        if let Some(g) = &self.gfx {
            g.window.request_redraw();
        }
    }
}
