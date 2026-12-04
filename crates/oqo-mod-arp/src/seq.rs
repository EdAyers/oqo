use crate::desc::RATE_BEATS;
use crate::{p, tel};
use oqo_module::{
    ActionEvent, ActionPhase, EventSink, Mods, NoteEvent, NoteId, NoteMsg, ParamBlock, ProcessCtx,
    Sequencer, Telemetry,
};

/// Notes the arp can hold (6 is the keyboard's rollover; a chord upstream adds more).
const HELD: usize = 16;
/// Largest pool shown in telemetry.
pub const MAX_POOL: usize = 16;

#[derive(Clone, Copy)]
struct Held {
    id: u64,
    degree: i16,
    chroma: i8,
    velocity: f32,
    /// Still physically down (false = kept alive by LATCH).
    down: bool,
}

pub struct ArpSeq {
    seed: u64,
    rng: u64,
    held: [Option<Held>; HELD],
    latched: bool,
    /// Index of the next step in the pattern; restarts when a new gesture begins.
    pos_i: u64,
    /// Steps played (also the source of output note ids).
    steps: u32,
    /// The sounding note and the absolute sample its Off is due.
    sounding: Option<(NoteId, u64)>,
    playhead: u32,
    pool_len: u32,
}

fn splitmix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl ArpSeq {
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            rng: splitmix(seed) | 1,
            held: [None; HELD],
            latched: false,
            pos_i: 0,
            steps: 0,
            sounding: None,
            playhead: 0,
            pool_len: 0,
        }
    }

    fn next_rand(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn any_down(&self) -> bool {
        self.held.iter().flatten().any(|h| h.down)
    }

    fn count(&self) -> usize {
        self.held.iter().flatten().count()
    }

    fn input(&mut self, ev: &NoteEvent) {
        match ev.msg {
            NoteMsg::On {
                id,
                degree,
                chroma,
                velocity,
                ..
            } => {
                if self.latched && !self.any_down() {
                    // a new gesture replaces the latched notes
                    self.held = [None; HELD];
                }
                if self.count() == 0 {
                    self.pos_i = 0;
                }
                if self.held.iter().flatten().any(|h| h.id == id.0) {
                    return;
                }
                if let Some(s) = self.held.iter_mut().find(|s| s.is_none()) {
                    *s = Some(Held {
                        id: id.0,
                        degree,
                        chroma,
                        velocity,
                        down: true,
                    });
                }
            }
            NoteMsg::Off { id } => {
                for s in self.held.iter_mut() {
                    match s {
                        Some(h) if h.id == id.0 && self.latched => h.down = false,
                        Some(h) if h.id == id.0 => *s = None,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    fn action(&mut self) {
        self.latched = !self.latched;
        if !self.latched {
            for s in self.held.iter_mut() {
                if matches!(s, Some(h) if !h.down) {
                    *s = None;
                }
            }
        }
    }

    /// The pool: held notes low to high, repeated over `octs` octaves.
    fn pool(&self, octs: usize, octave: i16, buf: &mut [(i16, i8, f32); HELD * 4]) -> usize {
        let mut base = [(0i16, 0i8, 0f32); HELD];
        let mut n = 0;
        for h in self.held.iter().flatten() {
            base[n] = (h.degree, h.chroma, h.velocity);
            n += 1;
        }
        // insertion sort by (degree, chroma): no allocation
        for i in 1..n {
            let mut j = i;
            while j > 0 && (base[j - 1].0, base[j - 1].1) > (base[j].0, base[j].1) {
                base.swap(j - 1, j);
                j -= 1;
            }
        }
        let mut m = 0;
        for o in 0..octs {
            for b in &base[..n] {
                buf[m] = (b.0 + o as i16 * octave, b.1, b.2);
                m += 1;
            }
        }
        m
    }
}

impl Sequencer for ArpSeq {
    fn process(
        &mut self,
        ctx: &ProcessCtx,
        params: &ParamBlock,
        notes: &[NoteEvent],
        actions: &[ActionEvent],
        out: &mut EventSink,
        tel: &mut Telemetry,
    ) {
        let t = ctx.transport;
        let pos = t.sample_pos;
        let n = ctx.frames as i64;
        let len = RATE_BEATS[params.index(p::RATE).min(RATE_BEATS.len() - 1)];
        let step_frames = len * t.frames_per_beat(ctx.sample_rate);
        let gate_frames = ((params.get(p::GATE) as f64 * step_frames) as u64).max(1);
        let octs = params.index(p::OCTS) + 1;
        let octave = ctx.scale.len().max(1) as i16;
        let pattern = params.index(p::PATTERN);

        // clicks first: LATCH is a block-rate switch (actions land on block starts)
        for a in actions.iter().filter(|a| a.phase == ActionPhase::Press) {
            let _ = a.offset;
            self.action();
        }

        let mut next_in = 0;
        let mut k = (t.beat / len).floor() as i64;
        loop {
            let f = (t.frame_of_beat(k as f64 * len, ctx.sample_rate) - 1e-6).ceil() as i64;
            if f >= n {
                break;
            }
            k += 1;
            if f < 0 {
                continue;
            }
            // everything that happens up to and including this frame comes first
            while next_in < notes.len() && notes[next_in].offset as i64 <= f {
                self.flush_off(pos + notes[next_in].offset as u64, pos, out);
                self.input(&notes[next_in]);
                next_in += 1;
            }
            self.flush_off(pos + f as u64, pos, out);
            let mut pool = [(0i16, 0i8, 0f32); HELD * 4];
            let m = self.pool(octs, octave, &mut pool);
            self.pool_len = m as u32;
            if m == 0 {
                self.pos_i = 0;
                continue;
            }
            let i = self.pos_i;
            self.pos_i += 1;
            let m64 = m as u64;
            let idx = match pattern {
                0 => i % m64,
                1 => m64 - 1 - i % m64,
                2 => {
                    let cycle = (2 * (m64 - 1)).max(1);
                    let c = i % cycle;
                    if c < m64 { c } else { cycle - c }
                }
                _ => self.next_rand() % m64,
            } as usize;
            self.steps = (self.steps + 1) & 0xff_ffff;
            self.playhead = idx as u32;
            let (degree, chroma, velocity) = pool[idx];
            let id = NoteId((1 << 40) | self.steps as u64);
            out.push(NoteEvent {
                offset: f as u32,
                msg: NoteMsg::On {
                    id,
                    degree,
                    chroma,
                    velocity,
                    mods: Mods::default(),
                },
            });
            self.sounding = Some((id, pos + f as u64 + gate_frames));
        }
        while next_in < notes.len() {
            self.flush_off(pos + notes[next_in].offset as u64, pos, out);
            self.input(&notes[next_in]);
            next_in += 1;
        }
        self.flush_off(pos + n as u64 - 1, pos, out);

        let mut pool = [(0i16, 0i8, 0f32); HELD * 4];
        let m = self.pool(octs, octave, &mut pool);
        if m == 0 {
            self.pool_len = 0;
        }
        tel.words[tel::STEPS] = self.steps as f32;
        tel.words[tel::HELD] = self.count() as f32;
        tel.words[tel::LATCHED] = self.latched as u8 as f32;
        tel.words[tel::PLAYHEAD] = self.playhead as f32;
        tel.words[tel::POOL_LEN] = m as f32;
        tel.words[tel::SOUNDING] = self.sounding.is_some() as u8 as f32;
        for (i, w) in tel.words[tel::POOL..tel::POOL + MAX_POOL]
            .iter_mut()
            .enumerate()
        {
            *w = if i < m { pool[i].0 as f32 } else { 0.0 };
        }
    }

    fn reset(&mut self) {
        *self = ArpSeq::new(self.seed);
    }
}

impl ArpSeq {
    /// Ends the sounding note if its Off is due by absolute sample `upto`.
    fn flush_off(&mut self, upto: u64, pos: u64, out: &mut EventSink) {
        if let Some((id, at)) = self.sounding
            && at <= upto
        {
            out.push(NoteEvent {
                offset: at.saturating_sub(pos) as u32,
                msg: NoteMsg::Off { id },
            });
            self.sounding = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oqo_module::{Ramp, Scale, Transport};

    const SR: f32 = 48_000.0;

    /// A tiny host: 120 BPM, blocks of the given sizes, events at absolute samples.
    struct Rig {
        arp: ArpSeq,
        pos: u64,
        out: Vec<(u64, NoteMsg)>,
        params: [f32; 4],
    }

    impl Rig {
        fn new(seed: u64) -> Self {
            Rig {
                arp: ArpSeq::new(seed),
                pos: 0,
                out: Vec::new(),
                params: [3.0, 0.0, 0.5, 0.0], // 1/16, UP, 50 %, 1 octave
            }
        }
        fn block(&mut self, n: usize, notes: &[(u32, NoteMsg)], actions: &[ActionPhase]) {
            let t = Transport {
                sample_pos: self.pos,
                beat: self.pos as f64 / 24_000.0,
                tempo_bpm: 120.0,
                playing: true,
                beats_per_bar: 4,
            };
            let ctx = ProcessCtx {
                frames: n,
                sample_rate: SR,
                transport: &t,
                scale: &Scale::MAJOR,
            };
            let ramps: Vec<Ramp> = self.params.iter().map(|&v| Ramp::flat(v)).collect();
            let evs: Vec<NoteEvent> = notes
                .iter()
                .map(|&(offset, msg)| NoteEvent { offset, msg })
                .collect();
            let acts: Vec<ActionEvent> = actions
                .iter()
                .map(|&phase| ActionEvent { offset: 0, phase })
                .collect();
            let mut buf = [NoteEvent {
                offset: 0,
                msg: NoteMsg::Bend { semitones: 0.0 },
            }; 64];
            let mut sink = EventSink::new(&mut buf);
            self.arp.process(
                &ctx,
                &ParamBlock { values: &ramps },
                &evs,
                &acts,
                &mut sink,
                &mut Telemetry::default(),
            );
            assert_eq!(sink.dropped, 0);
            for e in sink.as_slice() {
                assert!((e.offset as usize) < n);
                self.out.push((self.pos + e.offset as u64, e.msg));
            }
            self.pos += n as u64;
        }
        fn run_to(&mut self, end: u64, chunk: usize) {
            while self.pos < end {
                let n = chunk.min((end - self.pos) as usize);
                self.block(n, &[], &[]);
            }
        }
        fn ons(&self) -> Vec<(u64, i16)> {
            self.out
                .iter()
                .filter_map(|(t, m)| match m {
                    NoteMsg::On { degree, .. } => Some((*t, *degree)),
                    _ => None,
                })
                .collect()
        }
        fn offs(&self) -> usize {
            self.out
                .iter()
                .filter(|(_, m)| matches!(m, NoteMsg::Off { .. }))
                .count()
        }
    }

    fn key(id: u64, degree: i16) -> NoteMsg {
        NoteMsg::On {
            id: NoteId(id),
            degree,
            chroma: 0,
            velocity: 1.0,
            mods: Mods::default(),
        }
    }
    fn up(id: u64) -> NoteMsg {
        NoteMsg::Off { id: NoteId(id) }
    }

    fn play_chord(r: &mut Rig) {
        r.block(64, &[(0, key(1, 4)), (0, key(2, 0)), (0, key(3, 2))], &[]);
    }

    #[test]
    fn up_pattern_steps_on_the_sixteenth_grid() {
        let mut r = Rig::new(1);
        play_chord(&mut r);
        r.run_to(48_000, 64);
        // 1/16 at 120 BPM = 6000 samples; the first step is the grid point at 0
        let ons = r.ons();
        assert_eq!(ons[0], (0, 0));
        let want: Vec<(u64, i16)> = (0..8)
            .map(|k| (k * 6000, [0, 2, 4][(k % 3) as usize]))
            .collect();
        assert_eq!(ons, want);
        // gate 50 %: an Off 3000 samples after every On except the last one still ringing
        let offs: Vec<u64> = r
            .out
            .iter()
            .filter(|(_, m)| matches!(m, NoteMsg::Off { .. }))
            .map(|(t, _)| *t)
            .collect();
        assert_eq!(&offs[..3], &[3000, 9000, 15000]);
    }

    #[test]
    fn patterns_octaves_and_random_are_seeded() {
        let degs = |pattern: f32, octs: f32, seed: u64| {
            let mut r = Rig::new(seed);
            r.params[1] = pattern;
            r.params[3] = octs;
            play_chord(&mut r);
            r.run_to(6000 * 12, 64);
            r.ons().iter().map(|o| o.1).collect::<Vec<_>>()
        };
        assert_eq!(&degs(1.0, 0.0, 1)[..6], &[4, 2, 0, 4, 2, 0], "down");
        assert_eq!(
            &degs(2.0, 0.0, 1)[..8],
            &[0, 2, 4, 2, 0, 2, 4, 2],
            "up-down"
        );
        assert_eq!(
            &degs(0.0, 1.0, 1)[..7],
            &[0, 2, 4, 7, 9, 11, 0],
            "2 octaves"
        );
        let (a, b, c) = (degs(3.0, 0.0, 5), degs(3.0, 0.0, 5), degs(3.0, 0.0, 6));
        assert_eq!(a, b, "same seed, same notes");
        assert_ne!(a, c, "another track seed, other notes");
        assert!(a.iter().all(|d| [0, 2, 4].contains(d)));
    }

    #[test]
    fn events_do_not_depend_on_how_blocks_are_split() {
        let run = |sizes: &[usize]| {
            let mut r = Rig::new(3);
            r.params[1] = 3.0;
            play_chord(&mut r);
            let mut i = 0;
            while r.pos < 96_000 {
                r.block(sizes[i % sizes.len()], &[], &[]);
                i += 1;
            }
            r.out.retain(|(t, _)| *t < 96_000); // the runs overshoot by different amounts
            r.out
        };
        let a = run(&[64]);
        assert!(a.len() > 20);
        for sizes in [&[1][..], &[63, 17, 64, 5], &[1000, 3]] {
            // (offsets only fit in 64 blocks for the sink, so cap the size)
            let sizes: Vec<usize> = sizes.iter().map(|&s| s.min(64)).collect();
            let b = run(&sizes);
            if let Some(i) = a.iter().zip(&b).position(|(x, y)| x != y) {
                panic!("{sizes:?}: first difference {:?} vs {:?}", a[i], b[i]);
            }
            assert_eq!(a.len(), b.len(), "{sizes:?}");
        }
    }

    #[test]
    fn releasing_every_key_stops_the_arp_with_no_stuck_note() {
        let mut r = Rig::new(1);
        play_chord(&mut r);
        r.run_to(10_000, 64);
        r.block(64, &[(0, up(1)), (0, up(2)), (0, up(3))], &[]);
        r.run_to(60_000, 64);
        let on = r.ons().len();
        assert_eq!(on, r.offs(), "{:?}", r.out);
        assert!(
            r.ons().iter().all(|(t, _)| *t < 10_100),
            "nothing after release"
        );
    }

    #[test]
    fn latch_keeps_the_notes_and_a_new_gesture_replaces_them() {
        let mut r = Rig::new(1);
        r.block(64, &[(0, key(1, 0))], &[ActionPhase::Press]);
        r.run_to(1000, 64);
        r.block(64, &[(0, up(1))], &[]);
        r.run_to(30_000, 64);
        assert!(r.ons().len() >= 5, "still arpeggiating: {:?}", r.ons());
        assert!(r.ons().iter().all(|o| o.1 == 0));
        // a new key replaces the latched note
        r.block(64, &[(0, key(2, 4))], &[]);
        r.run_to(60_000, 64);
        let last = r.ons().last().unwrap().1;
        assert_eq!(last, 4);
        // latch off: the released notes go away and the arp falls silent
        r.block(64, &[(0, up(2))], &[ActionPhase::Press]);
        let n = r.ons().len();
        r.run_to(80_000, 64);
        assert_eq!(r.ons().len(), n);
        assert_eq!(r.ons().len(), r.offs());
        // a Release with no Press is ignored (contract amendment 10)
        r.block(64, &[], &[ActionPhase::Release]);
        assert_eq!(r.ons().len(), n);
    }
}
