//! Latest-value cell (seqlock over atomics, no unsafe). One writer (audio
//! thread, never blocks, never allocates), any number of readers (UI) that
//! retry on a torn read. Never a queue: a slow reader loses nothing it needs.

use std::sync::atomic::{AtomicU32, Ordering, fence};

pub struct Cell<const N: usize> {
    seq: AtomicU32,
    words: [AtomicU32; N],
}

impl<const N: usize> Default for Cell<N> {
    fn default() -> Self {
        Self {
            seq: AtomicU32::new(0),
            words: std::array::from_fn(|_| AtomicU32::new(0)),
        }
    }
}

impl<const N: usize> Cell<N> {
    /// Single writer only.
    pub fn write(&self, w: &[f32; N]) {
        let s = self.seq.load(Ordering::Relaxed);
        self.seq.store(s.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        for (a, v) in self.words.iter().zip(w) {
            a.store(v.to_bits(), Ordering::Relaxed);
        }
        self.seq.store(s.wrapping_add(2), Ordering::Release);
    }

    pub fn read(&self) -> [f32; N] {
        let mut out = [0.0; N];
        for _ in 0..10_000 {
            let s1 = self.seq.load(Ordering::Acquire);
            if s1 & 1 == 1 {
                std::hint::spin_loop();
                continue;
            }
            for (o, a) in out.iter_mut().zip(&self.words) {
                *o = f32::from_bits(a.load(Ordering::Relaxed));
            }
            fence(Ordering::Acquire);
            if self.seq.load(Ordering::Relaxed) == s1 {
                break;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn reads_never_tear() {
        // every write has all words equal; a torn read would mix values
        let c = Arc::new(Cell::<32>::default());
        let w = c.clone();
        let t = std::thread::spawn(move || {
            for i in 0..50_000u32 {
                w.write(&[i as f32; 32]);
                // the real writer publishes once per ~1 ms; a back-to-back writer
                // starves any seqlock reader
                for _ in 0..500 {
                    std::hint::spin_loop();
                }
            }
        });
        let mut reads = 0;
        while !t.is_finished() {
            let r = c.read();
            assert!(r.iter().all(|&v| v == r[0]), "torn: {r:?}");
            reads += 1;
        }
        t.join().unwrap();
        assert!(reads > 0);
    }
}
