//! `--kiosk`: keep the system's own gestures and shortcuts out of oqo's way *while oqo is the
//! focused app*. Off by default; nothing here changes a system setting, needs sudo, or outlives
//! the process (presentation options and event taps both die with it).
//!
//! Two layers, each independent:
//! 1. **Presentation options** (`NSApplication.presentationOptions`): hide the Dock and the menu
//!    bar, disable process switching (cmd-tab, cmd-shift-tab) and cmd-H. macOS applies them only
//!    while we are the active app and drops them when we quit or crash. We never disable
//!    force-quit or session termination, so there is always a way out.
//! 2. **An active event tap** (needs Accessibility; skipped with a message otherwise) that
//!    swallows cmd-tab and the trackpad *gesture event types* (magnify, rotate, swipe, begin/end
//!    gesture) only while we are focused. It cannot see the multi-finger Dock gestures (Mission
//!    Control, App Exposé, Spaces swipes, Notification Center, Launchpad pinch): the Dock reads
//!    those from the multitouch stream itself. Whether layer 1 stops them is exactly what Ed
//!    has to try with his hands (`plans/polish.md`).
//!
//! Recovery: `set_focused(false)` and `release()` clear both layers; `Window::run` calls
//! `release()` on every exit path (also panic and the system menu's Quit).

use objc2_app_kit::{NSApplication, NSApplicationPresentationOptions as Opt};
use objc2_foundation::MainThreadMarker;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::mpsc;

type EventRef = *mut c_void;
type TapCb = extern "C" fn(*mut c_void, u32, EventRef, *mut c_void) -> EventRef;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
}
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
const TAP_DISABLED_TIMEOUT: u32 = 0xFFFF_FFFE;
const TAP_DISABLED_USER: u32 = 0xFFFF_FFFF;
const FIELD_KEYCODE: u32 = 9;
const KEYCODE_TAB: i64 = 48;
const FLAG_COMMAND: u64 = 0x10_0000;
/// Rotate, begin/end gesture, gesture, magnify, swipe, smart magnify.
const GESTURE_TYPES: [u32; 7] = [18, 19, 20, 29, 30, 31, 32];

/// Are we swallowing right now (kiosk on and the window focused)?
static ARMED: AtomicBool = AtomicBool::new(false);
static TAP: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

/// Should the tap swallow this event? Pure, so it is tested.
pub fn swallows(armed: bool, ty: u32, keycode: i64, flags: u64) -> bool {
    armed
        && (GESTURE_TYPES.contains(&ty)
            || (ty == KEY_DOWN && keycode == KEYCODE_TAB && flags & FLAG_COMMAND != 0))
}

extern "C" fn on_event(_p: *mut c_void, ty: u32, event: EventRef, _u: *mut c_void) -> EventRef {
    if ty == TAP_DISABLED_TIMEOUT || ty == TAP_DISABLED_USER {
        let tap = TAP.load(Ordering::Relaxed);
        if !tap.is_null() {
            // SAFETY: the live port created in `start_tap`.
            unsafe { CGEventTapEnable(tap, true) };
        }
        return event;
    }
    let (code, flags) = if ty == KEY_DOWN {
        // SAFETY: event is valid for the duration of the callback.
        unsafe {
            (
                CGEventGetIntegerValueField(event, FIELD_KEYCODE),
                CGEventGetFlags(event),
            )
        }
    } else {
        (0, 0)
    };
    if swallows(ARMED.load(Ordering::Relaxed), ty, code, flags) {
        std::ptr::null_mut()
    } else {
        event
    }
}

