//! Pure state over `InputEvent`s: what's held right now (`Live`) and a
//! whole-session `Summary`. Live capture and log replay feed the same code,
//! so a replayed log prints the same summary as the session that recorded it.

use oqo_io::{InputEvent, Key, Touch, TouchFrame};
use std::collections::BTreeSet;
use std::fmt;

#[derive(Default)]
pub struct Live {
    pub held: Vec<Key>,
    pub touches: Vec<Touch>,
    /// Newest last: (t ns, key, down).
    pub recent: Vec<(u64, Key, bool)>,
}

impl Live {
    pub fn apply(&mut self, ev: &InputEvent) {
        match ev {
            InputEvent::Key(k) => {
                self.held.retain(|&h| h != k.key);
                if k.down {
                    self.held.push(k.key);
                }
                self.recent.push((k.t.0, k.key, k.down));
                if self.recent.len() > 8 {
                    self.recent.remove(0);
                }
            }
            InputEvent::Touch(f) => {
                self.touches = f
                    .touches
                    .iter()
                    .filter(|t| t.phase != oqo_io::TouchPhase::Ended)
                    .copied()
                    .collect();
            }
            InputEvent::Click(_) => {}
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Range {
    pub min: f32,
    pub max: f32,
    n: u64,
}

impl Range {
    fn add(&mut self, v: f32) {
        if self.n == 0 {
            self.min = v;
            self.max = v;
        } else {
            self.min = self.min.min(v);
            self.max = self.max.max(v);
        }
        self.n += 1;
    }
}

#[derive(Default)]
pub struct Summary {
    pub events: u64,
    pub key_downs: u64,
    pub key_ups: u64,
    pub touch_frames: u64,
    pub contacts: u64,
    pub max_touches: usize,
    pub max_keys: usize,
    pub first_t: Option<u64>,
    pub last_t: u64,
    pub x: Range,
    pub y: Range,
    pub pressure: Range,
    pub size: Range,
    pub angle: Range,
    pub major: Range,
    pub minor: Range,
    pub other_keys: BTreeSet<u16>,
    last_touch_t: Option<u64>,
    /// Intervals (ns) between consecutive non-empty touch frames, gaps over 100 ms excluded.
    dts: Vec<u64>,
    held: Vec<Key>,
}

impl Summary {
    pub fn from_events<'a>(evs: impl IntoIterator<Item = &'a InputEvent>) -> Self {
        let mut s = Self::default();
        for e in evs {
            s.observe(e);
        }
        s
    }

    pub fn observe(&mut self, ev: &InputEvent) {
        self.events += 1;
        let t = ev.t().0;
        self.first_t.get_or_insert(t);
        self.last_t = t;
        match ev {
            InputEvent::Key(k) => {
                self.held.retain(|&h| h != k.key);
                if k.down {
                    self.key_downs += 1;
                    self.held.push(k.key);
                    self.max_keys = self.max_keys.max(self.held.len());
                } else {
                    self.key_ups += 1;
                }
                if let Key::Other(c) = k.key {
                    self.other_keys.insert(c);
                }
            }
            InputEvent::Touch(f) => self.touch(f),
            InputEvent::Click(_) => {}
        }
    }

    fn touch(&mut self, f: &TouchFrame) {
        if f.touches.is_empty() {
            self.last_touch_t = None;
            return;
        }
        self.touch_frames += 1;
        if let Some(prev) = self.last_touch_t {
            let dt = f.t.0.saturating_sub(prev);
            if dt < 100_000_000 {
                self.dts.push(dt);
            }
        }
        self.last_touch_t = Some(f.t.0);
        let live = f
            .touches
            .iter()
            .filter(|t| t.phase != oqo_io::TouchPhase::Ended)
            .count();
        self.max_touches = self.max_touches.max(live);
        for t in &f.touches {
            if t.phase == oqo_io::TouchPhase::Began {
                self.contacts += 1;
            }
            self.x.add(t.x);
            self.y.add(t.y);
            self.pressure.add(t.pressure);
            self.size.add(t.size);
            self.angle.add(t.angle);
            self.major.add(t.major);
            self.minor.add(t.minor);
        }
    }

    /// Touch frames per second while fingers were down: (mean, median).
    pub fn touch_rate(&self) -> Option<(f64, f64)> {
        if self.dts.is_empty() {
            return None;
        }
        let mean = self.dts.iter().sum::<u64>() as f64 / self.dts.len() as f64;
        let mut d = self.dts.clone();
        d.sort_unstable();
        Some((1e9 / mean, 1e9 / d[d.len() / 2] as f64))
    }
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let span = self.first_t.map_or(0.0, |t| (self.last_t - t) as f64 / 1e9);
        writeln!(f, "events {}  span {:.3}s", self.events, span)?;
        writeln!(
            f,
            "keys: {} down, {} up, max {} held at once",
            self.key_downs, self.key_ups, self.max_keys
        )?;
        if !self.other_keys.is_empty() {
            writeln!(f, "unmapped keycodes: {:?}", self.other_keys)?;
        }
        write!(
            f,
            "touch: {} frames, {} contacts, max {} fingers",
            self.touch_frames, self.contacts, self.max_touches
        )?;
        match self.touch_rate() {
            Some((mean, med)) => writeln!(f, ", {mean:.1} Hz mean / {med:.1} Hz median")?,
            None => writeln!(f)?,
        }
        if self.touch_frames > 0 {
            for (name, r) in [
                ("x", self.x),
                ("y", self.y),
                ("pressure", self.pressure),
                ("size", self.size),
                ("angle", self.angle),
                ("major", self.major),
                ("minor", self.minor),
            ] {
                writeln!(f, "  {name:<8} {:.3} .. {:.3}", r.min, r.max)?;
            }
        }
        Ok(())
    }
}
