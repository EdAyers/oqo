use crate::{p, tel};
use oqo_module::{
    ActionEvent, ActionPhase, Canvas, Modulator, NoteEvent, ParamBlock, ProcessCtx, Stereo,
    Telemetry, View, ViewCtx,
};

/// One modulator. The host calls `process` once per 64-frame cell (any 1..=64 frames
/// is allowed: advance your state by `ctx.frames`, never once per call) and uses the
/// value for the whole cell; it ramps between cells, so no zipper noise. State is plain
/// fields; allocate in `create`, never here.
pub struct TplModulator {
    /// Position in the cycle, `0..1`.
    phase: f64,
}

impl TplModulator {
    pub fn new() -> Self {
        Self { phase: 0.0 }
    }
}

impl Default for TplModulator {
    fn default() -> Self {
        Self::new()
    }
}

/// One cycle of each shape at `w` in `0..1`: `-1..1`, starting at 0 (or -1) and rising.
fn shape(i: usize, w: f32) -> f32 {
    match i {
        0 => (w * std::f32::consts::TAU).sin(),
        1 => 1.0 - 4.0 * (w - 0.5).abs(),
        2 => {
            if w < 0.5 {
                1.0
            } else {
                -1.0
            }
        }
        _ => 2.0 * w - 1.0,
    }
}

impl Modulator for TplModulator {
    fn process(
        &mut self,
        ctx: &ProcessCtx,
        params: &ParamBlock,
        _notes: &[NoteEvent],
        _sidechain: Option<&Stereo>,
        actions: &[ActionEvent],
        tel: &mut Telemetry,
    ) -> f32 {
        // The click: only `Press` acts (a `Release` you never saw a `Press` for is ignored).
        for a in actions {
            if a.phase == ActionPhase::Press {
                self.phase = 0.0;
            }
        }
        // Params arrive as plain values (Hz here; a stepped param is an index). To lock to
        // the clock instead, derive the phase from `ctx.transport.beat` (the beat at the
        // start of this call): it is exact however the host cuts blocks.
        self.phase += params.get(p::RATE) as f64 * ctx.frames as f64 / ctx.sample_rate as f64;
        self.phase -= self.phase.floor();
        let w = self.phase as f32;
        let v = shape(params.index(p::SHAPE), w);
        // Telemetry: latest value wins; events are counters, never queues.
        tel.words[tel::VALUE] = v;
        tel.words[tel::PHASE] = w;
        v
    }

    /// Forget everything (swap). Real-time safe.
    fn reset(&mut self) {
        self.phase = 0.0;
    }
}

/// The module's stage: draws from params + telemetry (the host adds its own header line
/// above, where the modulator is aimed). It may keep its own state and animate on
/// `ctx.time`; it may not touch audio. Canvas: `size()` in cells, `text(col, row, ..)`,
/// braille `dot(x, y, ..)` with 2x4 dots per cell. Levels are brightness 0..=1. Must
/// survive any canvas size.
pub struct TplModView;

impl View for TplModView {
    fn draw(&mut self, ctx: &ViewCtx, canvas: &mut dyn Canvas) {
        let (cw, ch) = canvas.size();
        if cw < 8 || ch < 3 {
            return;
        }
        let (w, h) = (cw as i32 * 2, ch as i32 * 4);
        let shape_i = ctx.params[p::SHAPE] as usize;
        let (top, bot) = (2, h - 6);
        // one cycle of the wave across the stage, a dot riding it at the live phase
        for x in 0..w {
            let v = shape(shape_i, x as f32 / w as f32);
            let y = (top + bot) / 2 - (v * (bot - top) as f32 / 2.0) as i32;
            canvas.dot(x, y, 0.5);
        }
        let live = ctx.telemetry.words[tel::PHASE];
        let y =
            (top + bot) / 2 - (ctx.telemetry.words[tel::VALUE] * (bot - top) as f32 / 2.0) as i32;
        let x = (live * w as f32) as i32;
        for dy in -2..=2 {
            canvas.dot(x, y + dy, 1.0);
            canvas.dot(x + 1, y + dy, 1.0);
        }
        canvas.text(
            0,
            ch - 1,
            &format!(
                "{:.2}Hz  value {:+.2}",
                ctx.params[p::RATE],
                ctx.telemetry.words[tel::VALUE]
            ),
            0.55,
        );
    }
}
