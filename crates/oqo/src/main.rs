//! oqo CLI.
//!
//!   just run                         windowed instrument (Esc grabs/releases the trackpad, cmd-q quits)
//!   just run --fullscreen            fullscreen
//!   flags: --module <id> (any registered module, default saw; `oqo modules` lists them)
//!          --shape <id> --play <id> (sequencers before the instrument: keys > shape > play > instrument; e.g. --shape chord --play arp)
//!          --mod1 <id> --mod2 <id> --mod3 <id> (modulator slots, default lfo in all three; --no-mod empties them)
//!          --colour <id> --space <id> --glue <id> (effects: colour and space per track, glue on the master; default none = bypass; press a slot's number key again (or touch an empty slot's page) to pick its module live)
//!          --palm auto|size|edge|keys|travel|off (palm rejection on the trackpad, default auto; see docs/palm-rejection.md)
//!          --picker map|list (the modulation target picker; the grave key toggles it live)
//!          --secs N (quit by itself) --vol 0.5 --buffer 64 --haptics --kiosk --no-touch --no-log --selftest
//!          --kiosk (while focused: hide Dock + menu bar, block cmd-tab and gesture events; off by default, see crates/oqo-edge/src/kiosk.rs)
//!   oqo replay <log.jsonl> [--wav out.wav] [--png-dir dir] [--png-every 0.5] [--size 1920x1080]
//!   oqo synth <out.jsonl> [--seq|--mod]  write the deterministic demo session (the test fixture); --seq: the chord > arp one, --mod: the wobble bass
//!   oqo modules                      list the registered modules
//!   oqo unlock                       re-couple the cursor (panic button)

use oqo::live::{self, Control, LiveFront};
use oqo::replay::{self, Options};
use oqo::{demo, frames};
use oqo_edge::clock;
use oqo_edge::cursor;
use oqo_edge::window::{Window, WindowConfig};
use oqo_engine::analysis;
use oqo_io::{InputEvent, Key, LogWriter};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// The audio callback runs under assert_no_alloc: allocating there aborts.
#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const USAGE: &str = "\
usage: oqo [flags]                       windowed instrument (Esc grabs/releases the trackpad, cmd-q quits)
       oqo replay <log.jsonl> [--wav out.wav] [--png-dir dir] [--png-every 0.5] [--size 1920x1080]
       oqo synth <out.jsonl> [--seq|--mod]
       oqo palm <log.jsonl>...
       oqo modules                       list the registered modules
       oqo unlock                        re-couple the cursor (panic button)
       oqo --help                        this text
flags: --fullscreen  --secs N (quit by itself)  --vol 0.5  --buffer 64  --haptics  --kiosk  --no-touch  --no-log  --selftest
       --module <id>  --shape <id>  --play <id>  --mod1/--mod2/--mod3 <id>  --no-mod
       --colour <id>  --space <id>  --glue <id>  --palm auto|size|edge|keys|travel|off  --picker map|list
(the header of crates/oqo/src/main.rs describes each flag)";

/// The command line, consumed flag by flag; whatever is left over (or malformed) is an error.
struct Args(Vec<String>, Vec<String>);

impl Args {
    /// Errors unless every argument was consumed (bar `positionals` plain ones) and every
    /// option had a valid value: a mistyped flag must never start the app.
    fn done(&self, positionals: usize) -> Result<(), String> {
        if let Some(e) = self.1.first() {
            return Err(e.clone());
        }
        if let Some(a) = self.0.iter().find(|a| a.starts_with('-')) {
            return Err(format!("unknown flag {a}"));
        }
        match self.0.get(positionals) {
            Some(a) => Err(format!("unexpected argument {a}")),
            None => Ok(()),
        }
    }

    fn flag(&mut self, name: &str) -> bool {
        let n = self.0.len();
        self.0.retain(|a| a != name);
        self.0.len() != n
    }
    fn opt<T: std::str::FromStr>(&mut self, name: &str) -> Option<T> {
        let i = self.0.iter().position(|a| a == name)?;
        self.0.remove(i);
        if i >= self.0.len() {
            self.1.push(format!("{name} needs a value"));
            return None;
        }
        let v = self.0.remove(i);
        let r = v.parse().ok();
        if r.is_none() {
            self.1.push(format!("bad value {v:?} for {name}"));
        }
        r
    }
}

