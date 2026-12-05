//! M0 fit test: the eight sketched modules, declared against the contract
//! (descriptors only, validated), plus a real chord → arp chain written
//! against the `Sequencer` trait. Mirrors `docs/modules.md` §Fit test.

use oqo_module::Curve::{Exp, Linear};
use oqo_module::Unit as U;
use oqo_module::*;

const fn page(title: &'static str, params: &'static [u8]) -> PageDesc {
    PageDesc { title, params }
}
const fn action(name: &'static str) -> Option<ActionDesc> {
    Some(ActionDesc { name })
}
const HOST_ENV: VoiceSpec = VoiceSpec {
    max_voices: 8,
    default_voices: 8,
    env: EnvPolicy::Host,
};

// 1. gesture-lab synth ------------------------------------------------------
static SAW: ModuleDesc = ModuleDesc {
    about: "",
    id: "saw",
    name: "SAW",
    kind: Kind::Voiced {
        spec: HOST_ENV,
        keys: KeyLayout::Isomorphic,
    },
    params: &[
        ParamDesc::continuous("cutoff", "CUTOFF", 90.0, 13000.0, Exp, U::Hz, 1200.0),
        ParamDesc::continuous("res", "RES", 0.55, 9.0, Exp, U::None, 1.0),
        ParamDesc::continuous("envamt", "SWEEP", 0.0, 6.0, Linear, U::None, 2.0),
        ParamDesc::continuous("detune", "DETUNE", 0.0, 45.0, Linear, U::Cents, 9.0),
    ],
    pages: &[page("SOUND", &[0, 1, 2, 3])],
    action: None,
    presets: &[PresetDesc {
        name: "BITE",
        values: &[("cutoff", 400.0), ("res", 5.0)],
    }],
    telemetry: &["voices", "cutoff_hz", "res"],
};

// 2. Plaits (one engine set; ports MIT code) ---------------------------------
static PLAITS: ModuleDesc = ModuleDesc {
    about: "",
    id: "plaits",
    name: "PLAITS",
    kind: Kind::Voiced {
        spec: VoiceSpec {
            max_voices: 1,
            default_voices: 1,
            env: EnvPolicy::Own,
        },
        keys: KeyLayout::Isomorphic,
    },
    params: &[
        ParamDesc::continuous("harmonics", "HARM", 0.0, 1.0, Linear, U::None, 0.5),
        ParamDesc::continuous("timbre", "TIMBRE", 0.0, 1.0, Linear, U::None, 0.5),
        ParamDesc::continuous("morph", "MORPH", 0.0, 1.0, Linear, U::None, 0.5),
        ParamDesc::stepped(
            "model",
            "MODEL",
            &[
                "VA", "WSHP", "FM", "GRAIN", "ADD", "WTBL", "CHORD", "SPCH", "SWRM", "NOISE",
                "PRTL", "STRNG", "MODAL", "BD", "SD", "HH",
            ],
            0,
        ),
    ],
    pages: &[page("MACRO", &[0, 1, 2, 3])],
    action: None,
    presets: &[],
    telemetry: &["model", "trigs", "scope0..31"],
};

// 3. Drum kit (raw note interface, 4x4 pads) ---------------------------------
static KIT: ModuleDesc = ModuleDesc {
    about: "",
    id: "kit",
    name: "KIT",
    kind: Kind::Raw {
        keys: KeyLayout::Pads { cols: 4, rows: 4 },
    },
    params: &[
        ParamDesc::stepped("kit", "KIT", &["808", "909", "LOFI", "ACOUS"], 0),
        ParamDesc::bipolar("pitch", "PITCH", 12.0, Linear, U::Semitones),
        ParamDesc::continuous("decay", "DECAY", 0.4, 2.5, Exp, U::Ratio, 1.0),
        ParamDesc::bipolar("tone", "TONE", 1.0, Linear, U::None),
    ],
    pages: &[page("KIT", &[0, 1, 2, 3])],
    action: None,
    presets: &[],
    telemetry: &["hits[16]", "level[16]"],
};

