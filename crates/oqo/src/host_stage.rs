//! The stage of the host pages. The module draws its own stage on its pages; the
//! host pages (ENV and its shift layer SETTINGS) are the same for every module,
//! so the host draws them: the ADSR shape with a dot per sounding voice, and the
//! voice settings (mode, slots, glide, bend). Pure: params + telemetry in, dots out.

use crate::ui::format_value;
use oqo_engine::host_params::{
    BEND, BEND_RANGES, ENV_ATTACK, ENV_DECAY, ENV_RELEASE, ENV_SUSTAIN, GLIDE, HOST_PARAMS, KEY,
    MODE, MODE_LEGATO, MODE_MONO, SCALE, SCALES, TEMPO, VOICES,
};
use oqo_module::{Canvas, HostTelemetry, VoiceTel};

fn val(hp: &[f32], i: usize) -> f32 {
    hp.get(i).copied().unwrap_or(HOST_PARAMS[i].default)
}

/// An empty effect slot's stage: a sign saying so, and how to fill it.
pub fn empty_effect(c: &mut dyn Canvas, name: &str, key: &str) {
    let (w, h) = c.size();
    if w < 12 || h < 3 {
        return;
    }
    c.text(0, 0, &format!("{name}: empty (bypass)"), 0.7);
    c.text(
        0,
        2,
        &format!("press {key} again, or touch the pad, to pick a module for it"),
        0.45,
    );
    // a straight wire through the slot
    let (pw, ph) = (w as i32 * 2, h as i32 * 4);
    for x in 0..pw {
        c.dot(x, ph / 2, 0.25);
    }
}

/// An empty sequencer or modulator slot's stage: what the slot is, what can go in it, and
/// how to open the module picker.
pub fn empty_slot(c: &mut dyn Canvas, name: &str, what: &str, can_go: &[&str], key: &str) {
    let (w, h) = c.size();
    if w < 12 || h < 4 {
        return;
    }
    c.text(0, 0, &format!("{name}: empty. {what}"), 0.7);
    c.text(0, 2, &format!("can go here: {}", can_go.join("  ")), 0.45);
    c.text(
        0,
        3,
        &format!("press {key} again, or touch the pad, to pick one"),
        0.3,
    );
    let (pw, ph) = (w as i32 * 2, h as i32 * 4);
    for x in 0..pw {
        c.dot(x, ph / 2, 0.25);
    }
}

/// The exponential used for decay and release: 60 dB over the segment.
const K: f32 = 6.9;

struct Shape {
    x0: i32,
    xa: i32,
    xd: i32,
    xh: i32,
    xr: i32,
    top: i32,
    base: i32,
    s: f32,
}

impl Shape {
    fn y(&self, level: f32) -> i32 {
        self.base - (level.clamp(0.0, 1.0) * (self.base - self.top) as f32).round() as i32
    }

    /// Envelope level of a note held through to the end of the hold, at dot column `x`.
    fn level(&self, x: i32) -> f32 {
        let u = |a: i32, b: i32| (x - a) as f32 / (b - a).max(1) as f32;
        if x <= self.xa {
            u(self.x0, self.xa)
        } else if x <= self.xd {
            self.s + (1.0 - self.s) * (-K * u(self.xa, self.xd)).exp()
        } else if x <= self.xh {
            self.s
        } else {
            self.s * (-K * u(self.xh, self.xr)).exp()
        }
    }

    /// Where a voice sits on the shape, from its stage and envelope value.
    fn voice(&self, v: &VoiceTel) -> (i32, i32) {
        let e = v.env.clamp(0.0, 1.0);
        let lerp = |a: i32, b: i32, u: f32| a + ((b - a) as f32 * u.clamp(0.0, 1.0)).round() as i32;
        let x = match v.stage {
            0 => lerp(self.x0, self.xa, e),
            1 if e > self.s + 1e-3 => {
                lerp(self.xa, self.xd, ((1.0 - self.s) / (e - self.s)).ln() / K)
            }
            1 => (self.xd + self.xh) / 2,
            _ if e > self.s => self.xh,
            _ => lerp(self.xh, self.xr, (self.s.max(1e-3) / e.max(1e-6)).ln() / K),
        };
        (x, self.y(e))
    }
}