fn main() {
    let mut a = Args(std::env::args().skip(1).collect(), Vec::new());
    if a.0
        .iter()
        .any(|x| matches!(x.as_str(), "--help" | "-h" | "help"))
    {
        println!("{USAGE}");
        return;
    }
    let cmd = match a.0.first().map(String::as_str) {
        Some("replay" | "synth" | "unlock" | "play" | "modules" | "palm") => a.0.remove(0),
        _ => "play".to_string(),
    };
    let r = match cmd.as_str() {
        "replay" => cmd_replay(&mut a),
        "synth" => cmd_synth(&mut a),
        "palm" => cmd_palm(&mut a),
        "modules" => a.done(0).map(|()| {
            for e in oqo_modules::REGISTRY {
                println!("{:<12} {}", e.desc.id, e.desc.name);
            }
        }),
        "unlock" => a.done(0).map(|()| {
            cursor::set_decoupled(false);
            println!("cursor re-associated with the trackpad");
        }),
        _ => cmd_play(&mut a),
    };
    if let Err(e) = r {
        eprintln!("error: {e}\n\n{USAGE}");
        std::process::exit(2);
    }
}

fn cmd_synth(a: &mut Args) -> Result<(), String> {
    let seq = a.flag("--seq");
    let modu = a.flag("--mod");
    let out =
        a.0.first()
            .ok_or("usage: synth <out.jsonl> [--seq|--mod]")?;
    a.done(1)?;
    let evs = if seq {
        demo::seq_events()
    } else if modu {
        demo::mod_events()
    } else {
        demo::events()
    };
    std::fs::write(out, demo::to_jsonl(&evs)).map_err(|e| e.to_string())?;
    println!("wrote {out}");
    Ok(())
}

/// `--module <id>`: any registered module (default: the first-run instrument).
fn pick_module(a: &mut Args) -> Result<&'static oqo_module::ModuleEntry, String> {
    match a.opt::<String>("--module") {
        None => Ok(&oqo::DEFAULT_MODULE),
        Some(id) => oqo_modules::find(&id).ok_or_else(|| {
            format!(
                "no module {id:?}; registered: {}",
                oqo_modules::ids().join(", ")
            )
        }),
    }
}

/// The track from `--module` (instrument), `--shape` and `--play` (sequencers).
fn pick_track(a: &mut Args) -> Result<oqo::Track, String> {
    let inst = pick_module(a)?;
    let mut seq = |flag: &str| -> Result<Option<&'static oqo_module::ModuleEntry>, String> {
        match a.opt::<String>(flag) {
            None => Ok(None),
            Some(id) => {
                let e = oqo_modules::find(&id).ok_or_else(|| {
                    format!(
                        "no module {id:?}; registered: {}",
                        oqo_modules::ids().join(", ")
                    )
                })?;
                if e.desc.kind != oqo_module::Kind::Sequencer {
                    return Err(format!(
                        "{id} is not a sequencer, so it cannot go in {flag}"
                    ));
                }
                Ok(Some(e))
            }
        }
    };
    let shape = seq("--shape")?;
    let play = seq("--play")?;
    let no_mod = a.flag("--no-mod");
    let mut mods = [None; 3];
    for (i, flag) in ["--mod1", "--mod2", "--mod3"].into_iter().enumerate() {
        mods[i] = match a.opt::<String>(flag) {
            None if no_mod => None,
            None => oqo_modules::find("lfo"),
            Some(id) => {
                let e = oqo_modules::find(&id).ok_or_else(|| {
                    format!(
                        "no module {id:?}; registered: {}",
                        oqo_modules::ids().join(", ")
                    )
                })?;
                if !matches!(e.desc.kind, oqo_module::Kind::Modulator { .. }) {
                    return Err(format!(
                        "{id} is not a modulator, so it cannot go in {flag}"
                    ));
                }
                Some(e)
            }
        };
    }
    let mut fx = [None; 3];
    for (i, (flag, want)) in [
        ("--colour", oqo_module::EffectSlot::Colour),
        ("--space", oqo_module::EffectSlot::Space),
        ("--glue", oqo_module::EffectSlot::Glue),
    ]
    .into_iter()
    .enumerate()
    {
        if let Some(id) = a.opt::<String>(flag) {
            let e = oqo_modules::find(&id).ok_or_else(|| {
                format!(
                    "no module {id:?}; registered: {}",
                    oqo_modules::ids().join(", ")
                )
            })?;
            if e.desc.kind != (oqo_module::Kind::Effect { slot: want }) {
                return Err(format!("{id} is not an effect for {flag}"));
            }
            fx[i] = Some(e);
        }
    }
    let mut t = oqo::Track::with_seqs(inst, shape, play)
        .with_mods(mods)
        .with_fx(fx);
    t.picker = match a.opt::<String>("--picker").as_deref() {
        None | Some("map") => oqo::session::PickerMode::Map,
        Some("list") => oqo::session::PickerMode::List,
        Some(o) => return Err(format!("--picker is map or list, not {o:?}")),
    };
    if let Some(m) = a.opt::<String>("--palm") {
        t.palm = m.parse()?;
    }
    Ok(t)
}

