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
//! The module picker: a slot's number key pressed again while you are on its page (5 then 5),
//! or a touch on an empty slot's page, lays the modules that fit the slot out as cards (plus
//! EMPTY where the slot may be empty) with the pad absolute over them. Resting a finger on a
//! card for `DWELL_MS` swaps it in live so it is heard (`Session::swap_from`: built on the
//! control thread, params carried by id from the module that was there when the picker
//! opened); lifting keeps it; Esc or the slot's key again puts the original back exactly.
//! Swaps of a slot are never closer than `SWAP_GAP_MS`, so rapid hovering is click-free.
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
/// A trackpad press pushes the finger: values read the finger where it was this long before the
/// click arrived (the button's mechanics move it just before the event), ...
pub const CLICK_LOOKBACK_MS: u64 = 80;
/// ... and until this long after the release, ...
pub const CLICK_HOLD_MS: u64 = 80;
/// ... unless it moves further than this (normalised pad height): then it is a real move.
pub const CLICK_BREAK: f32 = 0.08;

/// What pressed the held action.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ClickSrc {
    Trackpad,
    Space,
}

/// Fingers pinned while a click is down.
#[derive(Clone)]
struct ClickHold {
    anchors: Vec<(u32, f32)>,
    /// When the click came up (`None` while held).
    until: Option<Nanos>,
}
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

