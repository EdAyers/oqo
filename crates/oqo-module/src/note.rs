//! Notes as scale degrees, and the global scale that resolves them to pitch.

/// Identity of one note from key-down to key-up. Sequencers that fan a note
/// out (chords) derive child ids with [`NoteId::child`], so they need no
/// allocator and replay stays deterministic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NoteId(pub u64);

impl NoteId {
    /// Deterministic id for the `i`-th (0..16) note generated from `self`.
    pub const fn child(self, i: u8) -> NoteId {
        NoteId((self.0 << 4) | (i as u64 & 0xf))
    }
}

/// Modifier keys held when the note was struck (bitset). `shift` is NOT
/// included: shift is the settings layer (see docs/modules.md §Challenges).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods(pub u8);
impl Mods {
    pub const CTRL: u8 = 1;
    pub const OPT: u8 = 2;
    pub const fn has(self, bit: u8) -> bool {
        self.0 & bit != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum NoteMsg {
    On {
        id: NoteId,
        /// Scale degree relative to the scale's base note (may be negative).
        degree: i16,
        /// Chromatic offset in semitones applied after scale resolution.
        chroma: i8,
        /// 0..=1.
        velocity: f32,
        mods: Mods,
    },
    Off {
        id: NoteId,
    },
    /// Pitch bend in semitones for the whole track (source: see open questions).
    Bend {
        semitones: f32,
    },
}

/// A note event with a sample offset inside the current block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteEvent {
    pub offset: u32,
    pub msg: NoteMsg,
}

/// Fixed-capacity output list. Pushing past capacity drops the event and
/// counts it (never allocates, never panics).
pub struct EventSink<'a> {
    buf: &'a mut [NoteEvent],
    len: usize,
    pub dropped: u32,
}

impl<'a> EventSink<'a> {
    pub fn new(buf: &'a mut [NoteEvent]) -> Self {
        Self {
            buf,
            len: 0,
            dropped: 0,
        }
    }
    pub fn push(&mut self, ev: NoteEvent) -> bool {
        if self.len == self.buf.len() {
            self.dropped += 1;
            return false;
        }
        self.buf[self.len] = ev;
        self.len += 1;
        true
    }
    pub fn as_slice(&self) -> &[NoteEvent] {
        &self.buf[..self.len]
    }
}

/// The global scale: plain data, `Copy`, sent to the engine as one message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scale {
    /// MIDI note of degree 0.
    pub base: u8,
    /// Pitch classes relative to degree 0, bit i = semitone i (bit 0 set).
    pub mask: u16,
}

impl Scale {
    pub const MAJOR: Scale = Scale {
        base: 48,
        mask: 0b1010_1011_0101,
    };
    pub const MINOR_PENTATONIC: Scale = Scale {
        base: 48,
        mask: 0b0100_1010_1001,
    };
    pub const CHROMATIC: Scale = Scale {
        base: 48,
        mask: 0xfff,
    };

    pub const fn len(&self) -> u32 {
        self.mask.count_ones()
    }
    pub const fn is_empty(&self) -> bool {
        self.mask == 0
    }

    /// Degree + chromatic offset → fractional MIDI note number.
    pub fn resolve(&self, degree: i16, chroma: i8) -> f32 {
        let n = self.len().max(1) as i32;
        let oct = (degree as i32).div_euclid(n);
        let idx = (degree as i32).rem_euclid(n) as u32;
        let mut seen = 0;
        let mut semi = 0;
        for s in 0..12 {
            if self.mask & (1 << s) != 0 {
                if seen == idx {
                    semi = s;
                    break;
                }
                seen += 1;
            }
        }
        self.base as f32 + (oct * 12 + semi) as f32 + chroma as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn major_degrees() {
        let s = Scale::MAJOR;
        assert_eq!(s.len(), 7);
        let p: Vec<f32> = (0..8).map(|d| s.resolve(d, 0)).collect();
        assert_eq!(p, [48., 50., 52., 53., 55., 57., 59., 60.]);
        assert_eq!(s.resolve(-1, 0), 47.0);
        assert_eq!(s.resolve(2, 1), 53.0);
    }

    #[test]
    fn pentatonic_octave_is_five_degrees() {
        let s = Scale::MINOR_PENTATONIC;
        assert_eq!(s.len(), 5);
        assert_eq!(s.resolve(5, 0), 60.0);
        assert_eq!(s.resolve(2, 0), 53.0);
    }

    #[test]
    fn sink_drops_without_panic() {
        let mut b = [NoteEvent {
            offset: 0,
            msg: NoteMsg::Bend { semitones: 0.0 },
        }; 2];
        let mut s = EventSink::new(&mut b);
        let e = b_event();
        assert!(s.push(e) && s.push(e) && !s.push(e));
        assert_eq!((s.as_slice().len(), s.dropped), (2, 1));
    }
    fn b_event() -> NoteEvent {
        NoteEvent {
            offset: 0,
            msg: NoteMsg::Off {
                id: NoteId(1).child(2),
            },
        }
    }
}
