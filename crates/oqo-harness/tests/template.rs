//! The scaffold template (`crates/oqo-mod-template`, copied by `just new-module`)
//! is itself a module and must always pass the harness, so a fresh module starts green.

use oqo_harness::{Options, run};

#[global_allocator]
static A: oqo_harness::alloc::CountingAlloc = oqo_harness::alloc::CountingAlloc;

#[test]
fn the_template_passes_the_harness() {
    let rep = run(&oqo_mod_template::ENTRY, &Options { out_dir: None });
    println!("{}", rep.render());
    assert!(rep.failures().is_empty(), "{}", rep.render());
    assert!(
        rep.checks
            .iter()
            .all(|c| c.status != oqo_harness::Status::Warn),
        "{}",
        rep.render()
    );
}

/// `scripts/new-module.sh` renames the template by exact tokens; if someone edits the
/// template and loses one, scaffolding would silently produce a module called "template".
#[test]
fn the_scaffold_script_tokens_are_still_in_the_template() {
    let root = oqo_harness::scratch_dir();
    let root = root.parent().unwrap().parent().unwrap();
    let read =
        |f: &str| std::fs::read_to_string(root.join("crates/oqo-mod-template").join(f)).unwrap();
    assert!(read("Cargo.toml").contains("oqo-mod-template"));
    assert!(read("src/desc.rs").contains("id: \"template\""));
    assert!(read("src/desc.rs").contains("name: \"TEMPLATE\""));
    assert!(
        read("src/lib.rs").contains("TemplateVoice") && read("src/lib.rs").contains("TemplateView")
    );
    let script = std::fs::read_to_string(root.join("scripts/new-module.sh")).unwrap();
    assert!(script.contains("new-module:deps") && script.contains("new-module:entries"));
    let reg = std::fs::read_to_string(root.join("crates/oqo-modules/src/lib.rs")).unwrap();
    assert!(reg.contains("// new-module:entries"));
}
