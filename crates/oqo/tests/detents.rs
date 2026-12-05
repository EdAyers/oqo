//! Detent feedback: a param that declares detents shows the division's name on the strip
//! and clicks (the haptic counter) when one is caught, from the strip alone.

use oqo::demo::Builder;
use oqo::session::Session;
use oqo::{Track, ui};
use oqo_io::Key;

#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

fn delay_session() -> Session {
    Track::new(&oqo::DEFAULT_MODULE)
        .with_fx([None, Some(&oqo_mod_delay::ENTRY), None])
        .session()
}

/// TIME's strip position (y) for a time in beats.
fn y_of(beats: f32) -> f32 {
    let d = &oqo_mod_delay::DESC.params[oqo_mod_delay::p::TIME];
    0.06 + 0.88 * d.to_norm(beats)
}

#[test]
fn catching_a_detent_clicks_and_the_strip_names_it() {
    let mut s = delay_session();
    let mut b = Builder::default();
    b.tap(0.0, Key::Digit6, 20.0);
    // slide TIME from 0.2 beats up past 1/8 (0.5) and 1/4 (1.0), finishing between them
    let ys: Vec<f32> = (0..=60)
        .map(|i| y_of(0.2 * (1.0f32 / 0.2).powf(i as f32 / 60.0) * 1.3))
        .collect();
    let pts: Vec<(u32, f32, f32)> = vec![(1, 0.1, ys[0])];
    let end: Vec<(u32, f32, f32)> = vec![(1, 0.1, *ys.last().unwrap())];
    b.drag(100.0, 800.0, &pts, &end);
    let mut out = Vec::new();
    let c0 = s.clicks;
    for e in &b.evs {
        s.feed(e, &mut out);
    }
    // the sweep crossed 1/8, 1/4T, 1/4 ... each caught detent is one click
    assert!(s.clicks - c0 >= 5, "clicks {}", s.clicks - c0);
}

#[test]
fn a_value_on_a_detent_shows_its_label_and_between_shows_the_number() {
    let d = &oqo_mod_delay::DESC.params[oqo_mod_delay::p::TIME];
    let dt = d.detents.unwrap();
    assert_eq!(ui::format_value(d, 0.62), "0.62b");
    let i = dt.find(0.5, 120.0).unwrap();
    assert_eq!(dt.labels[i], "1/8");
    // and on the screen: the TIME strip's value row reads "1/8"
    let t = Track::new(&oqo::DEFAULT_MODULE).with_fx([None, Some(&oqo_mod_delay::ENTRY), None]);
    let mut b = Builder::default();
    b.tap(0.0, Key::Digit6, 20.0);
    b.drag(100.0, 100.0, &[(1, 0.1, y_of(0.5))], &[(1, 0.1, y_of(0.5))]);
    b.drag(
        400.0,
        100.0,
        &[(1, 0.1, y_of(0.62))],
        &[(1, 0.1, y_of(0.62))],
    );
    let rp = oqo::replay::run_track(
        &b.evs,
        &t,
        48_000,
        &oqo::replay::Options {
            chunk: 256,
            snap_every: Some(0.1),
        },
    );
    let mut views = t.views();
    let hud = ui::Hud { lines: vec![] };
    let mut row = |secs: f64| -> String {
        let sn = rp.snaps.iter().find(|s| s.secs >= secs).unwrap();
        let scene = ui::build_views(&sn.session, &sn.snapshot, &mut views, sn.secs, 0.1, &hud);
        (0..oqo_gfx::scene::COLS)
            .map(|c| scene.cells[23 * oqo_gfx::scene::COLS + c].ch)
            .collect()
    };
    assert!(row(0.25).contains("1/8"), "{:?}", row(0.25));
    assert!(row(0.55).contains("0.62b"), "{:?}", row(0.55));
}