// 4. Arpeggiator --------------------------------------------------------------
const RATES: &[&str] = &["1/4", "1/8", "1/8T", "1/16", "1/16T", "1/32"];
static ARP: ModuleDesc = ModuleDesc {
    about: "",
    id: "arp",
    name: "ARP",
    kind: Kind::Sequencer,
    params: &[
        ParamDesc::stepped("rate", "RATE", RATES, 1),
        ParamDesc::stepped(
            "pattern",
            "PATTERN",
            &["UP", "DOWN", "UPDN", "CONV", "RAND", "PLAYED"],
            0,
        ),
        ParamDesc::continuous("gate", "GATE", 0.05, 1.0, Linear, U::Percent, 0.6),
        ParamDesc::stepped("octs", "OCTS", &["1", "2", "3", "4"], 0),
    ],
    pages: &[page("ARP", &[0, 1, 2, 3])],
    action: action("LATCH"),
    presets: &[],
    telemetry: &["step", "held", "latched", "steps_count"],
};

// 5. Chord mode ---------------------------------------------------------------
static CHORD: ModuleDesc = ModuleDesc {
    about: "",
    id: "chord",
    name: "CHORD",
    kind: Kind::Sequencer,
    params: &[
        ParamDesc::stepped(
            "type",
            "TYPE",
            &["DYAD", "TRIAD", "SUS2", "SUS4", "7TH", "9TH"],
            1,
        ),
        ParamDesc::stepped("inv", "INV", &["ROOT", "1ST", "2ND", "3RD"], 0),
        ParamDesc::continuous("spread", "SPREAD", 0.0, 1.0, Linear, U::Percent, 0.0),
        ParamDesc::continuous("strum", "STRUM", 0.0, 80.0, Linear, U::Seconds, 0.0),
    ],
    pages: &[page("CHORD", &[0, 1, 2, 3])],
    action: None,
    presets: &[],
    telemetry: &["root_degree", "n", "degree[8]", "name"],
};

// 6. Delay (space slot) ---------------------------------------------------------
static DELAY: ModuleDesc = ModuleDesc {
    about: "",
    id: "delay",
    name: "DELAY",
    kind: Kind::Effect {
        slot: EffectSlot::Space,
    },
    params: &[
        ParamDesc::stepped(
            "div",
            "TIME",
            &[
                "1/32", "1/16", "1/16.", "1/8", "1/8.", "1/4", "1/4.", "1/2", "1 BAR",
            ],
            3,
        ),
        ParamDesc::bipolar("fine", "FINE", 0.5, Linear, U::Percent),
        ParamDesc::continuous("feedback", "FEEDBK", 0.0, 0.95, Linear, U::Percent, 0.4),
        ParamDesc::continuous("mix", "MIX", 0.0, 1.0, Linear, U::Percent, 0.3),
    ],
    pages: &[page("ECHO", &[0, 1, 2, 3])],
    action: action("FREEZE"),
    presets: &[],
    telemetry: &["time_ms", "feedback", "in_level", "taps[32]"],
};

// 7. LFO modulator ---------------------------------------------------------------
static LFO: ModuleDesc = ModuleDesc {
    about: "",
    id: "lfo",
    name: "LFO",
    kind: Kind::Modulator {
        polarity: Polarity::Bipolar,
        sidechain: false,
    },
    params: &[
        ParamDesc::continuous("rate", "RATE", 0.05, 20.0, Exp, U::Hz, 2.0),
        ParamDesc::stepped("shape", "SHAPE", &["SIN", "TRI", "SAW", "SQR", "RND"], 0),
        ParamDesc::bipolar("skew", "SKEW", 1.0, Linear, U::None),
        ParamDesc::cyclic("phase", "PHASE", 360.0, U::None),
    ],
    pages: &[page("WAVE", &[0, 1, 2, 3])],
    action: action("RETRIG"),
    presets: &[],
    telemetry: &["value", "phase"],
};

