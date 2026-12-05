//! Palm rejection: which touch contacts are fingers on a strip and which are a palm
//! resting on the pad while the hands play keys. Pure in the input log (a verdict per
//! contact id, decided from the first frame and latched until the finger lifts), so live
//! runs and replays agree. The analysis behind the numbers is in `docs/palm-rejection.md`.
//!
//! What Ed's logs show (778 contacts over 16 sessions): contact length (`major`, mm) at
//! touch-down is bimodal. Fingers are 7-9 mm (496 of 541 contacts away from the edge); palm
//! contacts are 12-18 mm; only 3% sit between 10 and 11 mm. About a third of all
//! contacts are a palm at the left edge (x = 0.000, y 0.2-0.4: the heel of the left hand
//! resting there while it plays keys), which is strip 1; a few land at the right edge,
//! strip 4. Hence the default, `Auto`: size at touch-down plus a soft edge margin.

use oqo_io::{Nanos, Touch};
use std::str::FromStr;

/// A contact whose major axis is at least this (mm) at touch-down is a palm. Fingers: 7-9,
/// palms 12-18, 10-11 holds 3% of contacts.
pub const PALM_MM: f32 = 11.0;
/// A contact that grows to this (mm) later is a palm that landed (or a finger flattened
/// into one): dropped from then on. Real drags in the logs peak at 14.5 under hard presses.
pub const GROW_MM: f32 = 16.0;
/// Contacts starting this close (0..1) to the left or right edge are edge contacts.
pub const EDGE: f32 = 0.03;
/// `Auto`: an edge contact at least this wide (mm) is a palm (fingers: 99% below 9.5).
pub const EDGE_SOFT_MM: f32 = 9.5;
/// `Keys`: a contact starting within this many ms after a note key went down is ignored.
pub const KEY_MS: u64 = 150;
/// `Travel`: a contact does nothing until it has moved this far (pad widths/heights).
pub const MIN_TRAVEL: f32 = 0.04;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PalmMode {
    /// No filtering (the behaviour before the palm pass).
    Off,
    /// Contact length at touch-down (and growth later): see [`PALM_MM`].
    Size,
    /// Everything starting in the edge margin.
    Edge,
    /// Contacts starting right after a note key press.
    Keys,
    /// A contact has no effect until it moves (taps on a strip do nothing).
    Travel,
    /// Size, plus edge contacts that are even a little wide. The default.
    #[default]
    Auto,
}

impl PalmMode {
    pub const ALL: [PalmMode; 6] = [
        PalmMode::Off,
        PalmMode::Size,
        PalmMode::Edge,
        PalmMode::Keys,
        PalmMode::Travel,
        PalmMode::Auto,
    ];

    pub fn name(self) -> &'static str {
        match self {
            PalmMode::Off => "off",
            PalmMode::Size => "size",
            PalmMode::Edge => "edge",
            PalmMode::Keys => "keys",
            PalmMode::Travel => "travel",
            PalmMode::Auto => "auto",
        }
    }
}

