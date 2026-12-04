//! Keyboard capture via a `CGEventTap`. Key down/up and modifier changes are
//! converted to `oqo_io::KeyEvent`; auto-repeat is dropped here.
//!
//! Listen-only by default (keys still reach the focused app). With `grab`
//! the tap is active: keys, mouse, scroll and gesture events are swallowed
//! until the deadline passes, so cmd-combos and the cursor don't leak to the
//! system. The tap thread runs its own CFRunLoop.

use super::clock;
use oqo_io::{InputEvent, Key, KeyEvent, Nanos};
use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};

type EventRef = *mut c_void;
type TapCb = extern "C" fn(*mut c_void, u32, EventRef, *mut c_void) -> EventRef;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {}
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        mask: u64,
        cb: TapCb,
        user: *mut c_void,
    ) -> *mut c_void;
    fn CGEventTapEnable(tap: *mut c_void, enable: bool);
    fn CGEventGetIntegerValueField(e: EventRef, field: u32) -> i64;
    fn CGEventGetFlags(e: EventRef) -> u64;
    fn CGEventGetTimestamp(e: EventRef) -> u64;
    fn CGPreflightListenEventAccess() -> bool;
    fn CGRequestListenEventAccess() -> bool;
    fn AXIsProcessTrusted() -> bool;
    fn CFMachPortCreateRunLoopSource(
        a: *const c_void,
        port: *mut c_void,
        order: isize,
    ) -> *mut c_void;
    fn CFRunLoopGetCurrent() -> *mut c_void;
    fn CFRunLoopAddSource(rl: *mut c_void, src: *mut c_void, mode: *const c_void);
    fn CFRunLoopRun();
    static kCFRunLoopCommonModes: *const c_void;
}

const KEY_DOWN: u32 = 10;
const KEY_UP: u32 = 11;
const FLAGS_CHANGED: u32 = 12;
const TAP_DISABLED_TIMEOUT: u32 = 0xFFFF_FFFE;
const TAP_DISABLED_USER: u32 = 0xFFFF_FFFF;
const FIELD_AUTOREPEAT: u32 = 8;
const FIELD_KEYCODE: u32 = 9;
/// Mouse down/up/move/drag, scroll, other buttons, and gesture event types.
const POINTER_TYPES: [u32; 18] = [
    1, 2, 3, 4, 5, 6, 7, 22, 25, 26, 27, 18, 19, 20, 29, 30, 31, 32,
];

#[derive(Debug, Clone, Copy)]
pub struct Permissions {
    /// Input Monitoring (needed for the tap).
    pub input_monitoring: bool,
    /// Accessibility (needed for an active/grabbing tap).
    pub accessibility: bool,
}

pub fn permissions() -> Permissions {
    // SAFETY: no preconditions.
    unsafe {
        Permissions {
            input_monitoring: CGPreflightListenEventAccess(),
            accessibility: AXIsProcessTrusted(),
        }
    }
}

/// Asks macOS to show the Input Monitoring prompt (no-op if already decided).
pub fn request_input_monitoring() -> bool {
    // SAFETY: no preconditions.
    unsafe { CGRequestListenEventAccess() }
}

/// macOS virtual keycode (kVK_*) → physical key.
#[rustfmt::skip]
pub fn key_from_keycode(code: u16) -> Key {
    use Key::*;
    match code {
        50 => Grave, 18 => Digit1, 19 => Digit2, 20 => Digit3, 21 => Digit4, 23 => Digit5,
        22 => Digit6, 26 => Digit7, 28 => Digit8, 25 => Digit9, 29 => Digit0, 27 => Minus, 24 => Equal,
        12 => Q, 13 => W, 14 => E, 15 => R, 17 => T, 16 => Y, 32 => U, 34 => I, 31 => O, 35 => P,
        33 => LeftBracket, 30 => RightBracket, 42 => Backslash,
        0 => A, 1 => S, 2 => D, 3 => F, 5 => G, 4 => H, 38 => J, 40 => K, 37 => L, 41 => Semicolon, 39 => Quote,
        6 => Z, 7 => X, 8 => C, 9 => V, 11 => B, 45 => N, 46 => M, 43 => Comma, 47 => Period, 44 => Slash,
        49 => Space, 36 => Return, 48 => Tab, 51 => Backspace, 53 => Escape, 57 => CapsLock,
        123 => Left, 124 => Right, 126 => Up, 125 => Down,
        56 => LeftShift, 60 => RightShift, 59 => LeftControl, 62 => RightControl,
        58 => LeftOption, 61 => RightOption, 55 => LeftCommand, 54 => RightCommand, 63 => Fn,
        122 => F1, 120 => F2, 99 => F3, 118 => F4, 96 => F5, 97 => F6,
        98 => F7, 100 => F8, 101 => F9, 109 => F10, 103 => F11, 111 => F12,
        105 => F13, 107 => F14, 113 => F15, 106 => F16, 64 => F17, 79 => F18, 80 => F19, 90 => F20,
        other => Other(other),
    }
}