// 8. Tombola ------------------------------------------------------------------------
static TOMBOLA: ModuleDesc = ModuleDesc {
    about: "",
    id: "tombola",
    name: "TOMBOLA",
    kind: Kind::Sequencer,
    params: &[
        ParamDesc::bipolar("spin", "SPIN", 1.0, Linear, U::None),
        ParamDesc::continuous("gravity", "GRAVITY", 0.0, 1.0, Linear, U::None, 0.5),
        ParamDesc::continuous("bounce", "BOUNCE", 0.3, 1.0, Linear, U::None, 0.8),
        ParamDesc::stepped(
            "balls",
            "BALLS",
            &["1", "2", "3", "4", "5", "6", "7", "8"],
            2,
        ),
    ],
    pages: &[page("DRUM", &[0, 1, 2, 3])],
    action: action("SHAKE"),
    presets: &[],
    telemetry: &["angle", "hits", "last_wall", "ball[8].xy"],
};

#[test]
fn all_eight_declarations_validate() {
    for d in [&SAW, &PLAITS, &KIT, &ARP, &CHORD, &DELAY, &LFO, &TOMBOLA] {
        d.validate().unwrap();
    }
}

#[test]
fn validator_rejects_the_obvious_mistakes() {
    const SHORT: &[PageDesc] = &[page("ARP", &[0, 1, 2])];
    const FAT: &[PageDesc] = &[page("A", &[0, 1, 2, 3, 4])];
    const TWO: &[PageDesc] = &[page("A", &[0, 1, 2]), page("B", &[3, 4])];
    const FIVE: &[ParamDesc] = &[
        ParamDesc::stepped("rate", "RATE", RATES, 1),
        ParamDesc::stepped("pattern", "PATTERN", &["UP", "DOWN"], 0),
        ParamDesc::continuous("gate", "GATE", 0.05, 1.0, Linear, U::Percent, 0.6),
        ParamDesc::stepped("octs", "OCTS", &["1", "2", "3", "4"], 0),
        ParamDesc::continuous("prob", "PROB", 0.0, 1.0, Linear, U::Percent, 1.0),
    ];
    // a param left off the page is unreachable
    let mut bad = ARP;
    bad.pages = SHORT;
    assert!(bad.validate().unwrap_err().contains("no page"));
    // five params, or a second page, are refused in plain words
    for pages in [TWO, FAT] {
        let mut bad = ARP;
        bad.params = FIVE;
        bad.pages = pages;
        let e = bad.validate().unwrap_err();
        assert!(e.contains("one page of four") && e.contains("OP-1"), "{e}");
    }
}

#[test]
fn stepped_labels_must_fit_a_strip() {
    const FOUR: &[PageDesc] = &[page("ARP", &[0, 1, 2, 3])];
    const LONG: &[ParamDesc] = &[
        ParamDesc::stepped("rate", "RATE", &["1/4", "SPLENDIDLY LONG"], 0),
        ParamDesc::stepped("pattern", "PATTERN", &["UP", "DOWN"], 0),
        ParamDesc::continuous("gate", "GATE", 0.05, 1.0, Linear, U::Percent, 0.6),
        ParamDesc::stepped("octs", "OCTS", &["1", "2", "3", "4"], 0),
    ];
    const EMPTY: &[ParamDesc] = &[
        ParamDesc::stepped("rate", "RATE", &["1/4", ""], 0),
        ParamDesc::stepped("pattern", "PATTERN", &["UP", "DOWN"], 0),
        ParamDesc::continuous("gate", "GATE", 0.05, 1.0, Linear, U::Percent, 0.6),
        ParamDesc::stepped("octs", "OCTS", &["1", "2", "3", "4"], 0),
    ];
    for params in [LONG, EMPTY] {
        let mut bad = ARP;
        bad.params = params;
        bad.pages = FOUR;
        let e = bad.validate().unwrap_err();
        assert!(e.contains("rate") && e.contains("choice label"), "{e}");
    }
}

// ------------------------------------------------------------ chord → arp chain

const BLOCK: usize = 64;

fn ctx<'a>(beat: f64, pos: u64, t: &'a mut Transport, sc: &'a Scale) -> ProcessCtx<'a> {
    *t = Transport {
        sample_pos: pos,
        beat,
        tempo_bpm: 120.0,
        playing: true,
        beats_per_bar: 4,
    };
    ProcessCtx {
        frames: BLOCK,
        sample_rate: 48_000.0,
        transport: t,
        scale: sc,
    }
}

