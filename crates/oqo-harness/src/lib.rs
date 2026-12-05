//! The module harness: runs every check an oqo module has to pass, against the
//! real host, offline and headless. `just module <id>` prints the report for one
//! module; `tests/registry.rs` runs it for every registered module inside
//! `just check`, so a new module needs no test code.
//!
//! Failure messages are written for the person (or agent) who has to fix the
//! module: *what happened, with numbers*, then *what to do about it*.

pub mod alloc;
pub mod checks;
pub mod dsp;
pub mod effect;
pub mod modulator;
pub mod rig;
pub mod seq;
pub mod view;

use oqo_module::{Kind, ModuleEntry};
use std::fmt::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Pass,
    /// Worth reading, does not fail `just check`.
    Warn,
    Fail,
    /// Could not run here (no GPU adapter, kind not supported yet).
    Skip,
}

#[derive(Clone, Debug)]
pub struct Check {
    pub name: &'static str,
    pub status: Status,
    /// What was measured (numbers), or what went wrong.
    pub summary: String,
    /// Plain-words advice, set on failures and warnings.
    pub fix: String,
}

impl Check {
    pub fn pass(name: &'static str, summary: impl Into<String>) -> Self {
        Self {
            name,
            status: Status::Pass,
            summary: summary.into(),
            fix: String::new(),
        }
    }
    pub fn fail(name: &'static str, what: impl Into<String>, fix: impl Into<String>) -> Self {
        Self {
            name,
            status: Status::Fail,
            summary: what.into(),
            fix: fix.into(),
        }
    }
    pub fn warn(name: &'static str, what: impl Into<String>, fix: impl Into<String>) -> Self {
        Self {
            status: Status::Warn,
            ..Self::fail(name, what, fix)
        }
    }
    pub fn skip(name: &'static str, why: impl Into<String>) -> Self {
        Self {
            name,
            status: Status::Skip,
            summary: why.into(),
            fix: String::new(),
        }
    }
}

pub struct Report {
    pub module: String,
    pub kind: String,
    pub checks: Vec<Check>,
    /// Files written for a human/agent to look at or listen to.
    pub artifacts: Vec<PathBuf>,
}

impl Report {
    pub fn failures(&self) -> Vec<&Check> {
        self.checks
            .iter()
            .filter(|c| c.status == Status::Fail)
            .collect()
    }

    pub fn check(&self, name: &str) -> Option<&Check> {
        self.checks.iter().find(|c| c.name == name)
    }

    pub fn render(&self) -> String {
        let mut s = format!("module {} ({})\n", self.module, self.kind);
        for c in &self.checks {
            let tag = match c.status {
                Status::Pass => "pass",
                Status::Warn => "WARN",
                Status::Fail => "FAIL",
                Status::Skip => "skip",
            };
            let _ = writeln!(s, "  {tag}  {:<10} {}", c.name, c.summary);
            if !c.fix.is_empty() {
                let _ = writeln!(s, "        -> {}", c.fix);
            }
        }
        for a in &self.artifacts {
            let cap = a
                .file_name()
                .and_then(|f| f.to_str())
                .and_then(view::caption);
            match cap {
                Some(c) => writeln!(s, "  wrote {}\n        shows: {c}", a.display()),
                None => writeln!(s, "  wrote {}", a.display()),
            }
            .ok();
        }
        let _ = writeln!(
            s,
            "  {}",
            if self.failures().is_empty() {
                "OK"
            } else {
                "FAILED"
            }
        );
        s
    }
}

/// `<workspace>/scratch/modules`: where PNGs and WAVs land.
pub fn scratch_dir() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("workspace root");
    root.join("scratch/modules")
}

pub struct Options {
    /// Where artifacts go (`None` = write nothing).
    pub out_dir: Option<PathBuf>,
}

/// Runs a check, turning a panic inside the module into a failure.
pub fn guarded(name: &'static str, f: impl FnOnce() -> Check) -> Check {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(c) => c,
        Err(p) => {
            let msg = p
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "?".into());
            Check::fail(
                name,
                format!("panicked: {msg}"),
                "The module panicked (index out of range, unwrap on None, divide by zero in an \
                 integer, ...). Panics on the audio thread kill the app: remove them.",
            )
        }
    }
}

