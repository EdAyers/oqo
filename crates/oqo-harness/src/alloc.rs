//! Allocation counting for the real-time check. Same idea as `assert_no_alloc`
//! (allocating *or freeing* inside the guard is a violation) but it counts and
//! reports instead of aborting, so a broken module fails a test with a message
//! instead of killing the test binary. Install it in every binary/test that runs
//! the harness:
//!
//! ```ignore
//! #[global_allocator]
//! static A: oqo_harness::alloc::CountingAlloc = oqo_harness::alloc::CountingAlloc;
//! ```

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<usize> = const { Cell::new(0) };
    static BYTES: Cell<usize> = const { Cell::new(0) };
}

pub struct CountingAlloc;

fn note(size: usize) {
    let _ = ARMED.try_with(|a| {
        if a.get() {
            let _ = COUNT.try_with(|c| c.set(c.get() + 1));
            let _ = BYTES.try_with(|c| c.set(c.get() + size));
        }
    });
}

// SAFETY: forwards to `System`; the bookkeeping only touches const-initialised
// thread-locals without destructors, which never allocate.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        note(l.size());
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        note(l.size());
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        note(l.size());
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        note(n);
        unsafe { System.realloc(p, l, n) }
    }
}

/// Runs `f` and returns `(allocations + frees, bytes)` it caused on this thread.
pub fn count<R>(f: impl FnOnce() -> R) -> (R, usize, usize) {
    ARMED.with(|a| a.set(true));
    COUNT.with(|c| c.set(0));
    BYTES.with(|c| c.set(0));
    let r = f();
    ARMED.with(|a| a.set(false));
    (r, COUNT.with(Cell::get), BYTES.with(Cell::get))
}

/// True when [`CountingAlloc`] is this process's global allocator.
pub fn installed() -> bool {
    let (_, n, _) = count(|| std::hint::black_box(Box::new(7u64)));
    n > 0
}
