use crate::desc::MAX_STRUM;
use crate::{p, tel};
use oqo_module::{
    ActionEvent, EventSink, Mods, NoteEvent, NoteId, NoteMsg, ParamBlock, ProcessCtx, Sequencer,
    Telemetry,
};

/// Most notes in a chord (9TH = 5; inversions and voicings never add notes).
pub const MAX_NOTES: usize = 6;
/// Keys that can hold a chord at once (6 is the keyboard's rollover limit).
const HELD: usize = 16;
/// Strummed notes waiting for their time.
const PENDING: usize = 32;
/// Child ids per key (a NoteId has 16). A chord uses at most MAX_NOTES at once.
const SLOTS: usize = 16;

#[derive(Clone, Copy)]
struct Held {
    /// The key's note id; 0 = free slot.
    id: u64,
    degree: i16,
    chroma: i8,
    velocity: f32,
    mods: Mods,
    /// The shape (size, sus, inv, voicing) the sounding notes were built from.
    shape: u32,
    /// Child slot (the id's low nibble) -> degree it plays.
    deg: [i16; SLOTS],
    /// Bit s set: slot s is in use (sounding or waiting in `pending`).
    used: u16,
    /// Bit s set once slot s's On has gone out.
    started: u16,
}

const NO_HELD: Held = Held {
    id: 0,
    degree: 0,
    chroma: 0,
    velocity: 0.0,
    mods: Mods(0),
    shape: 0,
    deg: [0; SLOTS],
    used: 0,
    started: 0,
};

#[derive(Clone, Copy)]
struct Pending {
    /// Absolute sample the note starts at.
    due: u64,
    parent: u64,
    child: u8,
    msg: NoteMsg,
    used: bool,
}

const NO_NOTE: NoteMsg = NoteMsg::Bend { semitones: 0.0 };

pub struct ChordSeq {
    sr: f32,
    held: [Held; HELD],
    pending: [Pending; PENDING],
    chords: u32,
}

/// The chord for one key: degrees low to high, relative to the key's own degree
/// (before adding it). Pure, so it is unit-tested without a host.
///
/// `size`: 0 dyad (root + fifth), 1 triad, 2 7th, 3 9th. `sus`: 0 off, 1 sus2,
/// 2 sus4. `inv`: how many of the lowest notes move up an octave (mod count).
/// `voicing`: 0 close, 1 open (second from top drops an octave), 2 wide (open,
/// and the bass drops an octave too). `octave` = degrees in the scale.
/// ctrl (`seventh`) makes a dyad/triad a 7th chord.
pub fn stack(
    size: usize,
    sus: usize,
    inv: usize,
    voicing: usize,
    seventh: bool,
    octave: i16,
) -> ([i16; MAX_NOTES], usize) {
    const STEPS: [i16; 5] = [0, 2, 4, 6, 8];
    let mut d = [0i16; MAX_NOTES];
    let n = if size == 0 && !seventh {
        d[1] = 4;
        2
    } else {
        let n = match size {
            0 | 1 => 3,
            k => k + 2,
        }
        .max(if seventh { 4 } else { 0 });
        d[..n].copy_from_slice(&STEPS[..n]);
        n
    };
    if sus > 0 && n >= 3 {
        d[1] = if sus == 1 { 1 } else { 3 };
    }
    for x in d.iter_mut().take(inv % n) {
        *x += octave;
    }
    d[..n].sort_unstable();
    if voicing > 0 && n >= 3 {
        d[n - 2] -= octave;
        d[..n].sort_unstable();
        if voicing > 1 {
            d[0] -= octave;
        }
    }
    (d, n)
}

fn shape_key(params: &ParamBlock) -> u32 {
    (params.index(p::SIZE) as u32)
        | (params.index(p::SUS) as u32) << 8
        | (params.index(p::INV) as u32) << 16
        | (params.index(p::VOICING) as u32) << 24
}

fn shape_stack(params: &ParamBlock, mods: Mods, octave: i16) -> ([i16; MAX_NOTES], usize) {
    let sus = if mods.has(Mods::OPT) {
        2
    } else {
        params.index(p::SUS)
    };
    stack(
        params.index(p::SIZE),
        sus,
        params.index(p::INV),
        params.index(p::VOICING),
        mods.has(Mods::CTRL),
        octave,
    )
}