impl FromStr for PalmMode {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        PalmMode::ALL
            .into_iter()
            .find(|m| m.name() == s)
            .ok_or_else(|| {
                format!(
                    "--palm is one of {}, not {s:?}",
                    PalmMode::ALL.map(PalmMode::name).join("|")
                )
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Verdict {
    Finger,
    Palm,
    /// `Travel`: not yet moved far enough; path length so far and the last position.
    Waiting {
        travel: f32,
        x: f32,
        y: f32,
    },
}

/// Per-contact verdicts.
#[derive(Clone, Debug, Default)]
pub struct Palm {
    pub mode: PalmMode,
    verdicts: Vec<(u32, Verdict)>,
}

impl Palm {
    pub fn new(mode: PalmMode) -> Self {
        Palm {
            mode,
            verdicts: Vec::new(),
        }
    }

    fn is_edge(t: &Touch) -> bool {
        t.x < EDGE || t.x > 1.0 - EDGE
    }

    /// The verdict for a contact seen for the first time.
    fn first(&self, t: &Touch, now: Nanos, last_key: Option<Nanos>) -> Verdict {
        let palm = match self.mode {
            PalmMode::Off | PalmMode::Travel => false,
            PalmMode::Size => t.major >= PALM_MM,
            PalmMode::Edge => Self::is_edge(t),
            PalmMode::Keys => {
                last_key.is_some_and(|k| now.0 >= k.0 && now.0 - k.0 <= KEY_MS * 1_000_000)
            }
            PalmMode::Auto => t.major >= PALM_MM || (Self::is_edge(t) && t.major >= EDGE_SOFT_MM),
        };
        if palm {
            Verdict::Palm
        } else if self.mode == PalmMode::Travel {
            Verdict::Waiting {
                travel: 0.0,
                x: t.x,
                y: t.y,
            }
        } else {
            Verdict::Finger
        }
    }

    /// Splits the live contacts of a frame into `(fingers, palms)`. `last_key` is when a
    /// note key last went down. Ids that are gone are forgotten.
    pub fn filter(
        &mut self,
        live: &[Touch],
        now: Nanos,
        last_key: Option<Nanos>,
    ) -> (Vec<Touch>, Vec<Touch>) {
        self.verdicts
            .retain(|(id, _)| live.iter().any(|t| t.id == *id));
        let (mut fingers, mut palms) = (Vec::new(), Vec::new());
        for t in live {
            let at = match self.verdicts.iter().position(|(id, _)| *id == t.id) {
                Some(i) => i,
                None => {
                    let v = self.first(t, now, last_key);
                    self.verdicts.push((t.id, v));
                    self.verdicts.len() - 1
                }
            };
            let v = &mut self.verdicts[at].1;
            match *v {
                Verdict::Finger => {
                    if matches!(self.mode, PalmMode::Size | PalmMode::Auto) && t.major >= GROW_MM {
                        *v = Verdict::Palm;
                    }
                }
                Verdict::Waiting { travel, x, y } => {
                    let travel = travel + ((t.x - x).powi(2) + (t.y - y).powi(2)).sqrt();
                    *v = if travel >= MIN_TRAVEL {
                        Verdict::Finger
                    } else {
                        Verdict::Waiting {
                            travel,
                            x: t.x,
                            y: t.y,
                        }
                    };
                }
                Verdict::Palm => {}
            }
            match *v {
                Verdict::Finger => fingers.push(*t),
                _ => palms.push(*t),
            }
        }
        (fingers, palms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oqo_io::TouchPhase;

    fn touch(id: u32, x: f32, major: f32) -> Touch {
        Touch {
            id,
            phase: TouchPhase::Touching,
            x,
            y: 0.5,
            pressure: 10.0,
            size: 0.5,
            angle: 0.0,
            major,
            minor: 7.0,
        }
    }

    fn verdict(mode: PalmMode, t: Touch) -> bool {
        let mut p = Palm::new(mode);
        p.filter(&[t], Nanos(0), None).0.len() == 1
    }

    #[test]
    fn size_separates_the_two_bumps_of_the_logs() {
        assert!(verdict(PalmMode::Size, touch(1, 0.5, 8.5)));
        assert!(!verdict(PalmMode::Size, touch(1, 0.5, 14.0)));
        assert!(verdict(PalmMode::Off, touch(1, 0.0, 30.0)));
    }

    #[test]
    fn auto_lets_a_slim_finger_at_the_edge_through() {
        assert!(verdict(PalmMode::Auto, touch(1, 0.0, 8.0)));
        assert!(!verdict(PalmMode::Auto, touch(1, 0.0, 12.0)));
        assert!(!verdict(PalmMode::Auto, touch(1, 0.99, 9.8)));
        assert!(!verdict(PalmMode::Edge, touch(1, 0.0, 8.0)));
    }

    #[test]
    fn a_palm_stays_a_palm_and_a_growing_finger_becomes_one() {
        let mut p = Palm::new(PalmMode::Auto);
        assert_eq!(p.filter(&[touch(1, 0.5, 8.0)], Nanos(0), None).0.len(), 1);
        assert_eq!(p.filter(&[touch(1, 0.5, 17.0)], Nanos(1), None).1.len(), 1);
        // it shrinks again: still a palm until it lifts
        assert_eq!(p.filter(&[touch(1, 0.5, 8.0)], Nanos(2), None).1.len(), 1);
        p.filter(&[], Nanos(3), None);
        assert_eq!(p.filter(&[touch(1, 0.5, 8.0)], Nanos(4), None).0.len(), 1);
    }

    #[test]
    fn keys_mode_ignores_contacts_that_start_just_after_a_note() {
        let ms = |m: u64| Nanos(m * 1_000_000);
        let mut p = Palm::new(PalmMode::Keys);
        assert!(
            p.filter(&[touch(1, 0.5, 8.0)], ms(1100), Some(ms(1000)))
                .0
                .is_empty()
        );
        let mut p = Palm::new(PalmMode::Keys);
        assert_eq!(
            p.filter(&[touch(1, 0.5, 8.0)], ms(1300), Some(ms(1000)))
                .0
                .len(),
            1
        );
    }

    #[test]
    fn travel_mode_waits_for_movement() {
        let mut p = Palm::new(PalmMode::Travel);
        let at = |x: f32| Touch {
            y: x,
            ..touch(1, 0.5, 8.0)
        };
        assert!(p.filter(&[at(0.50)], Nanos(0), None).0.is_empty());
        assert!(p.filter(&[at(0.52)], Nanos(1), None).0.is_empty());
        assert_eq!(p.filter(&[at(0.56)], Nanos(2), None).0.len(), 1);
        assert_eq!(p.filter(&[at(0.56)], Nanos(3), None).0.len(), 1);
    }

    #[test]
    fn modes_parse() {
        for m in PalmMode::ALL {
            assert_eq!(m.name().parse::<PalmMode>(), Ok(m));
        }
        assert!("nope".parse::<PalmMode>().is_err());
    }
}

/// What a palm mode does to a recorded session: the numbers in `docs/palm-rejection.md`
/// (`oqo palm <logs>` prints them). "Palm" and "drag" are labelled from the touch data alone,
/// independent of any mode: a palm is a contact at least [`PALM_MM`] wide at touch-down (or
/// [`GROW_MM`] later); a drag is a small contact away from the edge that travels >= 0.15
/// of the pad for >= 150 ms.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Report {
    pub contacts: u32,
    pub palms: u32,
    pub drags: u32,
    pub rejected: u32,
    pub palms_rejected: u32,
    pub drags_rejected: u32,
    /// Contacts that began in strip 1 or 4 and were let through.
    pub edge_strip_live: u32,
    pub edge_strip_total: u32,
    /// Parameter writes to strips 1 and 4 caused by touches.
    pub edge_strip_writes: u32,
}

impl Report {
    pub fn add(&mut self, o: &Report) {
        self.contacts += o.contacts;
        self.palms += o.palms;
        self.drags += o.drags;
        self.rejected += o.rejected;
        self.palms_rejected += o.palms_rejected;
        self.drags_rejected += o.drags_rejected;
        self.edge_strip_live += o.edge_strip_live;
        self.edge_strip_total += o.edge_strip_total;
        self.edge_strip_writes += o.edge_strip_writes;
    }
}

struct Contact {
    id: u32,
    x0: f32,
    major0: f32,
    major_max: f32,
    travel: f32,
    last: (f32, f32),
    t0: Nanos,
    t1: Nanos,
    rejected: bool,
    began_in_edge_strip: bool,
}

/// Replays `events` through a session with `mode` on `track` and scores the filter.
pub fn analyse(events: &[oqo_io::InputEvent], track: &crate::Track, mode: PalmMode) -> Report {
    use oqo_io::InputEvent;
    let mut session = track.session();
    session.palm = Palm::new(mode);
    let mut live: Vec<Contact> = Vec::new();
    let mut done: Vec<Contact> = Vec::new();
    let mut r = Report::default();
    let mut out = Vec::new();
    for ev in events {
        out.clear();
        session.feed(ev, &mut out);
        let InputEvent::Touch(f) = ev else { continue };
        let now: Vec<&Touch> = f
            .touches
            .iter()
            .filter(|t| t.phase != oqo_io::TouchPhase::Ended)
            .collect();
        let (gone, kept): (Vec<_>, Vec<_>) = live
            .drain(..)
            .partition(|c| !now.iter().any(|t| t.id == c.id));
        done.extend(gone);
        live = kept;
        for t in now {
            let ign = session.ignored.iter().any(|i| i.id == t.id);
            match live.iter_mut().find(|c| c.id == t.id) {
                Some(c) => {
                    c.travel += ((t.x - c.last.0).powi(2) + (t.y - c.last.1).powi(2)).sqrt();
                    c.last = (t.x, t.y);
                    c.major_max = c.major_max.max(t.major);
                    c.t1 = f.t;
                    c.rejected = ign;
                }
                None => {
                    live.push(Contact {
                        id: t.id,
                        x0: t.x,
                        major0: t.major,
                        major_max: t.major,
                        travel: 0.0,
                        last: (t.x, t.y),
                        t0: f.t,
                        t1: f.t,
                        rejected: ign,
                        began_in_edge_strip: t.x < 0.25 || t.x >= 0.75,
                    });
                }
            }
        }
        // writes to the outer strips: SetParams of a frame whose fingers are all in strips 1/4
        let writes = out
            .iter()
            .filter(|c| matches!(c, oqo_module::Command::SetParam { .. }))
            .count() as u32;
        let outer = !session.touches.is_empty()
            && session.touches.iter().all(|t| t.x < 0.25 || t.x >= 0.75);
        if outer {
            r.edge_strip_writes += writes;
        }
    }
    done.extend(live);
    for c in &done {
        let palm = c.major0 >= PALM_MM || c.major_max >= GROW_MM;
        let drag = !palm
            && c.x0 >= EDGE
            && c.x0 <= 1.0 - EDGE
            && c.travel >= 0.15
            && c.t1.0 - c.t0.0 >= 150_000_000;
        r.contacts += 1;
        r.palms += palm as u32;
        r.drags += drag as u32;
        r.rejected += c.rejected as u32;
        r.palms_rejected += (palm && c.rejected) as u32;
        r.drags_rejected += (drag && c.rejected) as u32;
        if c.began_in_edge_strip {
            r.edge_strip_total += 1;
            r.edge_strip_live += !c.rejected as u32;
        }
    }
    r
}
