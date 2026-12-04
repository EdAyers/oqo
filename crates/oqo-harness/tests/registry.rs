//! Every registered module runs the full harness inside `just check`.
//! Nothing to add here when a module is added: it joins `oqo-modules`' registry.

use oqo_harness::{Options, run, scratch_dir};

#[global_allocator]
static A: oqo_harness::alloc::CountingAlloc = oqo_harness::alloc::CountingAlloc;

#[test]
fn every_registered_module_passes_the_harness() {
    let mut failed = Vec::new();
    for entry in oqo_modules::REGISTRY {
        let rep = run(
            entry,
            &Options {
                out_dir: Some(scratch_dir().join(entry.desc.id)),
            },
        );
        println!("{}", rep.render());
        if !rep.failures().is_empty() {
            failed.push(rep.render());
        }
    }
    assert!(
        failed.is_empty(),
        "module harness failures:\n{}",
        failed.join("\n")
    );
}
