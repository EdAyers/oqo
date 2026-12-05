//! Live plumbing: window/touch events → control thread (session, log) → `rtrb`
//! command ring → audio callback (engine) → speakers; telemetry flows back
//! through the engine's latest-value cells. Probes ride along so key → sound
//! and touch → param latency are measured on the real path.

use crate::Track;
use crate::session::Session;
use crate::ui::{self, Hud, Views};
use oqo_edge::audio::{self, AudioOut, CallbackInfo};
use oqo_edge::clock;
use oqo_edge::window::Frontend;
use oqo_engine::Shared;
use oqo_gfx::scene::Scene;
use oqo_io::{InputEvent, LogWriter};
use oqo_module::{Command, NoteMsg, Reply};
use std::io::BufWriter;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// One command through the ring, with the timestamps needed to measure it.
pub struct Wire {
    /// When the input happened as far as we can tell (key: stamped on arrival
    /// in the window handler; touch: the device's frame timestamp).
    pub t_origin: u64,
    /// When the control thread pushed it.
    pub t_ctrl: u64,
    pub cmd: Command,
    /// Injected by `--selftest` (touch id ≥ [`SYNTHETIC_ID`]), not a finger.
    pub synthetic: bool,
}

/// Touch ids at or above this are synthetic (selftest), never a real finger.
pub const SYNTHETIC_ID: u32 = 9000;

#[derive(Clone, Copy)]
pub struct Probe {
    pub synthetic: bool,
    pub is_key: bool,
    pub t_origin: u64,
    pub t_ctrl: u64,
    pub started: u64,
    pub presented: u64,
    pub frames: u32,
}

pub struct Audio {
    pub out: AudioOut,
    pub probes: rtrb::Consumer<Probe>,
    pub replies: rtrb::Consumer<Reply>,
    pub shared: Arc<Shared>,
}

pub fn start_audio(
    track: &Track,
    buffer: u32,
    gain: f32,
) -> Result<(Audio, rtrb::Producer<Wire>), String> {
    let sr = audio::default_rate()?;
    let (mut engine, shared) = track.engine(sr as f32)?;
    let (tx, mut rx) = rtrb::RingBuffer::<Wire>::new(4096);
    let (mut probe_tx, probes) = rtrb::RingBuffer::<Probe>::new(16384);
    let (mut reply_tx, replies) = rtrb::RingBuffer::<Reply>::new(64);
    let out = audio::start(
        buffer,
        gain,
        move |l: &mut [f32], r: &mut [f32], info: CallbackInfo| {
            oqo_engine::enable_ftz();
            while let Ok(w) = rx.pop() {
                let probe = match &w.cmd {
                    Command::Note {
                        msg: NoteMsg::On { .. },
                        ..
                    } => Some(true),
                    Command::SetParam { .. } => Some(false),
                    _ => None,
                };
                engine.push_command(w.cmd);
                if let Some(is_key) = probe {
                    let _ = probe_tx.push(Probe {
                        synthetic: w.synthetic,
                        is_key,
                        t_origin: w.t_origin,
                        t_ctrl: w.t_ctrl,
                        started: info.started,
                        presented: info.presented,
                        frames: l.len() as u32,
                    });
                }
            }
            engine.process(l, r);
            // hand back what left the engine (retired modules, drop counts) while the ring
            // has room: a reply must never be dropped here (a module's drop is a free)
            while reply_tx.slots() > 0 {
                let Some(rep) = engine.poll_reply() else {
                    break;
                };
                let _ = reply_tx.push(rep);
            }
        },
    )?;
    Ok((
        Audio {
            out,
            probes,
            replies,
            shared,
        },
        tx,
    ))
}

/// Input-side timing, collected by the control thread (microseconds).
#[derive(Default)]
pub struct InputStats {
    /// Touch frame: arrival at the control thread minus the device's frame timestamp.
    pub touch_lag_us: Vec<f64>,
    /// Key: arrival at the control thread minus the stamp taken in the window handler.
    pub key_hop_us: Vec<f64>,
    /// Interval between consecutive touch frames, by device timestamp / by arrival.
    pub touch_dt_dev_us: Vec<f64>,
    pub touch_dt_arr_us: Vec<f64>,
}

