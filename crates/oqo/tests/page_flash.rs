//! Page turn: the newly selected tab flashes for ~150 ms so a page change is visible
//! peripherally. Driven through the real session by key logs; frames in `scratch/page-flash/`.

use oqo::demo::Builder;
use oqo::replay::{self, Options};
use oqo::ui::{self, FLASH_SECS, Hud};
use oqo::{Track, frames};
use oqo_gfx::scene::{COLS, Scene};
use oqo_io::Key;
use std::path::Path;

#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

/// Glyph level of the selected tab (the one in brackets) and of the rule above it.
fn tab_levels(scene: &Scene) -> (f32, f32) {
    let row = |r: usize| &scene.cells[r * COLS..(r + 1) * COLS];
    let x = row(3)
        .iter()
        .position(|c| c.ch == '[')
        .expect("a selected tab");
    (row(3)[x].glyph, row(2)[x].glyph)
}

#[test]
fn a_page_turn_flashes_the_new_tab_for_150ms() {
    let track = Track::new(&oqo_mod_saw::ENTRY);
    let mut b = Builder::default();
    // a tap of 2 (ENV) at 1.0 s
    b.key(1000.0, Key::Digit2, true);
    b.key(1060.0, Key::Digit2, false);
    let rp = replay::run_track(
        &b.evs,
        &track,
        48_000,
        &Options {
            chunk: 256,
            snap_every: Some(0.01),
        },
    );
    let turn = rp
        .snaps
        .windows(2)
        .find(|w| w[0].session.page != w[1].session.page)
        .expect("the page changed")[1]
        .secs;
    let mut views = track.views();
    let hud = Hud { lines: vec![] };
    let mut seen = Vec::new();
    for s in &rp.snaps {
        let scene = ui::build_views(&s.session, &s.snapshot, &mut views, s.secs, 0.01, &hud);
        seen.push((s.secs, tab_levels(&scene)));
    }
    let at = |t: f64| {
        seen.iter()
            .min_by(|a, b| (a.0 - t).abs().total_cmp(&(b.0 - t).abs()))
            .unwrap()
            .1
    };
    let (rest_tab, rest_rule) = at(turn - 0.2);
    assert_eq!((rest_tab, rest_rule), (1.0, 0.3), "no flash at rest");
    let (tab, rule) = at(turn + 0.01);
    assert!(tab > 1.5 && rule > 0.8, "flash at the turn: {tab} {rule}");
    let (mid, _) = at(turn + 0.07);
    assert!(mid > 1.0 && mid < tab, "fading: {mid}");
    let (tab, rule) = at(turn + FLASH_SECS + 0.03);
    assert_eq!((tab, rule), (1.0, 0.3), "back to rest after the flash");

    // frames: just before, at, mid and after the flash
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scratch/page-flash");
    let _ = std::fs::remove_dir_all(&dir);
    let pick: Vec<_> = [-0.05, 0.01, 0.07, 0.25]
        .iter()
        .map(|d| {
            rp.snaps
                .iter()
                .min_by(|a, b| {
                    (a.secs - turn - d)
                        .abs()
                        .total_cmp(&(b.secs - turn - d).abs())
                })
                .unwrap()
                .clone()
        })
        .collect();
    // (the renderer's own view clock follows `secs`, so the flash shows in the PNGs)
    let _ = frames::render_track_frames(&pick, &track, &dir, (1280, 720));
}

#[test]
fn the_first_page_does_not_flash() {
    let mut t = ui::PageTurn::default();
    assert_eq!(t.update(0, 0.0), 0.0);
    assert_eq!(t.update(0, 5.0), 0.0);
    assert_eq!(t.update(3, 5.1), 1.0);
    assert!(t.update(3, 5.1 + FLASH_SECS / 2.0) < 0.6);
    assert_eq!(t.update(3, 5.1 + FLASH_SECS + 0.01), 0.0);
}