/// The tap: active, session level, head insertion. Err = why it is not there.
fn start_tap() -> Result<(), String> {
    // SAFETY: no preconditions.
    if !unsafe { AXIsProcessTrusted() } {
        return Err("no Accessibility permission for this terminal, so the event tap (cmd-tab and gesture events) is off; the presentation options still apply".into());
    }
    let mask = GESTURE_TYPES
        .iter()
        .fold(1u64 << KEY_DOWN, |m, t| m | (1 << t));
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        // SAFETY: options 0 = active (can swallow).
        let tap = unsafe { CGEventTapCreate(1, 0, 0, mask, on_event, std::ptr::null_mut()) };
        if tap.is_null() {
            let _ = tx.send(Err("could not create the event tap".to_string()));
            return;
        }
        TAP.store(tap, Ordering::Relaxed);
        // SAFETY: tap is a valid mach port; the run loop belongs to this thread.
        unsafe {
            let src = CFMachPortCreateRunLoopSource(std::ptr::null(), tap, 0);
            CFRunLoopAddSource(CFRunLoopGetCurrent(), src, kCFRunLoopCommonModes);
            CGEventTapEnable(tap, true);
        }
        let _ = tx.send(Ok(()));
        // SAFETY: runs until the process exits.
        unsafe { CFRunLoopRun() };
    });
    rx.recv().map_err(|e| e.to_string())?
}

/// The presentation options kiosk mode asks for (no force-quit or session-termination
/// blocking: the way out always stays).
fn options() -> Opt {
    Opt::NSApplicationPresentationHideDock
        | Opt::NSApplicationPresentationHideMenuBar
        | Opt::NSApplicationPresentationDisableProcessSwitching
        | Opt::NSApplicationPresentationDisableHideApplication
}

/// Kiosk state owned by the window (main thread).
pub struct Kiosk {
    on: bool,
}

impl Kiosk {
    /// Starts the event tap (once) and prints what is and is not active.
    pub fn start() -> Kiosk {
        match start_tap() {
            Ok(()) => eprintln!(
                "kiosk: event tap on (cmd-tab and gesture events swallowed while focused)"
            ),
            Err(e) => eprintln!("kiosk: {e}"),
        }
        eprintln!(
            "kiosk: dock + menu bar hidden, process switching off while focused; quit with cmd-q, or `oqo unlock` if the cursor is stuck"
        );
        Kiosk { on: false }
    }

    /// Called when focus changes: kiosk applies only while we are the focused app.
    pub fn set_focused(&mut self, focused: bool) {
        if focused == self.on {
            return;
        }
        self.on = focused;
        ARMED.store(focused, Ordering::Relaxed);
        if let Some(mtm) = MainThreadMarker::new() {
            let app = NSApplication::sharedApplication(mtm);
            app.setPresentationOptions(if focused { options() } else { Opt::empty() });
        }
    }

    /// Clears everything now (every exit path). Safe to call twice.
    pub fn release(&mut self) {
        release();
        self.on = false;
    }
}

/// Disarm the tap and restore the default presentation. Callable from the panic hook.
pub fn release() {
    ARMED.store(false, Ordering::Relaxed);
    if let Some(mtm) = MainThreadMarker::new() {
        NSApplication::sharedApplication(mtm).setPresentationOptions(Opt::empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swallows_only_while_armed_and_only_gestures_and_cmd_tab() {
        for ty in GESTURE_TYPES {
            assert!(swallows(true, ty, 0, 0));
            assert!(!swallows(false, ty, 0, 0), "never while unfocused");
        }
        assert!(swallows(true, KEY_DOWN, KEYCODE_TAB, FLAG_COMMAND));
        assert!(!swallows(false, KEY_DOWN, KEYCODE_TAB, FLAG_COMMAND));
        assert!(
            !swallows(true, KEY_DOWN, KEYCODE_TAB, 0),
            "plain tab is ours"
        );
        assert!(
            !swallows(true, KEY_DOWN, 12, FLAG_COMMAND),
            "cmd-q must work"
        );
        assert!(!swallows(true, 10, 53, 0), "esc must work");
        assert!(!swallows(true, 1, 0, 0), "mouse clicks pass");
    }

    #[test]
    fn kiosk_never_blocks_force_quit() {
        let o = options();
        assert!(!o.contains(Opt::NSApplicationPresentationDisableForceQuit));
        assert!(!o.contains(Opt::NSApplicationPresentationDisableSessionTermination));
    }
}
