//! The module registry: a plain list of every module the app can run. No
//! plugin loading (hosting is Phase 4). `just new-module <name>` appends to
//! this file and to `Cargo.toml` at the `new-module:` marker comments, so keep
//! the markers. The harness (`oqo-harness`) tests every entry listed here.

use oqo_module::ModuleEntry;

pub static REGISTRY: &[&ModuleEntry] = &[
    &oqo_mod_saw::ENTRY,
    &oqo_mod_fm::ENTRY,
    &oqo_mod_chord::ENTRY,
    &oqo_mod_arp::ENTRY,
    &oqo_mod_lfo::ENTRY,
    &oqo_mod_drive::ENTRY,
    &oqo_mod_delay::ENTRY,
    &oqo_mod_glue::ENTRY,
    &oqo_mod_plaits::ENTRY,
    &oqo_mod_reverb::ENTRY,
    // new-module:entries
];

/// Looks a module up by its descriptor id (`ModuleDesc::id`).
pub fn find(id: &str) -> Option<&'static ModuleEntry> {
    REGISTRY.iter().copied().find(|e| e.desc.id == id)
}

/// Descriptor ids of every registered module, in registry order.
pub fn ids() -> Vec<&'static str> {
    REGISTRY.iter().map(|e| e.desc.id).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn ids_are_unique_and_findable() {
        let ids = super::ids();
        for (i, id) in ids.iter().enumerate() {
            assert!(!ids[..i].contains(id), "duplicate module id {id}");
            assert_eq!(super::find(id).unwrap().desc.id, *id);
        }
        assert!(super::find("no-such-module").is_none());
    }

    /// The picker shows `about` on every module's card: a registered module must say what it is.
    #[test]
    fn every_module_has_a_one_line_about() {
        for e in super::REGISTRY {
            let a = e.desc.about;
            assert!(!a.is_empty(), "{}: about is empty", e.desc.id);
            assert!(
                !a.starts_with("TODO"),
                "{}: fill in `about` in desc.rs (one line for the picker)",
                e.desc.id
            );
            e.desc.validate().unwrap();
        }
    }
}
