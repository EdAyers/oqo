//! Headless PNG frames: session state → `ui::build` → wgpu offscreen → PNG.
//! The same scene function the window uses.

use crate::replay;
use crate::ui::{self, Hud};
use lab_gfx_wgpu::{Renderer, headless_device};
use oqo_io::InputEvent;
use std::path::{Path, PathBuf};

pub fn write_png(path: &Path, w: u32, h: u32, rgba: &[u8]) -> std::io::Result<()> {
    let f = std::fs::File::create(path)?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(rgba)?;
    Ok(())
}

/// Render a frame every `every_s` of log time (plus the first and last) into `dir`.
/// Returns the written paths with their log time in seconds.
pub fn render_frames(
    events: &[InputEvent],
    pressure_scale: f32,
    dir: &Path,
    every_s: f64,
    (w, h): (u32, u32),
) -> std::io::Result<Vec<(PathBuf, f64)>> {
    std::fs::create_dir_all(dir)?;
    let t0 = events.first().map_or(0, |e| e.t().0);
    let mut snaps = Vec::new();
    let mut next = 0.0;
    let mut last = None;
    replay::run_with(events, replay::SAMPLE_RATE, pressure_scale, 4096, |t, s| {
        let secs = (t.max(t0) - t0) as f64 / 1e9;
        if secs >= next {
            snaps.push((secs, s.clone()));
            next = secs + every_s;
        }
        last = Some((secs, s.clone()));
    });
    if let Some(l) = last
        && snaps.last().is_none_or(|s| s.0 < l.0)
    {
        snaps.push(l);
    }
    let Some(adapter) = headless_device_opt() else {
        return Err(std::io::Error::other("no GPU adapter"));
    };
    let mut r = Renderer::new(adapter.0, adapter.1, wgpu::TextureFormat::Rgba8Unorm, w, h);
    let hud = Hud {
        lines: vec!["replay".into()],
    };
    let mut out = Vec::new();
    for (i, (secs, s)) in snaps.iter().enumerate() {
        let scene = ui::build(s, *secs as f32, &hud);
        let rgba = r.render_to_rgba(&scene, *secs as f32);
        let p = dir.join(format!("frame-{i:03}-{secs:.2}s.png"));
        write_png(&p, w, h, &rgba)?;
        out.push((p, *secs));
    }
    Ok(out)
}

fn headless_device_opt() -> Option<(wgpu::Device, wgpu::Queue)> {
    std::panic::catch_unwind(|| {
        let (d, q, _) = headless_device();
        (d, q)
    })
    .ok()
}
