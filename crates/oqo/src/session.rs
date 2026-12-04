//! The surface layer: the whole control-side state as a pure function of the
//! input log. `feed(InputEvent) → Command*`: keys become notes (layout +
//! scale), touches become `SetParam`s on the strips of the current page. The
//! live control thread, offline replay and the tests all run exactly this.
//!
//! Key map: three letter rows are the isomorphic grid (Z row lowest; key right
//! = +1 degree, row up = +3 degrees). ←/→ turn the page (engine pages, then the
//! host's ENV page). Holding shift turns the ENV page into SETTINGS (mode, glide,
//! voices, bend), OP-1 style; shift+←/→ jumps to the host pages from anywhere. A
//! module with no host envelope has SETTINGS as an ordinary last page. ctrl/opt
//! are note modifiers, cmd never plays. Esc toggles trackpad
//! capture, cmd-q quits, Backspace resets the page. Caps Lock/F13 are never bound.

use oqo_engine::host_params::{HOST_PARAMS, defaults_norm, host_pages};
use oqo_io::{InputEvent, Key, Nanos, Touch, TouchFrame, TouchPhase};
use oqo_module::{
    Command, KeyLayout, Kind, Mods, ModuleDesc, NoteId, NoteMsg, PageDesc, ParamAddr, ParamDesc,
    ParamKind, Scale, Slot,
};

/// C natural minor from C3: a 7-note scale, so a row up (+3 degrees) is a fourth.
pub const DEFAULT_SCALE: Scale = Scale {
    base: 48,
    mask: 0b0101_1010_1101,
};

/// Strips per page (contract: N = 4).
pub const STRIPS: usize = 4;
/// Value change per pad-height of finger travel, for the relative strips.
pub const REL_GAIN: f32 = 1.4;
/// Absolute strips ignore the pad's dead margins: y in `LO..HI` spans the range.
const Y_LO: f32 = 0.06;
const Y_HI: f32 = 0.94;

/// One page as the surface sees it.
#[derive(Clone, Copy, Debug)]
pub struct Page {
    pub title: &'static str,
    pub slot: Slot,
    pub params: &'static [u8],
}

pub fn pages_of(desc: &'static ModuleDesc) -> Vec<Page> {
    let mut v: Vec<Page> = desc
        .pages
        .iter()
        .map(|p: &PageDesc| Page {
            title: p.title,
            slot: Slot::Instrument,
            params: p.params,
        })
        .collect();
    v.extend(host_pages(desc).into_iter().map(|p| Page {
        title: p.title,
        slot: Slot::Host,
        params: p.params,
    }));
    v
}

/// Is this the host's ENV page (the one shift turns into SETTINGS)?
pub fn is_env(p: &Page) -> bool {
    p.slot == Slot::Host && p.params.first() == Some(&(oqo_engine::host_params::ENV_ATTACK as u8))
}

#[derive(Clone, Copy, Debug)]
struct Finger {
    id: u32,
    slot: Slot,
    param: u16,
    last_y: f32,
}

/// Held keys → note ids, so key-up releases exactly the note that key started.
#[derive(Clone, Copy, Debug)]
struct HeldNote {
    key: Key,
    id: NoteId,
}

#[derive(Clone)]
pub struct Session {
    pub desc: &'static ModuleDesc,
    pub pages: Vec<Page>,
    /// The page ←/→ is on (an index into `pages`); [`Session::page`] is what is shown.
    pub page: usize,
    pub scale: Scale,
    /// Base values, normalised (what the strips set; stepped-relative params
    /// keep a fractional accumulator here).
    pub norm: Vec<f32>,
    pub host_norm: Vec<f32>,
    sent: Vec<f32>,
    host_sent: Vec<f32>,
    /// Does the trackpad belong to oqo (Esc toggles)?
    pub captured: bool,
    /// cmd-q seen.
    pub quit: bool,
    pub held_notes: Vec<Key>,
    notes: Vec<HeldNote>,
    next_id: u64,
    /// All keys held (display).
    pub held: Vec<Key>,
    pub touches: Vec<Touch>,
    fingers: Vec<Finger>,
    /// Strips (0..4) a finger is on right now.
    pub strip_active: [bool; STRIPS],
    /// Stepped param crossed a step this frame (haptic click), counted.
    pub clicks: u64,
    pub last_t: Nanos,
    pub n_touch_frames: u64,
    pub n_keys: u64,
}

