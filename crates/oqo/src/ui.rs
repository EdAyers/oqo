//! Session + telemetry → character-grid `Scene`. Pure: the live window and the
//! headless PNG frames call this same function. Layout (96×30 cells):
//!
//! ```text
//! row 1      title, page tabs, capture state
//! rows 4-12  the module's stage (its `View` draws here)
//! rows 14-22 the four strips, in the screen columns of the trackpad zones
//! rows 24-26 the key grid (held keys light up)
//! ```

use crate::host_stage;
use crate::session::{PickerMode, STRIPS, Session, is_blank, is_env, is_routing, is_song};
use oqo_engine::Snapshot;
use oqo_engine::host_params::MODS;
use oqo_gfx::scene::{COLS, Cell, ROWS, Scene, put, set_dot};
use oqo_io::Key;
use oqo_module::{Canvas, Kind, ParamDesc, ParamKind, Slot, Unit, View, ViewCtx};

/// The hint line (must fit the window: 92 cells).
pub const FOOTER: &str =
    "1-0 page (2x: pick)  shift 4/7-9: settings/routing  7-9+strip: mod  click (space): action";

pub const STAGE: (usize, usize, usize, usize) = (2, 4, 92, 9);
const PX: usize = 2;
const PW: usize = 92;
const LABEL_ROW: usize = 14;
const BAR_ROW: usize = 15;
const BAR_H: usize = 8;
const VALUE_ROW: usize = 23;
const KEY_ROW: usize = 24;

/// Mode colour identity (`oqo_gfx::scene::MODES`): orange while the trackpad
/// is ours, a quiet grey-white while it is released.
const MODE_PLAY: usize = 0;
const MODE_RELEASED: usize = 2;

pub struct Hud {
    pub lines: Vec<String>,
}

/// `Canvas` over a rectangle of the scene's cells.
pub struct RegionCanvas<'a> {
    pub cells: &'a mut [Cell],
    pub x0: usize,
    pub y0: usize,
    pub w: usize,
    pub h: usize,
}

impl Canvas for RegionCanvas<'_> {
    fn size(&self) -> (usize, usize) {
        (self.w, self.h)
    }
    fn text(&mut self, col: usize, row: usize, s: &str, level: f32) {
        if row >= self.h || col >= self.w {
            return;
        }
        let room = self.w - col;
        let s: String = s.chars().take(room).collect();
        put(self.cells, self.x0 + col, self.y0 + row, &s, level);
    }
    fn dot(&mut self, x: i32, y: i32, level: f32) {
        if x < 0 || y < 0 || x >= (self.w * 2) as i32 || y >= (self.h * 4) as i32 {
            return;
        }
        set_dot(
            self.cells,
            (self.x0 * 2) as i32 + x,
            (self.y0 * 4) as i32 + y,
            level,
        );
    }
}

/// Plain value → text, from the descriptor alone (no per-module formatting code).
pub fn format_value(d: &ParamDesc, v: f32) -> String {
    if let ParamKind::Stepped { labels } = d.kind {
        return labels
            .get(v.round().max(0.0) as usize)
            .copied()
            .unwrap_or("?")
            .to_string();
    }
    match d.unit {
        Unit::Hz if v >= 1000.0 => format!("{:.1}kHz", v / 1000.0),
        Unit::Hz => format!("{v:.0}Hz"),
        Unit::Seconds if v < 1.0 => format!("{:.0}ms", v * 1000.0),
        Unit::Seconds => format!("{v:.2}s"),
        Unit::Semitones => format!("{v:+.0}st"),
        Unit::Cents => format!("{v:.0}c"),
        Unit::Db => format!("{v:.1}dB"),
        Unit::Percent => format!("{:.0}%", v * 100.0),
        Unit::Ratio => format!("{v:.1}x"),
        Unit::Beats => format!("{v:.2}b"),
        Unit::Bpm => format!("{v:.0}bpm"),
        Unit::Degrees => format!("{v:.0}deg"),
        _ => match d.kind {
            ParamKind::Bipolar { .. } => format!("{v:+.2}"),
            _ => format!("{v:.2}"),
        },
    }
}

fn max_voices(s: &Session) -> usize {
    match s.desc.kind {
        Kind::Voiced { spec, .. } => spec.max_voices as usize,
        _ => 1,
    }
}

/// The view halves of a track: the instrument's, the two sequencer slots', the effect
/// slots' (colour, space, glue) and the three modulator slots'.
pub struct Views {
    pub inst: Box<dyn View>,
    pub seq: [Option<Box<dyn View>>; 2],
    pub fx: [Option<Box<dyn View>>; 3],
    pub mods: [Option<Box<dyn View>>; MODS],
    /// Which module each view above belongs to. `build_views` rebuilds a view when the
    /// session's module in that slot is another one (a live swap), looking it up in the
    /// registry. `None` = adopt whatever the session has on first use.
    pub ids: Option<ViewIds>,
    /// The shown page and when it last changed (the page-turn flash).
    pub turn: PageTurn,
}

/// How long the newly selected tab flashes after a page change.
pub const FLASH_SECS: f64 = 0.15;