/// Runs every check on one module.
pub fn run(entry: &'static ModuleEntry, opt: &Options) -> Report {
    let desc = entry.desc;
    let kind = match desc.kind {
        Kind::Voiced { .. } => "Voiced",
        Kind::Sequencer => "Sequencer",
        Kind::Raw { .. } => "Raw",
        Kind::Effect { .. } => "Effect",
        Kind::Modulator { .. } => "Modulator",
        _ => "?",
    };
    let mut rep = Report {
        module: desc.id.to_string(),
        kind: kind.to_string(),
        checks: Vec::new(),
        artifacts: Vec::new(),
    };
    let d = guarded("descriptor", || checks::descriptor(entry));
    let ok = d.status != Status::Fail;
    rep.checks.push(d);
    if !ok {
        for n in [
            "output", "params", "realtime", "chunks", "release", "modes", "cpu", "view",
        ] {
            rep.checks.push(Check::skip(n, "fix the descriptor first"));
        }
        return rep;
    }
    if desc.kind == Kind::Sequencer {
        rep.checks
            .push(guarded("balanced", || seq::balanced(entry)));
        rep.checks.push(guarded("grid", || seq::grid(entry)));
        rep.checks.push(guarded("params", || seq::params(entry)));
        rep.checks.push(guarded("chunks", || seq::chunks(entry)));
        rep.checks
            .push(guarded("determinism", || seq::determinism(entry)));
        rep.checks
            .push(guarded("realtime", || seq::realtime(entry)));
        rep.checks.push(guarded("cpu", || seq::cpu(entry)));
        let (c, files) = seq::view(entry, opt.out_dir.as_deref());
        rep.checks.push(c);
        rep.artifacts.extend(files);
        if let Some(dir) = &opt.out_dir
            && let Ok(Some(p)) = seq::demo_wav(entry, dir)
        {
            rep.artifacts.push(p);
        }
        return rep;
    }
    if matches!(desc.kind, Kind::Effect { .. }) {
        rep.checks.push(guarded("output", || effect::output(entry)));
        rep.checks.push(guarded("bypass", || effect::bypass(entry)));
        rep.checks
            .push(guarded("latency", || effect::latency(entry)));
        rep.checks.push(guarded("params", || effect::params(entry)));
        rep.checks.push(guarded("tail", || effect::tail(entry)));
        rep.checks.push(guarded("chunks", || effect::chunks(entry)));
        rep.checks
            .push(guarded("determinism", || effect::determinism(entry)));
        rep.checks
            .push(guarded("realtime", || effect::realtime(entry)));
        rep.checks.push(guarded("cpu", || effect::cpu(entry)));
        let (c, files) = effect::view(entry, opt.out_dir.as_deref());
        rep.checks.push(c);
        rep.artifacts.extend(files);
        if let Some(dir) = &opt.out_dir
            && let Ok(Some(p)) = effect::demo_wav(entry, dir)
        {
            rep.artifacts.push(p);
        }
        return rep;
    }
    if matches!(desc.kind, Kind::Modulator { .. }) {
        rep.checks
            .push(guarded("range", || modulator::range(entry)));
        rep.checks
            .push(guarded("moves", || modulator::moves(entry)));
        rep.checks
            .push(guarded("params", || modulator::params(entry)));
        rep.checks
            .push(guarded("chunks", || modulator::chunks(entry)));
        rep.checks
            .push(guarded("determinism", || modulator::determinism(entry)));
        rep.checks
            .push(guarded("realtime", || modulator::realtime(entry)));
        rep.checks.push(guarded("cpu", || modulator::cpu(entry)));
        let (c, files) = modulator::view(entry, opt.out_dir.as_deref());
        rep.checks.push(c);
        rep.artifacts.extend(files);
        if let Some(dir) = &opt.out_dir
            && let Ok(Some(p)) = modulator::demo_wav(entry, dir)
        {
            rep.artifacts.push(p);
        }
        return rep;
    }
    if !matches!(desc.kind, Kind::Voiced { .. }) {
        for n in [
            "output", "params", "realtime", "chunks", "release", "modes", "cpu", "view",
        ] {
            rep.checks.push(Check::skip(
                n,
                format!("the harness runs only Voiced modules so far ({kind}: M4-M6)"),
            ));
        }
        return rep;
    }
    rep.checks.push(guarded("output", || checks::output(entry)));
    rep.checks.push(guarded("params", || checks::params(entry)));
    rep.checks
        .push(guarded("realtime", || checks::realtime(entry)));
    rep.checks.push(guarded("chunks", || checks::chunks(entry)));
    rep.checks
        .push(guarded("release", || checks::release(entry)));
    rep.checks.push(guarded("modes", || checks::modes(entry)));
    rep.checks.push(guarded("cpu", || checks::cpu(entry)));
    let (c, files) = view::check(entry, opt.out_dir.as_deref());
    rep.checks.push(c);
    rep.artifacts.extend(files);
    if let Some(dir) = &opt.out_dir
        && let Ok(Some(p)) = checks::demo_wav(entry, dir)
    {
        rep.artifacts.push(p);
    }
    if let Some(dir) = &opt.out_dir
        && let Ok(Some(p)) = checks::modes_wav(entry, dir)
    {
        rep.artifacts.push(p);
    }
    rep
}
