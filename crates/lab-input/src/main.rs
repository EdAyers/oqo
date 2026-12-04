use lab_input::edge::{keys, touch};
use lab_input::rollover::Rollover;
use lab_input::summary::{Live, Summary};
use lab_input::{load_log, synth, view};
use oqo_io::{InputEvent, Key, LogWriter};
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const USAGE: &str = "\
usage: lab-input [--rollover] [--grab] [--secs N] [--pressure-scale F]
       lab-input replay <log.jsonl> [--rollover]
       lab-input doctor
       lab-input synth <out.jsonl>

Live: shows touches + held keys, writes scratch/input-<time>.jsonl.
Quit with Ctrl+Esc (or Ctrl-C when not grabbing).
--grab  swallow keys/mouse/gestures while running (needs Accessibility; hard cap --secs, default 120)
--rollover  chord rollover/ghosting test instead of the free view";

static SIGINT: AtomicBool = AtomicBool::new(false);
extern "C" fn on_sigint(_: i32) {
    SIGINT.store(true, Ordering::Relaxed);
}
unsafe extern "C" {
    fn signal(sig: i32, handler: extern "C" fn(i32)) -> usize;
    fn tcflush(fd: i32, q: i32) -> i32;
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |f: &str| args.iter().any(|a| a == f);
    let value = |f: &str| {
        args.iter()
            .position(|a| a == f)
            .and_then(|i| args.get(i + 1))
    };
    let code = match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            0
        }
        Some("doctor") => doctor(),
        Some("synth") => match args.get(1) {
            Some(p) => write_synth(p),
            None => usage_err(),
        },
        Some("replay") => match args.get(1) {
            Some(p) => replay(p, flag("--rollover")),
            None => usage_err(),
        },
        _ => live(
            flag("--rollover"),
            flag("--grab"),
            value("--secs").and_then(|s| s.parse().ok()),
            value("--pressure-scale")
                .and_then(|s| s.parse().ok())
                .unwrap_or(1.0),
        ),
    };
    std::process::exit(code);
}

fn usage_err() -> i32 {
    eprintln!("{USAGE}");
    2
}

fn write_synth(path: &str) -> i32 {
    let mut w = LogWriter::new(BufWriter::new(std::fs::File::create(path).unwrap())).unwrap();
    for e in synth::events() {
        w.write(&e).unwrap();
    }
    w.into_inner().flush().unwrap();
    0
}

fn replay(path: &str, rollover: bool) -> i32 {
    let evs = match load_log(&PathBuf::from(path)) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("{path}: {e}");
            return 1;
        }
    };
    print!("{}", Summary::from_events(&evs));
    if rollover {
        let mut r = Rollover::default();
        for e in &evs {
            if let InputEvent::Key(k) = e {
                r.apply(k);
            }
        }
        println!(
            "\nrollover ({} of {} chords reached):",
            r.results.len(),
            lab_input::rollover::CHORDS.len()
        );
        print!("{}", r.report());
    }
    0
}

fn doctor() -> i32 {
    println!("Multitouch:");
    match touch::devices() {
        Ok(d) => {
            for (i, dev) in d.iter().enumerate() {
                println!(
                    "  device {i}: builtin={} surface {:.1} x {:.1} mm",
                    dev.builtin, dev.width_mm, dev.height_mm
                );
            }
            if d.is_empty() {
                println!("  no devices");
            }
        }
        Err(e) => println!("  FAILED: {e}"),
    }
    let p = keys::permissions();
    println!("Permissions (for the app running this: your terminal):");
    println!(
        "  Input Monitoring: {}",
        if p.input_monitoring {
            "granted"
        } else {
            "NOT granted"
        }
    );
    println!(
        "  Accessibility:    {}",
        if p.accessibility {
            "granted"
        } else {
            "NOT granted (only --grab needs it)"
        }
    );
    let (tx, _rx) = mpsc::channel();
    match keys::start(tx, None) {
        Ok(()) => println!("  listen-only event tap: created"),
        Err(e) => println!("  listen-only event tap: FAILED, {e}"),
    }
    0
}