fn publish(tel: &mut Telemetry, root: i16, d: &[i16; MAX_NOTES], n: usize, chords: u32) {
    tel.words[tel::ROOT] = root as f32;
    tel.words[tel::COUNT] = n as f32;
    tel.words[tel::CHORDS] = (chords & 0xff_ffff) as f32;
    for (i, w) in tel.words[tel::DEGREES..tel::DEGREES + MAX_NOTES]
        .iter_mut()
        .enumerate()
    {
        *w = if i < n { (root + d[i]) as f32 } else { 0.0 };
    }
}

impl ChordSeq {
    /// Held keys whose chord params changed: notes that left the chord end,
    /// notes that joined start (at the block start, no strum), common tones are
    /// left sounding. Each note keeps its child id for as long as it sounds.
    fn revoice(
        &mut self,
        params: &ParamBlock,
        octave: i16,
        out: &mut EventSink,
        tel: &mut Telemetry,
    ) {
        let key = shape_key(params);
        for h in self.held.iter_mut().filter(|h| h.id != 0 && h.shape != key) {
            h.shape = key;
            let (d, n) = shape_stack(params, h.mods, octave);
            let mut keep = 0u16; // slots matched by a note of the new chord
            let mut fresh = [true; MAX_NOTES]; // new notes with no sounding twin
            for (i, step) in d[..n].iter().enumerate() {
                let want = h.degree + step;
                if let Some(s) =
                    (0..SLOTS).find(|&s| h.used & !keep & (1 << s) != 0 && h.deg[s] == want)
                {
                    keep |= 1 << s;
                    fresh[i] = false;
                }
            }
            let gone = h.used & !keep;
            for s in 0..SLOTS {
                if gone & (1 << s) == 0 {
                    continue;
                }
                let id = NoteId(h.id).child(s as u8);
                if h.started & (1 << s) != 0 {
                    out.push(NoteEvent {
                        offset: 0,
                        msg: NoteMsg::Off { id },
                    });
                } else {
                    // still waiting in a strum: it never starts
                    for q in self.pending.iter_mut() {
                        if q.used && q.parent == h.id && q.child as usize == s {
                            q.used = false;
                        }
                    }
                }
            }
            h.used = keep;
            h.started &= keep;
            for (i, step) in d[..n].iter().enumerate() {
                if !fresh[i] {
                    continue;
                }
                let Some(s) = (0..SLOTS).find(|&s| h.used & (1 << s) == 0) else {
                    continue;
                };
                h.used |= 1 << s;
                h.started |= 1 << s;
                h.deg[s] = h.degree + step;
                out.push(NoteEvent {
                    offset: 0,
                    msg: NoteMsg::On {
                        id: NoteId(h.id).child(s as u8),
                        degree: h.degree + step,
                        chroma: h.chroma,
                        velocity: h.velocity,
                        mods: h.mods,
                    },
                });
            }
            self.chords += 1;
            publish(tel, h.degree, &d, n, self.chords);
        }
    }

    pub fn new(sr: f32) -> Self {
        Self {
            sr,
            held: [NO_HELD; HELD],
            pending: [Pending {
                due: 0,
                parent: 0,
                child: 0,
                msg: NO_NOTE,
                used: false,
            }; PENDING],
            chords: 0,
        }
    }

    /// Sends every strummed note that is due by `upto` (absolute sample).
    fn flush(&mut self, upto: u64, pos: u64, out: &mut EventSink) {
        loop {
            // earliest due first, so strum order is kept
            let next = self
                .pending
                .iter()
                .enumerate()
                .filter(|(_, q)| q.used && q.due <= upto)
                .min_by_key(|(_, q)| q.due)
                .map(|(i, _)| i);
            let Some(i) = next else { return };
            let q = self.pending[i];
            self.pending[i].used = false;
            out.push(NoteEvent {
                offset: q.due.saturating_sub(pos) as u32,
                msg: q.msg,
            });
            if let Some(h) = self.held.iter_mut().find(|h| h.id == q.parent) {
                h.started |= 1 << q.child;
            }
        }
    }
}