pub fn env_stage(c: &mut dyn Canvas, hp: &[f32], host: &HostTelemetry) {
    let (cw, ch) = c.size();
    if cw < 24 || ch < 5 {
        return;
    }
    let (w, h) = (cw as i32 * 2, ch as i32 * 4);
    let n = |i: usize| HOST_PARAMS[i].to_norm(val(hp, i));
    // segment widths: a perceptual share of the width, growing with the time
    let (wa, wd, wh, wr) = (
        0.05 + 0.17 * n(ENV_ATTACK),
        0.07 + 0.22 * n(ENV_DECAY),
        0.12,
        0.07 + 0.22 * n(ENV_RELEASE),
    );
    let margin = 6;
    let k = (w - 2 * margin) as f32 / (wa + wd + wh + wr);
    let x0 = margin;
    let xa = x0 + (wa * k) as i32;
    let xd = xa + (wd * k) as i32;
    let xh = xd + (wh * k) as i32;
    let xr = xh + (wr * k) as i32;
    let sh = Shape {
        x0,
        xa,
        xd,
        xh,
        xr,
        top: 4,
        base: h - 8,
        s: val(hp, ENV_SUSTAIN).clamp(0.0, 1.0),
    };
    for x in x0..=xr {
        let y = sh.y(sh.level(x));
        c.dot(x, y, 1.0);
        c.dot(x, y + 1, 0.6);
        if x % 4 == 0 {
            let mut yy = y + 4;
            while yy <= sh.base {
                c.dot(x, yy, 0.14);
                yy += 4;
            }
        }
    }
    // segment boundaries and labels
    for x in [xa, xd, xh] {
        for y in (sh.top..=sh.base).step_by(5) {
            c.dot(x, y, 0.22);
        }
    }
    for (letter, i, a, b) in [
        ("A", ENV_ATTACK, x0, xa),
        ("D", ENV_DECAY, xa, xd),
        ("S", ENV_SUSTAIN, xd, xh),
        ("R", ENV_RELEASE, xh, xr),
    ] {
        let txt = format!("{letter} {}", format_value(&HOST_PARAMS[i], val(hp, i)));
        let col = (((a + b) / 2) as usize / 2).saturating_sub(txt.len() / 2);
        c.text(col.min(cw.saturating_sub(txt.len())), ch - 1, &txt, 0.5);
    }
    c.text(0, 0, "ENVELOPE", 0.55);
    // a dot per sounding voice, riding the shape
    for v in host.voices.iter().filter(|v| v.active) {
        let (x, y) = sh.voice(v);
        let level = if v.stage >= 2 { 0.6 } else { 1.0 };
        let r = 3.2;
        for dy in -5..=5i32 {
            for dx in -10..=10i32 {
                if ((dx as f32 * 0.5).powi(2) + (dy as f32).powi(2)).sqrt() <= r {
                    c.dot(x + dx, y + dy, level);
                }
            }
        }
    }
}

/// "VOICES 1/8", plus how many voices beyond the limit are still sounding (kept from before a
/// mode or count change; they die with their keys), so the label and the bars agree.
fn voices_label(host: &HostTelemetry, slots: usize, allowed: usize, max_voices: usize) -> String {
    let over = host
        .voices
        .iter()
        .take(slots)
        .enumerate()
        .filter(|(i, v)| v.active && *i >= allowed)
        .count();
    if over > 0 {
        format!("VOICES {allowed}/{max_voices} (+{over} still ringing)")
    } else {
        format!("VOICES {allowed}/{max_voices}")
    }
}