pub struct Control {
    pub session: Mutex<Session>,
    pub stats: Mutex<InputStats>,
    pub stop: AtomicBool,
}

/// Drops what the engine sends back (retired modules: this is where they are freed, off
/// the audio thread) and totals the drop counters. Runs until `stop`; the join handle
/// returns `(events, commands)` dropped and how many modules were retired.
pub fn spawn_reaper(
    mut replies: rtrb::Consumer<Reply>,
    stop: Arc<AtomicBool>,
) -> JoinHandle<(u32, u32, usize)> {
    std::thread::spawn(move || {
        let (mut ev, mut cmd, mut retired) = (0, 0, 0);
        loop {
            let done = stop.load(Ordering::Relaxed);
            while let Ok(r) = replies.pop() {
                match r {
                    Reply::Dropped { events, commands } => {
                        ev = events;
                        cmd = commands;
                    }
                    Reply::Retired(m) => {
                        retired += 1;
                        drop(m);
                    }
                    _ => {}
                }
            }
            if done {
                return (ev, cmd, retired);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    })
}

pub type LogFile = LogWriter<BufWriter<std::fs::File>>;

/// The control thread: the only place input events are interpreted live.
pub fn spawn_control(
    rx: Receiver<InputEvent>,
    mut tx: rtrb::Producer<Wire>,
    ctl: Arc<Control>,
    mut log: Option<LogFile>,
) -> JoinHandle<Option<LogFile>> {
    std::thread::spawn(move || {
        oqo_edge::thread::set_interactive_qos();
        let mut out = Vec::new();
        let mut last_dev: Option<u64> = None;
        let mut last_arr: Option<u64> = None;
        let mut last_flush = std::time::Instant::now();
        let t = clock::now().0;
        for cmd in ctl.session.lock().unwrap().start() {
            let _ = tx.push(Wire {
                t_origin: t,
                t_ctrl: t,
                cmd,
                synthetic: false,
            });
        }
        while !ctl.stop.load(Ordering::Relaxed) {
            let Ok(ev) = rx.recv_timeout(Duration::from_millis(50)) else {
                continue;
            };
            let now = clock::now().0;
            let synthetic = matches!(&ev, InputEvent::Touch(f) if f.touches.iter().any(|t| t.id >= SYNTHETIC_ID));
            if let Some(l) = log.as_mut() {
                let _ = l.write(&ev);
                if last_flush.elapsed() > Duration::from_millis(500) {
                    let _ = l.flush();
                    last_flush = std::time::Instant::now();
                }
            }
            if !synthetic {
                let mut st = ctl.stats.lock().unwrap();
                match &ev {
                    InputEvent::Touch(f) if !f.touches.is_empty() => {
                        if st.touch_lag_us.len() < 100_000 {
                            st.touch_lag_us.push((now as f64 - f.t.0 as f64) / 1e3);
                        }
                        if let (Some(d), Some(a)) = (last_dev, last_arr) {
                            let (dd, da) = (f.t.0 as f64 - d as f64, now as f64 - a as f64);
                            if dd < 50e6 && st.touch_dt_dev_us.len() < 100_000 {
                                st.touch_dt_dev_us.push(dd / 1e3);
                                st.touch_dt_arr_us.push(da / 1e3);
                            }
                        }
                        last_dev = Some(f.t.0);
                        last_arr = Some(now);
                    }
                    InputEvent::Touch(_) => last_dev = None,
                    InputEvent::Key(k) if st.key_hop_us.len() < 100_000 => {
                        st.key_hop_us.push((now as f64 - k.t.0 as f64) / 1e3);
                    }
                    _ => {}
                }
            }
            out.clear();
            ctl.session.lock().unwrap().feed(&ev, &mut out);
            for cmd in out.drain(..) {
                let _ = tx.push(Wire {
                    t_origin: ev.t().0,
                    t_ctrl: now,
                    cmd,
                    synthetic,
                });
            }
        }
        if let Some(l) = log.as_mut() {
            let _ = l.flush();
        }
        log
    })
}

// ---------------------------------------------------------------- the screen

/// What the window asks for each frame: scene from session + telemetry.
pub struct LiveFront {
    pub ctl: Arc<Control>,
    pub audio_shared: Arc<Shared>,
    pub views: Views,
    pub n_params: usize,
    pub probes: rtrb::Consumer<Probe>,
    pub lat: Latency,
    pub sr: u32,
    pub device_line: String,
    /// Trackpad tick on each step of a stepped param (`--haptics`).
    pub haptics: bool,
    last_t: f32,
    clicks_seen: u64,
    clicks_now: u64,
    quit: bool,
}

impl LiveFront {
    pub fn new(
        ctl: Arc<Control>,
        audio: &mut Audio,
        views: Views,
        n_params: usize,
        device_line: String,
    ) -> (Self, rtrb::Consumer<Reply>) {
        let (_dummy_tx, probes_dummy) = rtrb::RingBuffer::<Probe>::new(1);
        let probes = std::mem::replace(&mut audio.probes, probes_dummy);
        let (_t, replies_dummy) = rtrb::RingBuffer::<Reply>::new(1);
        let replies = std::mem::replace(&mut audio.replies, replies_dummy);
        (
            Self {
                ctl,
                audio_shared: audio.shared.clone(),
                views,
                n_params,
                probes,
                lat: Latency::default(),
                sr: audio.out.sample_rate,
                device_line,
                haptics: false,
                last_t: 0.0,
                clicks_seen: 0,
                clicks_now: 0,
                quit: false,
            },
            replies,
        )
    }
}

impl Frontend for LiveFront {
    fn scene(&mut self, t: f32) -> Scene {
        self.lat.drain(&mut self.probes);
        let session = self.ctl.session.lock().unwrap().clone();
        self.quit = session.quit;
        // all 16 instrument words: after a live swap the module's param count changes
        let snap = self.audio_shared.snapshot(
            oqo_engine::shared::HOST_OFFSET,
            oqo_engine::host_params::HOST_PARAMS.len(),
        );
        let key_ms = self.lat.recent_key_ours_ms(self.sr);
        let hud = Hud {
            lines: vec![
                format!(
                    "key->samples {}  touch frames {}  keys {}  voices {}",
                    key_ms.map_or("--".to_string(), |m| format!("{m:.2}ms")),
                    session.n_touch_frames,
                    session.n_keys,
                    snap.host.voices.iter().filter(|v| v.active).count()
                ),
                self.device_line.clone(),
            ],
        };
        let dt = t - self.last_t;
        self.last_t = t;
        self.clicks_now = session.clicks;
        ui::build_views(&session, &snap, &mut self.views, t as f64, dt, &hud)
    }

    fn wants_capture(&self) -> bool {
        self.ctl.session.lock().unwrap().captured
    }

    fn quit_requested(&self) -> bool {
        self.quit
    }

    fn haptic_tick(&mut self) -> bool {
        let fire = self.haptics && self.clicks_now != self.clicks_seen;
        self.clicks_seen = self.clicks_now;
        fire
    }
}

// ---------------------------------------------------------------- latency

#[derive(Default)]
pub struct Latency {
    pub key: Vec<Probe>,
    /// Param updates caused by real fingers.
    pub params: Vec<Probe>,
    /// Param updates from `--selftest`'s synthetic finger.
    pub params_syn: Vec<Probe>,
}

impl Latency {
    pub fn drain(&mut self, c: &mut rtrb::Consumer<Probe>) {
        while let Ok(p) = c.pop() {
            if p.is_key {
                self.key.push(p);
            } else if p.synthetic {
                self.params_syn.push(p);
            } else {
                self.params.push(p);
            }
        }
    }

    /// Median of the last few key-down latencies "ours", ms (for the HUD).
    pub fn recent_key_ours_ms(&self, sr: u32) -> Option<f64> {
        let n = self.key.len();
        if n == 0 {
            return None;
        }
        let mut v: Vec<f64> = self.key[n.saturating_sub(16)..]
            .iter()
            .map(|p| ours_ms(p, sr))
            .collect();
        Some(pct(&mut v, 0.5))
    }
}

pub fn pct(v: &mut [f64], p: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[((v.len() - 1) as f64 * p).round() as usize]
}

/// "Ours": event stamp → our last sample of the buffer handed to CoreAudio
/// (wait for the callback + one buffer). Excludes the HAL safety offset, device
/// and stream latency, and everything before the stamp.
fn ours_ms(p: &Probe, sr: u32) -> f64 {
    (p.started as f64 - p.t_origin as f64) / 1e6 + p.frames as f64 / sr as f64 * 1e3
}

fn row(name: &str, v: &mut [f64], note: &str) -> String {
    if v.is_empty() {
        return format!("  {name:<46} (no samples)\n");
    }
    format!(
        "  {name:<46} n={:<5} min {:7.3}  p50 {:7.3}  p95 {:7.3}  max {:7.3} ms  {note}\n",
        v.len(),
        pct(v, 0.0),
        pct(v, 0.5),
        pct(v, 0.95),
        pct(v, 1.0)
    )
}

/// Full latency report for the end of a session.
pub fn report(lat: &Latency, stats: &InputStats, sr: u32, device: &str) -> String {
    let mut o = String::new();
    let frames = lat
        .key
        .iter()
        .chain(&lat.params)
        .chain(&lat.params_syn)
        .map(|p| p.frames)
        .max()
        .unwrap_or(0);
    let buf_ms = frames as f64 / sr as f64 * 1e3;
    o += &format!("device: {device}, {sr} Hz, observed buffer {frames} frames = {buf_ms:.2} ms\n");
    if let Some(i) = oqo_edge::hal::default_output() {
        o += &format!("HAL: {}\n", oqo_edge::hal::describe(&i));
    }
    let ms = |f: &dyn Fn(&Probe) -> f64, ps: &[Probe]| -> Vec<f64> { ps.iter().map(f).collect() };
    for (name, ps) in [
        ("NOTE-ON (window event stamp -> ...)", &lat.key),
        (
            "TOUCH PARAM UPDATE, real fingers (device frame stamp -> ...)",
            &lat.params,
        ),
        (
            "TOUCH PARAM UPDATE, synthetic (selftest; stamped at injection)",
            &lat.params_syn,
        ),
    ] {
        o += &format!("{name}\n");
        o += &row(
            "A: stamp -> control thread pushed to ring",
            &mut ms(&|p| (p.t_ctrl as f64 - p.t_origin as f64) / 1e6, ps),
            "",
        );
        o += &row(
            "B: ring -> audio callback started",
            &mut ms(&|p| (p.started as f64 - p.t_ctrl as f64) / 1e6, ps),
            "",
        );
        o += &row(
            "ours = A+B + one buffer (to samples handed over)",
            &mut ms(&|p| ours_ms(p, sr), ps),
            "<- the roadmap number",
        );
        o += &row(
            "presented: stamp -> first frame of buffer at device",
            &mut ms(&|p| (p.presented as f64 - p.t_origin as f64) / 1e6, ps),
            "adds HAL safety offset",
        );
    }
    o += "TOUCH INPUT TIMING, real fingers (control thread)\n";
    let mut lag: Vec<f64> = stats.touch_lag_us.iter().map(|v| v / 1e3).collect();
    o += &row(
        "frame arrival - device timestamp",
        &mut lag,
        "device->callback->channel; may include clock skew",
    );
    let mut dev: Vec<f64> = stats.touch_dt_dev_us.iter().map(|v| v / 1e3).collect();
    o += &row("frame interval (device timestamps)", &mut dev, "");
    let mut arr: Vec<f64> = stats.touch_dt_arr_us.iter().map(|v| v / 1e3).collect();
    o += &row(
        "frame interval (arrival)",
        &mut arr,
        "jitter = spread vs the line above",
    );
    let mut hop: Vec<f64> = stats.key_hop_us.iter().map(|v| v / 1e3).collect();
    o += &row(
        "key: window handler -> control thread",
        &mut hop,
        "thread hop only",
    );
    o
}
