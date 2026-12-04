//! lab-audio: audio-out spike. Throwaway prototype; decisions live in plans/spike-audio.md.
//!
//!   just try audio                         play notes from the terminal keys (Esc quits)
//!   just try audio play --buffer 64 --sched --rec scratch/keys.jsonl
//!   just try audio latency --buffer 64 --secs 10 [--sched] [--load 4]
//!   just try audio render <log.jsonl> [out.wav]    offline: input log -> WAV (+ stats)
//!   just try audio analyze <file.wav>
//!   just try audio gen-log <out.jsonl>     write a small demo input log
//!   just try audio devices                 HAL info for the default output

#![allow(dead_code)] // throwaway lab: probe fields kept for ad-hoc inspection

mod clock;
mod device;
mod engine;
mod live;
mod offline;
mod report;
mod synth;

use oqo_io::{InputEvent, Key, KeyEvent, LogWriter, Nanos};
use std::io::{BufReader, Read};
use std::path::PathBuf;
use std::time::{Duration, Instant};

// Debug builds abort if the audio callback allocates (see live.rs).
#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

struct Args(Vec<String>);

impl Args {
    fn flag(&mut self, name: &str) -> bool {
        let n = self.0.len();
        self.0.retain(|a| a != name);
        self.0.len() != n
    }
    fn opt<T: std::str::FromStr>(&mut self, name: &str) -> Option<T> {
        let i = self.0.iter().position(|a| a == name)?;
        self.0.remove(i);
        if i < self.0.len() {
            self.0.remove(i).parse().ok()
        } else {
            None
        }
    }
}