impl Session {
    pub fn new(desc: &'static ModuleDesc) -> Self {
        let norm: Vec<f32> = desc.params.iter().map(ParamDesc::default_norm).collect();
        let host_norm = defaults_norm(desc);
        Self {
            desc,
            pages: pages_of(desc),
            page: 0,
            scale: DEFAULT_SCALE,
            sent: norm.clone(),
            host_sent: host_norm.clone(),
            norm,
            host_norm,
            captured: true,
            quit: false,
            held_notes: Vec::new(),
            notes: Vec::new(),
            next_id: 1,
            held: Vec::new(),
            touches: Vec::new(),
            fingers: Vec::new(),
            strip_active: [false; STRIPS],
            clicks: 0,
            last_t: Nanos(0),
            n_touch_frames: 0,
            n_keys: 0,
        }
    }

    /// Commands every run starts with (the session is the source of truth for the scale).
    pub fn start(&self) -> Vec<Command> {
        vec![Command::SetScale(self.scale)]
    }

    /// Index of the ENV page, if the module has one.
    fn env_index(&self) -> Option<usize> {
        self.pages.iter().position(is_env)
    }

    /// Pages ←/→ cycles through: everything except SETTINGS when it is the shift
    /// layer of an ENV page.
    pub fn ring_len(&self) -> usize {
        self.pages.len() - usize::from(self.env_index().is_some())
    }

    /// Index (into `pages`) of the page shown: the current one, or SETTINGS while
    /// shift is held on the ENV page.
    pub fn shown(&self) -> usize {
        if self.shift() && is_env(&self.pages[self.page]) {
            self.pages.len() - 1
        } else {
            self.page
        }
    }

    pub fn page(&self) -> &Page {
        &self.pages[self.shown()]
    }

    /// The param (descriptor, base norm) on strip `i` of the current page.
    pub fn strip(&self, i: usize) -> Option<(&'static ParamDesc, f32)> {
        let pg = self.page();
        let idx = *pg.params.get(i)? as usize;
        Some(match pg.slot {
            Slot::Host => (&HOST_PARAMS[idx], self.host_norm[idx]),
            _ => (&self.desc.params[idx], self.norm[idx]),
        })
    }

    fn bank(&mut self, slot: Slot) -> (&mut Vec<f32>, &mut Vec<f32>) {
        match slot {
            Slot::Host => (&mut self.host_norm, &mut self.host_sent),
            _ => (&mut self.norm, &mut self.sent),
        }
    }

