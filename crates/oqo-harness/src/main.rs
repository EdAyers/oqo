//! `just module <id>`: run the harness for one registered module and print the
//! report (numbers, PNG paths, WAV path). Exit code 1 on failures.
//! `oqo-harness --all` runs every registered module.

use oqo_harness::{Options, run, scratch_dir};

#[global_allocator]
static A: oqo_harness::alloc::CountingAlloc = oqo_harness::alloc::CountingAlloc;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ids: Vec<&str> = if args.iter().any(|a| a == "--all") {
        oqo_modules::ids()
    } else if args.is_empty() {
        eprintln!(
            "usage: oqo-harness <module id> | --all   (registered: {})",
            oqo_modules::ids().join(", ")
        );
        std::process::exit(2);
    } else {
        args.iter().map(String::as_str).collect()
    };
    let mut failed = false;
    for id in ids {
        let Some(entry) = oqo_modules::find(id) else {
            eprintln!(
                "no registered module {id:?} (registered: {}). Did `just new-module` run, \
                 or is it missing from crates/oqo-modules?",
                oqo_modules::ids().join(", ")
            );
            std::process::exit(2);
        };
        let rep = run(
            entry,
            &Options {
                out_dir: Some(scratch_dir().join(id)),
            },
        );
        print!("{}", rep.render());
        failed |= !rep.failures().is_empty();
    }
    if failed {
        std::process::exit(1);
    }
}