fn main() {
    let mut a = Args(std::env::args().skip(1).collect());
    let cmd = if a.0.is_empty() {
        "play".to_string()
    } else {
        a.0.remove(0)
    };
    let res = match cmd.as_str() {
        "play" => play(&mut a),
        "latency" => latency(&mut a),
        "render" => render(&mut a),
        "analyze" => analyze(&mut a),
        "gen-log" => gen_log(&mut a),
        "devices" => {
            println!(
                "{}",
                device::default_output()
                    .map_or("no default output".into(), |i| device::describe(&i))
            );
            Ok(())
        }
        other => Err(format!(
            "unknown command {other:?}; see the header of src/main.rs"
        )),
    };
    if let Err(e) = res {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn warn_bluetooth(info: &Option<device::OutputInfo>) {
    if info
        .as_ref()
        .and_then(|i| i.transport)
        .is_some_and(|t| t.is_bluetooth())
    {
        eprintln!(
            "WARNING: default output is Bluetooth: expect 100-250 ms extra latency. Use built-in speakers or wired headphones."
        );
    }
}

fn live_cfg(a: &mut Args, gain: f32) -> live::Config {
    live::Config {
        buffer: a.opt("--buffer"),
        sched: a.flag("--sched"),
        safety_frames: device::default_output()
            .and_then(|i| i.safety_offset)
            .unwrap_or(0),
        gain: a.opt("--vol").unwrap_or(gain),
    }
}

// ---------------------------------------------------------------- play

fn char_to_key(c: u8) -> Option<Key> {
    use Key::*;
    Some(match c.to_ascii_lowercase() {
        b'`' => Grave,
        b'1' => Digit1,
        b'2' => Digit2,
        b'3' => Digit3,
        b'4' => Digit4,
        b'5' => Digit5,
        b'6' => Digit6,
        b'7' => Digit7,
        b'8' => Digit8,
        b'9' => Digit9,
        b'0' => Digit0,
        b'-' => Minus,
        b'=' => Equal,
        b'q' => Q,
        b'w' => W,
        b'e' => E,
        b'r' => R,
        b't' => T,
        b'y' => Y,
        b'u' => U,
        b'i' => I,
        b'o' => O,
        b'p' => P,
        b'[' => LeftBracket,
        b']' => RightBracket,
        b'\\' => Backslash,
        b'a' => A,
        b's' => S,
        b'd' => D,
        b'f' => F,
        b'g' => G,
        b'h' => H,
        b'j' => J,
        b'k' => K,
        b'l' => L,
        b';' => Semicolon,
        b'\'' => Quote,
        b'z' => Z,
        b'x' => X,
        b'c' => C,
        b'v' => V,
        b'b' => B,
        b'n' => N,
        b'm' => M,
        b',' => Comma,
        b'.' => Period,
        b'/' => Slash,
        _ => return None,
    })
}

struct RawMode(libc::termios);

impl RawMode {
    fn enter() -> Option<Self> {
        // SAFETY: termios calls on stdin with a zeroed out-struct.
        unsafe {
            let mut t: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(0, &mut t) != 0 {
                return None;
            }
            let orig = t;
            libc::cfmakeraw(&mut t);
            libc::tcsetattr(0, libc::TCSANOW, &t);
            Some(RawMode(orig))
        }
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        // SAFETY: restoring the termios we saved.
        unsafe { libc::tcsetattr(0, libc::TCSANOW, &self.0) };
    }
}

fn play(a: &mut Args) -> Result<(), String> {
    let rec: Option<PathBuf> = a.opt("--rec");
    let cfg = live_cfg(a, 0.8);
    let info = device::default_output();
    warn_bluetooth(&info);
    let mut live = live::start(&cfg, 1 << 12)?;
    let mut log = match rec {
        Some(p) => {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            Some(
                LogWriter::new(std::io::BufWriter::new(
                    std::fs::File::create(p).map_err(|e| e.to_string())?,
                ))
                .map_err(|e| e.to_string())?,
            )
        }
        None => None,
    };
    println!(
        "{} @ {} Hz, buffer {:?}, {}. Play with the letter/number rows (fourths layout, Z = C2). Esc quits.\r",
        live.device_name,
        live.sample_rate,
        cfg.buffer,
        if cfg.sched { "scheduled" } else { "immediate" }
    );
    let _raw = RawMode::enter();
    let hold = Duration::from_millis(250);
    let mut releases: Vec<(Instant, Key)> = Vec::new();
    let send = |live: &mut live::Live, log: &mut Option<LogWriter<_>>, key, down, t| {
        let _ = live.events.push(live::Msg { t, key, down });
        if let Some(l) = log {
            let _ = l.write(&InputEvent::Key(KeyEvent {
                t: Nanos(t),
                key,
                down,
            }));
        }
    };
    let mut stdin = std::io::stdin();
    loop {
        let timeout = releases.first().map_or(100, |(t, _)| {
            t.saturating_duration_since(Instant::now()).as_millis() as i32
        });
        let mut pfd = libc::pollfd {
            fd: 0,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one valid pollfd.
        let ready = unsafe { libc::poll(&mut pfd, 1, timeout) } > 0;
        if ready {
            let mut buf = [0u8; 64];
            let t = clock::now_ns();
            let n = stdin.read(&mut buf).unwrap_or(0);
            if n == 0 {
                break;
            }
            if buf[..n] == [0x1b] || buf[..n].contains(&3) {
                break;
            }
            for &c in &buf[..n] {
                if let Some(k) = char_to_key(c) {
                    send(&mut live, &mut log, k, true, t);
                    releases.push((Instant::now() + hold, k));
                }
            }
        }
        while releases.first().is_some_and(|(t, _)| *t <= Instant::now()) {
            let (_, k) = releases.remove(0);
            send(&mut live, &mut log, k, false, clock::now_ns());
        }
    }
    drop(_raw);
    println!("\nbye");
    Ok(())
}

// ------------------------------------------------------------- latency

fn latency(a: &mut Args) -> Result<(), String> {
    let secs: f64 = a.opt("--secs").unwrap_or(10.0);
    let load: usize = a.opt("--load").unwrap_or(0);
    let cfg = live_cfg(a, 0.05);
    let info = device::default_output();
    warn_bluetooth(&info);
    let cb_cap = 1 << 17;
    let mut live = live::start(&cfg, cb_cap)?;

    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut threads = Vec::new();
    for _ in 0..load {
        let stop = stop.clone();
        threads.push(std::thread::spawn(move || {
            let mut x = 1.0f64;
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                x = std::hint::black_box(x * 1.0000001 + 1e-9);
            }
        }));
    }

    // Synthetic key presses at jittered intervals, so arrival phase vs the
    // buffer clock is uniformly random.
    let mut rng = 0x2545F4914F6CDD1Du64;
    let mut hits = Vec::new();
    let mut cbs = Vec::new();
    let keys = [Key::A, Key::S, Key::D, Key::F, Key::G];
    let start = Instant::now();
    let mut i = 0;
    while start.elapsed().as_secs_f64() < secs {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        let k = keys[i % keys.len()];
        i += 1;
        let _ = live.events.push(live::Msg {
            t: clock::now_ns(),
            key: k,
            down: true,
        });
        std::thread::sleep(Duration::from_millis(40));
        let _ = live.events.push(live::Msg {
            t: clock::now_ns(),
            key: k,
            down: false,
        });
        std::thread::sleep(Duration::from_micros(60_000 + rng % 100_000));
        while let Ok(c) = live.cbs.pop() {
            cbs.push(c);
        }
        while let Ok(h) = live.hits.pop() {
            hits.push(h);
        }
    }
    std::thread::sleep(Duration::from_millis(100));
    while let Ok(c) = live.cbs.pop() {
        cbs.push(c);
    }
    while let Ok(h) = live.hits.pop() {
        hits.push(h);
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    for t in threads {
        let _ = t.join();
    }
    drop(live.stream);
    // First callbacks include stream warm-up: drop 10.
    let cbs = cbs.get(10..).unwrap_or(&[]);
    let p = report::Params {
        device: &live.device_name,
        sr: live.sample_rate,
        requested_buffer: live.requested_buffer,
        sched: cfg.sched,
        load,
        secs,
        info: info.as_ref(),
    };
    print!("{}", report::build(&p, cbs, &hits));
    Ok(())
}

// ------------------------------------------------------- offline senses

fn render(a: &mut Args) -> Result<(), String> {
    let log =
        a.0.first()
            .ok_or("usage: render <log.jsonl> [out.wav]")?
            .clone();
    let out = PathBuf::from(
        a.0.get(1)
            .cloned()
            .unwrap_or_else(|| "scratch/render.wav".into()),
    );
    let f = std::fs::File::open(&log).map_err(|e| format!("{log}: {e}"))?;
    let samples =
        offline::render_log(BufReader::new(f), offline::SAMPLE_RATE).map_err(|e| e.to_string())?;
    if let Some(d) = out.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    offline::write_wav(&out, &samples, offline::SAMPLE_RATE).map_err(|e| e.to_string())?;
    println!("wrote {}", out.display());
    print_analysis(&samples, offline::SAMPLE_RATE);
    Ok(())
}

fn analyze(a: &mut Args) -> Result<(), String> {
    let p = a.0.first().ok_or("usage: analyze <file.wav>")?;
    let (s, sr) = offline::read_wav(std::path::Path::new(p)).map_err(|e| e.to_string())?;
    print_analysis(&s, sr);
    Ok(())
}

fn print_analysis(s: &[f32], sr: u32) {
    println!("{:?}", offline::stats(s));
    let on: Vec<String> = offline::onsets(s, sr, 0.003, 0.05)
        .iter()
        .map(|&i| format!("{:.2}ms", i as f64 * 1e3 / sr as f64))
        .collect();
    println!("onsets: {}", on.join(" "));
}

fn gen_log(a: &mut Args) -> Result<(), String> {
    let p = a.0.first().ok_or("usage: gen-log <out.jsonl>")?;
    if let Some(d) = std::path::Path::new(p).parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let f = std::fs::File::create(p).map_err(|e| e.to_string())?;
    let mut w = LogWriter::new(std::io::BufWriter::new(f)).map_err(|e| e.to_string())?;
    let t0 = 1_000_000_000u64;
    for (i, k) in [Key::Z, Key::C, Key::B, Key::M, Key::B, Key::C, Key::Z]
        .into_iter()
        .enumerate()
    {
        for (dt, down) in [(0, true), (200, false)] {
            let t = t0 + (i as u64 * 300 + dt) * 1_000_000;
            w.write(&InputEvent::Key(KeyEvent {
                t: Nanos(t),
                key: k,
                down,
            }))
            .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
