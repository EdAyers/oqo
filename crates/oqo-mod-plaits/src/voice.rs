use crate::desc::{MODEL_GAIN, MODELS, TEL_ENGINE, TEL_VOICE0};
use crate::p;
use mi_plaits_dsp::voice::{Modulations, Patch, Voice as Plaits};
use oqo_module::{Stereo, Telemetry, Voice, VoiceCtx, VoiceStart, VoiceStatus};

/// Plaits renders fixed blocks of this many frames (its engines size their buffers for it).
const BLOCK: usize = 24;

/// Engines that must be *struck* (a rising edge on note-on, high while the key is held):
/// the three DX7 banks and string, modal, kick, snare, hat. For the others the trigger is
/// left unpatched: they sound continuously and the host ENV shapes them.
fn is_struck(engine: usize) -> bool {
    matches!(engine, 2..=4 | 19..=23)
}

/// One Plaits voice. The host calls `process` with 1..=64 frames, Plaits wants 24: a tiny
/// FIFO re-blocks. A block is rendered at the frame where the FIFO runs dry, with the
/// params and pitch the host's ramps have *at that frame*, so the output depends only on
/// the voice's own sample count and not on where the host cut its calls.
pub struct PlaitsVoice {
    plaits: Box<Plaits<'static>>,
    patch: Patch,
    mods: Modulations,
    out: [f32; BLOCK],
    aux: [f32; BLOCK],
    /// Next unread frame of `out`/`aux`; `BLOCK` = empty.
    pos: usize,
    gain: f32,
    /// Loudness trim of the current model.
    trim: f32,
}

impl PlaitsVoice {
    pub fn boxed(sr: f32) -> Box<Self> {
        let mut plaits = Box::new(Plaits::new(BLOCK, sr));
        plaits.init();
        Box::new(Self {
            plaits,
            patch: Patch::default(),
            mods: Modulations {
                trigger_patched: false,
                ..Default::default()
            },
            out: [0.0; BLOCK],
            aux: [0.0; BLOCK],
            pos: BLOCK,
            gain: 1.0,
            trim: 1.0,
        })
    }

    fn render_block(&mut self, ctx: &VoiceCtx, i: usize) {
        let n = ctx.frames;
        let strip = ctx.params.index(p::MODEL).min(MODELS.len() - 1);
        let model = MODELS[strip].1;
        self.trim = MODEL_GAIN[strip];
        // Plaits eats one note per block: the pitch at the block's first frame (looking ahead
        // inside the host's call would depend on where the host cut it)
        self.patch.note = ctx.pitch.at(i, n);
        self.patch.engine = model;
        self.patch.harmonics = ctx.params.ramp(p::HARM).at(i, n).clamp(0.0, 1.0);
        self.patch.timbre = ctx.params.ramp(p::TIMBRE).at(i, n).clamp(0.0, 1.0);
        self.patch.morph = ctx.params.ramp(p::MORPH).at(i, n).clamp(0.0, 1.0);
        self.mods.trigger_patched = is_struck(model);
        self.mods.trigger = if ctx.gate { 1.0 } else { 0.0 };
        self.plaits
            .render(&self.patch, &self.mods, &mut self.out, &mut self.aux);
        self.pos = 0;
    }
}

impl Voice for PlaitsVoice {
    fn start(&mut self, note: &VoiceStart, _ctx: &VoiceCtx) {
        self.gain = 0.55 + 0.45 * note.velocity.clamp(0.0, 1.0);
        if note.retrigger {
            self.plaits.retrigger();
            self.pos = BLOCK; // render a fresh block at the very first frame
        }
    }

    fn process(&mut self, ctx: &VoiceCtx, out: &mut Stereo, tel: &mut Telemetry) -> VoiceStatus {
        let n = ctx.frames;
        let mut peak = 0.0f32;
        for i in 0..n {
            if self.pos >= BLOCK {
                self.render_block(ctx, i);
            }
            // OUT is the main signal, AUX the engine's variant (sub, second wave, ...):
            // a little mid/side so the voice has width but folds to mono unharmed.
            let (m, s) = (self.out[self.pos], self.aux[self.pos]);
            self.pos += 1;
            let l = (0.8 * m + 0.3 * s) * self.gain * self.trim * 0.5;
            let r = (0.8 * m - 0.3 * s) * self.gain * self.trim * 0.5;
            out.l[i] += l;
            out.r[i] += r;
            peak = peak.max(l.abs().max(r.abs()));
        }
        tel.words[TEL_ENGINE] = self.plaits.active_engine() as f32;
        tel.words[TEL_VOICE0 + ctx.index] = peak;
        VoiceStatus::Active
    }

    fn reset(&mut self) {
        self.plaits.retrigger();
        self.pos = BLOCK;
    }
}