/// The slot a number key stands for (inverse of [`slot_key`]).
fn number_slot(n: u8, shift: bool) -> Option<Slot> {
    Some(match n {
        1 | 2 => Slot::Sequencer(n - 1),
        3 => Slot::Instrument,
        5 => Slot::Colour,
        6 => Slot::Space,
        7..=9 => Slot::Modulator(n - 7),
        0 if shift => Slot::Master,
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
    /// Steering the module picker ([`SlotPicker`]).
    Module,
    /// A finger that must do nothing (a second finger while the module picker is open).
    Dead,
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

/// A finger must rest this long on a card before the module is swapped in to be heard
/// (milliseconds). Sweeping across cards loads nothing; each load builds a module and
/// fades 20 ms, so this is also what keeps rapid hovering from piling them up.
pub const DWELL_MS: u64 = 60;
/// No two swaps of a slot closer than this: the engine cuts a crossfade short when the
/// next swap arrives, which is a click unless the fade (`SWAP_FADE_MS`) has finished.
pub const SWAP_GAP_MS: u64 = 25;
const _: () = assert!(SWAP_GAP_MS as f32 > oqo_engine::engine::SWAP_FADE_MS);

/// The module picker: the cards of every module that fits one slot (plus EMPTY where the
/// slot may be empty) laid out on the stage, the pad absolute over them. Hovering a card
/// (after [`DWELL_MS`]) swaps that module in live so you hear it; lifting keeps it, Esc or
/// the slot's number key again puts the original back, params and all.
#[derive(Clone)]
pub struct SlotPicker {
    pub slot: Slot,
    /// `None` = EMPTY (bypass / no module).
    pub entries: Vec<Option<&'static ModuleEntry>>,
    /// The card under the finger.
    pub hover: usize,
    /// The card whose module is loaded right now (what you hear).
    pub loaded: usize,
    /// The card of the module that was there when the picker opened.
    pub orig: usize,
    finger: Option<u32>,
    hover_since: Nanos,
    last_swap: Option<Nanos>,
    orig_desc: Option<&'static ModuleDesc>,
    orig_norm: Vec<f32>,
    orig_mods: Modules<'static>,
    /// Each modulator's TARGET choice when the picker opened.
    targets: [usize; MODS],
}

/// The modules that can go in `slot`, in registry order; EMPTY first where the slot may be
/// empty (everything but the instrument).
pub fn slot_entries(slot: Slot) -> Vec<Option<&'static ModuleEntry>> {
    let fits = |e: &&ModuleEntry| match (slot, e.desc.kind) {
        (Slot::Instrument, Kind::Voiced { .. }) => true,
        (Slot::Sequencer(_), Kind::Sequencer) => true,
        (Slot::Modulator(_), Kind::Modulator { .. }) => true,
        (Slot::Colour, Kind::Effect { slot: s }) => s == EffectSlot::Colour,
        (Slot::Space, Kind::Effect { slot: s }) => s == EffectSlot::Space,
        (Slot::Master, Kind::Effect { slot: s }) => s == EffectSlot::Glue,
        _ => false,
    };
    let mut v: Vec<Option<&'static ModuleEntry>> = Vec::new();
    if slot != Slot::Instrument {
        v.push(None);
    }
    v.extend(oqo_modules::REGISTRY.iter().copied().filter(fits).map(Some));
    v
}

/// The number key of a slot's page (`true` = with shift), `None` for slots without one.
pub fn slot_key(slot: Slot) -> Option<(u8, bool)> {
    Some(match slot {
        Slot::Sequencer(i) if i < 2 => (1 + i, false),
        Slot::Instrument => (3, false),
        Slot::Colour => (5, false),
        Slot::Space => (6, false),
        Slot::Modulator(i) if (i as usize) < MODS => (7 + i, false),
        Slot::Master => (0, true),
        _ => return None,
    })
}

/// The picker header's words for a slot: its name and what it takes ("5 COLOUR: pick an
/// effect").
pub fn slot_words(slot: Slot) -> (String, &'static str, &'static str) {
    let (n, shift) = slot_key(slot).unwrap_or((0, false));
    let key = if shift {
        format!("shift+{n}")
    } else {
        n.to_string()
    };
    let (name, noun) = match slot {
        Slot::Instrument => ("SOUND", "an instrument"),
        Slot::Sequencer(0) => ("SHAPE", "a sequencer"),
        Slot::Sequencer(_) => ("PLAY", "a sequencer"),
        Slot::Colour => ("COLOUR", "an effect"),
        Slot::Space => ("SPACE", "an effect"),
        Slot::Master => ("GLUE", "an effect"),
        Slot::Modulator(i) => (MOD_EMPTY[(i as usize).min(MODS - 1)], "a modulator"),
        _ => ("", ""),
    };
    (key, name, noun)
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
    /// The module picker, while it is open.
    pub slot_picker: Option<SlotPicker>,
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
    /// Where the held click (trackpad click, or Space as its alias) went, and which of the two
    /// pressed it, so the release goes there too and the other one cannot double-press.
    click: Option<(Slot, ClickSrc)>,
    /// A click is anchoring the fingers on the strips so the press cannot move a value.
    hold: Option<ClickHold>,
    /// Recent raw `(id, t, y)` of the contacts (for the click's look-back).
    y_hist: Vec<(u32, Nanos, f32)>,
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
    /// Trackpad clicks (presses) seen.
    pub n_clicks: u64,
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
            slot_picker: None,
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
            hold: None,
            y_hist: Vec::new(),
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
            n_clicks: 0,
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
            InputEvent::Click(c) => self.click_event(c.down, out),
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
            if key == Key::Space {
                self.action_up(ClickSrc::Space, out);
            }
            if let Some(n) = digit(key) {
                self.number_up(n);
            }
            self.note_off(key, out);
            return;
        }
        if let (Some(n), Some(sp)) = (digit(key), self.slot_picker.as_ref())
            && !self.cmd_held()
        {
            // a number key while the module picker is open: its own key cancels (5 then 5
            // then 5 = open, close); any other key cancels and goes where it goes
            let same = slot_key(sp.slot) == Some((n, self.shift()));
            self.close_slot_picker(false, out);
            if same {
                if (7..=9).contains(&n) {
                    self.mod_used[(n - 7) as usize] = true; // its release must not turn the page
                }
                return;
            }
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
            Key::Escape if self.slot_picker.is_some() => self.close_slot_picker(false, out),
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
            k if !self.cmd_held() && digit(k).is_some() => self.number_down(digit(k).unwrap_or(0)),
            Key::Space => self.action_down(ClickSrc::Space, out),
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
            Key::Tab => self.tap(out),
            Key::Backspace => self.reset_page(out),
            _ if self.cmd_held() => {}
            _ => self.note_on(key, out),
        }
    }

    /// The trackpad click: the current page's module action (the picker: a random target),
    /// exactly what Space does. Ignored while the trackpad is not ours (a click then belongs
    /// to the system; the edge does not send it either). A release always goes through.
    fn click_event(&mut self, down: bool, out: &mut Vec<Command>) {
        if down {
            if self.captured {
                self.n_clicks += 1;
                self.action_down(ClickSrc::Trackpad, out);
            }
        } else {
            self.action_up(ClickSrc::Trackpad, out);
        }
    }

    fn action_down(&mut self, src: ClickSrc, out: &mut Vec<Command>) {
        if self.click.is_some() {
            return; // already held by the other one
        }
        if src == ClickSrc::Trackpad {
            self.anchor_fingers();
        }
        if self.picker.is_some() {
            self.pick_random(out);
            return;
        }
        let slot = match self.pages[self.page].slot {
            s @ (Slot::Sequencer(_) | Slot::Modulator(_)) if !is_blank(&self.pages[self.page]) => s,
            _ => Slot::Instrument,
        };
        self.click = Some((slot, src));
        out.push(Command::Action {
            track: 0,
            slot,
            phase: ActionPhase::Press,
            at: None,
        });
    }

    fn action_up(&mut self, src: ClickSrc, out: &mut Vec<Command>) {
        if src == ClickSrc::Trackpad
            && let Some(h) = self.hold.as_mut()
        {
            h.until = Some(self.last_t);
        }
        if let Some((slot, by)) = self.click
            && by == src
        {
            self.click = None;
            out.push(Command::Action {
                track: 0,
                slot,
                phase: ActionPhase::Release,
                at: None,
            });
        }
    }

    /// A press under a finger pushes it: pin every finger now on the pad to where it was
    /// `CLICK_LOOKBACK_MS` ago, until the click is up (plus `CLICK_HOLD_MS`) or the finger
    /// travels more than `CLICK_BREAK` (a real move). Pure in the log's times.
    fn anchor_fingers(&mut self) {
        let t = self.last_t;
        let from = t.0.saturating_sub(CLICK_LOOKBACK_MS * 1_000_000);
        let anchors = self
            .touches
            .iter()
            .map(|f| {
                let y = self
                    .y_hist
                    .iter()
                    .rev()
                    .find(|(id, ht, _)| *id == f.id && ht.0 <= from)
                    .or_else(|| self.y_hist.iter().find(|(id, _, _)| *id == f.id))
                    .map_or(f.y, |h| h.2);
                (f.id, y)
            })
            .collect();
        self.hold = Some(ClickHold {
            anchors,
            until: None,
        });
    }

    /// Applies the click hold to this frame's contacts and keeps the look-back history.
    fn hold_fingers(&mut self, t: Nanos, live: &mut [Touch]) {
        for f in live.iter() {
            self.y_hist.push((f.id, t, f.y));
        }
        let keep = t.0.saturating_sub(2 * CLICK_LOOKBACK_MS * 1_000_000);
        self.y_hist.retain(|(_, ht, _)| ht.0 >= keep);
        let Some(h) = self.hold.as_mut() else { return };
        if let Some(u) = h.until
            && t.0 > u.0 + CLICK_HOLD_MS * 1_000_000
        {
            self.hold = None;
            return;
        }
        for f in live.iter_mut() {
            if let Some(i) = h.anchors.iter().position(|a| a.0 == f.id) {
                let ay = h.anchors[i].1;
                if (f.y - ay).abs() > CLICK_BREAK {
                    h.anchors.swap_remove(i); // a real move: the finger is free again
                } else {
                    f.y = ay;
                }
            }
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
        let mut live: Vec<Touch> = f
            .touches
            .iter()
            .filter(|t| t.phase != TouchPhase::Ended)
            .copied()
            .collect();
        self.hold_fingers(f.t, &mut live);
        (self.touches, self.ignored) = self.palm.filter(&live, f.t, self.last_note_key);
        self.strip_active = [false; STRIPS];
        if !self.captured {
            self.fingers.clear();
            self.picker = None;
            self.close_slot_picker(false, out);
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
                Some(k) if k.role == Role::Dead => {
                    next.push(k);
                    continue;
                }
                Some(k) if k.role == Role::Module => {
                    // a finger whose picker is gone (Esc, a key) does nothing from then on
                    let mine = self.slot_picker.as_ref().and_then(|p| p.finger) == Some(k.id);
                    if mine {
                        self.slot_picker_move(t, out);
                    }
                    next.push(Finger {
                        last_y: t.y,
                        role: if mine { Role::Module } else { Role::Dead },
                        ..k
                    });
                    continue;
                }
                Some(k) if k.role == Role::Picker => {
                    self.picker_move(t, k.last_y, out);
                    next.push(Finger { last_y: t.y, ..k });
                    continue;
                }
                Some(_) => {}
                None => {
                    let pg = *self.page();
                    let blank = is_blank(&pg) && slot_key(pg.slot).is_some();
                    if self.slot_picker.is_none() && blank {
                        // touching an empty slot's page opens its module picker
                        self.open_slot_picker(pg.slot, Some(t));
                    } else if let Some(sp) = self.slot_picker.as_mut() {
                        // the first contact after a key opened it steers; others do nothing
                        if sp.finger.is_none() {
                            sp.finger = Some(t.id);
                        } else if sp.finger != Some(t.id) {
                            next.push(Finger {
                                id: t.id,
                                slot: pg.slot,
                                param: 0,
                                last_y: t.y,
                                role: Role::Dead,
                            });
                            continue;
                        }
                    }
                    if self.slot_picker.as_ref().and_then(|p| p.finger) == Some(t.id) {
                        self.slot_picker_move(t, out);
                        next.push(Finger {
                            id: t.id,
                            slot: pg.slot,
                            param: 0,
                            last_y: t.y,
                            role: Role::Module,
                        });
                        continue;
                    }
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
        // lifting the module picker's finger keeps the card it was on
        if let Some(f) = self.slot_picker.as_ref().and_then(|p| p.finger)
            && !next.iter().any(|k| k.id == f && k.role == Role::Module)
        {
            self.fingers = next.clone();
            self.close_slot_picker(true, out);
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
        // the key again, on the slot's last page: pick its module
        if let Some(slot) = number_slot(n, self.shift())
            && set.last() == Some(&self.page)
        {
            self.open_slot_picker(slot, None);
            return;
        }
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
        let Some(from) = self.slot_state(slot) else {
            return;
        };
        self.swap_from(slot, entry, from, true, out);
    }

    /// The module in `slot` and its base params (what a swap carries across by id).
    fn slot_state(&self, slot: Slot) -> Option<(Option<&'static ModuleDesc>, Vec<f32>)> {
        let norm = match slot {
            Slot::Instrument => self.norm.clone(),
            Slot::Sequencer(i) if i < 2 => self.seq_norm[i as usize].clone(),
            Slot::Colour | Slot::Space | Slot::Master => self.fx_norm[fx_i(slot)].clone(),
            Slot::Modulator(i) if (i as usize) < MODS => self.mod_norm[i as usize].clone(),
            _ => return None,
        };
        Some((self.modules().desc_of(slot), norm))
    }

    /// [`Session::swap_slot`] carrying the params across from `from` (a module and its
    /// params, not necessarily the one loaded now: the picker always carries from the
    /// original, so hovering A > B > C does not lose what A and C share). Putting back the
    /// very module `from` describes restores its params exactly. `settle` = also drop the
    /// fingers and the target picker (a swap by key); the module picker keeps its own.
    fn swap_from(
        &mut self,
        slot: Slot,
        entry: Option<&'static ModuleEntry>,
        from: (Option<&'static ModuleDesc>, Vec<f32>),
        settle: bool,
        out: &mut Vec<Command>,
    ) {
        let old = self.modules();
        let (old_desc, norm_old) = from;
        // the params of the new module: same id keeps its (plain) value
        let carried: Vec<f32> = match entry {
            Some(e) if old_desc.is_some_and(|d| d.id == e.desc.id) => norm_old.clone(),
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
                let m = i as usize;
                // a modulator put in a slot has its pages from then on; an emptied one is
                // unplugged (the engine sets its TARGET to OFF too)
                self.mods[m] = new_desc;
                self.mod_on[m] = new_desc.is_some();
                self.mod_sent[m] = carried.clone();
                self.mod_norm[m] = carried;
                if new_desc.is_none() {
                    let t = mod_target(m);
                    let off = HOST_PARAMS[t].to_norm(0.0);
                    self.host_norm[t] = off;
                    self.host_sent[t] = off;
                }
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
        if settle {
            self.fingers.clear();
            self.picker = None;
            self.strip_active = [false; STRIPS];
        }
        self.detent_at.clear();
        self.rebuild();
        // land on the slot's first page (an emptied slot is its blank page)
        if let Some(i) = self.pages.iter().position(|p| p.slot == slot) {
            self.page = i;
        }
    }

    // ------------------------------------------------------------ the module picker

    /// Opens the module picker on `slot` (`finger`: the contact that opened it, if a touch
    /// did; a key leaves the first contact to come to steer it). Does nothing while another
    /// picker is open or for a slot that has no number key.
    fn open_slot_picker(&mut self, slot: Slot, touch: Option<&Touch>) {
        if self.slot_picker.is_some() || self.picker.is_some() || slot_key(slot).is_none() {
            return;
        }
        let entries = slot_entries(slot);
        let Some((desc, norm)) = self.slot_state(slot) else {
            return;
        };
        let orig = entries
            .iter()
            .position(|e| e.map(|e| e.desc.id) == desc.map(|d| d.id))
            .unwrap_or(0);
        let mut sp = SlotPicker {
            slot,
            hover: orig,
            loaded: orig,
            orig,
            finger: touch.map(|t| t.id),
            hover_since: self.last_t,
            last_swap: None,
            orig_desc: desc,
            orig_norm: norm,
            orig_mods: self.modules(),
            targets: std::array::from_fn(|j| self.choice(j)),
            entries,
        };
        if let Some(t) = touch {
            sp.hover = picker::grid_hit(sp.entries.len(), t.x, t.y);
        }
        self.slot_picker = Some(sp);
    }

    /// A finger moved over the cards: the card under it is the hover, and a hover that has
    /// lasted [`DWELL_MS`] is loaded so it can be heard.
    fn slot_picker_move(&mut self, t: &Touch, out: &mut Vec<Command>) {
        let now = self.last_t;
        let Some(sp) = self.slot_picker.as_mut() else {
            return;
        };
        let h = picker::grid_hit(sp.entries.len(), t.x, t.y);
        if h != sp.hover {
            sp.hover = h;
            sp.hover_since = now;
        }
        self.audition(false, out);
    }

    /// Loads the hovered card if it is not loaded: after the dwell (and the swap gap), or
    /// at once with `now` (a lift) as long as the gap allows.
    fn audition(&mut self, lift: bool, out: &mut Vec<Command>) {
        let now = self.last_t.0;
        let Some(sp) = self.slot_picker.as_ref() else {
            return;
        };
        let ms = |a: u64| now.saturating_sub(a) / 1_000_000;
        let gap_ok = sp.last_swap.is_none_or(|l| ms(l.0) >= SWAP_GAP_MS);
        let dwelled = lift || ms(sp.hover_since.0) >= DWELL_MS;
        if sp.hover != sp.loaded && dwelled && gap_ok {
            let h = sp.hover;
            self.load_card(h, out);
        }
    }

    /// Swaps card `idx`'s module into the slot (params carried by id from the original's,
    /// TARGETs derived from the original's too), and records what is loaded.
    fn load_card(&mut self, idx: usize, out: &mut Vec<Command>) {
        let Some(sp) = self.slot_picker.as_ref() else {
            return;
        };
        let (slot, entry) = (sp.slot, sp.entries[idx]);
        let from = (sp.orig_desc, sp.orig_norm.clone());
        let (orig_mods, saved) = (sp.orig_mods, sp.targets);
        self.swap_from(slot, entry, from, false, out);
        // modulators follow their params from the *original* modules, not through whatever
        // was hovered on the way (A > B > C must not lose what A and C share)
        let new = self.modules();
        for (j, &c) in saved.iter().enumerate() {
            let want = match slot {
                Slot::Modulator(m) if m as usize == j && entry.is_none() => 0,
                _ => remap_choice(&orig_mods, &new, j, c),
            };
            if self.choice(j) != want {
                self.set_norm(
                    Slot::Host,
                    mod_target(j) as u16,
                    HOST_PARAMS[mod_target(j)].to_norm(want as f32),
                    out,
                );
            }
        }
        if let Some(sp) = self.slot_picker.as_mut() {
            sp.loaded = idx;
            sp.last_swap = Some(self.last_t);
        }
    }

    /// Closes the module picker. `keep`: the hovered card stays (a lift); otherwise the
    /// original module is put back with its params exactly.
    fn close_slot_picker(&mut self, keep: bool, out: &mut Vec<Command>) {
        if self.slot_picker.is_none() {
            return;
        }
        if keep {
            // a flick that lifts within the swap gap of the last load keeps what was heard
            self.audition(true, out);
        } else if let Some(sp) = self.slot_picker.as_ref()
            && sp.loaded != sp.orig
        {
            let o = sp.orig;
            self.load_card(o, out);
        }
        self.slot_picker = None;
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

    fn click_ev(ms: u64, down: bool) -> InputEvent {
        InputEvent::Click(oqo_io::ClickEvent {
            t: Nanos(ms * 1_000_000),
            down,
        })
    }

    fn actions(out: &[Command]) -> Vec<(Slot, ActionPhase)> {
        out.iter()
            .filter_map(|c| match c {
                Command::Action { slot, phase, .. } => Some((*slot, *phase)),
                _ => None,
            })
            .collect()
    }

    fn on_arp_page() -> Session {
        let mut s = seq_session();
        let mut o = Vec::new();
        for _ in 0..3 {
            s.feed(&key_ev(1, Key::Right, true), &mut o);
            s.feed(&key_ev(2, Key::Right, false), &mut o);
        }
        s
    }

    #[test]
    fn trackpad_click_is_the_same_action_as_space() {
        let mut a = on_arp_page();
        let mut b = on_arp_page();
        let (mut oa, mut ob) = (Vec::new(), Vec::new());
        a.feed(&click_ev(10, true), &mut oa);
        a.feed(&click_ev(20, false), &mut oa);
        b.feed(&key_ev(10, Key::Space, true), &mut ob);
        b.feed(&key_ev(20, Key::Space, false), &mut ob);
        assert_eq!(actions(&oa), actions(&ob));
        assert_eq!(
            actions(&oa),
            [
                (Slot::Sequencer(1), ActionPhase::Press),
                (Slot::Sequencer(1), ActionPhase::Release)
            ]
        );
    }

    #[test]
    fn click_and_space_do_not_double_press_or_release_each_other() {
        let mut s = on_arp_page();
        let mut o = Vec::new();
        s.feed(&click_ev(10, true), &mut o);
        s.feed(&key_ev(12, Key::Space, true), &mut o);
        s.feed(&key_ev(14, Key::Space, false), &mut o);
        assert_eq!(actions(&o).len(), 1, "one press, no release yet");
        s.feed(&click_ev(20, false), &mut o);
        assert_eq!(actions(&o).len(), 2);
    }

    #[test]
    fn click_while_the_trackpad_is_not_ours_does_nothing_but_release_still_does() {
        let mut s = on_arp_page();
        let mut o = Vec::new();
        s.feed(&click_ev(10, true), &mut o);
        s.feed(&key_ev(11, Key::Escape, true), &mut o);
        s.feed(&key_ev(12, Key::Escape, false), &mut o);
        assert!(!s.captured);
        s.feed(&click_ev(20, false), &mut o);
        assert_eq!(actions(&o).len(), 2, "a held click is never left hanging");
        o.clear();
        s.feed(&click_ev(30, true), &mut o);
        assert!(actions(&o).is_empty());
    }

    /// The finger's y as the strip sees it, with a press that pushes it by `push`.
    fn strip_values_around_a_click(push: f32, travel_after: f32) -> Vec<f32> {
        let mut s = Session::new(&DESC);
        let mut o = Vec::new();
        s.feed(&frame(0, 0.1, 0.5, TouchPhase::Began), &mut o);
        // steady at 0.5 for 200 ms
        for ms in (8..=200).step_by(8) {
            s.feed(&frame(ms, 0.1, 0.5, TouchPhase::Touching), &mut o);
        }
        // the button's mechanics push the finger over the 40 ms before the click event
        for ms in (208..=248).step_by(8) {
            s.feed(&frame(ms, 0.1, 0.5 + push, TouchPhase::Touching), &mut o);
        }
        o.clear();
        s.feed(&click_ev(250, true), &mut o);
        for ms in (256..=400).step_by(8) {
            s.feed(&frame(ms, 0.1, 0.5 + push, TouchPhase::Touching), &mut o);
        }
        s.feed(&click_ev(400, false), &mut o);
        for ms in (408..=560).step_by(8) {
            let y = 0.5 + push + travel_after * (ms - 408) as f32 / 152.0;
            s.feed(&frame(ms, 0.1, y, TouchPhase::Touching), &mut o);
        }
        o.iter()
            .filter_map(|c| match c {
                Command::SetParam { norm, .. } => Some(*norm),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_click_does_not_move_a_strip_the_finger_is_on() {
        let v = strip_values_around_a_click(0.05, 0.0);
        // pushed 0.05 up the pad before the click: pinned back to where it was 80 ms before
        // (the first command is the revert), then not a single further change
        assert!(v.len() <= 1, "{v:?}");
        // without the click handling that push would have moved it by 0.05/(Y_HI-Y_LO)
        let mut s = Session::new(&DESC);
        let mut o = Vec::new();
        s.feed(&frame(0, 0.1, 0.5, TouchPhase::Began), &mut o);
        s.feed(&frame(8, 0.1, 0.55, TouchPhase::Touching), &mut o);
        assert!(!o.is_empty(), "an unclicked push does move the value");
    }

    #[test]
    fn a_real_move_after_a_click_breaks_the_hold() {
        let v = strip_values_around_a_click(0.02, -0.3);
        assert!(v.len() >= 2, "the finger is free again: {v:?}");
        let last = *v.last().unwrap();
        assert!(last == 0.0, "and it follows the finger to the end: {last}");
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