pub fn settings_stage(c: &mut dyn Canvas, hp: &[f32], host: &HostTelemetry, max_voices: usize) {
    let (cw, ch) = c.size();
    if cw < 40 || ch < 7 {
        return;
    }
    let (w, h) = (cw as i32 * 2, ch as i32 * 4);
    let mode = val(hp, MODE).round() as usize;
    let (name, about) = match mode {
        MODE_MONO => (
            "MONO",
            "one voice, the last key wins, keys held below come back",
        ),
        MODE_LEGATO => (
            "LEGATO",
            "mono, and no new attack while a key is held: the pitch just moves",
        ),
        _ => (
            "POLY",
            "every key its own voice; the quietest releasing voice, else the oldest, is stolen",
        ),
    };
    c.text(0, 0, &format!("MODE  {name}"), 0.9);
    c.text(0, 1, about, 0.45);

    // voice slots: how many are allowed, which sound, how loud (mono modes use one)
    let allowed = if mode == MODE_MONO || mode == MODE_LEGATO {
        1
    } else {
        (val(hp, VOICES).round() as usize + 1).min(max_voices)
    };
    let slots = max_voices.min(8);
    let (bw, gap, y0, y1) = (10, 3, 14, h - 6);
    for i in 0..slots {
        let x = 2 + i as i32 * (bw + gap);
        let on = i < allowed;
        for yy in y0..=y1 {
            for xx in [x, x + bw] {
                if on || yy % 3 == 0 {
                    c.dot(xx, yy, if on { 0.5 } else { 0.15 });
                }
            }
        }
        for xx in x..=x + bw {
            c.dot(xx, y1, if on { 0.5 } else { 0.15 });
        }
        if let Some(v) = host.voices.get(i).filter(|v| v.active) {
            // a voice beyond the limit is a leftover (from a mode switch): drawn dimmer
            let lit = if on { 1.0 } else { 0.6 };
            let top = y1 - (v.env.clamp(0.0, 1.0) * (y1 - y0) as f32).round() as i32;
            for yy in top..y1 {
                for xx in x + 2..x + bw - 1 {
                    if (xx + yy) % 2 == 0 {
                        c.dot(xx, yy, if v.released { 0.5 } else { lit });
                    }
                }
            }
        }
    }
    c.text(
        0,
        ch - 1,
        &voices_label(host, slots, allowed, max_voices),
        0.5,
    );

    // glide: a low note, then a high one reached after the glide time
    let g = val(hp, GLIDE);
    let gx0 = (w / 2 + 14).min(w - 40);
    let (gl, gr) = (gx0, w - 6);
    let span = (gr - gl) as f32;
    let (ylo, yhi) = (h - 9, 14);
    let run = (g / 2.0).sqrt().clamp(0.0, 1.0) * span * 0.6; // 0 .. 60% of the width
    let step = gl + (span * 0.2) as i32;
    for x in gl..=gr {
        let y = if x < step {
            ylo
        } else if x as f32 >= step as f32 + run {
            yhi
        } else {
            let u = (x - step) as f32 / run.max(1.0);
            ylo - ((ylo - yhi) as f32 * u).round() as i32
        };
        c.dot(x, y, 1.0);
        if (x - step) as f32 >= 0.0 && ((x - step) as f32) <= run {
            c.dot(x, y + 1, 0.5);
        }
    }
    // a vertical riser for a step (no glide)
    if run < 1.0 {
        for y in yhi..=ylo {
            c.dot(step, y, 1.0);
        }
    }
    let gtxt = format!("GLIDE {}", format_value(&HOST_PARAMS[GLIDE], g));
    c.text((gl / 2) as usize, ch - 1, &gtxt, 0.5);
    let range = BEND_RANGES[(val(hp, BEND).round() as usize).min(BEND_RANGES.len() - 1)];
    let btxt = format!("BEND +-{range:.0}st");
    c.text(cw.saturating_sub(btxt.len()), 0, &btxt, 0.35);
}

