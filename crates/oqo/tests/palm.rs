//! Palm rejection on real contacts: `fixtures/palm.jsonl` is four contacts cut from Ed's
//! logs (a left-heel palm and a right-edge palm, each with a note key pressed during it, then a
//! real drag on strip 1 and one on strip 4). Numbers over all of Ed's logs: docs/palm-rejection.md.

use oqo::palm::{Palm, PalmMode};
use oqo::session::Session;
use oqo_io::InputEvent;
use oqo_module::Command;
use std::path::Path;

#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/palm.jsonl");

/// SetParam commands each contact id (1..=4) caused.
fn writes(mode: PalmMode) -> [u32; 4] {
    let events = oqo::load_log(Path::new(FIXTURE)).unwrap();
    let mut s = Session::new(oqo::DEFAULT_MODULE.desc);
    s.palm = Palm::new(mode);
    let mut n = [0; 4];
    let mut out = Vec::new();
    for ev in &events {
        out.clear();
        s.feed(ev, &mut out);
        if let InputEvent::Touch(f) = ev {
            let id = f.touches[0].id as usize;
            n[id - 1] += out
                .iter()
                .filter(|c| matches!(c, Command::SetParam { .. }))
                .count() as u32;
        }
    }
    n
}

#[test]
fn the_default_drops_the_palms_and_keeps_the_drags() {
    assert_eq!(PalmMode::default(), PalmMode::Auto);
    let n = writes(PalmMode::Auto);
    assert_eq!((n[0], n[1]), (0, 0), "palms write nothing: {n:?}");
    assert!(n[2] > 20 && n[3] > 10, "real drags still work: {n:?}");
}

#[test]
fn without_the_filter_the_palms_move_params() {
    let n = writes(PalmMode::Off);
    assert!(n[0] > 0 && n[1] > 0, "{n:?}");
}

#[test]
fn every_filtering_mode_keeps_the_drags() {
    for m in [PalmMode::Size, PalmMode::Edge, PalmMode::Auto] {
        let n = writes(m);
        assert_eq!((n[0], n[1]), (0, 0), "{m:?} {n:?}");
        assert!(n[2] > 20 && n[3] > 10, "{m:?} {n:?}");
    }
}

#[test]
fn travel_mode_still_lets_a_long_drag_through() {
    let n = writes(PalmMode::Travel);
    assert!(n[2] > 20 && n[3] > 10, "{n:?}");
}
