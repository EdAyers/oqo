//! Trackpad haptic tick via `NSHapticFeedbackManager` (no permission needed;
//! only fires while a finger is on the trackpad and the system setting allows
//! it). Called from the main thread. Raw ObjC runtime calls, no crate.

use std::ffi::{c_char, c_void};

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *mut c_void;
    fn objc_msgSend();
}
#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}

/// `NSHapticFeedbackPatternLevelChange`: the "detent" feel.
const LEVEL_CHANGE: isize = 2;
/// `NSHapticFeedbackPerformanceTimeNow`.
const NOW: usize = 1;

/// Returns false if the haptic manager is unavailable.
pub fn tick() -> bool {
    // SAFETY: standard objc_msgSend calls with the documented selector
    // signatures: `+defaultPerformer` -> id; `-performFeedbackPattern:performanceTime:`
    // takes (NSInteger, NSUInteger). Null results are checked.
    unsafe {
        let cls = objc_getClass(c"NSHapticFeedbackManager".as_ptr());
        if cls.is_null() {
            return false;
        }
        let get: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
            std::mem::transmute(objc_msgSend as *const ());
        let performer = get(cls, sel_registerName(c"defaultPerformer".as_ptr()));
        if performer.is_null() {
            return false;
        }
        let perform: unsafe extern "C" fn(*mut c_void, *mut c_void, isize, usize) =
            std::mem::transmute(objc_msgSend as *const ());
        perform(
            performer,
            sel_registerName(c"performFeedbackPattern:performanceTime:".as_ptr()),
            LEVEL_CHANGE,
            NOW,
        );
        true
    }
}
