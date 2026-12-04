//! Decouple the trackpad from the system cursor while the app is focused.
//! `CGAssociateMouseAndMouseCursorPosition(false)` needs no permission. It
//! must be undone when we lose focus or exit, so a guard re-associates on drop.

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGAssociateMouseAndMouseCursorPosition(connected: u32) -> i32;
}

/// Returns the CoreGraphics error code (0 = ok).
pub fn set_decoupled(decoupled: bool) -> i32 {
    // SAFETY: plain function with a boolean argument, no pointers.
    unsafe { CGAssociateMouseAndMouseCursorPosition(u32::from(!decoupled)) }
}

/// Re-couples the cursor on drop (including unwinding).
pub struct CursorGuard;

impl Drop for CursorGuard {
    fn drop(&mut self) {
        set_decoupled(false);
    }
}