/// Page-change detector driven by the frame clock (so headless frames show the flash too).
#[derive(Clone, Copy, Debug)]
pub struct PageTurn {
    page: Option<usize>,
    at: f64,
}

impl Default for PageTurn {
    fn default() -> Self {
        PageTurn {
            page: None,
            at: f64::NEG_INFINITY,
        }
    }
}

impl PageTurn {
    /// Notes the page shown at `time`; returns the flash strength, 1 at the change fading to 0
    /// over [`FLASH_SECS`]. The first page ever seen does not flash.
    pub fn update(&mut self, shown: usize, time: f64) -> f32 {
        if self.page.is_some_and(|p| p != shown) {
            self.at = time;
        }
        self.page = Some(shown);
        let age = time - self.at;
        if (0.0..FLASH_SECS).contains(&age) {
            (1.0 - age / FLASH_SECS) as f32
        } else {
            0.0
        }
    }
}

/// Descriptor ids of the modules the views were built for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ViewIds {
    pub inst: &'static str,
    pub seq: [Option<&'static str>; 2],
    pub fx: [Option<&'static str>; 3],
    pub mods: [Option<&'static str>; MODS],
}

impl Views {
    /// Rebuilds the views of every slot whose module changed since the last call.
    pub fn sync(&mut self, s: &Session) {
        let want = ViewIds {
            inst: s.desc.id,
            seq: s.seqs.map(|d| d.map(|d| d.id)),
            fx: s.fx.map(|d| d.map(|d| d.id)),
            mods: s.mods.map(|d| d.map(|d| d.id)),
        };
        let Some(have) = self.ids else {
            self.ids = Some(want);
            return;
        };
        if have == want {
            return;
        }
        let make = |id: &str| oqo_modules::find(id).map(|e| (e.view)());
        if have.inst != want.inst
            && let Some(v) = make(want.inst)
        {
            self.inst = v;
        }
        for i in 0..2 {
            if have.seq[i] != want.seq[i] {
                self.seq[i] = want.seq[i].and_then(make);
            }
        }
        for i in 0..3 {
            if have.fx[i] != want.fx[i] {
                self.fx[i] = want.fx[i].and_then(make);
            }
        }
        for i in 0..MODS {
            if have.mods[i] != want.mods[i] {
                self.mods[i] = want.mods[i].and_then(make);
            }
        }
        self.ids = Some(want);
    }
}

/// `time`/`dt`: the view's own clock (seconds), not audio time.
pub fn build_views(
    s: &Session,
    snap: &Snapshot,
    views: &mut Views,
    time: f64,
    dt: f32,
    hud: &Hud,
) -> Scene {
    views.sync(s);
    let flash = views.turn.update(s.shown(), time);
    build_inner(
        s,
        snap,
        views.inst.as_mut(),
        &mut views.seq,
        &mut views.fx,
        &mut views.mods,
        time,
        dt,
        hud,
        flash,
    )
}

/// A track with no sequencer views (sequencer pages stay blank).
pub fn build(
    s: &Session,
    snap: &Snapshot,
    view: &mut dyn View,
    time: f64,
    dt: f32,
    hud: &Hud,
) -> Scene {
    build_inner(
        s,
        snap,
        view,
        &mut [None, None],
        &mut [None, None, None],
        &mut [None, None, None],
        time,
        dt,
        hud,
        0.0,
    )
}

/// Effective plain value of a param on any page (what the DSP got, modulation included).
fn effective(snap: &Snapshot, slot: Slot, param: u16) -> Option<f32> {
    let p = param as usize;
    match slot {
        Slot::Instrument => snap.params.get(p),
        Slot::Host => snap.host_params.get(p),
        Slot::Sequencer(i) => snap.seq[i as usize & 1].params.get(p),
        Slot::Modulator(i) => snap.mods[(i as usize).min(MODS - 1)].params.get(p),
        Slot::Colour => snap.fx[0].params.get(p),
        Slot::Space => snap.fx[1].params.get(p),
        Slot::Master => snap.fx[2].params.get(p),
        _ => None,
    }
    .copied()
}

#[allow(clippy::too_many_arguments)]
fn build_inner(
    s: &Session,
    snap: &Snapshot,
    view: &mut dyn View,
    seq_views: &mut [Option<Box<dyn View>>; 2],
    fx_views: &mut [Option<Box<dyn View>>; 3],
    mod_views: &mut [Option<Box<dyn View>>; MODS],
    time: f64,
    dt: f32,
    hud: &Hud,
    flash: f32,
) -> Scene {
    let mut cells = vec![Cell::default(); COLS * ROWS];
    let mode = if s.captured { MODE_PLAY } else { MODE_RELEASED };

    // header
    // the signal path: keys, then the sequencer slots that are filled, then the instrument
    let mut chain = String::from("oqo  ");
    for d in s.seqs.iter().flatten() {
        chain += &format!("{} > ", d.name);
    }
    chain += s.desc.name;
    for d in s.fx[..2].iter().flatten() {
        chain += &format!(" > {}", d.name);
    }
    if let Some(d) = s.fx[2] {
        chain += &format!("  | {}", d.name);
    }
    for (i, d) in s.mods.iter().enumerate() {
        if let (Some(d), true) = (d, s.mod_on[i]) {
            chain += &format!("   ~{} {}", i + 1, d.name);
        }
    }
    put(&mut cells, 2, 1, &chain, 1.0);
    put(
        &mut cells,
        COLS - 38,
        1,
        &if s.captured {
            "trackpad ON   esc: release".to_string()
        } else {
            "trackpad OFF  esc: grab".to_string()
        },
        if s.captured { 0.6 } else { 1.0 },
    );
    put(&mut cells, 2, 2, &"=".repeat(COLS - 4), 0.3);
    // the page tabs: every slot with its number key (see `tab_row`)
    for (x, label, level) in tab_row(s) {
        let selected = label.starts_with('[');
        if selected && flash > 0.0 {
            // page turn: the new tab burns brighter than the resting 1.0, and the rule above
            // it lights up, for a moment
            put(&mut cells, x, 3, &label, 1.0 + flash);
            put(
                &mut cells,
                x,
                2,
                &"=".repeat(label.chars().count()),
                0.3 + 0.7 * flash,
            );
        } else {
            put(&mut cells, x, 3, &label, level);
        }
    }

    // stage: the module's own drawing
    {
        let (x0, y0, w, h) = STAGE;
        let page = s.page();
        let (params, telemetry) = match page.slot {
            Slot::Sequencer(i) => {
                let q = &snap.seq[i as usize & 1];
                (&q.params, &q.telemetry)
            }
            Slot::Modulator(i) => {
                let q = &snap.mods[(i as usize).min(MODS - 1)];
                (&q.params, &q.telemetry)
            }
            Slot::Colour | Slot::Space | Slot::Master => {
                let q = &snap.fx[fx_k(page.slot)];
                (&q.params, &q.telemetry)
            }
            _ => (&snap.params, &snap.module),
        };
        let ctx = ViewCtx {
            params,
            telemetry,
            host: &snap.host,
            time,
            dt,
        };
        let mut c = RegionCanvas {
            cells: &mut cells,
            x0,
            y0,
            w,
            h,
        };
        if is_blank(page) && matches!(page.slot, Slot::Sequencer(_) | Slot::Modulator(_)) {
            let (what, kind) = match page.slot {
                Slot::Sequencer(0) => ("Notes pass straight through.", Kind::Sequencer),
                Slot::Sequencer(_) => ("Notes pass straight through.", Kind::Sequencer),
                _ => (
                    "A modulator moves a param by itself.",
                    Kind::Modulator {
                        polarity: oqo_module::Polarity::Bipolar,
                        sidechain: false,
                    },
                ),
            };
            let names: Vec<&str> = oqo_modules::REGISTRY
                .iter()
                .filter(|e| std::mem::discriminant(&e.desc.kind) == std::mem::discriminant(&kind))
                .map(|e| e.desc.name)
                .collect();
            host_stage::empty_slot(
                &mut c,
                page.title,
                what,
                &names,
                &crate::session::slot_words(page.slot).0,
            );
        } else if let Slot::Sequencer(i) = page.slot {
            if let Some(v) = seq_views[i as usize & 1].as_mut() {
                v.draw(&ctx, &mut c);
            }
        } else if matches!(page.slot, Slot::Colour | Slot::Space | Slot::Master) {
            let k = fx_k(page.slot);
            match (s.fx[k], fx_views[k].as_mut()) {
                (Some(_), Some(v)) => v.draw(&ctx, &mut c),
                _ => host_stage::empty_effect(
                    &mut c,
                    page.title,
                    &crate::session::slot_words(page.slot).0,
                ),
            }
        } else if let Slot::Modulator(i) = page.slot {
            // the module draws under a line the host owns: where it is aimed, how far
            let i = (i as usize).min(MODS - 1);
            host_stage::mod_header(&mut c, &routing_info(s, snap, i));
            if let Some(v) = mod_views[i].as_mut() {
                let mut sub = RegionCanvas {
                    cells: c.cells,
                    x0,
                    y0: y0 + 1,
                    w,
                    h: h - 1,
                };
                v.draw(&ctx, &mut sub);
            }
        } else if page.slot == Slot::Host {
            // ENV, SETTINGS and SONG are the same for every module: the host draws them
            if let Some(m) = is_routing(page) {
                host_stage::routing_stage(&mut c, &routing_info(s, snap, m));
            } else if is_song(page) {
                host_stage::song_stage(&mut c, &snap.host_params, &snap.host);
            } else if is_env(page) {
                host_stage::env_stage(&mut c, &snap.host_params, &snap.host);
            } else {
                host_stage::settings_stage(&mut c, &snap.host_params, &snap.host, max_voices(s));
            }
        } else {
            view.draw(&ctx, &mut c);
        }
    }

    // strips, in the screen columns of the trackpad zones
    let w = PW / STRIPS;
    for i in 0..STRIPS {
        let x0 = PX + i * w;
        let active = s.strip_active[i];
        match s.strip(i) {
            Some((d, norm)) => {
                // a modulated strip: the base stays where the finger put it, the live
                // value (what the sound gets) moves around it
                let pg = s.page();
                let idx = pg.params[i] as u16;
                let by = s.modulators_of(pg.slot, idx);
                let eff = (!by.is_empty())
                    .then(|| effective(snap, pg.slot, idx))
                    .flatten();
                let mut name = d.name.to_string();
                for j in &by {
                    name += &format!(" ~{}", j + 1);
                }
                put(
                    &mut cells,
                    x0 + 1,
                    LABEL_ROW,
                    &name,
                    if active { 1.0 } else { 0.7 },
                );
                let shown = eff.unwrap_or_else(|| d.to_plain(norm));
                // a TARGET strip says what it is aimed at, not "T7"
                let text = match is_routing(pg).filter(|_| i == 0) {
                    Some(m) => s
                        .target(m)
                        .map_or("OFF".to_string(), |t| format!("{} {}", t.module, t.name)),
                    None => match d
                        .detents
                        .and_then(|dt| dt.find(shown, s.bpm()).map(|i| dt.labels[i]))
                    {
                        // on a detent: its name ("1/4"), not the number
                        Some(label) => label.to_string(),
                        None => format_value(d, shown),
                    },
                };
                put(
                    &mut cells,
                    x0 + 1,
                    VALUE_ROW,
                    &text,
                    if active { 1.0 } else { 0.55 },
                );
                let eff_norm = eff.map(|e| d.to_norm(e));
                // detents: a tick on the strip at each, the caught one long
                let caught = d.detents.and_then(|dt| dt.find(shown, s.bpm()));
                let ticks: Vec<(f32, bool)> = d.detents.map_or(Vec::new(), |dt| {
                    (0..dt.labels.len())
                        .map(|k| (d.to_norm(dt.plain(k, s.bpm())), caught == Some(k)))
                        .collect()
                });
                bar(
                    &mut cells,
                    (x0 + 1, BAR_ROW, w - 2, BAR_H),
                    d,
                    norm,
                    active,
                    eff_norm,
                    &ticks,
                );
            }
            None => bar_empty(&mut cells, (x0 + 1, BAR_ROW, w - 2, BAR_H)),
        }
    }
    if s.slot_picker.is_some() {
        slot_picker_overlay(&mut cells, s);
    } else if s.picker.is_some() {
        picker_overlay(&mut cells, s, snap);
    } else {
        fingers(&mut cells, s);
    }
    keyboard(&mut cells, s);

    for (i, l) in hud.lines.iter().take(2).enumerate() {
        put(&mut cells, 2, 27 + i, l, 0.45);
    }
    match s.assign_key() {
        Some(m) => put(
            &mut cells,
            2,
            ROWS - 1,
            &format!(
                "hold {}: touch any strip to aim modulator ~{} at it   (let go without touching: its page)",
                m + 7,
                m + 1
            ),
            1.0,
        ),
        None => put(&mut cells, 2, ROWS - 1, FOOTER, 0.3),
    }
    // no beat pulse on the screen edge (Ed: maybe later, with experimentation; see plans/ux.md)
    Scene {
        cells,
        mode,
        pulse: 0.0,
    }
}

/// One page tab before layout.
struct Tab {
    key: String,
    title: String,
    on: bool,
    level: f32,
}

impl Tab {
    fn label(&self) -> String {
        let t = &self.title;
        if t.is_empty() {
            format!("{} -", self.key)
        } else if self.on {
            format!("[{} {}]", self.key, t)
        } else {
            format!("{} {}", self.key, t)
        }
    }
}

/// Columns the tab row may use (x 2 up to the window's right margin).
const TAB_W: usize = COLS - 4;

/// Shortens titles until the row fits `width`: the longest title loses a character first (a
/// non-selected one before the selected one, which is the one being read), never below 3.
fn fit_tabs(tabs: &mut [Tab], width: usize) {
    let total = |t: &[Tab]| {
        t.iter().map(|t| t.label().chars().count()).sum::<usize>() + 2 * t.len().saturating_sub(1)
    };
    while total(tabs) > width {
        let pick = tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.title.chars().count() > 3)
            .max_by_key(|(_, t)| (t.title.chars().count() - usize::from(t.on), !t.on))
            .map(|(i, _)| i);
        let Some(i) = pick else { break };
        let t = &mut tabs[i].title;
        t.pop();
        // an ellipsis-free cut: a trailing space would read as a gap
        while t.ends_with(' ') {
            t.pop();
        }
    }
}

/// The page tabs as (x, label, brightness): every slot with its number key. The number belongs
/// to the slot, so it never moves; an empty slot is dim. Shift+0 is the master's glue. Fits the
/// window whatever the titles are (`fit_tabs`).
fn tab_row(s: &Session) -> Vec<(usize, String, f32)> {
    let mut tabs = Vec::new();
    for (n, shift) in [
        (1, false),
        (2, false),
        (3, false),
        (4, false),
        (5, false),
        (6, false),
        (7, false),
        (8, false),
        (9, false),
        (0, false),
        (0, true),
    ] {
        let set = s.number_pages(n, shift);
        // (a modulator's ROUTING is a host page, but it is that modulator's shift layer)
        let on = set.contains(&s.page)
            || ((7..=9).contains(&n) && is_routing(&s.pages[s.page]) == Some((n - 7) as usize));
        let key = if shift {
            format!("S+{n}")
        } else {
            n.to_string()
        };
        let dormant = (7..=9)
            .contains(&n)
            .then(|| s.mods[(n - 7) as usize])
            .flatten();
        let (title, level) = match (set.first(), dormant) {
            // a filled modulator that was never aimed has no pages yet: its name, dim
            (None, Some(d)) => (d.name.to_string(), 0.3),
            (None, None) => (String::new(), 0.12),
            (Some(&first), _) => {
                let p = if on { s.page() } else { &s.pages[first] };
                let title = match set.iter().position(|&i| i == s.page) {
                    Some(k) if set.len() > 1 => format!("{} {}/{}", p.title, k + 1, set.len()),
                    _ => p.title.to_string(),
                };
                let level = if on {
                    1.0
                } else if is_blank(p) {
                    0.2
                } else {
                    0.4
                };
                (title, level)
            }
        };
        tabs.push(Tab {
            key,
            title,
            on,
            level,
        });
    }
    fit_tabs(&mut tabs, TAB_W);
    let mut x = 2;
    tabs.iter()
        .map(|t| {
            let label = t.label();
            let at = x;
            x += label.chars().count() + 2;
            (at, label, t.level)
        })
        .collect()
}

fn fx_k(slot: Slot) -> usize {
    match slot {
        Slot::Colour => 0,
        Slot::Space => 1,
        _ => 2,
    }
}

fn routing_info(s: &Session, snap: &Snapshot, m: usize) -> host_stage::RoutingInfo {
    let t = s.target(m);
    let (mut base, mut eff, mut base_text, mut eff_text) =
        (None, None, String::new(), String::new());
    if let Some(t) = t {
        let d = s.param_desc(t.slot, t.param);
        let b = s.base(t.slot, t.param);
        base = Some(b);
        base_text = format_value(d, d.to_plain(b));
        if let Some(e) = effective(snap, t.slot, t.param) {
            eff = Some(d.to_norm(e));
            eff_text = format_value(d, e);
        }
    }
    host_stage::RoutingInfo {
        m,
        module: s.mods[m].map_or("", |d| d.name),
        target: t.map(|t| (t.module.clone(), t.name)),
        depth: s.depth(m),
        value: snap.mods[m].value,
        base,
        eff,
        base_text,
        eff_text,
    }
}

/// The picker over the stage and the strips (rows 4-22): the 2D map of the track, or the
/// page-ordered list. A finger ring shows where the pad is pointing.
fn picker_overlay(cells: &mut [Cell], s: &Session, snap: &Snapshot) {
    let Some(pk) = s.picker else {
        return;
    };
    let m = pk.modulator;
    let (top, bottom) = (4usize, 22usize);
    // the picker replaces the stage and the strips: wipe text and dots
    for y in top..=bottom {
        for x in PX..PX + PW {
            cells[y * COLS + x] = Cell::default();
        }
    }
    let sel = s.choice(m).checked_sub(1);
    let sel_name = s
        .target(m)
        .map_or("OFF".to_string(), |t| format!("{} {}", t.module, t.name));
    let mode = match s.picker_mode {
        PickerMode::Map => "map",
        PickerMode::List => "list",
    };
    put(
        cells,
        PX,
        top,
        &format!("~{} TARGET  -> {sel_name}", m + 1),
        1.0,
    );
    put(
        cells,
        PX + PW - 40,
        top,
        &format!("{mode}  ` swaps  click: dice (space too)  lift: pick"),
        0.4,
    );
    let live = effective_of_target(s, snap, m);
    if let Some(txt) = live {
        put(cells, PX, top + 1, &txt, 0.55);
    }
    match s.picker_mode {
        PickerMode::Map => {
            let cols = s.picker_columns(m);
            let rows = crate::picker::rows(&cols);
            if cols.is_empty() || rows == 0 {
                return;
            }
            let (y0, avail) = (top + 3, bottom - top - 3);
            let rh = (avail / rows).clamp(1, 2);
            let cw = PW / cols.len();
            for (c, col) in cols.iter().enumerate() {
                let x = PX + c * cw;
                put(cells, x + 1, y0 - 1, &col.label, 0.85);
                for (r, &e) in col.entries.iter().enumerate() {
                    let on = sel == Some(e);
                    let t = &s.tables[m][e];
                    let txt = if on {
                        format!(">{}<", t.name)
                    } else {
                        format!(" {}", t.name)
                    };
                    put(cells, x + 1, y0 + r * rh, &txt, if on { 1.0 } else { 0.45 });
                }
                if c > 0 {
                    for y in (y0 * 4 - 4)..((y0 + rows * rh) * 4) {
                        if y % 3 == 0 {
                            set_dot(cells, (x * 2) as i32, y as i32, 0.2);
                        }
                    }
                }
            }
            // where the finger is: the pad is absolute over this rectangle
            if s.captured {
                let (gw, gh) = ((PW * 2) as f32, (rows * rh * 4) as f32);
                for t in s.touches.iter().take(1) {
                    let cx = (PX * 2) as f32 + t.x * gw;
                    let cy = (y0 * 4) as f32 + (1.0 - t.y) * gh;
                    ring(cells, cx, cy, t.pressure, 0.8, false);
                }
            }
        }
        PickerMode::List => {
            let list = s.list_choices(m);
            let at = s.list_pos(m);
            let rows = bottom - top - 3;
            let first = at
                .saturating_sub(rows / 2)
                .min(list.len().saturating_sub(rows));
            let mut last_mod = String::new();
            for (r, &c) in list.iter().enumerate().skip(first).take(rows) {
                let y = top + 2 + (r - first);
                let (label, name) = match c.checked_sub(1) {
                    None => (String::new(), "OFF".to_string()),
                    Some(e) => (
                        s.tables[m][e].module.clone(),
                        s.tables[m][e].name.to_string(),
                    ),
                };
                if label != last_mod {
                    put(cells, PX + 2, y, &label, 0.8);
                    last_mod = label;
                }
                let on = r == at;
                put(
                    cells,
                    PX + 14,
                    y,
                    &if on {
                        format!(">{name}<")
                    } else {
                        format!(" {name}")
                    },
                    if on { 1.0 } else { 0.45 },
                );
            }
            put(
                cells,
                PX + 40,
                top + 2,
                "slide a finger up/down the pad: one click per entry",
                0.35,
            );
        }
    }
}

/// Word-wraps `text` to lines of at most `w` chars, at most `max` lines (the last gets cut).
fn wrap(text: &str, w: usize, max: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(l) if l.chars().count() + 1 + word.chars().count() <= w => {
                l.push(' ');
                l.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
    }
    lines.truncate(max);
    lines
}

/// What an EMPTY card says for a slot.
fn empty_words(slot: Slot) -> &'static str {
    match slot {
        Slot::Sequencer(_) => "Nothing here: notes pass straight through.",
        Slot::Modulator(_) => "No modulator: this slot does nothing.",
        _ => "Nothing here: the sound goes through untouched (bypass).",
    }
}

