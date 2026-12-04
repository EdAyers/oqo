//! The voice-mode checks must bite: a hard-cut steal clicks, the host's fade does not.

use oqo_harness::checks::{self, CLICK_RATIO};
use oqo_harness::{Options, Status, run};
use oqo_module::ModuleEntry;

#[global_allocator]
static A: oqo_harness::alloc::CountingAlloc = oqo_harness::alloc::CountingAlloc;

fn entry(id: &str) -> &'static ModuleEntry {
    oqo_modules::REGISTRY
        .iter()
        .find(|e| e.desc.id == id)
        .unwrap_or_else(|| panic!("no module {id}"))
}

#[test]
fn the_click_detector_bites_on_a_hard_cut_steal_and_passes_the_fade() {
    for id in ["saw", "fm"] {
        let (fade, fade_jump) = checks::steal_click(entry(id), None).unwrap();
        let (cut, cut_jump) = checks::steal_click(entry(id), Some(0.0)).unwrap();
        println!(
            "{id}: with the 3 ms fade {fade:.2}x ({fade_jump:.4}), hard cut {cut:.2}x ({cut_jump:.4}); limit {CLICK_RATIO}x"
        );
        assert!(fade < CLICK_RATIO, "{id}: the fade clicks");
        // a saw at its default brightness has wrap edges as steep as a restart, which
        // hides one; a sine-based module shows it plainly
        if id == "fm" {
            assert!(
                cut > CLICK_RATIO * 2.0,
                "{id}: a hard cut should be clearly over the limit"
            );
        }
    }
}

#[test]
fn every_module_is_checked_in_every_voice_mode() {
    for e in oqo_modules::REGISTRY
        .iter()
        .filter(|e| matches!(e.desc.kind, oqo_module::Kind::Voiced { .. }))
    {
        let rep = run(e, &Options { out_dir: None });
        let c = rep.check("modes").expect("modes check exists");
        assert_eq!(c.status, Status::Pass, "{}: {c:?}", e.desc.id);
    }
}