fn block(desc: &ModuleDesc, over: &[(&str, f32)]) -> Vec<Ramp> {
    desc.params
        .iter()
        .map(|p| {
            let v = over
                .iter()
                .find(|(id, _)| *id == p.id)
                .map_or(p.default, |o| o.1);
            Ramp::flat(v)
        })
        .collect()
}

struct Chord {
    held: [(u64, u8); 8], // (parent id, children), 0 = free slot
}

impl Sequencer for Chord {
    fn process(
        &mut self,
        c: &ProcessCtx,
        p: &ParamBlock,
        notes: &[NoteEvent],
        _: &[ActionEvent],
        out: &mut EventSink,
        tel: &mut Telemetry,
    ) {
        let size = 2 + p.index(0) as i16; // DYAD=2 .. 9TH=5
        let n_scale = c.scale.len() as i16;
        for ev in notes {
            match ev.msg {
                NoteMsg::On {
                    id,
                    degree,
                    chroma,
                    velocity,
                    mods,
                } => {
                    let sus = p.index(1);
                    let inv = p.index(2) as i16;
                    let mut count = 0u8;
                    for i in 0..size {
                        // stack in degree space: 0, +2, +4, +6, +8; sus swaps the third
                        let mut step = 2 * i;
                        if i == 1 && sus > 0 {
                            step = if sus == 1 { 1 } else { 3 };
                        }
                        let up = if i < inv { n_scale } else { 0 }; // inversion: lowest notes up an octave
                        let m = NoteMsg::On {
                            id: id.child(i as u8),
                            degree: degree + step + up,
                            chroma,
                            velocity,
                            mods,
                        };
                        out.push(NoteEvent {
                            offset: ev.offset,
                            msg: m,
                        });
                        count += 1;
                    }
                    if let Some(s) = self.held.iter_mut().find(|s| s.1 == 0) {
                        *s = (id.0, count);
                    }
                    tel.words[0] = degree as f32;
                    tel.words[1] = count as f32;
                }
                NoteMsg::Off { id } => {
                    if let Some(s) = self.held.iter_mut().find(|s| s.0 == id.0 && s.1 > 0) {
                        for i in 0..s.1 {
                            out.push(NoteEvent {
                                offset: ev.offset,
                                msg: NoteMsg::Off { id: id.child(i) },
                            });
                        }
                        *s = (0, 0);
                    }
                }
                _ => {}
            }
        }
    }
    fn reset(&mut self) {
        self.held = [(0, 0); 8];
    }
}

#[derive(Default)]
struct Arp {
    held: [Option<(NoteId, i16)>; 8],
    step: u64,
    counter: u64,
    pending_off: Option<(NoteId, u64)>, // absolute sample
}

