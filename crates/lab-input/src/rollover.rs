//! Rollover/ghosting test: a list of chord shapes to hold down. For each
//! attempt we record the largest set of keys that were down at once and
//! compare it with the target. Pure, so a recorded key log replays to the
//! same report.

use oqo_io::{Key, KeyEvent};

pub struct Chord {
    pub name: &'static str,
    pub keys: &'static [Key],
}

use Key::*;
pub const CHORDS: &[Chord] = &[
    Chord {
        name: "left hand home row",
        keys: &[A, S, D, F],
    },
    Chord {
        name: "right hand home row",
        keys: &[J, K, L, Semicolon],
    },
    Chord {
        name: "both hands home row",
        keys: &[A, S, D, F, J, K, L, Semicolon],
    },
    Chord {
        name: "adjacent rows, left (QWER+ASDF)",
        keys: &[Q, W, E, R, A, S, D, F],
    },
    Chord {
        name: "adjacent rows, right (UIOP+JKL;)",
        keys: &[U, I, O, P, J, K, L, Semicolon],
    },
    Chord {
        name: "three rows block (WER SDF XCV)",
        keys: &[W, E, R, S, D, F, X, C, V],
    },
    Chord {
        name: "column stack QAZ",
        keys: &[Q, A, Z],
    },
    Chord {
        name: "diagonal ZSE",
        keys: &[Z, S, E],
    },
    Chord {
        name: "bottom row left (ZXCV)",
        keys: &[Z, X, C, V],
    },
    Chord {
        name: "number row (1234)",
        keys: &[Digit1, Digit2, Digit3, Digit4],
    },
    Chord {
        name: "mixed hands scatter (A E K O)",
        keys: &[A, E, K, O],
    },
    Chord {
        name: "both hands, 3+3 spread",
        keys: &[Q, D, V, Y, K, Comma],
    },
    Chord {
        name: "space + left 3 (A S D)",
        keys: &[Space, A, S, D],
    },
    Chord {
        name: "space + both hands (A D J L)",
        keys: &[Space, A, D, J, L],
    },
    Chord {
        name: "shift + 3 (A S D)",
        keys: &[LeftShift, A, S, D],
    },
    Chord {
        name: "cmd + option + 2 (A S)",
        keys: &[LeftCommand, LeftOption, A, S],
    },
    Chord {
        name: "ctrl + shift + 3 (J K L)",
        keys: &[LeftControl, LeftShift, J, K, L],
    },
    Chord {
        name: "fn + 3 (A S D)",
        keys: &[Fn, A, S, D],
    },
];

#[derive(Clone)]
pub struct Result {
    pub chord: usize,
    pub attempts: u32,
    pub peak: Vec<Key>,
    pub missing: Vec<Key>,
    pub extra: Vec<Key>,
}

impl Result {
    pub fn ok(&self) -> bool {
        self.missing.is_empty()
    }
}

/// Attempts allowed per chord before moving on.
pub const MAX_ATTEMPTS: u32 = 2;

#[derive(Default, Clone)]
pub struct Rollover {
    pub current: usize,
    pub attempts: u32,
    pub held: Vec<Key>,
    pub peak: Vec<Key>,
    pub results: Vec<Result>,
    /// Result of the attempt that just finished, for display.
    pub last: Option<Result>,
}

impl Rollover {
    pub fn done(&self) -> bool {
        self.current >= CHORDS.len()
    }

    pub fn apply(&mut self, ev: &KeyEvent) {
        if self.done() {
            return;
        }
        self.held.retain(|&k| k != ev.key);
        if ev.down {
            self.held.push(ev.key);
            if self.held.len() > self.peak.len() {
                self.peak = self.held.clone();
            }
        } else if self.held.is_empty() && !self.peak.is_empty() {
            self.finish_attempt();
        }
    }

    fn finish_attempt(&mut self) {
        let target = CHORDS[self.current].keys;
        let peak = std::mem::take(&mut self.peak);
        self.attempts += 1;
        let r = Result {
            chord: self.current,
            attempts: self.attempts,
            missing: target
                .iter()
                .copied()
                .filter(|k| !peak.contains(k))
                .collect(),
            extra: peak
                .iter()
                .copied()
                .filter(|k| !target.contains(k))
                .collect(),
            peak,
        };
        if r.ok() || self.attempts >= MAX_ATTEMPTS {
            self.current += 1;
            self.attempts = 0;
            self.results.push(r.clone());
        }
        self.last = Some(r);
    }

    pub fn report(&self) -> String {
        let mut s = String::new();
        for r in &self.results {
            let name = CHORDS[r.chord].name;
            if r.ok() && r.extra.is_empty() {
                s += &format!("ok      {name}\n");
            } else if r.ok() {
                s += &format!("GHOST   {name}: extra keys appeared {:?}\n", r.extra);
            } else {
                s += &format!(
                    "DROPPED {name}: missing {:?} (got {} of {}){}\n",
                    r.missing,
                    r.peak.len(),
                    CHORDS[r.chord].keys.len(),
                    if r.extra.is_empty() {
                        String::new()
                    } else {
                        format!(", extra {:?}", r.extra)
                    },
                );
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oqo_io::Nanos;

    fn ev(key: Key, down: bool) -> KeyEvent {
        KeyEvent {
            t: Nanos(0),
            key,
            down,
        }
    }

    fn press_all(r: &mut Rollover, keys: &[Key]) {
        for &k in keys {
            r.apply(&ev(k, true));
        }
        for &k in keys {
            r.apply(&ev(k, false));
        }
    }

    #[test]
    fn passes_when_all_keys_overlap_and_retries_when_dropped() {
        let mut r = Rollover::default();
        press_all(&mut r, CHORDS[0].keys);
        assert_eq!(r.current, 1);
        assert!(r.results[0].ok());
        // Keyboard drops F: first attempt fails and the chord is retried.
        press_all(&mut r, &[J, K, L]);
        assert_eq!(r.current, 1);
        assert_eq!(r.last.as_ref().unwrap().missing, vec![Semicolon]);
        press_all(&mut r, &[J, K, L]);
        assert_eq!(r.current, 2);
        assert!(!r.results[1].ok());
        assert!(
            r.report()
                .contains("DROPPED right hand home row: missing [Semicolon]")
        );
    }

    #[test]
    fn sequential_taps_are_not_a_chord() {
        let mut r = Rollover::default();
        press_all(&mut r, &[A]);
        assert_eq!((r.current, r.attempts), (0, 1));
        assert_eq!(r.last.as_ref().unwrap().missing, vec![S, D, F]);
    }
}
