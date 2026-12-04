//! Thread scheduling hints (platform call, so it lives at the edge).

unsafe extern "C" {
    fn pthread_set_qos_class_self_np(qos_class: u32, relative_priority: i32) -> i32;
}

/// Ask the scheduler to treat this thread as latency-critical (UI-interactive
/// QoS): it keeps the thread on a performance core with short wake-up latency.
pub fn set_interactive_qos() {
    // SAFETY: plain libc call with two integers; QOS_CLASS_USER_INTERACTIVE = 0x21.
    unsafe { pthread_set_qos_class_self_np(0x21, 0) };
}