/// Device-dependent flag bit that says whether this specific modifier key is down.
fn modifier_mask(code: u16) -> Option<u64> {
    Some(match code {
        59 => 0x1,       // left control
        56 => 0x2,       // left shift
        60 => 0x4,       // right shift
        55 => 0x8,       // left command
        54 => 0x10,      // right command
        58 => 0x20,      // left option
        61 => 0x40,      // right option
        62 => 0x2000,    // right control
        57 => 0x1_0000,  // caps lock: the *latched state*, not the finger
        63 => 0x80_0000, // fn
        _ => return None,
    })
}

/// Pure decode of one tap event's fields. `None` = not a key event we log.
fn decode(ty: u32, code: u16, flags: u64, autorepeat: bool, t: Nanos) -> Option<KeyEvent> {
    let (down, key) = match ty {
        KEY_DOWN if autorepeat => return None,
        KEY_DOWN => (true, key_from_keycode(code)),
        KEY_UP => (false, key_from_keycode(code)),
        FLAGS_CHANGED => (flags & modifier_mask(code)? != 0, key_from_keycode(code)),
        _ => return None,
    };
    Some(KeyEvent { t, key, down })
}

static TX: OnceLock<Sender<InputEvent>> = OnceLock::new();
static TAP: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static GRAB: AtomicBool = AtomicBool::new(false);
/// Host-clock ns after which a grabbing tap passes everything through.
static GRAB_DEADLINE: AtomicU64 = AtomicU64::new(0);

extern "C" fn on_event(
    _proxy: *mut c_void,
    ty: u32,
    event: EventRef,
    _user: *mut c_void,
) -> EventRef {
    if ty == TAP_DISABLED_TIMEOUT || ty == TAP_DISABLED_USER {
        let tap = TAP.load(Ordering::Relaxed);
        if !tap.is_null() {
            // SAFETY: tap is the live port created in `start`.
            unsafe { CGEventTapEnable(tap, true) };
        }
        return event;
    }
    let grabbing =
        GRAB.load(Ordering::Relaxed) && clock::now().0 < GRAB_DEADLINE.load(Ordering::Relaxed);
    if POINTER_TYPES.contains(&ty) {
        return if grabbing {
            std::ptr::null_mut()
        } else {
            event
        };
    }
    // SAFETY: event is valid for the duration of the callback.
    let (code, flags, rep, ts) = unsafe {
        (
            CGEventGetIntegerValueField(event, FIELD_KEYCODE) as u16,
            CGEventGetFlags(event),
            CGEventGetIntegerValueField(event, FIELD_AUTOREPEAT) != 0,
            CGEventGetTimestamp(event),
        )
    };
    let t = clock::on_host_clock(clock::ticks_to_ns(ts));
    if let (Some(ev), Some(tx)) = (decode(ty, code, flags, rep, t), TX.get()) {
        let _ = tx.send(InputEvent::Key(ev));
    }
    // Reserved keys (Ed's Caps Lock → F13 remap) always reach the system.
    if grabbing && !key_from_keycode(code).is_reserved() {
        std::ptr::null_mut()
    } else {
        event
    }
}