/// `oqo palm <log.jsonl>...`: what each palm mode does to recorded sessions.
fn cmd_palm(a: &mut Args) -> Result<(), String> {
    let track = pick_track(a)?;
    if a.0.is_empty() {
        return Err("usage: palm <log.jsonl>...".into());
    }
    a.done(usize::MAX)?;
    let logs: Vec<Vec<InputEvent>> = a
        .0
        .iter()
        .map(|p| oqo::load_log_lenient(std::path::Path::new(p)).map_err(|e| format!("{p}: {e}")))
        .collect::<Result<_, _>>()?;
    println!(
        "{:<7} {:>8} {:>8} {:>7} {:>14} {:>14} {:>16} {:>13}",
        "mode",
        "contacts",
        "rejected",
        "palms",
        "palms caught",
        "drags lost",
        "strip1/4 live",
        "strip1/4 writes"
    );
    for mode in oqo::palm::PalmMode::ALL {
        let mut r = oqo::palm::Report::default();
        for ev in &logs {
            r.add(&oqo::palm::analyse(ev, &track, mode));
        }
        println!(
            "{:<7} {:>8} {:>8} {:>7} {:>8}/{:<5} {:>8}/{:<5} {:>9}/{:<6} {:>13}",
            mode.name(),
            r.contacts,
            r.rejected,
            r.palms,
            r.palms_rejected,
            r.palms,
            r.drags_rejected,
            r.drags,
            r.edge_strip_live,
            r.edge_strip_total,
            r.edge_strip_writes
        );
    }
    Ok(())
}

fn cmd_replay(a: &mut Args) -> Result<(), String> {
    let track = pick_track(a)?;
    let wav: Option<PathBuf> = a.opt("--wav");
    let png_dir: Option<PathBuf> = a.opt("--png-dir");
    let every: f64 = a.opt("--png-every").unwrap_or(0.5);
    let size: String = a.opt("--size").unwrap_or_else(|| "1920x1080".into());
    let (w, h) = size
        .split_once('x')
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .ok_or("bad --size")?;
    let log =
        a.0.first()
            .ok_or("usage: replay <log.jsonl> [--wav f] [--png-dir d]")?;
    a.done(1)?;
    let events = oqo::load_log(std::path::Path::new(log)).map_err(|e| e.to_string())?;
    let rp = replay::run_track(
        &events,
        &track,
        replay::SAMPLE_RATE,
        &Options {
            chunk: 256,
            snap_every: png_dir.is_some().then_some(every),
        },
    );
    let st = analysis::stats(&rp.left);
    println!(
        "{} events -> {:.2}s audio: peak {:.3} rms {:.4} nan {} denormal {}",
        events.len(),
        rp.left.len() as f64 / rp.sr as f64,
        st.peak,
        st.rms,
        st.nan,
        st.denormal
    );
    let on = analysis::onsets(&rp.left, rp.sr, 0.01, 0.05);
    println!(
        "note onsets (s): {:?}",
        on.iter()
            .map(|&i| (i as f64 / rp.sr as f64 * 1000.0).round() / 1000.0)
            .collect::<Vec<_>>()
    );
    let s = &rp.session;
    println!(
        "final: page {} norm {:?} host {:?} captured {} dropped {:?}",
        s.page().title,
        s.norm
            .iter()
            .map(|v| (v * 1000.0).round() / 1000.0)
            .collect::<Vec<_>>(),
        s.host_norm
            .iter()
            .map(|v| (v * 1000.0).round() / 1000.0)
            .collect::<Vec<_>>(),
        s.captured,
        rp.dropped
    );
    if let Some(p) = wav {
        analysis::write_wav(&p, &rp.left, &rp.right, rp.sr).map_err(|e| e.to_string())?;
        println!("wrote {}", p.display());
    }
    if let Some(d) = png_dir {
        match frames::render_track_frames(&rp.snaps, &track, &d, (w, h))
            .map_err(|e| e.to_string())?
        {
            Some(fr) => println!("wrote {} frames to {}", fr.len(), d.display()),
            None => println!("no GPU adapter: no frames written"),
        }
    }
    Ok(())
}