/// What the host knows about a modulator slot's routing, for its header and ROUTING stage.
#[derive(Clone, Debug)]
pub struct RoutingInfo {
    pub m: usize,
    pub module: &'static str,
    /// `(module, param)` names of the target, `None` = OFF.
    pub target: Option<(String, &'static str)>,
    /// `-1..=1`.
    pub depth: f32,
    /// What the modulator produced in the latest cell, `-1..=1`.
    pub value: f32,
    /// The target's base and effective (live) strip positions, `0..1`, with their texts.
    pub base: Option<f32>,
    pub eff: Option<f32>,
    pub base_text: String,
    pub eff_text: String,
}

fn disc(c: &mut dyn Canvas, x: i32, y: i32, r: f32, level: f32) {
    let ri = r.ceil() as i32 + 1;
    for dy in -ri..=ri {
        for dx in -2 * ri..=2 * ri {
            if ((dx as f32 * 0.5).powi(2) + (dy as f32).powi(2)).sqrt() <= r {
                c.dot(x + dx, y + dy, level);
            }
        }
    }
}

/// The host's line over a modulator's own stage: where it is aimed and how far.
pub fn mod_header(c: &mut dyn Canvas, r: &RoutingInfo) {
    let (cw, ch) = c.size();
    if cw < 20 || ch < 2 {
        return;
    }
    let to = match &r.target {
        Some((m, n)) => format!("{m} {n}   depth {:+.2}", r.depth),
        None => "OFF (shift: ROUTING)".to_string(),
    };
    c.text(0, 0, &format!("~{} {} -> {to}", r.m + 1, r.module), 0.8);
    let tag = "shift: ROUTING";
    if r.target.is_some() && cw > 60 + tag.len() {
        c.text(cw - tag.len(), 0, tag, 0.3);
    }
}

/// ROUTING: the target's whole strip as a track, the base as a tick, how far the
/// modulator can swing it (depth) as a bracket, and the live value as a bead.
pub fn routing_stage(c: &mut dyn Canvas, r: &RoutingInfo) {
    let (cw, ch) = c.size();
    if cw < 40 || ch < 7 {
        return;
    }
    let (w, h) = (cw as i32 * 2, ch as i32 * 4);
    c.text(0, 0, &format!("ROUTING  ~{} {}", r.m + 1, r.module), 0.9);
    let Some((tm, tn)) = &r.target else {
        c.text(
            0,
            1,
            &format!(
                "-> OFF   hold {} and touch any strip, or touch TARGET to pick",
                r.m + 1
            ),
            0.5,
        );
        return;
    };
    c.text(0, 1, &format!("-> {tm} {tn}"), 0.9);
    let (x0, x1, y) = (8, w - 8, 16);
    let at = |v: f32| x0 + (v.clamp(0.0, 1.0) * (x1 - x0) as f32).round() as i32;
    for x in x0..=x1 {
        if x % 3 == 0 {
            c.dot(x, y, 0.22);
        }
    }
    for x in [x0, x1] {
        for dy in -4..=4 {
            c.dot(x, y + dy, 0.3);
        }
    }
    if let Some(b) = r.base {
        // the swing: base +- depth (normalised units), clamped to the strip
        let (lo, hi) = (at(b - r.depth.abs()), at(b + r.depth.abs()));
        for x in lo..=hi {
            c.dot(x, y - 3, 0.55);
            c.dot(x, y + 3, 0.55);
        }
        for dy in -3..=3 {
            c.dot(lo, y + dy, 0.55);
            c.dot(hi, y + dy, 0.55);
        }
        for dy in -7..=7 {
            c.dot(at(b), y + dy, 1.0);
            c.dot(at(b) + 1, y + dy, 0.6);
        }
    }
    if let Some(e) = r.eff {
        disc(c, at(e), y, 3.4, 1.0);
    }
    c.text(
        0,
        ch - 1,
        &format!(
            "base {}   now {}   modulator {:+.2}",
            r.base_text, r.eff_text, r.value
        ),
        0.55,
    );
    // depth: bipolar bar from the centre
    let (cx, dy) = (w / 2, h - 13);
    let reach = ((w / 2 - 12) as f32 * r.depth.clamp(-1.0, 1.0)) as i32;
    for x in (cx.min(cx + reach))..=(cx.max(cx + reach)) {
        for k in 0..3 {
            c.dot(x, dy + k, 0.9);
        }
    }
    for k in -3..=5 {
        c.dot(cx, dy + k, 0.4);
    }
    c.text(
        (cx as usize / 2).saturating_sub(5),
        ch - 2,
        &format!("DEPTH {:+.2}", r.depth),
        0.6,
    );
}

const NOTE_NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

/// SONG: the clock and the key. The 12 pitch classes as columns, the ones in
/// the scale standing tall (the key's root tallest), and four beat lamps for the
/// bar that light up on the beat. Same numbers the engine is using.
pub fn song_stage(c: &mut dyn Canvas, hp: &[f32], host: &HostTelemetry) {
    let (cw, ch) = c.size();
    if cw < 40 || ch < 7 {
        return;
    }
    let (w, h) = (cw as i32 * 2, ch as i32 * 4);
    let tempo = val(hp, TEMPO).round();
    let key = (val(hp, KEY).round() as usize).min(11);
    let scale = (val(hp, SCALE).round() as usize).min(SCALES.len() - 1);
    let mask = SCALES[scale];
    let labels = match HOST_PARAMS[SCALE].kind {
        oqo_module::ParamKind::Stepped { labels } => labels,
        _ => &[],
    };
    c.text(
        0,
        0,
        &format!(
            "SONG  {tempo:.0} BPM   {} {}",
            NOTE_NAMES[key],
            labels.get(scale).copied().unwrap_or("?")
        ),
        0.9,
    );
    c.text(
        0,
        1,
        "tab taps the tempo; every sequencer and the grid follow",
        0.4,
    );
    // four beat lamps: the beat in the bar, brightest on the beat
    let beat = host.beat.max(0.0);
    let (cur, frac) = ((beat as usize) % 4, beat.fract());
    for i in 0..4usize {
        let x0 = w - 4 * 14 + i as i32 * 14;
        let level = if i == cur { 1.0 - 0.7 * frac } else { 0.2 };
        for y in 0..6 {
            for x in 0..8 {
                if i == cur || x == 0 || x == 7 || y == 0 || y == 5 {
                    c.dot(x0 + x, y, level);
                }
            }
        }
    }
    // pitch classes
    let (step, x0) = ((w - 16) / 12, 8);
    let (y0, y1) = (14, h - 8);
    for (pc, name) in NOTE_NAMES.iter().enumerate() {
        let rel = (pc + 12 - key) % 12;
        let inside = mask & (1 << rel) != 0;
        let x = x0 + pc as i32 * step;
        let top = if rel == 0 {
            y0
        } else if inside {
            y0 + 6
        } else {
            y1 - 2
        };
        let level = if rel == 0 {
            1.0
        } else if inside {
            0.7
        } else {
            0.18
        };
        for xx in x..x + step - 3 {
            for yy in top..=y1 {
                if inside && (xx + yy) % 2 == 0 || yy == top || yy == y1 {
                    c.dot(xx, yy, level);
                }
            }
        }
        let col = ((x + step / 2 - 2) / 2) as usize;
        c.text(col, ch - 1, name, if inside { 0.8 } else { 0.25 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape() -> Shape {
        Shape {
            x0: 6,
            xa: 40,
            xd: 90,
            xh: 120,
            xr: 170,
            top: 4,
            base: 28,
            s: 0.2,
        }
    }
    fn at(stage: u8, env: f32) -> (i32, i32) {
        shape().voice(&VoiceTel {
            active: true,
            pitch: 60.0,
            env,
            released: stage >= 2,
            stage,
        })
    }

    #[test]
    fn a_voice_sits_on_its_envelope_stage() {
        let s = shape();
        assert!((6..40).contains(&at(0, 0.5).0), "attack");
        assert!((40..90).contains(&at(1, 0.5).0), "decay");
        assert!((90..120).contains(&at(1, 0.2).0), "sustain");
        assert!((120..170).contains(&at(2, 0.05).0), "release");
        // later in a stage = further right; the dot is on the drawn curve
        assert!(at(1, 0.3).0 > at(1, 0.8).0);
        assert!(at(2, 0.02).0 > at(2, 0.1).0);
        let (x, y) = at(1, 0.5);
        assert!((y - s.y(s.level(x))).abs() <= 2, "{x} {y}");
    }

    #[test]
    fn voices_label_counts_leftover_voices() {
        let on = VoiceTel {
            active: true,
            ..Default::default()
        };
        let mut host = HostTelemetry::default();
        host.voices[0] = on;
        host.voices[1] = on;
        host.voices[3] = on;
        assert_eq!(
            voices_label(&host, 8, 1, 8),
            "VOICES 1/8 (+2 still ringing)"
        );
        assert_eq!(voices_label(&host, 8, 4, 8), "VOICES 4/8");
        assert_eq!(
            voices_label(&HostTelemetry::default(), 8, 1, 8),
            "VOICES 1/8"
        );
    }

    #[test]
    fn both_stages_survive_tiny_canvases() {
        struct C(usize, usize);
        impl Canvas for C {
            fn size(&self) -> (usize, usize) {
                (self.0, self.1)
            }
            fn text(&mut self, _: usize, _: usize, _: &str, _: f32) {}
            fn dot(&mut self, _: i32, _: i32, _: f32) {}
        }
        let host = HostTelemetry::default();
        for (w, h) in [(0, 0), (1, 1), (10, 3), (30, 6), (92, 9), (300, 80)] {
            env_stage(&mut C(w, h), &[], &host);
            settings_stage(&mut C(w, h), &[], &host, 8);
            song_stage(&mut C(w, h), &[], &host);
        }
    }
}
