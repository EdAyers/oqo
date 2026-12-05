//! The surface layer: the whole control-side state as a pure function of the
//! input log. `feed(InputEvent) → Command*`: keys become notes (layout +
//! scale), touches become `SetParam`s on the strips of the current page. The
//! live control thread, offline replay and the tests all run exactly this.
//!
//! Key map: three letter rows are the isomorphic grid (Z row lowest; key right
//! = +1 degree, row up = +3 degrees). The number row is the pages, one key per *slot*, so
//! getting to a page never depends on the page you are on: 1 shape sequencer, 2 play
//! sequencer, 3 instrument, 4 ENV, 5 colour, 6 space, 7/8/9 the modulators, 0 SONG,
//! shift+0 the master's glue. The number belongs to the slot, never to what is loaded in
//! it; an empty slot is a blank page saying what can go there. Shift+number is that page's
//! shift layer while it is held (shift+4: SETTINGS, shift+7/8/9: the modulator's ROUTING).
//! A slot with several pages (an instrument's engine pages) steps through them when its
//! key is pressed again. ←/→ still step through the ring (secondary; Up/Down are gone).
//! A module with no host envelope has SETTINGS as an ordinary page, on 4.
//! ctrl/opt are note modifiers (chord mode reads them), cmd never plays. Space is the
//! trackpad click for now (the module action of the current page: the arp's LATCH); Tab
//! taps the tempo. Esc toggles trackpad capture, cmd-q quits, Backspace resets the page.
//! Caps Lock/F13 are never bound.
//!
//! Effects: `=` and `-` swap the module in the slot of the current page for the next/previous
//! one that fits it (effects also cycle through empty = bypass), live and click-free: the
//! session builds the new module and sends it as `Command::Swap`/`Clear`, carrying the params
//! across by id. (Until the picker, M7.)
//!
//! Modulation: holding 7/8/9 and touching any strip makes that param modulator 1/2/3's
//! target (the finger only points, it sets nothing) and the page turns to that ROUTING;
//! a tap on the key without a touch goes to the modulator's page (a filled slot gets its
//! pages the first time). The page turn waits for the key to come up, because the touch
//! needs the page you were on. Touching TARGET opens the picker (a 2D map of the track
//! under the finger, or a one-strip list: the grave key toggles); lifting selects, Space
//! picks at random while it is open.
//!
//! Palm rejection (`palm`) filters the touches before any of this sees them.

use crate::palm::{Palm, PalmMode};
use crate::picker;
use oqo_engine::host_params::{
    HOST_PARAMS, KEY, MODE, MODS, ROUTING_PAGES, SCALE, SONG_PAGE, TEMPO, defaults_norm,
    host_pages, mod_depth, mod_target, song_scale,
};
use oqo_engine::slot_seed;
use oqo_engine::targets::{Modules, Target, choice_of, remap_choice, targets};
use oqo_io::{InputEvent, Key, Nanos, Touch, TouchFrame, TouchPhase};
use oqo_module::{
    ActionPhase, Command, EffectSlot, InitCtx, KeyLayout, Kind, MAX_SWAP_PARAMS, Mods, ModuleDesc,
    ModuleEntry, NoteId, NoteMsg, PageDesc, ParamAddr, ParamDesc, ParamKind, Scale, Slot,
};

/// C natural minor from C3: a 7-note scale, so a row up (+3 degrees) is a fourth.
pub const DEFAULT_SCALE: Scale = Scale {
    base: 48,
    mask: 0b0101_1010_1101,
};

/// Strips per page (contract: N = 4).
pub const STRIPS: usize = 4;
/// Value change per pad-height of finger travel, for the relative strips.
pub const REL_GAIN: f32 = 1.4;
/// Absolute strips ignore the pad's dead margins: y in `LO..HI` spans the range.
const Y_LO: f32 = 0.06;
const Y_HI: f32 = 0.94;

/// One page as the surface sees it.
#[derive(Clone, Copy, Debug)]
pub struct Page {
    pub title: &'static str,
    pub slot: Slot,
    pub params: &'static [u8],
}