fn cmd_play(a: &mut Args) -> Result<(), String> {
    let track = pick_track(a)?;
    let fullscreen = a.flag("--fullscreen");
    let secs: Option<f64> = a.opt("--secs");
    let buffer: u32 = a.opt("--buffer").unwrap_or(64);
    let vol: f32 = a.opt("--vol").unwrap_or(0.5);
    let no_touch = a.flag("--no-touch");
    let no_log = a.flag("--no-log");
    let selftest = a.flag("--selftest");
    let haptics = a.flag("--haptics");
    let kiosk = a.flag("--kiosk");
    a.done(0)?;
    if let Some(i) = oqo_edge::hal::default_output()
        && i.transport.is_some_and(|t| t.is_bluetooth())
    {
        eprintln!("warning: Bluetooth output adds ~150ms+ latency; use built-in or wired");
    }

    let (mut audio, ring_tx) = live::start_audio(&track, buffer, vol)?;
    let device_line = format!(
        "{} {}Hz buf {}",
        audio.out.device_name, audio.out.sample_rate, buffer
    );
    let mut session = track.session();
    session.sample_rate = audio.out.sample_rate as f32;
    let ctl = Arc::new(Control {
        session: Mutex::new(session),
        stats: Mutex::new(Default::default()),
        stop: Default::default(),
    });
    let (tx, rx) = channel::<InputEvent>();

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let log_path = format!("scratch/oqo-{stamp}.jsonl");
    let log = if no_log {
        None
    } else {
        std::fs::create_dir_all("scratch").map_err(|e| e.to_string())?;
        let f = std::fs::File::create(&log_path).map_err(|e| e.to_string())?;
        Some(LogWriter::new(std::io::BufWriter::new(f)).map_err(|e| e.to_string())?)
    };
    let control = live::spawn_control(rx, ring_tx, ctl.clone(), log);

    if !no_touch {
        match oqo_edge::touch::start(tx.clone(), 1.0) {
            Ok(d) => println!("multitouch: {d:?}"),
            Err(e) => eprintln!("multitouch unavailable: {e}"),
        }
    }

    let window = Window::new()?;
    if selftest {
        spawn_selftest(window.injector(), tx.clone(), secs.unwrap_or(10.0));
    }
    let (mut front, replies) = LiveFront::new(
        ctl.clone(),
        &mut audio,
        track.views(),
        track.inst.desc.params.len(),
        device_line,
    );
    // frees modules the engine retires (live swaps) off the audio thread, and counts drops
    let reaper_stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let reaper = live::spawn_reaper(replies, reaper_stop.clone());
    front.haptics = haptics;
    let wstats = window.run(
        WindowConfig {
            title: "oqo".into(),
            windowed: !fullscreen,
            secs,
            kiosk,
        },
        tx.clone(),
        &mut front,
    );
    cursor::set_decoupled(false);

    // wrap up
    std::thread::sleep(Duration::from_millis(100));
    ctl.stop.store(true, Ordering::Relaxed);
    let _ = control.join();
    front.lat.drain(&mut front.probes);
    let stats = ctl.stats.lock().unwrap();
    let mut rep = live::report(
        &front.lat,
        &stats,
        audio.out.sample_rate,
        &audio.out.device_name,
    );
    let mut fm = wstats
        .as_ref()
        .map(|w| w.frame_ms.clone())
        .unwrap_or_default();
    rep += &format!(
        "\nframe interval (render): n={} p50 {:.2} p99 {:.2} ms\n",
        fm.len(),
        live::pct(&mut fm.clone(), 0.5),
        live::pct(&mut fm, 0.99)
    );
    reaper_stop.store(true, Ordering::Relaxed);
    if let Ok((events, commands, retired)) = reaper.join() {
        if events > 0 || commands > 0 {
            rep += &format!("engine dropped events {events} commands {commands}\n");
        }
        rep += &format!("modules swapped out and freed off the audio thread: {retired}\n");
    }
    let sess = ctl.session.lock().unwrap();
    rep += &format!(
        "touch frames {}   keys {}   clicks {}\n",
        sess.n_touch_frames, sess.n_keys, sess.n_clicks
    );
    if selftest {
        rep += "\nSELFTEST: keys are synthetic events injected through the window event path and touch\nframes are synthetic (stamped at injection), so these numbers cover the software path only.\n";
    }
    println!("{rep}");
    if !no_log {
        let rp = format!("scratch/oqo-{stamp}.report.txt");
        let _ = std::fs::write(&rp, &rep);
        println!(
            "log: {log_path}\nreport: {rp}\nreplay: oqo replay {log_path} --wav scratch/oqo.wav --png-dir scratch/oqo-frames"
        );
    }
    wstats.map(|_| ())
}

