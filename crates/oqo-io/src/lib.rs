//! Record/replay boundary types for oqo input (v0).
//!
//! Platform edges (MultitouchSupport, CGEventTap, ...) convert raw events into
//! these types immediately; nothing past the edge sees platform types. Every
//! value here is plain data, serialisable to an input log and replayable
//! headless (see `docs/methodology.md#senses`).
//!
//! v0: shape chosen before the Phase 1 spikes. Spikes may propose changes in
//! their track file; the lead applies them here.

use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, Write};

/// Monotonic host time in nanoseconds (macOS: `mach_absolute_time` converted
/// to ns). One clock for input and audio, so key → sound latency is a
/// subtraction. Only differences are meaningful.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Nanos(pub u64);

/// One sample of every finger on the trackpad.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TouchFrame {
    pub t: Nanos,
    /// All current contacts. Empty means no fingers (sent once after the last lift).
    pub touches: Vec<Touch>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Touch {
    /// Stable for the lifetime of one finger contact.
    pub id: u32,
    pub phase: TouchPhase,
    /// Position normalised to 0..=1, origin bottom-left of the trackpad.
    pub x: f32,
    pub y: f32,
    /// Force in raw device units (built-in trackpad: ~0 light touch upwards;
    /// max not yet calibrated). Normalise in the consumer, not here.
    pub pressure: f32,
    /// Contact area, device units.
    pub size: f32,
    /// Contact ellipse: orientation in radians, axes in mm. `angle` is a
    /// constant pi/2 on Ed's MacBook (orientation not reported): don't map it.
    pub angle: f32,
    pub major: f32,
    pub minor: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TouchPhase {
    /// First frame of this contact.
    Began,
    Touching,
    /// Last frame of this contact; the id is free afterwards.
    Ended,
}

/// A physical key going down or up. Auto-repeat is dropped at the edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyEvent {
    pub t: Nanos,
    pub key: Key,
    pub down: bool,
}

/// The trackpad's physical click (the button under the glass) going down or up. Always the
/// primary button; other buttons and force-click stages are not events (a force click is a
/// second, deeper stage of the same press: it is not told apart). Only sent while oqo owns the
/// trackpad. Added after log v1: old logs simply have none, and still replay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ClickEvent {
    pub t: Nanos,
    pub down: bool,
}

/// Physical key position (ANSI layout), independent of the keyboard language
/// setting. Modifiers are keys like any other; held state is derived.
#[rustfmt::skip]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Key {
    Grave, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0, Minus, Equal,
    Q, W, E, R, T, Y, U, I, O, P, LeftBracket, RightBracket, Backslash,
    A, S, D, F, G, H, J, K, L, Semicolon, Quote,
    Z, X, C, V, B, N, M, Comma, Period, Slash,
    Space, Return, Tab, Backspace, Escape, CapsLock,
    Left, Right, Up, Down,
    LeftShift, RightShift, LeftControl, RightControl,
    LeftOption, RightOption, LeftCommand, RightCommand, Fn,
    F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12,
    F13, F14, F15, F16, F17, F18, F19, F20,
    /// Unmapped key: platform scancode, kept only so logs show it. Never match on the value.
    Other(u16),
}

#[rustfmt::skip]
const ROWS: [&[Key]; 4] = {
    use Key::*;
    [
        &[Grave, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0, Minus, Equal],
        &[Q, W, E, R, T, Y, U, I, O, P, LeftBracket, RightBracket, Backslash],
        &[A, S, D, F, G, H, J, K, L, Semicolon, Quote],
        &[Z, X, C, V, B, N, M, Comma, Period, Slash],
    ]
};

impl Key {
    /// Keys oqo must never bind or grab. Ed remaps Caps Lock to F13
    /// system-wide for text completion (e.g. F13 a l space → α); it must keep
    /// working while oqo runs.
    pub fn is_reserved(self) -> bool {
        matches!(self, Key::CapsLock | Key::F13)
    }

    /// `(row, col)` on the four character rows: row 0 is the number row
    /// (starting at `` ` ``), row 3 the bottom row (starting at Z). Columns
    /// count from the leftmost key of each row; physical stagger is not applied.
    pub fn grid_position(self) -> Option<(u8, u8)> {
        ROWS.iter().enumerate().find_map(|(r, row)| {
            let c = row.iter().position(|&k| k == self)?;
            Some((r as u8, c as u8))
        })
    }
}

/// Everything that can appear in an input log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InputEvent {
    Touch(TouchFrame),
    Key(KeyEvent),
    Click(ClickEvent),
}

impl InputEvent {
    pub fn t(&self) -> Nanos {
        match self {
            InputEvent::Touch(f) => f.t,
            InputEvent::Key(k) => k.t,
            InputEvent::Click(c) => c.t,
        }
    }
}

/// Input log format: JSON lines. First line is the header
/// `{"oqo_input_log":1}`, then one [`InputEvent`] per line in time order.
/// Plain text so agents and humans can read, grep and hand-edit logs.
pub const LOG_VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Header {
    oqo_input_log: u32,
}

