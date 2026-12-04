//! Headless PNG frames: session + telemetry snapshots → `ui::build` → wgpu
//! offscreen → PNG. The same scene function the window uses; the module's view
//! instance persists across frames (so views may animate), driven by log time.

use crate::Track;
use crate::replay::Snap;
use crate::ui::{self, Hud};
use oqo_gfx::{Renderer, headless_device, write_png};
use oqo_module::ModuleEntry;
use std::path::{Path, PathBuf};

/// One PNG per snapshot into `dir`. `Ok(None)` when there is no GPU adapter.
pub fn render_frames(
    snaps: &[Snap],
    entry: &'static ModuleEntry,
    dir: &Path,
    size: (u32, u32),
) -> std::io::Result<Option<Vec<(PathBuf, f64)>>> {
    render_track_frames(snaps, &Track::new(entry), dir, size)
}

pub fn render_track_frames(
    snaps: &[Snap],
    track: &Track,
    dir: &Path,
    (w, h): (u32, u32),
) -> std::io::Result<Option<Vec<(PathBuf, f64)>>> {
    let Some((d, q, _)) = headless_device() else {
        return Ok(None);
    };
    std::fs::create_dir_all(dir)?;
    let mut r = Renderer::new(d, q, wgpu::TextureFormat::Rgba8Unorm, w, h);
    let mut views = track.views();
    let hud = Hud {
        lines: vec!["replay".into()],
    };
    let mut out = Vec::new();
    let mut prev = 0.0;
    for (i, s) in snaps.iter().enumerate() {
        let scene = ui::build_views(
            &s.session,
            &s.snapshot,
            &mut views,
            s.secs,
            (s.secs - prev) as f32,
            &hud,
        );
        prev = s.secs;
        let rgba = r.render_to_rgba(&scene, s.secs as f32);
        let p = dir.join(format!("frame-{i:03}-{:.2}s.png", s.secs));
        write_png(&p, w, h, &rgba)?;
        out.push((p, s.secs));
    }
    Ok(Some(out))
}