    fn desc_of(&self, slot: Slot, param: u16) -> &'static ParamDesc {
        match slot {
            Slot::Host => &HOST_PARAMS[param as usize],
            _ => &self.desc.params[param as usize],
        }
    }

    pub fn feed(&mut self, ev: &InputEvent, out: &mut Vec<Command>) {
        self.last_t = ev.t();
        match ev {
            InputEvent::Key(k) => self.key(k.key, k.down, out),
            InputEvent::Touch(f) => self.touch(f, out),
        }
    }

    // ------------------------------------------------------------ keys

    fn mods(&self) -> Mods {
        let has = |a: Key, b: Key| self.held.contains(&a) || self.held.contains(&b);
        let mut m = 0;
        if has(Key::LeftControl, Key::RightControl) {
            m |= Mods::CTRL;
        }
        if has(Key::LeftOption, Key::RightOption) {
            m |= Mods::OPT;
        }
        Mods(m)
    }

    fn cmd_held(&self) -> bool {
        self.held.contains(&Key::LeftCommand) || self.held.contains(&Key::RightCommand)
    }

    fn key(&mut self, key: Key, down: bool, out: &mut Vec<Command>) {
        if key.is_reserved() {
            return; // Caps Lock / F13 belong to Ed's text-completion remap
        }
        let was_down = self.held.contains(&key);
        self.held.retain(|&h| h != key);
        if down {
            self.held.push(key);
        }
        if down == was_down {
            return; // repeat / duplicate
        }
        self.n_keys += 1;
        if !down {
            self.note_off(key, out);
            return;
        }
        match key {
            Key::LeftCommand | Key::RightCommand => {
                // macOS swallows key-ups while cmd is held: don't leave notes hanging
                self.release_all(out);
            }
            Key::Q if self.cmd_held() => {
                self.quit = true;
                self.release_all(out);
            }
            Key::Escape => {
                self.captured = !self.captured;
                self.fingers.clear();
                self.strip_active = [false; STRIPS];
            }
            Key::Left | Key::Right if self.shift() => {
                // shift+arrows: the host pages (ENV, shown as SETTINGS while shift is down)
                if let Some(i) = self
                    .env_index()
                    .or_else(|| self.pages.iter().position(|p| p.slot == Slot::Host))
                {
                    self.page = i;
                }
            }
            Key::Left | Key::Right => {
                let n = self.ring_len();
                let cur = self.page.min(n - 1);
                self.page = if key == Key::Right {
                    (cur + 1) % n
                } else {
                    (cur + n - 1) % n
                };
            }
            Key::Backspace => self.reset_page(out),
            _ if self.cmd_held() => {}
            _ => self.note_on(key, out),
        }
    }

    pub fn shift(&self) -> bool {
        self.held.contains(&Key::LeftShift) || self.held.contains(&Key::RightShift)
    }

    fn degree_of(&self, key: Key) -> Option<i16> {
        let (row, col) = key.grid_position()?;
        if row == 0 {
            return None; // the number row is not a note row
        }
        let r = 3 - row as i16; // Z row = 0
        let c = col as i16;
        let layout = match self.desc.kind {
            Kind::Voiced { keys, .. } | Kind::Raw { keys } => keys,
            _ => KeyLayout::Isomorphic,
        };
        match layout {
            KeyLayout::Pads { cols, rows } => {
                (c < cols as i16 && r < rows as i16).then_some(r * cols as i16 + c)
            }
            _ => Some(c + 3 * r),
        }
    }

    fn note_on(&mut self, key: Key, out: &mut Vec<Command>) {
        let Some(degree) = self.degree_of(key) else {
            return;
        };
        let id = NoteId(self.next_id);
        self.next_id += 1;
        self.notes.push(HeldNote { key, id });
        self.held_notes.push(key);
        out.push(Command::Note {
            track: 0,
            msg: NoteMsg::On {
                id,
                degree,
                chroma: 0,
                velocity: 1.0,
                mods: self.mods(),
            },
            at: None,
        });
    }

    fn note_off(&mut self, key: Key, out: &mut Vec<Command>) {
        if let Some(i) = self.notes.iter().position(|n| n.key == key) {
            let n = self.notes.remove(i);
            self.held_notes.retain(|&k| k != key);
            out.push(Command::Note {
                track: 0,
                msg: NoteMsg::Off { id: n.id },
                at: None,
            });
        }
    }

    fn release_all(&mut self, out: &mut Vec<Command>) {
        for n in std::mem::take(&mut self.notes) {
            out.push(Command::Note {
                track: 0,
                msg: NoteMsg::Off { id: n.id },
                at: None,
            });
        }
        self.held_notes.clear();
    }

    fn reset_page(&mut self, out: &mut Vec<Command>) {
        let pg = *self.page();
        for &i in pg.params {
            let d = self.desc_of(pg.slot, i as u16);
            self.set_norm(pg.slot, i as u16, d.default_norm(), out);
        }
    }

    // ------------------------------------------------------------ touch

    fn set_norm(&mut self, slot: Slot, param: u16, norm: f32, out: &mut Vec<Command>) {
        let d = self.desc_of(slot, param);
        let (bank, sent) = self.bank(slot);
        bank[param as usize] = norm;
        // stepped params send the quantised value, and only when the step changes
        let q = match d.kind {
            ParamKind::Stepped { labels } => {
                let n = labels.len().max(2) as f32 - 1.0;
                (norm.clamp(0.0, 1.0) * n).round() / n
            }
            _ => norm,
        };
        if sent[param as usize] == q {
            return;
        }
        sent[param as usize] = q;
        if matches!(d.kind, ParamKind::Stepped { .. }) {
            self.clicks += 1;
        }
        out.push(Command::SetParam {
            addr: ParamAddr {
                track: 0,
                slot,
                param,
            },
            norm: q,
            at: None,
        });
    }

    fn touch(&mut self, f: &TouchFrame, out: &mut Vec<Command>) {
        self.n_touch_frames += 1;
        self.touches = f
            .touches
            .iter()
            .filter(|t| t.phase != TouchPhase::Ended)
            .copied()
            .collect();
        self.strip_active = [false; STRIPS];
        if !self.captured {
            self.fingers.clear();
            return;
        }
        let live: Vec<Touch> = self.touches.clone();
        let mut next: Vec<Finger> = Vec::with_capacity(live.len());
        for t in &live {
            let prev = self.fingers.iter().find(|k| k.id == t.id).copied();
            // the strip is chosen at touch-down by x, and the param it drives
            // stays that one even if the page turns or the finger drifts
            let (zone, slot, param) = match prev {
                Some(k) => (self.zone_of(k.slot, k.param), k.slot, k.param),
                None => {
                    let z = ((t.x * STRIPS as f32) as usize).min(STRIPS - 1);
                    let pg = self.page();
                    match pg.params.get(z) {
                        Some(&p) => (Some(z), pg.slot, p as u16),
                        None => continue, // no param under this strip on this page
                    }
                }
            };
            if let Some(z) = zone {
                self.strip_active[z] = true;
            }
            let d = self.desc_of(slot, param);
            let cur = match slot {
                Slot::Host => self.host_norm[param as usize],
                _ => self.norm[param as usize],
            };
            let relative = match d.kind {
                ParamKind::Cyclic { .. } => true,
                ParamKind::Stepped { labels } => labels.len() > 8,
                _ => false,
            };
            let v = ((t.y - Y_LO) / (Y_HI - Y_LO)).clamp(0.0, 1.0);
            let new = if relative {
                match prev {
                    Some(k) => {
                        let x = cur + (t.y - k.last_y) * REL_GAIN;
                        if d.is_cyclic() {
                            x.rem_euclid(1.0)
                        } else {
                            x.clamp(0.0, 1.0)
                        }
                    }
                    None => cur, // relative: no jump on touch-down
                }
            } else {
                match d.kind {
                    ParamKind::Stepped { labels } => {
                        // n <= 8 zones across the strip
                        let n = labels.len();
                        let i = ((v * n as f32) as usize).min(n - 1);
                        i as f32 / (n - 1) as f32
                    }
                    _ => v,
                }
            };
            if new != cur {
                self.set_norm(slot, param, new, out);
            }
            next.push(Finger {
                id: t.id,
                slot,
                param,
                last_y: t.y,
            });
        }
        self.fingers = next;
    }

    /// Which strip of the *current* page shows this param (for the display).
    fn zone_of(&self, slot: Slot, param: u16) -> Option<usize> {
        let pg = self.page();
        (pg.slot == slot)
            .then(|| pg.params.iter().position(|&p| p as u16 == param))
            .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oqo_io::TouchFrame;
    use oqo_module::{Curve, EnvPolicy, ModuleDesc, VoiceSpec};

    const LABELS4: [&str; 4] = ["A", "B", "C", "D"];
    const LABELS12: [&str; 12] = [
        "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12",
    ];
    static PARAMS: [ParamDesc; 4] = [
        ParamDesc::stepped("few", "FEW", &LABELS4, 0),
        ParamDesc::stepped("many", "MANY", &LABELS12, 0),
        ParamDesc::cyclic("ph", "PHASE", 360.0, oqo_module::Unit::None),
        ParamDesc::continuous(
            "c",
            "C",
            0.0,
            1.0,
            Curve::Linear,
            oqo_module::Unit::None,
            0.5,
        ),
    ];
    static DESC: ModuleDesc = ModuleDesc {
        id: "t",
        name: "T",
        kind: Kind::Voiced {
            spec: VoiceSpec {
                max_voices: 1,
                default_voices: 1,
                env: EnvPolicy::Host,
            },
            keys: KeyLayout::Isomorphic,
        },
        params: &PARAMS,
        pages: &[PageDesc {
            title: "P",
            params: &[0, 1, 2, 3],
        }],
        action: None,
        presets: &[],
        telemetry: &[],
    };

    fn frame(ms: u64, x: f32, y: f32, phase: TouchPhase) -> InputEvent {
        InputEvent::Touch(TouchFrame {
            t: Nanos(ms * 1_000_000),
            touches: vec![Touch {
                id: 1,
                phase,
                x,
                y,
                pressure: 1.0,
                size: 1.0,
                angle: 0.0,
                major: 1.0,
                minor: 1.0,
            }],
        })
    }

    fn set_values(out: &[Command], param: u16) -> Vec<f32> {
        out.iter()
            .filter_map(|c| match c {
                Command::SetParam { addr, norm, .. } if addr.param == param => Some(*norm),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn few_choices_are_absolute_zones_many_and_cyclic_are_relative() {
        let mut s = Session::new(&DESC);
        let mut out = Vec::new();
        // strip 0, 4 choices: position picks the zone, no relative drift
        for (i, y) in [0.1, 0.4, 0.6, 0.95].into_iter().enumerate() {
            let ph = if i == 0 {
                TouchPhase::Began
            } else {
                TouchPhase::Touching
            };
            s.feed(&frame(i as u64 * 8, 0.1, y, ph), &mut out);
        }
        s.feed(&frame(40, 0.1, 0.95, TouchPhase::Ended), &mut out);
        let few = set_values(&out, 0);
        // zones: y 0.1 -> A (default, not re-sent), 0.4 -> B, 0.6 -> C, 0.95 -> D
        assert_eq!(few, vec![1.0 / 3.0, 2.0 / 3.0, 1.0]);
        assert!(s.clicks >= 3);

        // strip 1, 12 choices: touch-down does not jump; motion moves relative, one command per step
        out.clear();
        s.feed(&frame(100, 0.35, 0.9, TouchPhase::Began), &mut out);
        assert!(set_values(&out, 1).is_empty(), "no jump on touch-down");
        for i in 1..=20 {
            s.feed(
                &frame(
                    100 + i * 8,
                    0.35,
                    0.9 - i as f32 * 0.02,
                    TouchPhase::Touching,
                ),
                &mut out,
            );
        }
        // moved down 0.4 pad heights x 1.4 gain: clamps at 0 (started at 0): nothing sent
        assert!(set_values(&out, 1).is_empty());
        s.feed(&frame(300, 0.35, 0.2, TouchPhase::Ended), &mut out);
        s.feed(&frame(310, 0.35, 0.2, TouchPhase::Began), &mut out);
        for i in 1..=10 {
            s.feed(
                &frame(
                    310 + i * 8,
                    0.35,
                    0.2 + i as f32 * 0.02,
                    TouchPhase::Touching,
                ),
                &mut out,
            );
        }
        let many = set_values(&out, 1);
        assert!(
            many.len() >= 2 && many.windows(2).all(|w| w[1] > w[0]),
            "{many:?}"
        );
        let n = 11.0;
        assert!(
            many.iter().all(|v| ((v * n).round() - v * n).abs() < 1e-4),
            "quantised"
        );

        // strip 2, cyclic: relative and wraps through the ends
        out.clear();
        s.feed(&frame(490, 0.35, 0.5, TouchPhase::Ended), &mut out);
        out.clear();
        s.feed(&frame(500, 0.6, 0.05, TouchPhase::Began), &mut out);
        for i in 1..=95 {
            s.feed(
                &frame(
                    500 + i * 8,
                    0.6,
                    0.05 + i as f32 * 0.01,
                    TouchPhase::Touching,
                ),
                &mut out,
            );
        }
        let ph = set_values(&out, 2);
        assert!(
            ph.iter().any(|&v| v > 0.5) && ph.last().unwrap() < &0.5,
            "wrapped: {ph:?}"
        );
    }

    static OWN: ModuleDesc = ModuleDesc {
        id: "own",
        name: "OWN",
        kind: Kind::Voiced {
            spec: VoiceSpec {
                max_voices: 1,
                default_voices: 1,
                env: EnvPolicy::Own,
            },
            keys: KeyLayout::Isomorphic,
        },
        params: &PARAMS,
        pages: &[PageDesc {
            title: "P",
            params: &[0, 1, 2, 3],
        }],
        action: None,
        presets: &[],
        telemetry: &[],
    };

    #[test]
    fn an_own_envelope_module_has_settings_minus_what_does_not_apply() {
        let mut s = Session::new(&OWN);
        // no ENV page; SETTINGS is an ordinary page, without a VOICES strip (one voice)
        assert_eq!(
            s.pages.iter().map(|p| p.title).collect::<Vec<_>>(),
            ["P", "SETTINGS"]
        );
        assert_eq!(s.ring_len(), 2);
        assert_eq!(s.pages[1].params.len(), 3);
        let key = |k: Key| {
            InputEvent::Key(oqo_io::KeyEvent {
                t: Nanos(1),
                key: k,
                down: true,
            })
        };
        let mut out = Vec::new();
        s.feed(&key(Key::Right), &mut out);
        assert_eq!(s.page().title, "SETTINGS");
        s.feed(
            &InputEvent::Key(oqo_io::KeyEvent {
                t: Nanos(2),
                key: Key::Right,
                down: false,
            }),
            &mut out,
        );
        s.feed(&key(Key::Right), &mut out);
        assert_eq!(s.page().title, "P");
        // and a polyphonic Host module starts with VOICES at its default_voices
        let host = Session::new(&DESC);
        assert_eq!(host.host_norm[oqo_engine::host_params::VOICES], 0.0);
    }

    #[test]
    fn a_finger_keeps_its_param_when_the_page_turns() {
        let mut s = Session::new(oqo_mod_saw::ENTRY.desc);
        let mut out = Vec::new();
        s.feed(&frame(0, 0.1, 0.3, TouchPhase::Began), &mut out); // strip 0 = CUTOFF
        let key = |k: Key| {
            InputEvent::Key(oqo_io::KeyEvent {
                t: Nanos(1),
                key: k,
                down: true,
            })
        };
        s.feed(&key(Key::Right), &mut out); // page OSC: strip 0 would be DETUNE
        out.clear();
        s.feed(&frame(8, 0.1, 0.8, TouchPhase::Touching), &mut out);
        assert!(
            matches!(out.as_slice(), [Command::SetParam { addr, .. }] if addr.param == 0 && addr.slot == Slot::Instrument)
        );
        assert!(
            !s.strip_active[0],
            "cutoff is not on this page, so no strip lights"
        );
    }
}
