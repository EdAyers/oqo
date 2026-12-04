use crate::desc::INTERVALS;
use crate::{p, tel};
use oqo_module::{
    ActionEvent, Canvas, EventSink, NoteEvent, NoteMsg, ParamBlock, ProcessCtx, Sequencer,
    Telemetry, View, ViewCtx,
};

/// Keys the module tracks at once (the keyboard holds 6; a chord upstream adds more).
const HELD: usize = 16;

/// One sequencer. The host calls `process` once per sub-block of 1..=64 frames
/// (any length, and the cut points move: your output must not depend on them),
/// with the events that arrived in it. State lives here as plain fields.
pub struct TplSeq {
    /// Ids of the keys that got a second note (so their Off ends it too).
    held: [Option<u64>; HELD],
    notes: u32,
}

impl TplSeq {
    pub fn new() -> Self {
        Self {
            held: [None; HELD],
            notes: 0,
        }
    }
}

impl Default for TplSeq {
    fn default() -> Self {
        Self::new()
    }
}

impl Sequencer for TplSeq {
    fn process(
        &mut self,
        ctx: &ProcessCtx,
        params: &ParamBlock,
        notes: &[NoteEvent],
        _actions: &[ActionEvent],
        out: &mut EventSink,
        tel: &mut Telemetry,
    ) {
        // Params arrive as plain values; a stepped param is an index. (`ctx.scale`, the
        // global scale, tells you how many degrees make an octave: `ctx.scale.len()`.)
        let interval = INTERVALS[params.index(p::INTERVAL).min(INTERVALS.len() - 1)];
        // An interval of 7 is an octave in a 7-note scale; use the scale's own length.
        let up = interval.map(|i| if i == 7 { ctx.scale.len() as i16 } else { i });
        for ev in notes {
            // The key's own event always goes through, at its own offset.
            out.push(*ev);
            match ev.msg {
                NoteMsg::On {
                    id,
                    degree,
                    chroma,
                    velocity,
                    mods,
                } => {
                    let (Some(up), Some(slot)) = (up, self.held.iter().position(|h| h.is_none()))
                    else {
                        continue;
                    };
                    // Ids for the notes you add are derived from the key's id
                    // (`child(i)`, i < 16), so no allocator is needed and replays agree.
                    out.push(NoteEvent {
                        offset: ev.offset,
                        msg: NoteMsg::On {
                            id: id.child(1),
                            degree: degree + up,
                            chroma,
                            velocity: velocity * params.get(p::VELOCITY),
                            mods,
                        },
                    });
                    self.held[slot] = Some(id.0);
                    self.notes = (self.notes + 1) & 0xff_ffff;
                }
                // Every On you send needs exactly one Off with the same id: when the
                // key's Off comes in, end the note you added for it.
                NoteMsg::Off { id } => {
                    if let Some(h) = self.held.iter_mut().find(|h| **h == Some(id.0)) {
                        out.push(NoteEvent {
                            offset: ev.offset,
                            msg: NoteMsg::Off { id: id.child(1) },
                        });
                        *h = None;
                    }
                }
                _ => {}
            }
        }
        // Telemetry: latest value wins; events are counters, never queues.
        tel.words[tel::NOTES] = self.notes as f32;
        tel.words[tel::HELD] = self.held.iter().flatten().count() as f32;
    }

    /// Forget everything (transport stop, swap). Real-time safe.
    fn reset(&mut self) {
        *self = TplSeq::new();
    }
}

/// The module's stage: draws from params + telemetry. It may keep its own state and
/// animate on `ctx.time`; it may not touch audio. Canvas: `size()` in cells,
/// `text(col, row, ..)`, braille `dot(x, y, ..)` with 2x4 dots per cell. Levels are
/// brightness 0..=1. Must survive any canvas size.
pub struct TplView;

impl View for TplView {
    fn draw(&mut self, ctx: &ViewCtx, canvas: &mut dyn Canvas) {
        let (cw, ch) = canvas.size();
        if cw < 8 || ch < 3 {
            return;
        }
        let held = ctx.telemetry.words[tel::HELD] as i32;
        canvas.text(
            0,
            0,
            &format!(
                "HARMONY  +{} degrees  {:.0}%",
                INTERVALS[(ctx.params[p::INTERVAL] as usize).min(INTERVALS.len() - 1)].unwrap_or(0),
                ctx.params[p::VELOCITY] * 100.0
            ),
            0.6,
        );
        // one pair of dots per held key: the key and the note added on top of it
        for k in 0..held.min(12) {
            let x = 8 + k * 14;
            for dy in 0..6 {
                canvas.dot(x, ch as i32 * 4 - 8 - dy, 1.0);
                canvas.dot(x + 6, ch as i32 * 4 - 14 - dy, 0.6);
            }
        }
    }
}