/// The module picker over the stage and the strips (rows 4-22): one card per module that
/// fits the slot, laid out as the pad is (absolute), the hovered card boxed, the module
/// that was there marked, the one you are hearing marked.
fn slot_picker_overlay(cells: &mut [Cell], s: &Session) {
    let Some(sp) = s.slot_picker.as_ref() else {
        return;
    };
    let (top, bottom) = (4usize, 22usize);
    // (the strips' value row goes too: the cards cover everything between header and keys)
    for y in top..=VALUE_ROW {
        for x in PX..PX + PW {
            cells[y * COLS + x] = Cell::default();
        }
    }
    let (key, name, noun) = crate::session::slot_words(sp.slot);
    put(cells, PX, top, &format!("{key} {name}: pick {noun}"), 1.0);
    let hint = format!("slide to hear   lift: keep   esc or {key}: put it back");
    put(cells, PX + PW - hint.chars().count(), top, &hint, 0.4);
    let card_name = |i: usize| sp.entries[i].map_or("EMPTY", |e| e.desc.name);
    let state = if sp.loaded == sp.orig {
        format!("now {}", card_name(sp.orig))
    } else {
        format!(
            "was {}, hearing {}",
            card_name(sp.orig),
            card_name(sp.loaded)
        )
    };
    put(cells, PX, top + 1, &state, 0.55);

    let (cols, rows) = crate::picker::grid(sp.entries.len());
    let y0 = top + 3;
    let ch = (bottom + 1 - y0) / rows;
    let cw = PW / cols;
    for (i, e) in sp.entries.iter().enumerate() {
        let (cx, cy) = (PX + (i % cols) * cw, y0 + (i / cols) * ch);
        let hot = i == sp.hover;
        let (text_lv, dim_lv) = if hot { (1.0, 0.7) } else { (0.6, 0.35) };
        // the card's box, in dots: bright for the hovered card
        let (x0, x1) = ((cx * 2 + 1) as i32, ((cx + cw) * 2 - 2) as i32);
        let (y_top, y_bot) = ((cy * 4 + 1) as i32, ((cy + ch) * 4 - 3) as i32);
        let edge = if hot { 0.9 } else { 0.18 };
        for x in x0..=x1 {
            set_dot(cells, x, y_top, edge);
            set_dot(cells, x, y_bot, edge);
        }
        for y in y_top..=y_bot {
            set_dot(cells, x0, y, edge);
            set_dot(cells, x1, y, edge);
        }
        let w = cw.saturating_sub(4);
        let mut row = cy + 1;
        let title = e.map_or("EMPTY", |e| e.desc.name);
        put(cells, cx + 2, row, title, text_lv);
        let tag = if i == sp.loaded && i != sp.orig {
            Some("hearing")
        } else if i == sp.orig {
            Some(if sp.loaded == sp.orig { "now" } else { "was" })
        } else {
            None
        };
        if let Some(tag) = tag {
            let t = format!("[{tag}]");
            put(cells, cx + cw - 2 - t.chars().count(), row, &t, text_lv);
        }
        row += 2;
        let about = e.map_or(empty_words(sp.slot), |e| e.desc.about);
        for l in wrap(about, w, 3) {
            put(cells, cx + 2, row, &l, text_lv);
            row += 1;
        }
        if let Some(e) = e {
            // the four knobs, as the strips will label them
            let names: Vec<&str> = e.desc.params.iter().map(|p| p.name).collect();
            row += 1;
            for l in wrap(&names.join("  "), w, 2) {
                if row < cy + ch - 1 {
                    put(cells, cx + 2, row, &l, dim_lv);
                }
                row += 1;
            }
        }
    }
    // where the finger is: the pad is absolute over the cards
    if s.captured {
        let (gw, gh) = ((PW * 2) as f32, (rows * ch * 4) as f32);
        for t in s.touches.iter().take(1) {
            let cx = (PX * 2) as f32 + t.x * gw;
            let cy = (y0 * 4) as f32 + (1.0 - t.y) * gh;
            ring(cells, cx, cy, t.pressure, 0.8, false);
        }
    }
}