/// Starts the tap thread. `grab_for_ns = Some(d)`: swallow input for `d` ns
/// (needs Accessibility). Fails (e.g. missing permission) before returning.
pub fn start(tx: Sender<InputEvent>, grab_for_ns: Option<u64>) -> Result<(), String> {
    let _ = TX.set(tx);
    let grab = grab_for_ns.is_some();
    GRAB.store(grab, Ordering::Relaxed);
    GRAB_DEADLINE.store(clock::now().0 + grab_for_ns.unwrap_or(0), Ordering::Relaxed);
    let mut mask = (1u64 << KEY_DOWN) | (1 << KEY_UP) | (1 << FLAGS_CHANGED);
    if grab {
        mask |= POINTER_TYPES.iter().fold(0, |m, t| m | (1u64 << t));
    }
    let (ready_tx, ready_rx) = mpsc::channel();
    std::thread::spawn(move || {
        // SAFETY: session tap, head insertion; options 0 = active, 1 = listen-only.
        let tap = unsafe {
            CGEventTapCreate(
                1,
                0,
                if grab { 0 } else { 1 },
                mask,
                on_event,
                std::ptr::null_mut(),
            )
        };
        if tap.is_null() {
            let _ = ready_tx.send(Err(if grab {
                "cannot create active event tap (needs Input Monitoring + Accessibility for this terminal)".to_string()
            } else {
                "cannot create event tap (needs Input Monitoring for this terminal)".to_string()
            }));
            return;
        }
        TAP.store(tap, Ordering::Relaxed);
        // SAFETY: tap is a valid mach port; run loop belongs to this thread.
        unsafe {
            let src = CFMachPortCreateRunLoopSource(std::ptr::null(), tap, 0);
            CFRunLoopAddSource(CFRunLoopGetCurrent(), src, kCFRunLoopCommonModes);
            CGEventTapEnable(tap, true);
        }
        let _ = ready_tx.send(Ok(()));
        // SAFETY: runs until the process exits.
        unsafe { CFRunLoopRun() };
    });
    ready_rx.recv().map_err(|e| e.to_string())??;
    // macOS only refuses taps that include key down/up when permission is
    // missing; a tap that also listens to flagsChanged is created anyway and
    // then silently receives nothing. So the tap succeeding proves nothing.
    if !permissions().input_monitoring {
        return Err("event tap created but Input Monitoring is NOT granted, so key events will not arrive (System Settings > Privacy & Security > Input Monitoring: add your terminal, then restart it)".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    unsafe extern "C" {
        fn CGEventCreateKeyboardEvent(src: *const c_void, code: u16, down: bool) -> EventRef;
        fn CGEventSetTimestamp(e: EventRef, t: u64);
        fn CFRelease(o: *const c_void);
    }

    #[test]
    fn keycode_map_is_injective_and_complete() {
        let named: Vec<u16> = (0..128)
            .filter(|&c| !matches!(key_from_keycode(c), Key::Other(_)))
            .collect();
        let keys: HashSet<Key> = named.iter().map(|&c| key_from_keycode(c)).collect();
        assert_eq!(keys.len(), named.len(), "two keycodes map to one Key");
        assert_eq!(named.len(), 86, "every non-Other Key has a keycode");
        assert_eq!(key_from_keycode(0), Key::A);
        assert_eq!(key_from_keycode(105), Key::F13); // Ed's Caps Lock remap
        assert!(key_from_keycode(105).is_reserved());
    }

    #[test]
    fn modifiers_use_per_key_bits() {
        let t = Nanos(1);
        // Left shift pressed, then right shift pressed while left held, then left released.
        assert!(decode(FLAGS_CHANGED, 56, 0x2, false, t).unwrap().down);
        assert!(decode(FLAGS_CHANGED, 60, 0x6, false, t).unwrap().down);
        let up = decode(FLAGS_CHANGED, 56, 0x4, false, t).unwrap();
        assert_eq!((up.key, up.down), (Key::LeftShift, false));
        assert!(decode(FLAGS_CHANGED, 0, 0x2, false, t).is_none());
        assert!(
            decode(KEY_DOWN, 0, 0, true, t).is_none(),
            "auto-repeat dropped"
        );
    }

    #[test]
    fn decodes_a_real_cgevent_without_posting_it() {
        // SAFETY: creates (never posts) events, releases them.
        unsafe {
            let e = CGEventCreateKeyboardEvent(std::ptr::null(), 38, true);
            assert!(!e.is_null());
            CGEventSetTimestamp(e, 123);
            assert_eq!(CGEventGetIntegerValueField(e, FIELD_KEYCODE), 38);
            assert_eq!(CGEventGetTimestamp(e), 123);
            let ev = decode(KEY_DOWN, 38, CGEventGetFlags(e), false, Nanos(5)).unwrap();
            assert_eq!((ev.key, ev.down), (Key::J, true));
            CFRelease(e);
        }
    }
}