struct RawMode(Option<String>);
impl RawMode {
    fn enter() -> Self {
        let saved = Command::new("stty")
            .arg("-g")
            .output()
            .ok()
            .filter(|o| o.status.success());
        let saved = saved.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
        if saved.is_some() {
            let _ = Command::new("stty").args(["-echo", "-icanon"]).status();
        }
        print!("\x1b[?1049h\x1b[?25l");
        Self(saved)
    }
}
impl Drop for RawMode {
    fn drop(&mut self) {
        print!("\x1b[?25h\x1b[?1049l");
        let _ = std::io::stdout().flush();
        // SAFETY: drop keystrokes typed during the session so they don't reach the shell.
        unsafe { tcflush(0, 0) };
        if let Some(s) = &self.0 {
            let _ = Command::new("stty").arg(s).status();
        }
    }
}

fn live(rollover: bool, grab: bool, secs: Option<f64>, pressure_scale: f32) -> i32 {
    let secs = secs.or(grab.then_some(120.0));
    let (tx, rx) = mpsc::channel();
    // SAFETY: handler only stores to an atomic.
    unsafe { signal(2, on_sigint) };
    if !keys::permissions().input_monitoring {
        keys::request_input_monitoring();
    }
    let mut status = String::new();
    match touch::start(tx.clone(), pressure_scale) {
        Ok(d) => status += &format!("trackpad ok ({} dev) ", d.len()),
        Err(e) => status += &format!("TRACKPAD FAILED: {e} "),
    }
    let grab_ns = grab.then(|| (secs.unwrap_or(120.0) * 1e9) as u64);
    match keys::start(tx, grab_ns) {
        Ok(()) => {
            status += if grab {
                "keys ok (grabbing) "
            } else {
                "keys ok "
            }
        }
        Err(e) => status += &format!("KEYS FAILED: {e} "),
    }
    let stamp = Command::new("date")
        .arg("+%Y%m%d-%H%M%S")
        .output()
        .map_or("now".into(), |o| {
            String::from_utf8_lossy(&o.stdout).trim().to_string()
        });
    let path = PathBuf::from(format!("scratch/input-{stamp}.jsonl"));
    let _ = std::fs::create_dir_all("scratch");
    let mut log = LogWriter::new(BufWriter::new(
        std::fs::File::create(&path).expect("create log"),
    ))
    .unwrap();

    let mut state = Live::default();
    let mut sum = Summary::default();
    let mut roll = Rollover::default();
    let start = Instant::now();
    let mut last_draw = Instant::now() - Duration::from_secs(1);
    let mut quit = false;
    let mut pending = true;
    {
        let _raw = RawMode::enter();
        while !quit
            && !SIGINT.load(Ordering::Relaxed)
            && secs.is_none_or(|s| start.elapsed().as_secs_f64() < s)
        {
            let mut dirty = false;
            if let Ok(first) = rx.recv_timeout(Duration::from_millis(16)) {
                for ev in std::iter::once(first).chain(rx.try_iter()) {
                    let _ = log.write(&ev);
                    state.apply(&ev);
                    sum.observe(&ev);
                    if let InputEvent::Key(k) = &ev {
                        roll.apply(k);
                        if k.down
                            && k.key == Key::Escape
                            && state
                                .held
                                .iter()
                                .any(|h| matches!(h, Key::LeftControl | Key::RightControl))
                        {
                            quit = true;
                        }
                    }
                    dirty = true;
                }
            }
            pending |= dirty;
            let since = last_draw.elapsed();
            if since > Duration::from_millis(33) && (pending || since > Duration::from_millis(250))
            {
                {
                    let s = if rollover {
                        view::rollover(&state, &roll, &status)
                    } else {
                        view::live(&state, &sum, &status)
                    };
                    let mut out = String::from("\x1b[H");
                    for l in s.lines() {
                        out += l;
                        out += "\x1b[K\n";
                    }
                    out += "\x1b[J";
                    print!("{out}");
                    let _ = std::io::stdout().flush();
                    last_draw = Instant::now();
                    pending = false;
                }
            }
        }
    }
    let _ = log.into_inner().flush();
    println!("{status}");
    println!(
        "device timestamps off the host clock: {}",
        lab_input::edge::clock::fallbacks()
    );
    print!("{sum}");
    if rollover {
        print!("\nrollover:\n{}", roll.report());
    }
    println!("log: {}", path.display());
    0
}