fn effective_of_target(s: &Session, snap: &Snapshot, m: usize) -> Option<String> {
    let t = s.target(m)?;
    let d = s.param_desc(t.slot, t.param);
    let e = effective(snap, t.slot, t.param)?;
    Some(format!(
        "base {}   now {}   depth {:+.2}",
        format_value(d, d.to_plain(s.base(t.slot, t.param))),
        format_value(d, e),
        s.depth(m)
    ))
}

type Rect = (usize, usize, usize, usize);

fn dots(cells: &mut [Cell], (x0, y0, w, h): Rect, f: impl Fn(i32, i32) -> Option<f32>) {
    for py in 0..(h * 4) as i32 {
        for px in 0..(w * 2) as i32 {
            if let Some(l) = f(px, py) {
                set_dot(cells, (x0 * 2) as i32 + px, (y0 * 4) as i32 + py, l);
            }
        }
    }
}

/// A strip: fills from the bottom to the value (bipolar: from the centre,
/// with a centre mark). Stepped params show their zones as notches.
fn bar(
    cells: &mut [Cell],
    rect: Rect,
    d: &ParamDesc,
    v: f32,
    active: bool,
    eff: Option<f32>,
    ticks: &[(f32, bool)],
) {
    let (_, _, w, h) = rect;
    let total = (h * 4) as i32;
    let top = ((1.0 - v.clamp(0.0, 1.0)) * total as f32) as i32;
    let base = if active { 0.8 } else { 0.28 };
    let bipolar = matches!(d.kind, ParamKind::Bipolar { .. });
    let steps = match d.kind {
        ParamKind::Stepped { labels } => labels.len() as i32,
        _ => 0,
    };
    let mid = total / 2;
    // the live value as a bead on a string from the base: (centre column, y)
    let bead = eff.map(|e| {
        (
            (w * 2) as i32 / 2,
            ((1.0 - e.clamp(0.0, 1.0)) * total as f32) as i32,
        )
    });
    dots(cells, rect, |px, py| {
        if let Some((cx, ey)) = bead {
            let (lo, hi) = (ey.min(top), ey.max(top));
            let r2 = (px - cx).pow(2) + ((py - ey) * 2 / 3).pow(2);
            if r2 <= 9 {
                return Some(1.0);
            }
            if px == cx && py >= lo && py <= hi {
                return Some(0.9);
            }
        }
        let on_edge = py >= top && py < top + 2;
        let inside = if bipolar {
            (py >= top && py < mid) || (py >= mid && py < top)
        } else {
            py >= top
        };
        let frame = px == 0 || px == (w * 2) as i32 - 1;
        let notch = steps > 1 && px < 3 && py % (total / steps).max(1) == 0;
        // a detent: a short tick on the left edge, long and bright while it is caught
        let tick = ticks.iter().find_map(|&(n, caught)| {
            let ty = ((1.0 - n.clamp(0.0, 1.0)) * (total - 1) as f32) as i32;
            (py == ty && px < if caught { 9 } else { 4 }).then_some(caught)
        });
        if let Some(caught) = tick {
            Some(if caught { 1.0 } else { 0.5 })
        } else if on_edge {
            Some(1.0)
        } else if inside && (px + py) % 2 == 0 {
            Some(base)
        } else if (bipolar && py == mid && px % 2 == 0) || notch {
            Some(0.4)
        } else if frame && py % 3 == 0 {
            Some(0.18)
        } else {
            None
        }
    });
}