impl Sequencer for ChordSeq {
    fn process(
        &mut self,
        ctx: &ProcessCtx,
        params: &ParamBlock,
        notes: &[NoteEvent],
        _actions: &[ActionEvent],
        out: &mut EventSink,
        tel: &mut Telemetry,
    ) {
        let pos = ctx.transport.sample_pos;
        let octave = ctx.scale.len().max(1) as i16;
        let spread = (params.get(p::STRUM).clamp(0.0, MAX_STRUM) * self.sr) as u64;
        self.revoice(params, octave, out, tel);
        for ev in notes {
            self.flush(pos + ev.offset as u64, pos, out);
            match ev.msg {
                NoteMsg::On {
                    id,
                    degree,
                    chroma,
                    velocity,
                    mods,
                } => {
                    let Some(slot) = self.held.iter().position(|h| h.id == 0) else {
                        continue; // more keys than the table holds: ignore the extra key
                    };
                    let (d, n) = shape_stack(params, mods, octave);
                    // STRUM is the time the whole roll takes: n notes, n-1 gaps
                    let gap = spread / (n as u64 - 1).max(1);
                    let mut h = NO_HELD;
                    h.id = id.0;
                    h.degree = degree;
                    h.chroma = chroma;
                    h.velocity = velocity;
                    h.mods = mods;
                    h.shape = shape_key(params);
                    for (i, step) in d[..n].iter().enumerate() {
                        h.deg[i] = degree + step;
                        h.used |= 1 << i;
                        let msg = NoteMsg::On {
                            id: id.child(i as u8),
                            degree: degree + step,
                            chroma,
                            velocity,
                            mods,
                        };
                        let due = pos + ev.offset as u64 + gap * i as u64;
                        if i == 0 || gap == 0 {
                            out.push(NoteEvent {
                                offset: ev.offset,
                                msg,
                            });
                            h.started |= 1 << i;
                        } else if let Some(q) = self.pending.iter_mut().find(|q| !q.used) {
                            *q = Pending {
                                due,
                                parent: id.0,
                                child: i as u8,
                                msg,
                                used: true,
                            };
                        } else {
                            // a full pending queue drops the note: 32 strummed notes at once
                            h.used &= !(1 << i);
                        }
                    }
                    self.held[slot] = h;
                    self.chords += 1;
                    publish(tel, degree, &d, n, self.chords);
                }
                NoteMsg::Off { id } => {
                    if let Some(h) = self.held.iter_mut().find(|h| h.id == id.0 && h.id != 0) {
                        for i in 0..SLOTS as u8 {
                            if h.started & (1 << i) != 0 {
                                out.push(NoteEvent {
                                    offset: ev.offset,
                                    msg: NoteMsg::Off { id: id.child(i) },
                                });
                            }
                        }
                        *h = NO_HELD;
                    }
                    for q in self.pending.iter_mut().filter(|q| q.parent == id.0) {
                        q.used = false; // a strum cut short never started those notes
                    }
                }
                _ => {}
            }
        }
        self.flush(pos + ctx.frames as u64 - 1, pos, out);
        tel.words[tel::HELD] = self.held.iter().filter(|h| h.id != 0).count() as f32;
    }