pub struct LogWriter<W: Write> {
    w: W,
}

impl<W: Write> LogWriter<W> {
    pub fn new(mut w: W) -> io::Result<Self> {
        serde_json::to_writer(
            &mut w,
            &Header {
                oqo_input_log: LOG_VERSION,
            },
        )?;
        w.write_all(b"\n")?;
        Ok(Self { w })
    }

    pub fn write(&mut self, ev: &InputEvent) -> io::Result<()> {
        serde_json::to_writer(&mut self.w, ev)?;
        self.w.write_all(b"\n")
    }

    /// Flush buffered writes (a live session calls this periodically so a crash loses little).
    pub fn flush(&mut self) -> io::Result<()> {
        self.w.flush()
    }

    pub fn into_inner(self) -> W {
        self.w
    }
}

/// Reads a log written by [`LogWriter`]. Fails on a missing or unknown header.
pub fn read_log(r: impl BufRead) -> io::Result<impl Iterator<Item = io::Result<InputEvent>>> {
    let mut lines = r.lines();
    let first = lines
        .next()
        .ok_or_else(|| invalid("empty input log".into()))??;
    let header: Header =
        serde_json::from_str(&first).map_err(|e| invalid(format!("bad log header: {e}")))?;
    if header.oqo_input_log != LOG_VERSION {
        return Err(invalid(format!(
            "unsupported input log version {}",
            header.oqo_input_log
        )));
    }
    Ok(lines
        .filter(|l| l.as_ref().map_or(true, |l| !l.trim().is_empty()))
        .map(|l| serde_json::from_str(&l?).map_err(|e| invalid(e.to_string()))))
}

fn invalid(msg: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<InputEvent> {
        vec![
            InputEvent::Key(KeyEvent {
                t: Nanos(1_000),
                key: Key::A,
                down: true,
            }),
            InputEvent::Touch(TouchFrame {
                t: Nanos(2_000),
                touches: vec![Touch {
                    id: 3,
                    phase: TouchPhase::Began,
                    x: 0.25,
                    y: 0.75,
                    pressure: 0.5,
                    size: 1.0,
                    angle: 0.0,
                    major: 8.0,
                    minor: 7.0,
                }],
            }),
            InputEvent::Key(KeyEvent {
                t: Nanos(3_000),
                key: Key::Other(0x7f),
                down: false,
            }),
        ]
    }

    #[test]
    fn log_round_trips() {
        let mut w = LogWriter::new(Vec::new()).unwrap();
        for ev in sample() {
            w.write(&ev).unwrap();
        }
        let bytes = w.into_inner();
        let back: Vec<_> = read_log(&bytes[..])
            .unwrap()
            .collect::<io::Result<_>>()
            .unwrap();
        assert_eq!(back, sample());
    }

    #[test]
    fn log_is_readable_text() {
        let mut w = LogWriter::new(Vec::new()).unwrap();
        w.write(&sample()[0]).unwrap();
        let text = String::from_utf8(w.into_inner()).unwrap();
        assert_eq!(
            text,
            "{\"oqo_input_log\":1}\n{\"key\":{\"t\":1000,\"key\":\"A\",\"down\":true}}\n"
        );
    }

    #[test]
    fn click_is_a_line_of_its_own_and_log_stays_v1() {
        let ev = InputEvent::Click(ClickEvent {
            t: Nanos(7),
            down: true,
        });
        let mut w = LogWriter::new(Vec::new()).unwrap();
        w.write(&ev).unwrap();
        let text = String::from_utf8(w.into_inner()).unwrap();
        assert_eq!(
            text,
            "{\"oqo_input_log\":1}\n{\"click\":{\"t\":7,\"down\":true}}\n"
        );
        let back: Vec<_> = read_log(text.as_bytes())
            .unwrap()
            .collect::<io::Result<_>>()
            .unwrap();
        assert_eq!(back, vec![ev]);
        assert_eq!(back[0].t(), Nanos(7));
    }

    #[test]
    fn rejects_missing_or_unknown_header() {
        assert!(read_log(&b""[..]).is_err());
        assert!(read_log(&b"{\"key\":{}}\n"[..]).is_err());
        assert!(read_log(&b"{\"oqo_input_log\":99}\n"[..]).is_err());
    }

    #[test]
    fn grid_positions_follow_physical_rows() {
        assert_eq!(Key::Digit1.grid_position(), Some((0, 1)));
        assert_eq!(Key::Q.grid_position(), Some((1, 0)));
        assert_eq!(Key::A.grid_position(), Some((2, 0)));
        assert_eq!(Key::Slash.grid_position(), Some((3, 9)));
        assert_eq!(Key::Space.grid_position(), None);
    }

    #[test]
    fn caps_lock_remap_is_reserved() {
        assert!(Key::F13.is_reserved() && Key::CapsLock.is_reserved());
        assert!(!Key::A.is_reserved());
    }
}