fn bar_empty(cells: &mut [Cell], rect: Rect) {
    let (_, _, w, _) = rect;
    dots(cells, rect, |px, py| {
        ((px == 0 || px == (w * 2) as i32 - 1) && py % 6 == 0).then_some(0.1)
    });
}

/// Finger rings over the strips region (the pad mirror).
fn fingers(cells: &mut [Cell], s: &Session) {
    if !s.captured {
        return;
    }
    let (w, h) = ((PW * 2) as f32, (BAR_H * 4) as f32);
    // contacts the palm filter ignores: a small dim ring, so you can see what it did
    for t in &s.ignored {
        let cx = PX as f32 * 2.0 + t.x * w;
        let cy = BAR_ROW as f32 * 4.0 + (1.0 - t.y) * h;
        ring(cells, cx, cy, 0.0, 0.22, false);
    }
    for t in &s.touches {
        let cx = PX as f32 * 2.0 + t.x * w;
        let cy = BAR_ROW as f32 * 4.0 + (1.0 - t.y) * h;
        ring(cells, cx, cy, t.pressure, 1.0, true);
    }
}

/// Force (device units) at which the cursor ring is at its largest.
const PRESSURE_FULL: f32 = 150.0;

/// Cursor ring radius in dots for a force: a light touch is a small ring, a hard press a
/// big one (visual only; pressure controls nothing).
pub fn ring_radius(pressure: f32) -> f32 {
    let p = (pressure / PRESSURE_FULL).clamp(0.0, 1.0);
    3.5 + 8.5 * p.sqrt()
}

