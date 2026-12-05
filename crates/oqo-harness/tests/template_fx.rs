//! The effect template (`crates/oqo-mod-template-fx`, copied by
//! `just new-module <name> --kind effect`) is itself a module and must always pass the
//! harness, so a fresh effect starts green.

use oqo_harness::{Options, Status, run};

#[global_allocator]
static A: oqo_harness::alloc::CountingAlloc = oqo_harness::alloc::CountingAlloc;

#[test]
fn the_effect_template_passes_the_harness() {
    let rep = run(&oqo_mod_template_fx::ENTRY, &Options { out_dir: None });
    println!("{}", rep.render());
    assert!(rep.failures().is_empty(), "{}", rep.render());
    assert!(
        rep.checks.iter().all(|c| c.status != Status::Warn),
        "{}",
        rep.render()
    );
}

/// `new-module.sh --kind effect` renames the template by exact tokens; if someone edits the
/// template and loses one, scaffolding would silently produce a module called "tplfx".
#[test]
fn the_effect_scaffold_tokens_are_still_in_the_template() {
    let root = oqo_harness::scratch_dir();
    let root = root.parent().unwrap().parent().unwrap();
    let read =
        |f: &str| std::fs::read_to_string(root.join("crates/oqo-mod-template-fx").join(f)).unwrap();
    assert!(read("Cargo.toml").contains("oqo-mod-template-fx"));
    assert!(read("src/desc.rs").contains("id: \"tplfx\""));
    assert!(read("src/desc.rs").contains("name: \"TPLFX\""));
    assert!(read("src/lib.rs").contains("TplFx") && read("src/lib.rs").contains("TplFxView"));
    assert!(read("src/fx.rs").contains("TplFx") && read("src/fx.rs").contains("TplFxView"));
    assert!(read("src/lib.rs").contains("//! The effect template:"));
    let script = std::fs::read_to_string(root.join("scripts/new-module.sh")).unwrap();
    assert!(script.contains("--kind effect") && script.contains("template-fx"));
}
