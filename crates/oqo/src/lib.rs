//! oqo, the app: surface layer (`session`: keys/touches → commands), screen
//! (`ui`), the live plumbing (`live`) and the headless path (`replay`,
//! `frames`) that runs the very same session and engine without hardware.

pub mod demo;
pub mod frames;
pub mod host_stage;
pub mod live;
pub mod palm;
pub mod picker;
pub mod replay;
pub mod session;
pub mod ui;

use oqo_engine::{Engine, Shared};
use oqo_module::ModuleEntry;
use std::sync::Arc;

/// The instrument oqo starts with (the module registry arrives with M2/M7).
pub static DEFAULT_MODULE: ModuleEntry = oqo_mod_saw::ENTRY;

/// Seed of the (only) track: every random choice in a module derives from it,
/// so live runs, replays and the harness agree.
pub const TRACK_SEED: u64 = 1;

/// One track as the app builds it: an instrument and the two sequencer slots
/// before it (shape, then play; `None` = empty = pass-through). Everything that
/// has to agree about the track (session pages, engine, views) is made from this.
#[derive(Clone, Copy)]
pub struct Track {
    pub inst: &'static ModuleEntry,
    pub seqs: [Option<&'static ModuleEntry>; 2],
    /// The three modulator slots; `None` = no module there. A filled slot stays dormant
    /// (not evaluated, no pages) until the shortcut or the picker aims it.
    pub mods: [Option<&'static ModuleEntry>; 3],
    /// Effects: colour, space (this track's), then the master's glue; `None` = empty =
    /// bypass, bit-identical to a build without effects.
    pub fx: [Option<&'static ModuleEntry>; 3],
    /// How the target picker starts (the grave key toggles it live).
    pub picker: session::PickerMode,
    /// How palm contacts on the trackpad are told from fingers (`--palm`).
    pub palm: palm::PalmMode,
}

impl Track {
    pub fn new(inst: &'static ModuleEntry) -> Self {
        Track {
            inst,
            seqs: [None, None],
            mods: [None; 3],
            fx: [None; 3],
            picker: session::PickerMode::Map,
            palm: palm::PalmMode::default(),
        }
    }

    pub fn with_seqs(
        inst: &'static ModuleEntry,
        shape: Option<&'static ModuleEntry>,
        play: Option<&'static ModuleEntry>,
    ) -> Self {
        Track {
            inst,
            seqs: [shape, play],
            mods: [None; 3],
            fx: [None; 3],
            picker: session::PickerMode::Map,
            palm: palm::PalmMode::default(),
        }
    }

    /// The same track with modulators in its three slots.
    pub fn with_mods(mut self, mods: [Option<&'static ModuleEntry>; 3]) -> Self {
        self.mods = mods;
        self
    }

    /// The same track with effects in colour, space and glue.
    pub fn with_fx(mut self, fx: [Option<&'static ModuleEntry>; 3]) -> Self {
        self.fx = fx;
        self
    }

    pub fn session(&self) -> session::Session {
        let mut s = session::Session::with_track(
            self.inst.desc,
            self.seqs.map(|s| s.map(|e| e.desc)),
            self.mods.map(|s| s.map(|e| e.desc)),
        )
        .with_fx(self.fx.map(|s| s.map(|e| e.desc)));
        s.picker_mode = self.picker;
        s.palm = palm::Palm::new(self.palm);
        s
    }

    pub fn engine(&self, sample_rate: f32) -> Result<(Engine, Arc<Shared>), String> {
        let (mut e, shared) = Engine::new(sample_rate, TRACK_SEED, self.inst)?;
        for (i, s) in self.seqs.iter().enumerate() {
            if let Some(s) = s {
                e.set_sequencer(i, s, TRACK_SEED)?;
            }
        }
        for (i, m) in self.mods.iter().enumerate() {
            if let Some(m) = m {
                e.set_modulator(i, m, TRACK_SEED)?;
            }
        }
        for (i, f) in self.fx.iter().enumerate() {
            if let Some(f) = f {
                e.set_effect(i, f, TRACK_SEED)?;
            }
        }
        Ok((e, shared))
    }

    pub fn views(&self) -> ui::Views {
        ui::Views {
            inst: (self.inst.view)(),
            seq: self.seqs.map(|s| s.map(|e| (e.view)())),
            fx: self.fx.map(|s| s.map(|e| (e.view)())),
            mods: self.mods.map(|s| s.map(|e| (e.view)())),
            ids: Some(ui::ViewIds {
                inst: self.inst.desc.id,
                seq: self.seqs.map(|s| s.map(|e| e.desc.id)),
                fx: self.fx.map(|s| s.map(|e| e.desc.id)),
                mods: self.mods.map(|s| s.map(|e| e.desc.id)),
            }),
            turn: Default::default(),
        }
    }
}

pub fn load_log(path: &std::path::Path) -> std::io::Result<Vec<oqo_io::InputEvent>> {
    let f = std::io::BufReader::new(std::fs::File::open(path)?);
    oqo_io::read_log(f)?.collect()
}

/// Like [`load_log`], but stops quietly at a line that does not parse (a log cut short by
/// a crash or a kill ends in half a line).
pub fn load_log_lenient(path: &std::path::Path) -> std::io::Result<Vec<oqo_io::InputEvent>> {
    let f = std::io::BufReader::new(std::fs::File::open(path)?);
    Ok(oqo_io::read_log(f)?.map_while(Result::ok).collect())
}

// Unit tests need the allocation-guard allocator, like the binary.
#[cfg(test)]
#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;