/// A finger ring (and optionally a centre dot) whose radius follows the pressure.
fn ring(cells: &mut [Cell], cx: f32, cy: f32, pressure: f32, level: f32, centre: bool) {
    let r = ring_radius(pressure);
    let span = (r / 0.75).ceil() as i32 + 2;
    for dy in -span..=span {
        for dx in -span..=span {
            let d = ((dx as f32).powi(2) + (dy as f32 * 0.75).powi(2)).sqrt();
            if (d > r - 1.4 && d < r) || (centre && d < 1.2) {
                set_dot(cells, (cx as i32) + dx, (cy as i32) + dy, level);
            }
        }
    }
}

const KEY_ROWS: [&[Key]; 3] = {
    use Key::*;
    [
        &[Q, W, E, R, T, Y, U, I, O, P],
        &[A, S, D, F, G, H, J, K, L, Semicolon],
        &[Z, X, C, V, B, N, M, Comma, Period, Slash],
    ]
};

pub fn key_char(k: Key) -> char {
    match k {
        Key::Semicolon => ';',
        Key::Comma => ',',
        Key::Period => '.',
        Key::Slash => '/',
        k => format!("{k:?}").chars().next().unwrap_or('?'),
    }
}

fn keyboard(cells: &mut [Cell], s: &Session) {
    for (r, row) in KEY_ROWS.iter().enumerate() {
        for (c, &k) in row.iter().enumerate() {
            let x = 28 + c * 4 + r;
            let held = s.held_notes.contains(&k);
            let ch = key_char(k);
            let txt = if held {
                format!("({ch})")
            } else {
                format!("[{ch}]")
            };
            put(cells, x, KEY_ROW + r, &txt, if held { 1.0 } else { 0.22 });
        }
    }
    put(cells, 2, KEY_ROW, "NOTES", 0.5);
    put(
        cells,
        2,
        KEY_ROW + 1,
        &format!("fingers {}", s.touches.len()),
        0.5,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(key: &str, title: &str, on: bool) -> Tab {
        Tab {
            key: key.into(),
            title: title.into(),
            on,
            level: 1.0,
        }
    }

    fn width(t: &[Tab]) -> usize {
        t.iter().map(|t| t.label().chars().count()).sum::<usize>() + 2 * (t.len() - 1)
    }

    #[test]
    fn fit_tabs_shortens_long_titles_and_keeps_short_rows() {
        let mut short = vec![tab("1", "SAW", true), tab("2", "ENV", false)];
        fit_tabs(&mut short, TAB_W);
        assert_eq!(short[0].title, "SAW");
        let mut long: Vec<Tab> = (1..=11)
            .map(|i| tab(&i.to_string(), "A VERY LONG BLANK PAGE TITLE 1/3", i == 4))
            .collect();
        fit_tabs(&mut long, TAB_W);
        assert!(width(&long) <= TAB_W, "{}", width(&long));
        // the selected tab is never cut harder than the others
        assert!(long[3].title.chars().count() >= long[0].title.chars().count());
    }

    /// Every page of every kind of track, with all slots filled and empty: the tab row ends
    /// inside the window and never overlaps itself.
    #[test]
    fn the_tab_row_fits_in_every_state() {
        let full = || {
            let lfo = &oqo_mod_lfo::ENTRY;
            crate::Track::with_seqs(
                &oqo_mod_saw::ENTRY,
                Some(&oqo_mod_chord::ENTRY),
                Some(&oqo_mod_arp::ENTRY),
            )
            .with_mods([Some(lfo), Some(lfo), Some(lfo)])
            .with_fx([
                Some(&oqo_mod_drive::ENTRY),
                Some(&oqo_mod_delay::ENTRY),
                Some(&oqo_mod_glue::ENTRY),
            ])
        };
        let mut tracks = vec![full(), crate::Track::new(&oqo_mod_saw::ENTRY)];
        for e in oqo_modules::REGISTRY {
            if matches!(e.desc.kind, oqo_module::Kind::Voiced { .. }) {
                tracks.push(crate::Track::new(e));
            }
        }
        let mut n = 0;
        for t in tracks {
            let mut s = t.session();
            for page in 0..s.pages.len() {
                s.page = page;
                let row = tab_row(&s);
                let mut end = 2;
                for (x, label, _) in &row {
                    assert!(*x >= end, "overlap at page {page}");
                    end = x + label.chars().count();
                }
                assert!(end <= COLS - 2, "page {page}: row ends at {end} of {COLS}");
                n += 1;
            }
        }
        assert!(n > 30, "{n}");
    }

    #[test]
    fn the_footer_fits_the_window() {
        assert!(super::FOOTER.chars().count() <= oqo_gfx::scene::COLS - 4);
    }
}
