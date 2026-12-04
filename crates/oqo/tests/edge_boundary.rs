//! Raw platform types never leave `oqo-edge` (record/replay boundary): the
//! engine, the contract, the modules, the graphics scene and the app logic must
//! not even name them, so everything they see can be recorded and replayed.

use std::path::Path;

const FORBIDDEN: &[&str] = &[
    "winit",
    "cpal",
    "mach_",
    "MultitouchSupport",
    "CoreGraphics",
    "CoreAudio",
    "objc_",
    "dlopen",
    "extern \"C\"",
    "pthread_",
];

fn scan(dir: &Path, hits: &mut Vec<String>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            scan(&p, hits);
        } else if p.extension().is_some_and(|x| x == "rs") {
            let text = std::fs::read_to_string(&p).unwrap();
            for (i, line) in text.lines().enumerate() {
                let code = line.split("//").next().unwrap_or("");
                for f in FORBIDDEN {
                    if code.contains(f) {
                        hits.push(format!("{}:{}: {f}", p.display(), i + 1));
                    }
                }
            }
        }
    }
}

#[test]
fn only_the_edge_crate_touches_platform_apis() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut hits = Vec::new();
    for c in [
        "oqo",
        "oqo-engine",
        "oqo-module",
        "oqo-mod-saw",
        "oqo-gfx",
        "oqo-io",
    ] {
        scan(&crates.join(c).join("src"), &mut hits);
    }
    assert!(
        hits.is_empty(),
        "platform types outside oqo-edge:\n{}",
        hits.join("\n")
    );
    // and none of those crates may depend on the platform crates either
    for c in [
        "oqo",
        "oqo-engine",
        "oqo-module",
        "oqo-mod-saw",
        "oqo-gfx",
        "oqo-io",
    ] {
        let toml = std::fs::read_to_string(crates.join(c).join("Cargo.toml")).unwrap();
        for dep in ["winit", "cpal", "mach2", "libc"] {
            assert!(
                !toml.lines().any(|l| l.trim_start().starts_with(dep)),
                "{c} depends on {dep}"
            );
        }
    }
}