/// The two sequencer slots' modules (shape, then play); `None` = empty = pass-through.
pub type SeqDescs = [Option<&'static ModuleDesc>; 2];

/// The effect slots' modules: colour, space, glue (the master's); `None` = empty = bypass.
pub type FxDescs = [Option<&'static ModuleDesc>; 3];

/// The effect slots in order, as page/command addresses.
pub const FX_SLOT: [Slot; 3] = [Slot::Colour, Slot::Space, Slot::Master];
/// What an empty effect slot's page is called.
const FX_EMPTY: [&str; 3] = ["COLOUR", "SPACE", "GLUE"];

/// What an empty sequencer slot's page is called (shape, play).
const SEQ_EMPTY: [&str; 2] = ["SHAPE", "PLAY"];
/// What an empty modulator slot's page is called.
const MOD_EMPTY: [&str; MODS] = ["MOD 1", "MOD 2", "MOD 3"];

/// The three modulator slots' modules; `None` = no module there (the slot cannot be used).
pub type ModDescs = [Option<&'static ModuleDesc>; MODS];

/// Depth a modulator gets when the shortcut first aims it (a quarter of the strip each way).
pub const DEFAULT_DEPTH: f32 = 0.25;
/// List-picker travel: list entries per pad height of finger motion.
const LIST_GAIN: f32 = 14.0;

/// Page order: instrument pages, ENV, shape pages, play pages, SONG, SETTINGS.
/// SETTINGS stays last (it is the shift layer of ENV); SONG sits just before it.
pub fn pages_of(desc: &'static ModuleDesc, seqs: SeqDescs) -> Vec<Page> {
    pages_of_track(desc, seqs, [None; 3], [None; MODS], [false; MODS])
}

/// Page order: instrument pages, ENV, shape pages, play pages (a blank page for an empty
/// sequencer slot), the pages of each filled effect slot, the pages of each modulator that is
/// `on`, SONG, SETTINGS, the ROUTING page of each modulator that is on (the shift layer of
/// its pages: reachable with shift, or by landing there from the shortcut), and last a blank
/// page for each empty effect or modulator slot (outside the ring; the number keys reach them).
/// The order does not matter for navigation: [`Session::number_pages`] finds pages by slot.
pub fn pages_of_track(
    desc: &'static ModuleDesc,
    seqs: SeqDescs,
    fx: FxDescs,
    mods: ModDescs,
    on: [bool; MODS],
) -> Vec<Page> {
    let page = |slot: Slot| {
        move |p: &PageDesc| Page {
            title: p.title,
            slot,
            params: p.params,
        }
    };
    let mut v: Vec<Page> = desc.pages.iter().map(page(Slot::Instrument)).collect();
    let host = host_pages(desc);
    let (settings, env) = match host.split_last() {
        Some((last, rest)) => (Some(last), rest),
        None => (None, &[][..]),
    };
    v.extend(env.iter().map(|p| page(Slot::Host)(p)));
    for (i, d) in seqs.iter().enumerate() {
        match d {
            Some(d) => v.extend(d.pages.iter().map(page(Slot::Sequencer(i as u8)))),
            None => v.push(Page {
                title: SEQ_EMPTY[i],
                slot: Slot::Sequencer(i as u8),
                params: &[],
            }),
        }
    }
    for (i, d) in fx.iter().enumerate() {
        if let Some(d) = d {
            v.extend(d.pages.iter().map(page(FX_SLOT[i])));
        }
    }
    for (i, d) in mods.iter().enumerate() {
        if let (Some(d), true) = (d, on[i]) {
            v.extend(d.pages.iter().map(page(Slot::Modulator(i as u8))));
        }
    }
    v.push(page(Slot::Host)(&SONG_PAGE));
    v.extend(settings.map(|p| page(Slot::Host)(p)));
    for (i, on) in on.iter().enumerate() {
        if *on && mods[i].is_some() {
            v.push(page(Slot::Host)(&ROUTING_PAGES[i]));
        }
    }
    for (i, d) in fx.iter().enumerate() {
        if d.is_none() {
            v.push(Page {
                title: FX_EMPTY[i],
                slot: FX_SLOT[i],
                params: &[],
            });
        }
    }
    for (i, d) in mods.iter().enumerate() {
        if d.is_none() {
            v.push(Page {
                title: MOD_EMPTY[i],
                slot: Slot::Modulator(i as u8),
                params: &[],
            });
        }
    }
    v
}

/// The blank page of an empty slot (effect, sequencer or modulator).
pub fn is_blank(p: &Page) -> bool {
    p.params.is_empty()
}

/// Which modulator's ROUTING page is this (the host's TARGET/DEPTH strips)?
pub fn is_routing(p: &Page) -> Option<usize> {
    let first = *p.params.first()? as usize;
    (p.slot == Slot::Host)
        .then(|| (0..MODS).find(|&i| mod_target(i) == first))
        .flatten()
}

/// Is this the host's SETTINGS page?
pub fn is_settings(p: &Page) -> bool {
    p.slot == Slot::Host && p.params.first() == Some(&(MODE as u8))
}

/// Is this the host's SONG page (tempo, key, scale)?
pub fn is_song(p: &Page) -> bool {
    p.slot == Slot::Host && p.params.first() == Some(&(TEMPO as u8))
}

/// Is this the host's ENV page (the one shift turns into SETTINGS)?
pub fn is_env(p: &Page) -> bool {
    p.slot == Slot::Host && p.params.first() == Some(&(oqo_engine::host_params::ENV_ATTACK as u8))
}

/// The number row key as its digit.
pub fn digit(k: Key) -> Option<u8> {
    Some(match k {
        Key::Digit0 => 0,
        Key::Digit1 => 1,
        Key::Digit2 => 2,
        Key::Digit3 => 3,
        Key::Digit4 => 4,
        Key::Digit5 => 5,
        Key::Digit6 => 6,
        Key::Digit7 => 7,
        Key::Digit8 => 8,
        Key::Digit9 => 9,
        _ => return None,
    })
}

fn fx_i(slot: Slot) -> usize {
    match slot {
        Slot::Colour => 0,
        Slot::Space => 1,
        _ => 2,
    }
}

/// What a finger is doing: driving a strip, pointing at a param for the modulation
/// shortcut (it sets nothing), or steering the target picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Strip,
    Assign,
    Picker,
}

#[derive(Clone, Copy, Debug)]
struct Finger {
    id: u32,
    slot: Slot,
    param: u16,
    last_y: f32,
    role: Role,
}

/// How the target picker maps the trackpad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerMode {
    /// A 2D map of the track: modules across, params down, the pad absolute over it.
    Map,
    /// One strip, relative, through the params in page order.
    List,
}

/// The open picker: which modulator, which finger, and (list mode) where in the list.
#[derive(Clone, Copy, Debug)]
pub struct Picker {
    pub modulator: usize,
    finger: u32,
    /// List mode: position in `0..=table.len()` (fractional between clicks).
    acc: f32,
}

/// Held keys → note ids, so key-up releases exactly the note that key started.
#[derive(Clone, Copy, Debug)]
struct HeldNote {
    key: Key,
    id: NoteId,
}

#[derive(Clone)]
pub struct Session {
    pub desc: &'static ModuleDesc,
    pub seqs: SeqDescs,
    /// Colour, space, glue.
    pub fx: FxDescs,
    pub pages: Vec<Page>,
    /// The page ←/→ is on (an index into `pages`); [`Session::page`] is what is shown.
    pub page: usize,
    pub scale: Scale,
    /// Base values, normalised (what the strips set; stepped-relative params
    /// keep a fractional accumulator here).
    pub norm: Vec<f32>,
    pub host_norm: Vec<f32>,
    /// Base values of the sequencer slots' params.
    pub seq_norm: [Vec<f32>; 2],
    /// Base values of the effect slots' params.
    pub fx_norm: [Vec<f32>; 3],
    /// Base values of the modulator slots' params.
    pub mod_norm: [Vec<f32>; MODS],
    pub mods: ModDescs,
    /// Modulators whose pages exist: a slot joins when the shortcut or the picker first
    /// aims it, and stays (OFF unplugs it, the pages stay).
    pub mod_on: [bool; MODS],
    /// What each modulator's TARGET choices mean (the engine builds the same tables).
    pub tables: [Vec<Target>; MODS],
    pub picker: Option<Picker>,
    pub picker_mode: PickerMode,
    rng: u64,
    sent: Vec<f32>,
    host_sent: Vec<f32>,
    seq_sent: [Vec<f32>; 2],
    mod_sent: [Vec<f32>; MODS],
    fx_sent: [Vec<f32>; 3],
    /// Sample rate modules built for a live swap are created at (set by whoever owns the
    /// audio: live start-up, replay).
    pub sample_rate: f32,
    /// Tap-tempo: recent tap times.
    taps: Vec<Nanos>,
    /// Where the held click (Space) went, so its release goes there too.
    click: Option<Slot>,
    /// Does the trackpad belong to oqo (Esc toggles)?
    pub captured: bool,
    /// cmd-q seen.
    pub quit: bool,
    pub held_notes: Vec<Key>,
    notes: Vec<HeldNote>,
    next_id: u64,
    /// All keys held (display).
    pub held: Vec<Key>,
    pub touches: Vec<Touch>,
    /// Modulator page keys (7/8/9) held and used as the shortcut (a touch went with them):
    /// their release must not turn the page.
    mod_used: [bool; MODS],
    /// Contacts the palm filter is ignoring right now (the screen shows them dimly).
    pub ignored: Vec<Touch>,
    pub palm: Palm,
    /// When a note key last went down (palm filter, `keys` mode).
    last_note_key: Option<Nanos>,
    fingers: Vec<Finger>,
    /// Strips (0..4) a finger is on right now.
    pub strip_active: [bool; STRIPS],
    /// Stepped param crossed a step, or a param with detents caught one (haptic click), counted.
    pub clicks: u64,
    /// The detent each param with [`oqo_module::Detents`] is on, to click when one is caught.
    detent_at: Vec<(Slot, u16, Option<usize>)>,
    pub last_t: Nanos,
    pub n_touch_frames: u64,
    pub n_keys: u64,
}

impl Session {
    pub fn new(desc: &'static ModuleDesc) -> Self {
        Self::with_sequencers(desc, [None, None])
    }

    pub fn with_sequencers(desc: &'static ModuleDesc, seqs: SeqDescs) -> Self {
        Self::with_track(desc, seqs, [None; MODS])
    }

    pub fn with_track(desc: &'static ModuleDesc, seqs: SeqDescs, mods: ModDescs) -> Self {
        let norm: Vec<f32> = desc.params.iter().map(ParamDesc::default_norm).collect();
        let host_norm = defaults_norm(desc);
        let seq_norm: [Vec<f32>; 2] = std::array::from_fn(|i| {
            seqs[i].map_or(Vec::new(), |d| {
                d.params.iter().map(ParamDesc::default_norm).collect()
            })
        });
        let mod_norm: [Vec<f32>; MODS] = std::array::from_fn(|i| {
            mods[i].map_or(Vec::new(), |d| {
                d.params.iter().map(ParamDesc::default_norm).collect()
            })
        });
        let m = Modules {
            inst: desc,
            seqs,
            fx: [None; 3],
            mods,
        };
        Self {
            desc,
            seqs,
            fx: [None; 3],
            fx_norm: [Vec::new(), Vec::new(), Vec::new()],
            fx_sent: [Vec::new(), Vec::new(), Vec::new()],
            sample_rate: 48_000.0,
            pages: pages_of(desc, seqs),
            mods,
            mod_on: [false; MODS],
            tables: std::array::from_fn(|j| targets(&m, j)),
            picker: None,
            picker_mode: PickerMode::Map,
            rng: 0x2545_F491_4F6C_DD1D,
            mod_sent: mod_norm.clone(),
            mod_norm,
            page: 0,
            scale: DEFAULT_SCALE,
            sent: norm.clone(),
            host_sent: host_norm.clone(),
            seq_sent: seq_norm.clone(),
            seq_norm,
            taps: Vec::new(),
            click: None,
            norm,
            host_norm,
            captured: true,
            quit: false,
            held_notes: Vec::new(),
            notes: Vec::new(),
            next_id: 1,
            held: Vec::new(),
            touches: Vec::new(),
            mod_used: [false; MODS],
            ignored: Vec::new(),
            palm: Palm::new(PalmMode::default()),
            last_note_key: None,
            fingers: Vec::new(),
            strip_active: [false; STRIPS],
            clicks: 0,
            detent_at: Vec::new(),
            last_t: Nanos(0),
            n_touch_frames: 0,
            n_keys: 0,
        }
    }

    /// The same session with modules in the effect slots (colour, space, glue).
    pub fn with_fx(mut self, fx: FxDescs) -> Self {
        self.fx = fx;
        for i in 0..3 {
            self.fx_norm[i] = fx[i].map_or(Vec::new(), |d| {
                d.params.iter().map(ParamDesc::default_norm).collect()
            });
            self.fx_sent[i] = self.fx_norm[i].clone();
        }
        self.rebuild();
        self
    }

    /// The track's modules as descriptors.
    pub fn modules(&self) -> Modules<'static> {
        Modules {
            inst: self.desc,
            seqs: self.seqs,
            fx: self.fx,
            mods: self.mods,
        }
    }

    /// Pages and target tables after the modules changed.
    fn rebuild(&mut self) {
        let m = self.modules();
        self.tables = std::array::from_fn(|j| targets(&m, j));
        self.pages = pages_of_track(self.desc, self.seqs, self.fx, self.mods, self.mod_on);
        self.page = self.page.min(self.pages.len() - 1);
    }

    /// Commands every run starts with (the session is the source of truth for the scale).
    pub fn start(&self) -> Vec<Command> {
        vec![Command::SetScale(self.scale)]
    }

    /// Index of the ENV page, if the module has one.
    fn env_index(&self) -> Option<usize> {
        self.pages.iter().position(is_env)
    }

    /// Indices (into `pages`) that ←/→ cycles through: everything except SONG
    /// and, when it is the shift layer of an ENV page, SETTINGS.
    pub fn ring(&self) -> Vec<usize> {
        let has_env = self.env_index().is_some();
        (0..self.pages.len())
            .filter(|&i| {
                let p = &self.pages[i];
                !is_song(p)
                    && is_routing(p).is_none()
                    && !is_blank(p)
                    && !(has_env && is_settings(p))
            })
            .collect()
    }

    fn settings_index(&self) -> Option<usize> {
        self.pages.iter().position(is_settings)
    }

    /// Index of modulator `m`'s ROUTING page, if it is on.
    pub fn routing_index(&self, m: usize) -> Option<usize> {
        self.pages.iter().position(|p| is_routing(p) == Some(m))
    }

    /// Index of modulator `m`'s first page, if it is on.
    pub fn mod_page_index(&self, m: usize) -> Option<usize> {
        self.pages
            .iter()
            .position(|p| p.slot == Slot::Modulator(m as u8))
    }

    pub fn ring_len(&self) -> usize {
        self.ring().len()
    }

    /// Index (into `pages`) of the page shown: the current one, or SETTINGS while
    /// shift is held on the ENV page.
    pub fn shown(&self) -> usize {
        let cur = &self.pages[self.page];
        if self.shift() {
            if is_env(cur)
                && let Some(i) = self.settings_index()
            {
                return i;
            }
            if let Slot::Modulator(m) = cur.slot
                && let Some(i) = self.routing_index(m as usize)
            {
                return i;
            }
        }
        self.page
    }

    pub fn page(&self) -> &Page {
        &self.pages[self.shown()]
    }

    /// The param (descriptor, base norm) on strip `i` of the current page.
    pub fn strip(&self, i: usize) -> Option<(&'static ParamDesc, f32)> {
        let pg = self.page();
        let idx = *pg.params.get(i)? as u16;
        Some((self.desc_of(pg.slot, idx), self.base_norm(pg.slot, idx)))
    }

    fn base_norm(&self, slot: Slot, param: u16) -> f32 {
        let p = param as usize;
        match slot {
            Slot::Host => self.host_norm[p],
            Slot::Sequencer(i) => self.seq_norm[i as usize & 1][p],
            Slot::Modulator(i) => self.mod_norm[(i as usize).min(MODS - 1)][p],
            Slot::Colour | Slot::Space | Slot::Master => self.fx_norm[fx_i(slot)][p],
            _ => self.norm[p],
        }
    }

    fn bank(&mut self, slot: Slot) -> (&mut Vec<f32>, &mut Vec<f32>) {
        match slot {
            Slot::Host => (&mut self.host_norm, &mut self.host_sent),
            Slot::Sequencer(i) => (
                &mut self.seq_norm[i as usize & 1],
                &mut self.seq_sent[i as usize & 1],
            ),
            Slot::Modulator(i) => {
                let i = (i as usize).min(MODS - 1);
                (&mut self.mod_norm[i], &mut self.mod_sent[i])
            }
            Slot::Colour | Slot::Space | Slot::Master => {
                let i = fx_i(slot);
                (&mut self.fx_norm[i], &mut self.fx_sent[i])
            }
            _ => (&mut self.norm, &mut self.sent),
        }
    }

    fn desc_of(&self, slot: Slot, param: u16) -> &'static ParamDesc {
        match slot {
            Slot::Host => &HOST_PARAMS[param as usize],
            Slot::Sequencer(i) => {
                &self.seqs[i as usize & 1]
                    .expect("page of an empty slot")
                    .params[param as usize]
            }
            Slot::Modulator(i) => {
                &self.mods[(i as usize).min(MODS - 1)]
                    .expect("page of an empty modulator slot")
                    .params[param as usize]
            }
            Slot::Colour | Slot::Space | Slot::Master => {
                &self.fx[fx_i(slot)]
                    .expect("page of an empty effect slot")
                    .params[param as usize]
            }
            _ => &self.desc.params[param as usize],
        }
    }

    pub fn feed(&mut self, ev: &InputEvent, out: &mut Vec<Command>) {
        self.last_t = ev.t();
        match ev {
            InputEvent::Key(k) => self.key(k.key, k.down, out),
            InputEvent::Touch(f) => self.touch(f, out),
        }
    }

    // ------------------------------------------------------------ keys

    fn mods(&self) -> Mods {
        let has = |a: Key, b: Key| self.held.contains(&a) || self.held.contains(&b);
        let mut m = 0;
        if has(Key::LeftControl, Key::RightControl) {
            m |= Mods::CTRL;
        }
        if has(Key::LeftOption, Key::RightOption) {
            m |= Mods::OPT;
        }
        Mods(m)
    }

    fn cmd_held(&self) -> bool {
        self.held.contains(&Key::LeftCommand) || self.held.contains(&Key::RightCommand)
    }

    fn key(&mut self, key: Key, down: bool, out: &mut Vec<Command>) {
        if key.is_reserved() {
            return; // Caps Lock / F13 belong to Ed's text-completion remap
        }
        let was_down = self.held.contains(&key);
        self.held.retain(|&h| h != key);
        if down {
            self.held.push(key);
        }
        if down == was_down {
            return; // repeat / duplicate
        }
        self.n_keys += 1;
        if !down {
            if key == Key::Space
                && let Some(slot) = self.click.take()
            {
                out.push(Command::Action {
                    track: 0,
                    slot,
                    phase: ActionPhase::Release,
                    at: None,
                });
            }
            if let Some(n) = digit(key) {
                self.number_up(n);
            }
            self.note_off(key, out);
            return;
        }
        match key {
            Key::LeftCommand | Key::RightCommand => {
                // macOS swallows key-ups while cmd is held: don't leave notes hanging
                self.release_all(out);
            }
            Key::Q if self.cmd_held() => {
                self.quit = true;
                self.release_all(out);
            }
            Key::Escape => {
                self.captured = !self.captured;
                self.fingers.clear();
                self.picker = None;
                self.strip_active = [false; STRIPS];
            }
            Key::Left | Key::Right if is_routing(&self.pages[self.page]).is_some() => {
                // off the ROUTING page, back to the modulator's own pages
                let m = is_routing(&self.pages[self.page]).unwrap_or(0);
                self.page = self.mod_page_index(m).unwrap_or(self.page);
            }
            Key::Left | Key::Right => {
                let ring = self.ring();
                let n = ring.len();
                // from a page outside the ring (SONG) the ring is re-entered at an end
                self.page = match ring.iter().position(|&i| i == self.page) {
                    Some(cur) if key == Key::Right => ring[(cur + 1) % n],
                    Some(cur) => ring[(cur + n - 1) % n],
                    None if key == Key::Right => ring[0],
                    None => ring[n - 1],
                };
            }
            Key::Equal if !self.cmd_held() => self.cycle(1, out),
            Key::Minus if !self.cmd_held() => self.cycle(-1, out),
            k if !self.cmd_held() && digit(k).is_some() => self.number_down(digit(k).unwrap_or(0)),
            Key::Space if self.picker.is_some() => self.pick_random(out),
            Key::Grave => {
                self.picker_mode = match self.picker_mode {
                    PickerMode::Map => PickerMode::List,
                    PickerMode::List => PickerMode::Map,
                };
                if let Some(m) = self.picker.map(|p| p.modulator) {
                    let c = self.list_pos(m) as f32;
                    if let Some(p) = self.picker.as_mut() {
                        p.acc = c;
                    }
                }
            }
            Key::Space => {
                let slot = match self.pages[self.page].slot {
                    s @ (Slot::Sequencer(_) | Slot::Modulator(_))
                        if !is_blank(&self.pages[self.page]) =>
                    {
                        s
                    }
                    _ => Slot::Instrument,
                };
                self.click = Some(slot);
                out.push(Command::Action {
                    track: 0,
                    slot,
                    phase: ActionPhase::Press,
                    at: None,
                });
            }
            Key::Tab => self.tap(out),
            Key::Backspace => self.reset_page(out),
            _ if self.cmd_held() => {}
            _ => self.note_on(key, out),
        }
    }

    /// Tap tempo: the mean of the last (up to 4) intervals between taps, taps
    /// more than 2 s apart start over. Pure in the event times, so replays agree.
    fn tap(&mut self, out: &mut Vec<Command>) {
        let t = self.last_t;
        if self
            .taps
            .last()
            .is_some_and(|l| t.0.saturating_sub(l.0) > 2_000_000_000)
        {
            self.taps.clear();
        }
        self.taps.push(t);
        if self.taps.len() > 5 {
            self.taps.remove(0);
        }
        if self.taps.len() >= 2 {
            let span = (self.taps[self.taps.len() - 1].0 - self.taps[0].0) as f64 / 1e9;
            let bpm = 60.0 / (span / (self.taps.len() - 1) as f64);
            let bpm = bpm.round().clamp(40.0, 240.0) as f32;
            self.set_norm(
                Slot::Host,
                TEMPO as u16,
                HOST_PARAMS[TEMPO].to_norm(bpm),
                out,
            );
        }
    }

    pub fn shift(&self) -> bool {
        self.held.contains(&Key::LeftShift) || self.held.contains(&Key::RightShift)
    }

    fn degree_of(&self, key: Key) -> Option<i16> {
        let (row, col) = key.grid_position()?;
        if row == 0 {
            return None; // the number row is not a note row
        }
        let r = 3 - row as i16; // Z row = 0
        let c = col as i16;
        let layout = match self.desc.kind {
            Kind::Voiced { keys, .. } | Kind::Raw { keys } => keys,
            _ => KeyLayout::Isomorphic,
        };
        match layout {
            KeyLayout::Pads { cols, rows } => {
                (c < cols as i16 && r < rows as i16).then_some(r * cols as i16 + c)
            }
            _ => Some(c + 3 * r),
        }
    }

    fn note_on(&mut self, key: Key, out: &mut Vec<Command>) {
        let Some(degree) = self.degree_of(key) else {
            return;
        };
        self.last_note_key = Some(self.last_t);
        let id = NoteId(self.next_id);
        self.next_id += 1;
        self.notes.push(HeldNote { key, id });
        self.held_notes.push(key);
        out.push(Command::Note {
            track: 0,
            msg: NoteMsg::On {
                id,
                degree,
                chroma: 0,
                velocity: 1.0,
                mods: self.mods(),
            },
            at: None,
        });
    }

    fn note_off(&mut self, key: Key, out: &mut Vec<Command>) {
        if let Some(i) = self.notes.iter().position(|n| n.key == key) {
            let n = self.notes.remove(i);
            self.held_notes.retain(|&k| k != key);
            out.push(Command::Note {
                track: 0,
                msg: NoteMsg::Off { id: n.id },
                at: None,
            });
        }
    }

    fn release_all(&mut self, out: &mut Vec<Command>) {
        for n in std::mem::take(&mut self.notes) {
            out.push(Command::Note {
                track: 0,
                msg: NoteMsg::Off { id: n.id },
                at: None,
            });
        }
        self.held_notes.clear();
    }

    fn reset_page(&mut self, out: &mut Vec<Command>) {
        let pg = *self.page();
        for &i in pg.params {
            let d = self.desc_of(pg.slot, i as u16);
            self.set_norm(pg.slot, i as u16, d.default_norm(), out);
        }
    }

    // ------------------------------------------------------------ touch

    fn set_norm(&mut self, slot: Slot, param: u16, norm: f32, out: &mut Vec<Command>) {
        let d = self.desc_of(slot, param);
        self.bank(slot).0[param as usize] = norm;
        // stepped params send the quantised value, and only when the step changes
        let q = match d.kind {
            ParamKind::Stepped { labels } => {
                let n = labels.len().max(2) as f32 - 1.0;
                (norm.clamp(0.0, 1.0) * n).round() / n
            }
            _ => norm,
        };
        // a detent caught (entering one, or moving to the next) clicks, even between sends
        let hit = d.detents.map(|dt| {
            let tempo = HOST_PARAMS[TEMPO].to_plain(self.host_norm[TEMPO]);
            dt.find(d.to_plain(norm), tempo)
        });
        if let Some(now) = hit {
            let at = self
                .detent_at
                .iter()
                .position(|(s, p, _)| *s == slot && *p == param);
            let before = at.and_then(|i| self.detent_at[i].2);
            match at {
                Some(i) => self.detent_at[i].2 = now,
                None => self.detent_at.push((slot, param, now)),
            }
            if now.is_some() && now != before {
                self.clicks += 1;
            }
        }
        let sent = self.bank(slot).1;
        if sent[param as usize] == q {
            return;
        }
        sent[param as usize] = q;
        if matches!(d.kind, ParamKind::Stepped { .. }) {
            self.clicks += 1;
        }
        out.push(Command::SetParam {
            addr: ParamAddr {
                track: 0,
                slot,
                param,
            },
            norm: q,
            at: None,
        });
        if slot == Slot::Host && (param as usize == KEY || param as usize == SCALE) {
            let idx = |i: usize| HOST_PARAMS[i].to_plain(self.host_norm[i]).round() as usize;
            self.scale = song_scale(idx(KEY), idx(SCALE));
        }
    }

    fn touch(&mut self, f: &TouchFrame, out: &mut Vec<Command>) {
        self.n_touch_frames += 1;
        let live: Vec<Touch> = f
            .touches
            .iter()
            .filter(|t| t.phase != TouchPhase::Ended)
            .copied()
            .collect();
        (self.touches, self.ignored) = self.palm.filter(&live, f.t, self.last_note_key);
        self.strip_active = [false; STRIPS];
        if !self.captured {
            self.fingers.clear();
            self.picker = None;
            return;
        }
        let live: Vec<Touch> = self.touches.clone();
        let mut next: Vec<Finger> = Vec::with_capacity(live.len());
        for t in &live {
            let prev = self.fingers.iter().find(|k| k.id == t.id).copied();
            match prev {
                Some(k) if k.role == Role::Assign => {
                    next.push(Finger { last_y: t.y, ..k });
                    continue;
                }
                Some(k) if k.role == Role::Picker => {
                    self.picker_move(t, k.last_y, out);
                    next.push(Finger { last_y: t.y, ..k });
                    continue;
                }
                Some(_) => {}
                None => {
                    // a new finger on a strip: the modulation shortcut, or the picker
                    let z = ((t.x * STRIPS as f32) as usize).min(STRIPS - 1);
                    let pg = *self.page();
                    if let Some(&p) = pg.params.get(z) {
                        let role = if let Some(m) = self.assign_key() {
                            self.mod_used[m] = true;
                            self.assign(m, pg.slot, p as u16, out);
                            Some(Role::Assign)
                        } else if let (Some(m), 0) = (is_routing(&pg), z) {
                            self.open_picker(m, t, out);
                            Some(Role::Picker)
                        } else {
                            None
                        };
                        if let Some(role) = role {
                            next.push(Finger {
                                id: t.id,
                                slot: pg.slot,
                                param: p as u16,
                                last_y: t.y,
                                role,
                            });
                            continue;
                        }
                    }
                }
            }
            // the strip is chosen at touch-down by x, and the param it drives
            // stays that one even if the page turns or the finger drifts
            let (zone, slot, param) = match prev {
                Some(k) => (self.zone_of(k.slot, k.param), k.slot, k.param),
                None => {
                    let z = ((t.x * STRIPS as f32) as usize).min(STRIPS - 1);
                    let pg = self.page();
                    match pg.params.get(z) {
                        Some(&p) => (Some(z), pg.slot, p as u16),
                        None => continue, // no param under this strip on this page
                    }
                }
            };
            if let Some(z) = zone {
                self.strip_active[z] = true;
            }
            let d = self.desc_of(slot, param);
            let cur = self.base_norm(slot, param);
            let relative = match d.kind {
                ParamKind::Cyclic { .. } => true,
                ParamKind::Stepped { labels } => labels.len() > 8,
                _ => false,
            };
            let v = ((t.y - Y_LO) / (Y_HI - Y_LO)).clamp(0.0, 1.0);
            let new = if relative {
                match prev {
                    Some(k) => {
                        let x = cur + (t.y - k.last_y) * REL_GAIN;
                        if d.is_cyclic() {
                            x.rem_euclid(1.0)
                        } else {
                            x.clamp(0.0, 1.0)
                        }
                    }
                    None => cur, // relative: no jump on touch-down
                }
            } else {
                match d.kind {
                    ParamKind::Stepped { labels } => {
                        // n <= 8 zones across the strip
                        let n = labels.len();
                        let i = ((v * n as f32) as usize).min(n - 1);
                        i as f32 / (n - 1) as f32
                    }
                    _ => v,
                }
            };
            if new != cur {
                self.set_norm(slot, param, new, out);
            }
            next.push(Finger {
                id: t.id,
                slot,
                param,
                last_y: t.y,
                role: Role::Strip,
            });
        }
        // lifting the picker's finger closes it: the target it was on is the choice
        if let Some(pk) = self.picker
            && !next
                .iter()
                .any(|f| f.id == pk.finger && f.role == Role::Picker)
        {
            self.picker = None;
        }
        self.fingers = next;
    }

    // ------------------------------------------------------------ swapping modules

    /// The pages (indices) a number key leads to: the key belongs to a slot, never to what
    /// is loaded in it, so the numbers do not shift. 1 shape, 2 play, 3 instrument, 4 ENV (or
    /// SETTINGS where the module has no host envelope), 5 colour, 6 space, 7/8/9 the
    /// modulators, 0 SONG, shift+0 the master's glue. An instrument or modulator with several
    /// pages answers to the same key for all of them.
    pub fn number_pages(&self, n: u8, shift: bool) -> Vec<usize> {
        let of = |f: &dyn Fn(&Page) -> bool| -> Vec<usize> {
            (0..self.pages.len())
                .filter(|&i| f(&self.pages[i]))
                .collect()
        };
        match n {
            1 => of(&|p| p.slot == Slot::Sequencer(0)),
            2 => of(&|p| p.slot == Slot::Sequencer(1)),
            3 => of(&|p| p.slot == Slot::Instrument),
            4 => match self.env_index() {
                Some(i) => vec![i],
                None => self.settings_index().into_iter().collect(),
            },
            5 => of(&|p| p.slot == Slot::Colour),
            6 => of(&|p| p.slot == Slot::Space),
            7..=9 => of(&|p| p.slot == Slot::Modulator(n - 7)),
            _ if shift => of(&|p| p.slot == Slot::Master),
            _ => of(&is_song),
        }
    }

    /// Goes to the page of number key `n`; the same key again steps through the slot's pages.
    fn goto_number(&mut self, n: u8) {
        if let 7..=9 = n {
            let m = (n - 7) as usize;
            if self.mods[m].is_some() {
                self.join(m); // a filled modulator slot has its pages as soon as you go there
            }
        }
        let set = self.number_pages(n, self.shift());
        let Some(&first) = set.first() else {
            return;
        };
        self.page = match set.iter().position(|&i| i == self.page) {
            Some(k) => set[(k + 1) % set.len()],
            None => first,
        };
    }

    /// A number key went down. 1-6 and 0 go to their page at once. 7/8/9 wait: held with a
    /// touch on a strip they aim that modulator there (the touch needs the page you are on),
    /// and only a tap with no touch goes to the page, on release.
    fn number_down(&mut self, n: u8) {
        match n {
            7..=9 => self.mod_used[(n - 7) as usize] = false,
            _ => self.goto_number(n),
        }
    }

    fn number_up(&mut self, n: u8) {
        if let 7..=9 = n
            && !self.mod_used[(n - 7) as usize]
            && self.captured
        {
            self.goto_number(n);
        }
    }

    /// The slot the current page belongs to (ENV is the instrument's); `None` on SONG,
    /// SETTINGS and ROUTING.
    fn page_slot(&self) -> Option<Slot> {
        let pg = &self.pages[self.page];
        match pg.slot {
            Slot::Host if is_env(pg) => Some(Slot::Instrument),
            Slot::Host => None,
            Slot::Sequencer(_) | Slot::Modulator(_) if is_blank(pg) => None, // the picker's (M7)
            s => Some(s),
        }
    }

    /// `=` / `-`: the module in the current page's slot becomes the next / previous one
    /// that fits it. Instruments, sequencers and modulators cycle among their own kind;
    /// effects cycle through the effects for the slot with empty (bypass) first.
    fn cycle(&mut self, dir: i32, out: &mut Vec<Command>) {
        let Some(slot) = self.page_slot() else {
            return;
        };
        let fits = |e: &&ModuleEntry| match (slot, e.desc.kind) {
            (Slot::Instrument, Kind::Voiced { .. }) => true,
            (Slot::Sequencer(_), Kind::Sequencer) => true,
            (Slot::Modulator(_), Kind::Modulator { .. }) => true,
            (Slot::Colour, Kind::Effect { slot: s }) => s == EffectSlot::Colour,
            (Slot::Space, Kind::Effect { slot: s }) => s == EffectSlot::Space,
            (Slot::Master, Kind::Effect { slot: s }) => s == EffectSlot::Glue,
            _ => false,
        };
        let mut cands: Vec<Option<&'static ModuleEntry>> = Vec::new();
        if matches!(slot, Slot::Colour | Slot::Space | Slot::Master) {
            cands.push(None);
        }
        cands.extend(oqo_modules::REGISTRY.iter().copied().filter(fits).map(Some));
        let cur = self.modules().desc_of(slot).map(|d| d.id);
        let at = cands
            .iter()
            .position(|c| c.map(|e| e.desc.id) == cur)
            .unwrap_or(0);
        let next = (at as i32 + dir).rem_euclid(cands.len() as i32) as usize;
        if next != at {
            self.swap_slot(slot, cands[next], out);
        }
    }

    /// Puts `entry` (or nothing, for an effect or sequencer slot) into `slot`: builds the
    /// module here (control thread), carries the params across by id, keeps every
    /// modulator on a target that still exists, rebuilds the pages, and sends the
    /// command. The engine makes the same remap with the same descriptors.
    pub fn swap_slot(
        &mut self,
        slot: Slot,
        entry: Option<&'static ModuleEntry>,
        out: &mut Vec<Command>,
    ) {
        let old = self.modules();
        let old_desc = old.desc_of(slot);
        let Some(norm_old) = (match slot {
            Slot::Instrument => Some(self.norm.clone()),
            Slot::Sequencer(i) if i < 2 => Some(self.seq_norm[i as usize].clone()),
            Slot::Colour | Slot::Space | Slot::Master => Some(self.fx_norm[fx_i(slot)].clone()),
            Slot::Modulator(i) if (i as usize) < MODS => Some(self.mod_norm[i as usize].clone()),
            _ => None,
        }) else {
            return;
        };
        // the params of the new module: same id keeps its (plain) value
        let carried: Vec<f32> = match entry {
            Some(e) => e
                .desc
                .params
                .iter()
                .map(|d| {
                    old_desc
                        .and_then(|od| {
                            od.params
                                .iter()
                                .position(|p| p.id == d.id)
                                .map(|k| (&od.params[k], norm_old[k]))
                        })
                        .map_or(d.default_norm(), |(od, n)| d.to_norm(od.to_plain(n)))
                })
                .collect(),
            None => Vec::new(),
        };
        match entry {
            Some(e) => {
                let module = (e.create)(&InitCtx {
                    sample_rate: self.sample_rate,
                    seed: slot_seed(slot, crate::TRACK_SEED),
                });
                let mut params_norm = [0.0; MAX_SWAP_PARAMS];
                for (a, b) in params_norm.iter_mut().zip(&carried) {
                    *a = *b;
                }
                out.push(Command::Swap {
                    track: 0,
                    slot,
                    desc: e.desc,
                    module,
                    params_norm,
                    at: None,
                });
            }
            None => out.push(Command::Clear {
                track: 0,
                slot,
                at: None,
            }),
        }
        // the session's own picture
        let new_desc = entry.map(|e| e.desc);
        match slot {
            Slot::Instrument => {
                if let Some(d) = new_desc {
                    self.desc = d;
                }
                self.sent = carried.clone();
                self.norm = carried;
            }
            Slot::Sequencer(i) => {
                self.seqs[i as usize] = new_desc;
                self.seq_sent[i as usize] = carried.clone();
                self.seq_norm[i as usize] = carried;
            }
            Slot::Colour | Slot::Space | Slot::Master => {
                let i = fx_i(slot);
                self.fx[i] = new_desc;
                self.fx_sent[i] = carried.clone();
                self.fx_norm[i] = carried;
            }
            Slot::Modulator(i) => {
                if let Some(d) = new_desc {
                    self.mods[i as usize] = Some(d);
                }
                self.mod_sent[i as usize] = carried.clone();
                self.mod_norm[i as usize] = carried;
            }
            _ => {}
        }
        // modulators keep their targets where the param still exists (the engine does the same)
        let new = self.modules();
        for j in 0..MODS {
            let t = mod_target(j);
            let c = self.choice(j);
            let n = remap_choice(&old, &new, j, c);
            if n != c {
                let q = HOST_PARAMS[t].to_norm(n as f32);
                self.host_norm[t] = q;
                self.host_sent[t] = q;
            }
        }
        self.fingers.clear();
        self.picker = None;
        self.strip_active = [false; STRIPS];
        self.detent_at.clear();
        self.rebuild();
        // land on the slot's first page (an emptied slot is its blank page)
        if let Some(i) = self.pages.iter().position(|p| p.slot == slot) {
            self.page = i;
        }
    }

    // ------------------------------------------------------------ modulation

    /// The modulator (0..3) whose page key (7/8/9) is held: the shortcut is active.
    pub fn assign_key(&self) -> Option<usize> {
        self.held.iter().rev().find_map(|&k| {
            digit(k)
                .filter(|n| (7..=9).contains(n))
                .map(|n| (n - 7) as usize)
        })
    }

    /// Modulator `m`'s TARGET choice (0 = OFF) from its base value.
    pub fn choice(&self, m: usize) -> usize {
        let i = mod_target(m);
        HOST_PARAMS[i].to_plain(self.host_norm[i]).round() as usize
    }

    /// Modulator `m`'s DEPTH (`-1..=1`).
    pub fn depth(&self, m: usize) -> f32 {
        let i = mod_depth(m);
        HOST_PARAMS[i].to_plain(self.host_norm[i])
    }

    /// What modulator `m` is aimed at.
    pub fn target(&self, m: usize) -> Option<&Target> {
        self.choice(m)
            .checked_sub(1)
            .and_then(|k| self.tables[m].get(k))
    }

    /// The active modulators (on, aimed, depth not 0) that move `(slot, param)`.
    pub fn modulators_of(&self, slot: Slot, param: u16) -> Vec<usize> {
        (0..MODS)
            .filter(|&j| {
                self.mod_on[j]
                    && self.depth(j) != 0.0
                    && self
                        .target(j)
                        .is_some_and(|t| t.slot == slot && t.param == param)
            })
            .collect()
    }

    /// The picker's map for modulator `m`: columns of the modules it can aim at (the
    /// other modulators only once their pages exist).
    pub fn picker_columns(&self, m: usize) -> Vec<picker::Column> {
        let on = self.mod_on;
        picker::columns(&self.tables[m], |t| match t.slot {
            Slot::Modulator(i) => on[(i as usize).min(MODS - 1)],
            _ => true,
        })
    }

    /// The list picker's entries as TARGET choices: OFF, then every visible target in page order.
    pub fn list_choices(&self, m: usize) -> Vec<usize> {
        let on = self.mod_on;
        std::iter::once(0)
            .chain(
                self.tables[m]
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| match t.slot {
                        Slot::Modulator(i) => on[(i as usize).min(MODS - 1)],
                        _ => true,
                    })
                    .map(|(i, _)| i + 1),
            )
            .collect()
    }

    /// Where the current target sits in [`Session::list_choices`].
    pub fn list_pos(&self, m: usize) -> usize {
        let c = self.choice(m);
        self.list_choices(m)
            .iter()
            .position(|&x| x == c)
            .unwrap_or(0)
    }

    /// The tempo, in BPM.
    pub fn bpm(&self) -> f32 {
        HOST_PARAMS[TEMPO].to_plain(self.host_norm[TEMPO])
    }

    /// Base value (normalised) of a param on any page.
    pub fn base(&self, slot: Slot, param: u16) -> f32 {
        self.base_norm(slot, param)
    }

    /// The descriptor of a param on any page.
    pub fn param_desc(&self, slot: Slot, param: u16) -> &'static ParamDesc {
        self.desc_of(slot, param)
    }

    fn set_target(&mut self, m: usize, choice: usize, out: &mut Vec<Command>) {
        let i = mod_target(m);
        self.set_norm(
            Slot::Host,
            i as u16,
            HOST_PARAMS[i].to_norm(choice as f32),
            out,
        );
        let d = mod_depth(m);
        if choice > 0 && self.host_norm[d] == HOST_PARAMS[d].default_norm() {
            // an aimed modulator with no depth would be silent: start with some
            self.set_norm(
                Slot::Host,
                d as u16,
                HOST_PARAMS[d].to_norm(DEFAULT_DEPTH),
                out,
            );
        }
    }

    /// The shortcut: modulator `m` now aims at `(slot, param)` (if the track allows it),
    /// its pages join the ring, and the screen lands on its ROUTING.
    fn assign(&mut self, m: usize, slot: Slot, param: u16, out: &mut Vec<Command>) {
        if self.mods[m].is_none() {
            return;
        }
        let choice = choice_of(&self.tables[m], slot, param);
        if choice == 0 {
            return; // not a target (stepped, a modulator that cannot be reached, SONG...)
        }
        self.set_target(m, choice, out);
        self.join(m);
        if let Some(i) = self.routing_index(m) {
            self.page = i;
        }
    }

    /// Modulator `m`'s pages appear.
    fn join(&mut self, m: usize) {
        if !self.mod_on[m] {
            self.mod_on[m] = true;
            self.rebuild();
        }
    }

    fn open_picker(&mut self, m: usize, t: &Touch, out: &mut Vec<Command>) {
        self.picker = Some(Picker {
            modulator: m,
            finger: t.id,
            acc: self.list_pos(m) as f32,
        });
        // the map is absolute: touching down already selects; the list is relative
        if self.picker_mode == PickerMode::Map {
            self.picker_move(t, t.y, out);
        }
    }

    fn picker_move(&mut self, t: &Touch, last_y: f32, out: &mut Vec<Command>) {
        let Some(mut pk) = self.picker else {
            return;
        };
        let m = pk.modulator;
        match self.picker_mode {
            PickerMode::Map => {
                if let Some(i) = picker::hit(&self.picker_columns(m), t.x, t.y)
                    && self.choice(m) != i + 1
                {
                    self.set_target(m, i + 1, out);
                }
            }
            PickerMode::List => {
                // up the pad = up the list; one click per entry
                let list = self.list_choices(m);
                let n = (list.len() - 1) as f32;
                pk.acc = (pk.acc - (t.y - last_y) * LIST_GAIN).clamp(0.0, n);
                self.picker = Some(pk);
                let c = list[pk.acc.round() as usize];
                if self.choice(m) != c {
                    self.set_target(m, c, out);
                }
            }
        }
    }

    /// Space while the picker is open: a random target (deterministic: a function of the log).
    fn pick_random(&mut self, out: &mut Vec<Command>) {
        let Some(m) = self.picker.map(|p| p.modulator) else {
            return;
        };
        let cols = self.picker_columns(m);
        let all: Vec<usize> = cols
            .iter()
            .flat_map(|c| c.entries.iter().copied())
            .collect();
        if all.is_empty() {
            return;
        }
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        let i = all[(self.rng >> 11) as usize % all.len()];
        self.set_target(m, i + 1, out);
        let pos = self.list_pos(m) as f32;
        if let Some(p) = self.picker.as_mut() {
            p.acc = pos;
        }
    }

    /// Which strip of the *current* page shows this param (for the display).
    fn zone_of(&self, slot: Slot, param: u16) -> Option<usize> {
        let pg = self.page();
        (pg.slot == slot)
            .then(|| pg.params.iter().position(|&p| p as u16 == param))
            .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oqo_engine::host_params::HOST_PARAMS;
    use oqo_io::TouchFrame;
    use oqo_module::{Curve, EnvPolicy, ModuleDesc, VoiceSpec};

    const LABELS4: [&str; 4] = ["A", "B", "C", "D"];
    const LABELS12: [&str; 12] = [
        "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12",
    ];
    static PARAMS: [ParamDesc; 4] = [
        ParamDesc::stepped("few", "FEW", &LABELS4, 0),
        ParamDesc::stepped("many", "MANY", &LABELS12, 0),
        ParamDesc::cyclic("ph", "PHASE", 360.0, oqo_module::Unit::None),
        ParamDesc::continuous(
            "c",
            "C",
            0.0,
            1.0,
            Curve::Linear,
            oqo_module::Unit::None,
            0.5,
        ),
    ];
    static DESC: ModuleDesc = ModuleDesc {
        about: "",
        id: "t",
        name: "T",
        kind: Kind::Voiced {
            spec: VoiceSpec {
                max_voices: 1,
                default_voices: 1,
                env: EnvPolicy::Host,
            },
            keys: KeyLayout::Isomorphic,
        },
        params: &PARAMS,
        pages: &[PageDesc {
            title: "P",
            params: &[0, 1, 2, 3],
        }],
        action: None,
        presets: &[],
        telemetry: &[],
    };

    fn frame(ms: u64, x: f32, y: f32, phase: TouchPhase) -> InputEvent {
        InputEvent::Touch(TouchFrame {
            t: Nanos(ms * 1_000_000),
            touches: vec![Touch {
                id: 1,
                phase,
                x,
                y,
                pressure: 1.0,
                size: 1.0,
                angle: 0.0,
                major: 1.0,
                minor: 1.0,
            }],
        })
    }

    fn set_values(out: &[Command], param: u16) -> Vec<f32> {
        out.iter()
            .filter_map(|c| match c {
                Command::SetParam { addr, norm, .. } if addr.param == param => Some(*norm),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn few_choices_are_absolute_zones_many_and_cyclic_are_relative() {
        let mut s = Session::new(&DESC);
        let mut out = Vec::new();
        // strip 0, 4 choices: position picks the zone, no relative drift
        for (i, y) in [0.1, 0.4, 0.6, 0.95].into_iter().enumerate() {
            let ph = if i == 0 {
                TouchPhase::Began
            } else {
                TouchPhase::Touching
            };
            s.feed(&frame(i as u64 * 8, 0.1, y, ph), &mut out);
        }
        s.feed(&frame(40, 0.1, 0.95, TouchPhase::Ended), &mut out);
        let few = set_values(&out, 0);
        // zones: y 0.1 -> A (default, not re-sent), 0.4 -> B, 0.6 -> C, 0.95 -> D
        assert_eq!(few, vec![1.0 / 3.0, 2.0 / 3.0, 1.0]);
        assert!(s.clicks >= 3);

        // strip 1, 12 choices: touch-down does not jump; motion moves relative, one command per step
        out.clear();
        s.feed(&frame(100, 0.35, 0.9, TouchPhase::Began), &mut out);
        assert!(set_values(&out, 1).is_empty(), "no jump on touch-down");
        for i in 1..=20 {
            s.feed(
                &frame(
                    100 + i * 8,
                    0.35,
                    0.9 - i as f32 * 0.02,
                    TouchPhase::Touching,
                ),
                &mut out,
            );
        }
        // moved down 0.4 pad heights x 1.4 gain: clamps at 0 (started at 0): nothing sent
        assert!(set_values(&out, 1).is_empty());
        s.feed(&frame(300, 0.35, 0.2, TouchPhase::Ended), &mut out);
        s.feed(&frame(310, 0.35, 0.2, TouchPhase::Began), &mut out);
        for i in 1..=10 {
            s.feed(
                &frame(
                    310 + i * 8,
                    0.35,
                    0.2 + i as f32 * 0.02,
                    TouchPhase::Touching,
                ),
                &mut out,
            );
        }
        let many = set_values(&out, 1);
        assert!(
            many.len() >= 2 && many.windows(2).all(|w| w[1] > w[0]),
            "{many:?}"
        );
        let n = 11.0;
        assert!(
            many.iter().all(|v| ((v * n).round() - v * n).abs() < 1e-4),
            "quantised"
        );

        // strip 2, cyclic: relative and wraps through the ends
        out.clear();
        s.feed(&frame(490, 0.35, 0.5, TouchPhase::Ended), &mut out);
        out.clear();
        s.feed(&frame(500, 0.6, 0.05, TouchPhase::Began), &mut out);
        for i in 1..=95 {
            s.feed(
                &frame(
                    500 + i * 8,
                    0.6,
                    0.05 + i as f32 * 0.01,
                    TouchPhase::Touching,
                ),
                &mut out,
            );
        }
        let ph = set_values(&out, 2);
        assert!(
            ph.iter().any(|&v| v > 0.5) && ph.last().unwrap() < &0.5,
            "wrapped: {ph:?}"
        );
    }

    static OWN: ModuleDesc = ModuleDesc {
        about: "",
        id: "own",
        name: "OWN",
        kind: Kind::Voiced {
            spec: VoiceSpec {
                max_voices: 1,
                default_voices: 1,
                env: EnvPolicy::Own,
            },
            keys: KeyLayout::Isomorphic,
        },
        params: &PARAMS,
        pages: &[PageDesc {
            title: "P",
            params: &[0, 1, 2, 3],
        }],
        action: None,
        presets: &[],
        telemetry: &[],
    };

    #[test]
    fn an_own_envelope_module_has_settings_minus_what_does_not_apply() {
        let mut s = Session::new(&OWN);
        // no ENV page; SETTINGS is an ordinary page, without a VOICES strip (one voice)
        let titles: Vec<_> = s.pages.iter().map(|p| p.title).collect();
        assert_eq!(
            titles,
            [
                "P", "SHAPE", "PLAY", "SONG", "SETTINGS", "COLOUR", "SPACE", "GLUE", "MOD 1",
                "MOD 2", "MOD 3"
            ]
        );
        assert_eq!(s.ring_len(), 2, "SONG is reached with 0 only");
        assert_eq!(s.pages[4].params.len(), 3);
        assert_eq!(
            s.number_pages(4, false),
            [4],
            "4 is SETTINGS without a host envelope"
        );
        let key = |k: Key| {
            InputEvent::Key(oqo_io::KeyEvent {
                t: Nanos(1),
                key: k,
                down: true,
            })
        };
        let mut out = Vec::new();
        s.feed(&key(Key::Right), &mut out);
        assert_eq!(s.page().title, "SETTINGS");
        s.feed(
            &InputEvent::Key(oqo_io::KeyEvent {
                t: Nanos(2),
                key: Key::Right,
                down: false,
            }),
            &mut out,
        );
        s.feed(&key(Key::Right), &mut out);
        assert_eq!(s.page().title, "P");
        // and a polyphonic Host module starts with VOICES at its default_voices
        let host = Session::new(&DESC);
        assert_eq!(host.host_norm[oqo_engine::host_params::VOICES], 0.0);
    }

    #[test]
    fn a_finger_keeps_its_param_when_the_page_turns() {
        let mut s = Session::new(oqo_mod_saw::ENTRY.desc);
        let mut out = Vec::new();
        s.feed(&frame(0, 0.1, 0.3, TouchPhase::Began), &mut out); // strip 0 = CUTOFF
        let key = |k: Key| {
            InputEvent::Key(oqo_io::KeyEvent {
                t: Nanos(1),
                key: k,
                down: true,
            })
        };
        s.feed(&key(Key::Right), &mut out); // page OSC: strip 0 would be DETUNE
        out.clear();
        s.feed(&frame(8, 0.1, 0.8, TouchPhase::Touching), &mut out);
        assert!(
            matches!(out.as_slice(), [Command::SetParam { addr, .. }] if addr.param == 0 && addr.slot == Slot::Instrument)
        );
        assert!(
            !s.strip_active[0],
            "cutoff is not on this page, so no strip lights"
        );
    }

    fn key_ev(ms: u64, k: Key, down: bool) -> InputEvent {
        InputEvent::Key(oqo_io::KeyEvent {
            t: Nanos(ms * 1_000_000),
            key: k,
            down,
        })
    }

    fn seq_session() -> Session {
        Session::with_sequencers(
            oqo_mod_saw::ENTRY.desc,
            [
                Some(oqo_mod_chord::ENTRY.desc),
                Some(oqo_mod_arp::ENTRY.desc),
            ],
        )
    }

    #[test]
    fn sequencer_pages_follow_env_and_song_hangs_off_shift() {
        let mut s = seq_session();
        let titles = |s: &Session| s.pages.iter().map(|p| p.title).collect::<Vec<_>>();
        assert_eq!(
            titles(&s),
            [
                "SOUND", "ENV", "CHORD", "ARP", "SONG", "SETTINGS", "COLOUR", "SPACE", "GLUE",
                "MOD 1", "MOD 2", "MOD 3"
            ]
        );
        // the ring skips SONG and SETTINGS
        assert_eq!(s.ring(), [0, 1, 2, 3]);
        // number keys: 1 shape, 2 play, 3 instrument, 4 ENV, 0 SONG; wherever you are
        for (key, title) in [
            (Key::Digit2, "ARP"),
            (Key::Digit1, "CHORD"),
            (Key::Digit4, "ENV"),
            (Key::Digit0, "SONG"),
            (Key::Digit3, "SOUND"),
        ] {
            let mut o = Vec::new();
            s.feed(&key_ev(1, key, true), &mut o);
            s.feed(&key_ev(2, key, false), &mut o);
            assert_eq!(s.page().title, title);
        }
        let mut out = Vec::new();
        let press = |s: &mut Session, out: &mut Vec<Command>, k: Key| {
            s.feed(&key_ev(1, k, true), out);
            s.feed(&key_ev(2, k, false), out);
        };
        for _ in 0..3 {
            press(&mut s, &mut out, Key::Right);
        }
        assert_eq!((s.page().title, s.page().slot), ("ARP", Slot::Sequencer(1)));
        press(&mut s, &mut out, Key::Right);
        assert_eq!(s.page().title, "SOUND", "the ring wraps");
        // 4 = ENV (SETTINGS while shift is held), 0 = SONG
        s.feed(&key_ev(3, Key::LeftShift, true), &mut out);
        press(&mut s, &mut out, Key::Digit4);
        assert_eq!(s.pages[s.page].title, "ENV");
        assert_eq!(s.page().title, "SETTINGS");
        s.feed(&key_ev(4, Key::LeftShift, false), &mut out);
        press(&mut s, &mut out, Key::Digit0);
        assert_eq!(s.pages[s.page].title, "SONG");
        // plain arrows re-enter the ring from SONG at either end
        press(&mut s, &mut out, Key::Left);
        assert_eq!(s.page().title, "ARP");
        // a strip on a sequencer page sends a SetParam for that slot
        out.clear();
        s.feed(&frame(0, 0.1, 0.1, TouchPhase::Began), &mut out);
        s.feed(&frame(8, 0.1, 0.9, TouchPhase::Touching), &mut out);
        assert!(matches!(
            out.last(),
            Some(Command::SetParam { addr, .. }) if addr.slot == Slot::Sequencer(1) && addr.param == 0
        ));
    }

    #[test]
    fn space_clicks_the_current_modules_action_and_releases_it() {
        let mut s = seq_session();
        let mut out = Vec::new();
        for _ in 0..3 {
            s.feed(&key_ev(1, Key::Right, true), &mut out);
            s.feed(&key_ev(2, Key::Right, false), &mut out);
        }
        out.clear();
        s.feed(&key_ev(10, Key::Space, true), &mut out);
        s.feed(&key_ev(20, Key::Space, false), &mut out);
        let want = [ActionPhase::Press, ActionPhase::Release];
        let got: Vec<_> = out
            .iter()
            .map(|c| match c {
                Command::Action { slot, phase, .. } => {
                    assert_eq!(*slot, Slot::Sequencer(1));
                    *phase
                }
                _ => panic!(),
            })
            .collect();
        assert_eq!(got, want);
    }

    #[test]
    fn tap_tempo_averages_the_intervals_and_restarts_after_a_pause() {
        let mut s = Session::new(&DESC);
        let mut out = Vec::new();
        let tempo = |out: &[Command]| {
            out.iter().rev().find_map(|c| match c {
                Command::SetParam { addr, norm, .. } if addr.param as usize == TEMPO => {
                    Some(HOST_PARAMS[TEMPO].to_plain(*norm))
                }
                _ => None,
            })
        };
        // four taps 0.48 s apart = 125 BPM; 0.4 s apart = 150
        for (i, ms) in [0u64, 480, 960, 1440].into_iter().enumerate() {
            s.feed(&key_ev(ms, Key::Tab, true), &mut out);
            s.feed(&key_ev(ms + 20, Key::Tab, false), &mut out);
            if i == 0 {
                assert_eq!(tempo(&out), None, "one tap is not a tempo");
            }
        }
        assert_eq!(tempo(&out).map(f32::round), Some(125.0));
        out.clear();
        for ms in [10_000u64, 10_400, 10_800] {
            s.feed(&key_ev(ms, Key::Tab, true), &mut out);
            s.feed(&key_ev(ms + 20, Key::Tab, false), &mut out);
        }
        assert_eq!(tempo(&out).map(f32::round), Some(150.0));
    }

    #[test]
    fn key_and_scale_strips_move_the_grid_scale() {
        let mut s = seq_session();
        let mut out = Vec::new();
        // SONG (0): strip 1 = KEY (12 choices, relative), strip 2 = SCALE (8, absolute zones)
        s.feed(&key_ev(2, Key::Digit0, true), &mut out);
        s.feed(&key_ev(3, Key::Digit0, false), &mut out);
        assert_eq!(s.page().title, "SONG");
        assert_eq!(s.scale, DEFAULT_SCALE);
        s.feed(&frame(10, 0.6, 0.06, TouchPhase::Began), &mut out); // SCALE zone 0 = MAJOR
        s.feed(&frame(18, 0.6, 0.06, TouchPhase::Touching), &mut out);
        assert_eq!(s.scale, song_scale(0, 0));
        assert_eq!(s.scale.len(), 7);
        s.feed(&frame(26, 0.6, 0.94, TouchPhase::Touching), &mut out); // last zone = CHROMATIC
        assert_eq!(s.scale.len(), 12);
    }
}