/// Synthetic key presses (through the window event path) and touch frames (through
/// the touch channel) so the software path can be measured without hands.
fn spawn_selftest(inj: oqo_edge::window::Injector, tx: Sender<InputEvent>, secs: f64) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(800));
        let t_end = Instant::now() + Duration::from_secs_f64((secs - 1.5).max(1.0));
        let keys = [Key::A, Key::D, Key::G, Key::K];
        let mut i = 0usize;
        let mut seed = 12345u64;
        let mut rnd = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as f64 / (1u64 << 31) as f64
        };
        let mut phase_y = 0.0f32;
        // module swaps through the real picker: a slot's key twice opens it, a second synthetic
        // finger rests on a card (id + 1, ~600 ms: it is heard, then kept when it lifts), and
        // the strip finger waits. Colour: DRIVE in, then out again (its key is pressed once on
        // its page); space the same with DELAY. The engine retires modules without a free and
        // the report counts them.
        let start = Instant::now();
        let mut swaps = vec![
            (1.0, Key::Digit5),
            (1.1, Key::Digit5),
            (2.0, Key::Digit5),
            (2.8, Key::Digit6),
            (2.9, Key::Digit6),
            (3.8, Key::Digit6),
        ]
        .into_iter()
        .peekable();
        // (start s, length s, card x): where the card finger rests
        let windows = [
            (1.2, 0.6, 0.75f32),
            (2.1, 0.6, 0.25),
            (3.0, 0.6, 0.75),
            (3.9, 0.6, 0.25),
        ];
        let mut on_card = false;
        let mut next_key = Instant::now();
        let mut key_up_at: Option<(Instant, Key)> = None;
        let mut next_click = Instant::now() + Duration::from_millis(500);
        let mut click_up_at: Option<Instant> = None;
        while Instant::now() < t_end {
            let now = Instant::now();
            if let Some(&(at, k)) = swaps.peek()
                && now.duration_since(start).as_secs_f64() >= at
            {
                inj.key(k, true);
                inj.key(k, false);
                swaps.next();
            }
            if now >= next_key {
                let k = keys[i % keys.len()];
                i += 1;
                inj.key(k, true);
                key_up_at = Some((now + Duration::from_millis(120), k));
                next_key = now + Duration::from_millis(250 + (rnd() * 150.0) as u64);
            }
            // a trackpad click every ~700 ms, through the window event path like the real button
            if now >= next_click {
                inj.click(true);
                click_up_at = Some(now + Duration::from_millis(80));
                next_click = now + Duration::from_millis(700);
            }
            if let Some(at) = click_up_at
                && now >= at
            {
                inj.click(false);
                click_up_at = None;
            }
            if let Some((at, k)) = key_up_at
                && now >= at
            {
                inj.key(k, false);
                key_up_at = None;
            }
            // a finger resting on a picker card, in its windows: nothing else touches then
            let el = now.duration_since(start).as_secs_f64();
            if let Some(&(_, _, x)) = windows.iter().find(|w| el >= w.0 && el < w.0 + w.1) {
                on_card = true;
                let _ = tx.send(InputEvent::Touch(oqo_io::TouchFrame {
                    t: clock::now(),
                    touches: vec![demo::finger(
                        live::SYNTHETIC_ID + 1,
                        oqo_io::TouchPhase::Touching,
                        x,
                        0.5,
                    )],
                }));
                std::thread::sleep(Duration::from_micros(8000));
                continue;
            }
            if on_card {
                // lift it (an empty frame), and let the strip finger start again next time round
                on_card = false;
                let _ = tx.send(InputEvent::Touch(oqo_io::TouchFrame {
                    t: clock::now(),
                    touches: vec![],
                }));
            }
            // one synthetic finger sliding on strip 0 at ~125 Hz
            phase_y = (phase_y + 0.004) % 1.0;
            let y = 0.2 + 0.6 * (phase_y * std::f32::consts::TAU).sin().abs();
            let _ = tx.send(InputEvent::Touch(oqo_io::TouchFrame {
                t: clock::now(),
                touches: vec![demo::finger(
                    live::SYNTHETIC_ID,
                    oqo_io::TouchPhase::Touching,
                    0.1,
                    y,
                )],
            }));
            std::thread::sleep(Duration::from_micros(8000));
        }
        let _ = tx.send(InputEvent::Touch(oqo_io::TouchFrame {
            t: clock::now(),
            touches: vec![],
        }));
    });
}