    fn reset(&mut self) {
        *self = ChordSeq::new(self.sr);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn degrees(size: usize, sus: usize, inv: usize, voicing: usize, seventh: bool) -> Vec<i16> {
        let (d, n) = stack(size, sus, inv, voicing, seventh, 7);
        d[..n].to_vec()
    }

    #[test]
    fn stacks_are_thirds_in_degree_space() {
        assert_eq!(degrees(1, 0, 0, 0, false), [0, 2, 4]);
        assert_eq!(degrees(0, 0, 0, 0, false), [0, 4]);
        assert_eq!(degrees(2, 0, 0, 0, false), [0, 2, 4, 6]);
        assert_eq!(degrees(3, 0, 0, 0, false), [0, 2, 4, 6, 8]);
        // ctrl: a 7th on a triad or dyad, nothing extra on a 9th
        assert_eq!(degrees(1, 0, 0, 0, true), [0, 2, 4, 6]);
        assert_eq!(degrees(0, 0, 0, 0, true), [0, 2, 4, 6]);
        assert_eq!(degrees(3, 0, 0, 0, true), [0, 2, 4, 6, 8]);
    }

    #[test]
    fn sus_inversion_and_voicing() {
        assert_eq!(degrees(1, 1, 0, 0, false), [0, 1, 4]);
        assert_eq!(degrees(1, 2, 0, 0, false), [0, 3, 4]);
        assert_eq!(degrees(1, 0, 1, 0, false), [2, 4, 7]);
        assert_eq!(degrees(1, 0, 2, 0, false), [4, 7, 9]);
        assert_eq!(
            degrees(1, 0, 3, 0, false),
            [0, 2, 4],
            "inversion wraps round the note count"
        );
        assert_eq!(degrees(0, 0, 1, 0, false), [4, 7]);
        // open: the second from the top drops an octave; wide: the bass too
        assert_eq!(degrees(1, 0, 0, 1, false), [-5, 0, 4]);
        assert_eq!(degrees(1, 0, 0, 2, false), [-12, 0, 4]);
        // voicings need three notes
        assert_eq!(degrees(0, 0, 0, 2, false), [0, 4]);
    }

    use oqo_module::{NoteId, ProcessCtx, Scale, Transport};

    fn run(
        seq: &mut ChordSeq,
        params: &[f32; 5],
        pos: u64,
        frames: usize,
        notes: &[NoteEvent],
    ) -> Vec<(u64, NoteMsg)> {
        let t = Transport {
            sample_pos: pos,
            beat: 0.0,
            tempo_bpm: 120.0,
            playing: true,
            beats_per_bar: 4,
        };
        let ctx = ProcessCtx {
            frames,
            sample_rate: 48_000.0,
            transport: &t,
            scale: &Scale::MAJOR,
        };
        let ramps: Vec<_> = params.iter().map(|&v| oqo_module::Ramp::flat(v)).collect();
        let mut buf = [NoteEvent {
            offset: 0,
            msg: NO_NOTE,
        }; 32];
        let mut sink = EventSink::new(&mut buf);
        let mut tel = Telemetry::default();
        seq.process(
            &ctx,
            &ParamBlock { values: &ramps },
            notes,
            &[],
            &mut sink,
            &mut tel,
        );
        sink.as_slice()
            .iter()
            .map(|e| (pos + e.offset as u64, e.msg))
            .collect()
    }

    fn on(id: u64, offset: u32) -> NoteEvent {
        NoteEvent {
            offset,
            msg: NoteMsg::On {
                id: NoteId(id),
                degree: 3,
                chroma: 0,
                velocity: 1.0,
                mods: Mods::default(),
            },
        }
    }
    fn off(id: u64, offset: u32) -> NoteEvent {
        NoteEvent {
            offset,
            msg: NoteMsg::Off { id: NoteId(id) },
        }
    }

    #[test]
    fn a_key_becomes_a_triad_and_its_release_ends_every_note() {
        let mut c = ChordSeq::new(48_000.0);
        let p = [1.0, 0.0, 0.0, 0.0, 0.0];
        let a = run(&mut c, &p, 0, 64, &[on(5, 10)]);
        let degs: Vec<i16> = a
            .iter()
            .map(|(t, m)| match m {
                NoteMsg::On { degree, .. } => {
                    assert_eq!(*t, 10);
                    *degree
                }
                _ => panic!(),
            })
            .collect();
        assert_eq!(degs, [3, 5, 7]);
        let b = run(&mut c, &p, 64, 64, &[off(5, 3)]);
        let ids: Vec<u64> = b
            .iter()
            .map(|(t, m)| match m {
                NoteMsg::Off { id } => {
                    assert_eq!(*t, 67);
                    id.0
                }
                _ => panic!(),
            })
            .collect();
        assert_eq!(ids, [5 << 4, (5 << 4) | 1, (5 << 4) | 2]);
    }

    #[test]
    fn a_strum_spans_blocks_and_a_short_key_never_starts_the_late_notes() {
        let mut c = ChordSeq::new(48_000.0);
        // STRUM 0.02 s over three notes = 480 frames between notes
        let p = [1.0, 0.0, 0.0, 0.0, 0.02];
        let mut ons = run(&mut c, &p, 0, 64, &[on(1, 0)]);
        for b in 1..20u64 {
            ons.extend(run(&mut c, &p, b * 64, 64, &[]));
        }
        let times: Vec<u64> = ons.iter().map(|(t, _)| *t).collect();
        assert_eq!(times, [0, 480, 960]);
        // a short key: released after the second note began, before the third
        let mut c = ChordSeq::new(48_000.0);
        let mut all = run(&mut c, &p, 0, 64, &[on(1, 0)]);
        for b in 1..10u64 {
            let ev = if b == 8 { vec![off(1, 0)] } else { vec![] };
            all.extend(run(&mut c, &p, b * 64, 64, &ev));
        }
        for b in 10..30u64 {
            all.extend(run(&mut c, &p, b * 64, 64, &[]));
        }
        let n_on = all
            .iter()
            .filter(|(_, m)| matches!(m, NoteMsg::On { .. }))
            .count();
        let n_off = all
            .iter()
            .filter(|(_, m)| matches!(m, NoteMsg::Off { .. }))
            .count();
        assert_eq!((n_on, n_off), (2, 2), "{all:?}");
    }

    #[test]
    fn ctrl_and_opt_override_for_one_note() {
        let mut c = ChordSeq::new(48_000.0);
        let p = [1.0, 0.0, 0.0, 0.0, 0.0];
        let mut e = on(1, 0);
        if let NoteMsg::On { mods, .. } = &mut e.msg {
            *mods = Mods(Mods::CTRL | Mods::OPT);
        }
        let a = run(&mut c, &p, 0, 64, &[e]);
        let degs: Vec<i16> = a
            .iter()
            .filter_map(|(_, m)| match m {
                NoteMsg::On { degree, .. } => Some(*degree),
                _ => None,
            })
            .collect();
        assert_eq!(degs, [3, 6, 7, 9], "7sus4 on degree 3");
    }

    /// Applies events to a sounding map id -> degree; panics on unbalanced ones.
    fn apply(snd: &mut std::collections::BTreeMap<u64, i16>, evs: &[(u64, NoteMsg)]) {
        for (_, m) in evs {
            match m {
                NoteMsg::On { id, degree, .. } => {
                    assert!(snd.insert(id.0, *degree).is_none(), "double On {id:?}");
                }
                NoteMsg::Off { id } => {
                    assert!(snd.remove(&id.0).is_some(), "Off without On {id:?}");
                }
                _ => {}
            }
        }
    }

    fn sounding(snd: &std::collections::BTreeMap<u64, i16>) -> Vec<i16> {
        let mut v: Vec<i16> = snd.values().copied().collect();
        v.sort_unstable();
        v
    }

    #[test]
    fn sweeping_a_param_while_held_revoices_without_stuck_notes() {
        let mut snd = std::collections::BTreeMap::new();
        let mut c = ChordSeq::new(48_000.0);
        let mut p = [1.0, 0.0, 0.0, 0.0, 0.0];
        let mut pos = 0;
        apply(&mut snd, &run(&mut c, &p, pos, 64, &[on(5, 0)]));
        // (param index, values to sweep through)
        let sweeps: [(usize, &[f32]); 4] = [
            (0, &[0.0, 2.0, 3.0, 1.0]),
            (1, &[1.0, 2.0, 0.0]),
            (2, &[1.0, 2.0, 3.0, 0.0]),
            (3, &[1.0, 2.0, 0.0]),
        ];
        for (k, vals) in sweeps {
            for &v in vals {
                p[k] = v;
                pos += 64;
                let before = sounding(&snd);
                let evs = run(&mut c, &p, pos, 64, &[]);
                apply(&mut snd, &evs);
                let (d, n) = stack(
                    p[0] as usize,
                    p[1] as usize,
                    p[2] as usize,
                    p[3] as usize,
                    false,
                    7,
                );
                let mut want: Vec<i16> = d[..n].iter().map(|x| x + 3).collect();
                want.sort_unstable();
                assert_eq!(sounding(&snd), want, "param {k} = {v}");
                // common tones are never retriggered
                for (_, m) in &evs {
                    if let NoteMsg::On { degree, .. } = m {
                        assert!(!before.contains(degree), "retriggered {degree}");
                    }
                }
                // an unchanged block is silent
                pos += 64;
                assert!(run(&mut c, &p, pos, 64, &[]).is_empty());
            }
        }
        pos += 64;
        apply(&mut snd, &run(&mut c, &p, pos, 64, &[off(5, 0)]));
        assert!(snd.is_empty(), "stuck notes: {snd:?}");
    }

    #[test]
    fn joining_notes_skip_the_strum_and_a_waiting_strum_note_can_leave() {
        let mut c = ChordSeq::new(48_000.0);
        let mut p = [1.0, 0.0, 0.0, 0.0, 0.1];
        let mut snd = std::collections::BTreeMap::new();
        apply(&mut snd, &run(&mut c, &p, 0, 64, &[on(1, 0)]));
        assert_eq!(snd.len(), 1, "only the first note so far");
        p[0] = 3.0; // 9th while the strum is still waiting
        let evs = run(&mut c, &p, 64, 64, &[]);
        assert!(
            evs.iter().all(|(t, _)| *t == 64),
            "joiners at once: {evs:?}"
        );
        apply(&mut snd, &evs);
        p[0] = 0.0; // dyad: 5 notes down to 2; waiting notes must never start
        apply(&mut snd, &run(&mut c, &p, 128, 64, &[]));
        for b in 3..400u64 {
            apply(&mut snd, &run(&mut c, &p, b * 64, 64, &[]));
        }
        assert_eq!(sounding(&snd), [3, 7]);
        apply(&mut snd, &run(&mut c, &p, 400 * 64, 64, &[off(1, 0)]));
        assert!(snd.is_empty());
    }
}