impl Sequencer for Arp {
    fn process(
        &mut self,
        c: &ProcessCtx,
        p: &ParamBlock,
        notes: &[NoteEvent],
        _: &[ActionEvent],
        out: &mut EventSink,
        tel: &mut Telemetry,
    ) {
        for ev in notes {
            match ev.msg {
                NoteMsg::On { id, degree, .. } => {
                    if let Some(s) = self.held.iter_mut().find(|s| s.is_none()) {
                        *s = Some((id, degree));
                    }
                }
                NoteMsg::Off { id } => {
                    for s in self.held.iter_mut() {
                        if matches!(s, Some((i, _)) if *i == id) {
                            *s = None;
                        }
                    }
                }
                _ => {}
            }
        }
        let len = [1.0, 0.5, 1.0 / 3.0, 0.25, 1.0 / 6.0, 0.125][p.index(0)];
        let fpb = c.transport.frames_per_beat(c.sample_rate);
        let end = c.transport.sample_pos + c.frames as u64;
        // pending note-off crossing into this block
        if let Some((id, at)) = self.pending_off
            && at < end
        {
            let off = at.saturating_sub(c.transport.sample_pos) as u32;
            out.push(NoteEvent {
                offset: off,
                msg: NoteMsg::Off { id },
            });
            self.pending_off = None;
        }
        // steps whose boundary falls inside this block
        loop {
            let step_beat = self.step as f64 * len;
            let at = c.transport.sample_pos as f64 + (step_beat - c.transport.beat) * fpb;
            if at >= end as f64 {
                break;
            }
            self.step += 1;
            if at < c.transport.sample_pos as f64 {
                continue; // started mid-block earlier: skip stale steps
            }
            let mut ds: [i16; 8] = [0; 8];
            let mut n = 0;
            for (_, d) in self.held.iter().flatten() {
                ds[n] = *d;
                n += 1;
            }
            ds[..n].sort_unstable();
            if n == 0 {
                continue;
            }
            let d = ds[((self.step - 1) as usize) % n];
            self.counter += 1;
            let id = NoteId((1 << 40) | self.counter);
            let off = (at - c.transport.sample_pos as f64) as u32;
            out.push(NoteEvent {
                offset: off,
                msg: NoteMsg::On {
                    id,
                    degree: d,
                    chroma: 0,
                    velocity: 0.8,
                    mods: Mods::default(),
                },
            });
            self.pending_off = Some((id, (at + p.get(2) as f64 * len * fpb) as u64));
        }
        tel.words[0] = self.step as f32;
        tel.words[1] = self.held.iter().flatten().count() as f32;
    }
    fn reset(&mut self) {
        *self = Arp::default();
    }
}

#[test]
fn chord_feeds_arp_across_blocks_with_balanced_notes() {
    let scale = Scale::MAJOR;
    let mut chord = Chord { held: [(0, 0); 8] };
    let mut arp = Arp::default();
    let (cp, ap) = (block(&CHORD, &[]), block(&ARP, &[("rate", 3.0)])); // rate index 3 = 1/16
    let mut tel = Telemetry::default();
    let mut t = Transport {
        sample_pos: 0,
        beat: 0.0,
        tempo_bpm: 120.0,
        playing: true,
        beats_per_bar: 4,
    };
    let (mut ons, mut offs) = (Vec::new(), Vec::new());
    let key = NoteId(7);
    let blocks = 48_000 * 2 / BLOCK; // 2 s = 4 beats
    for b in 0..blocks {
        let pos = (b * BLOCK) as u64;
        let beat = pos as f64 / 24_000.0;
        let mut keys = Vec::new();
        if b == 0 {
            keys.push(NoteEvent {
                offset: 0,
                msg: NoteMsg::On {
                    id: key,
                    degree: 0,
                    chroma: 0,
                    velocity: 1.0,
                    mods: Mods::default(),
                },
            });
        }
        if b == blocks - 20 {
            keys.push(NoteEvent {
                offset: 0,
                msg: NoteMsg::Off { id: key },
            });
        }
        let c = ctx(beat, pos, &mut t, &scale);
        let mut buf1 = [NoteEvent {
            offset: 0,
            msg: NoteMsg::Bend { semitones: 0.0 },
        }; 16];
        let mut s1 = EventSink::new(&mut buf1);
        chord.process(
            &c,
            &ParamBlock { values: &cp },
            &keys,
            &[],
            &mut s1,
            &mut tel,
        );
        let mut buf2 = [NoteEvent {
            offset: 0,
            msg: NoteMsg::Bend { semitones: 0.0 },
        }; 16];
        let mut s2 = EventSink::new(&mut buf2);
        arp.process(
            &c,
            &ParamBlock { values: &ap },
            s1.as_slice(),
            &[],
            &mut s2,
            &mut tel,
        );
        assert_eq!((s1.dropped, s2.dropped), (0, 0));
        for e in s2.as_slice() {
            assert!((e.offset as usize) < BLOCK);
            match e.msg {
                NoteMsg::On { degree, .. } => ons.push(degree),
                NoteMsg::Off { .. } => offs.push(()),
                _ => {}
            }
        }
    }
    // triad in degree space cycles 0,2,4 at 1/16 (4 beats = 16 steps)
    assert!(ons.len() >= 15, "{}", ons.len());
    assert_eq!(&ons[..6], &[0, 2, 4, 0, 2, 4]);
    assert!(offs.len() + 1 >= ons.len());
}
