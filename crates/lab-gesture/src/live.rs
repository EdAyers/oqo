//! Live plumbing: input events → control thread (session, log, param
//! smoothing happens in the synth) → SPSC ring → audio callback. Probes flow
//! back so key → sound and touch → param latency are measured on the real path.

use crate::engine::Engine;
use crate::session::{AudioMsg, Session};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use lab_audio::clock;
use lab_audio::report::pct;
use oqo_io::{InputEvent, LogWriter};
use std::io::BufWriter;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// One message through the ring, with the timestamps needed to measure it.
#[derive(Clone, Copy)]
pub struct Wire {
    /// When the input happened as far as we can tell (key: stamped on arrival
    /// in the window handler; touch: the device's frame timestamp).
    pub t_origin: u64,
    /// When the control thread pushed it.
    pub t_ctrl: u64,
    pub msg: AudioMsg,
    /// Injected by `--selftest` (touch id >= SYNTHETIC_ID), not a finger.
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
    /// Callback actually started running.
    pub cb_start: u64,
    /// HAL host time at which the buffer's first frame is presented to the device.
    pub cb_host: u64,
    pub frames: u32,
}

pub struct Audio {
    pub stream: cpal::Stream,
    pub probes: rtrb::Consumer<Probe>,
    pub device_name: String,
    pub sample_rate: u32,
}

pub fn start_audio(buffer: u32, gain: f32) -> Result<(Audio, rtrb::Producer<Wire>), String> {
    clock::init();
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or("no output device")?;
    let name = device
        .description()
        .map(|d| d.to_string())
        .unwrap_or_else(|_| "?".into());
    let sup = device.default_output_config().map_err(|e| e.to_string())?;
    if sup.sample_format() != cpal::SampleFormat::F32 {
        return Err(format!(
            "unsupported sample format {:?}",
            sup.sample_format()
        ));
    }
    let sample_rate = sup.sample_rate();
    let channels = sup.channels() as usize;
    let config = cpal::StreamConfig {
        channels: sup.channels(),
        sample_rate,
        buffer_size: cpal::BufferSize::Fixed(buffer),
    };
    let (tx, mut rx) = rtrb::RingBuffer::<Wire>::new(4096);
    let (mut probe_tx, probes) = rtrb::RingBuffer::<Probe>::new(16384);
    let mut engine = Engine::new(sample_rate);
    let mut mono = vec![0.0f32; 16384]; // allocated here, never in the callback
    let stream = device
        .build_output_stream(
            config,
            move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
                assert_no_alloc::assert_no_alloc(|| {
                    let cb_start = clock::now_ns();
                    let cb_host = info.timestamp().callback.as_nanos() as u64;
                    let frames = data.len() / channels;
                    if frames > mono.len() {
                        data.fill(0.0);
                        return;
                    }
                    while let Ok(w) = rx.pop() {
                        // immediate placement: sample 0 of this buffer
                        engine.push(engine.pos, w.msg);
                        if matches!(w.msg, AudioMsg::Key { down: false, .. }) {
                            continue; // key-ups are not a latency of interest
                        }
                        let _ = probe_tx.push(Probe {
                            synthetic: w.synthetic,
                            is_key: matches!(w.msg, AudioMsg::Key { down: true, .. }),
                            t_origin: w.t_origin,
                            t_ctrl: w.t_ctrl,
                            cb_start,
                            cb_host,
                            frames: frames as u32,
                        });
                    }
                    let out = &mut mono[..frames];
                    engine.render(out);
                    for (f, frame) in data.chunks_mut(channels).enumerate() {
                        frame.fill(out[f] * gain);
                    }
                });
            },
            |e| eprintln!("stream error: {e}"),
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((
        Audio {
            stream,
            probes,
            device_name: name,
            sample_rate,
        },
        tx,
    ))
}

/// Input-side timing, collected by the control thread (microseconds).
#[derive(Default)]
pub struct InputStats {
    /// Touch frame: arrival at control thread minus the device's frame timestamp.
    pub touch_lag_us: Vec<f64>,
    /// Key: arrival at control thread minus the stamp taken in the window handler.
    pub key_hop_us: Vec<f64>,
    /// Interval between consecutive touch frames, by device timestamp / by arrival.
    pub touch_dt_dev_us: Vec<f64>,
    pub touch_dt_arr_us: Vec<f64>,
}

pub struct Shared {
    pub session: Mutex<Session>,
    pub stats: Mutex<InputStats>,
    pub stop: AtomicBool,
}

pub type LogFile = LogWriter<BufWriter<std::fs::File>>;

unsafe extern "C" {
    fn pthread_set_qos_class_self_np(qos_class: u32, relative_priority: i32) -> i32;
}

/// Ask the scheduler to treat this thread as latency-critical (UI-interactive QoS):
/// it keeps the thread on a performance core with short wake-up latency.
fn set_interactive_qos() {
    // SAFETY: plain libc call with two integers; QOS_CLASS_USER_INTERACTIVE = 0x21.
    unsafe { pthread_set_qos_class_self_np(0x21, 0) };
}

/// The control thread: the only place input events are interpreted live.
pub fn spawn_control(
    rx: Receiver<InputEvent>,
    mut tx: rtrb::Producer<Wire>,
    shared: Arc<Shared>,
    mut log: Option<LogFile>,
) -> JoinHandle<Option<LogFile>> {
    std::thread::spawn(move || {
        set_interactive_qos();
        let mut out = Vec::new();
        let mut last_dev: Option<u64> = None;
        let mut last_arr: Option<u64> = None;
        let mut last_flush = std::time::Instant::now();
        while !shared.stop.load(Ordering::Relaxed) {
            let Ok(ev) = rx.recv_timeout(Duration::from_millis(50)) else {
                continue;
            };
            let now = clock::now_ns();
            let synthetic = matches!(&ev, InputEvent::Touch(f) if f.touches.iter().any(|t| t.id >= SYNTHETIC_ID));
            if let Some(l) = log.as_mut() {
                let _ = l.write(&ev);
                if last_flush.elapsed() > Duration::from_millis(500) {
                    let _ = l.flush();
                    last_flush = std::time::Instant::now();
                }
            }
            if !synthetic {
                let mut st = shared.stats.lock().unwrap();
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
            shared.session.lock().unwrap().feed(&ev, &mut out);
            for &msg in &out {
                let _ = tx.push(Wire {
                    t_origin: ev.t().0,
                    t_ctrl: now,
                    msg,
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

/// "Ours": event stamp → our last sample of the buffer handed to CoreAudio
/// (wait for the callback + one buffer). Excludes HAL safety offset, device
/// and stream latency, and everything before the stamp.
fn ours_ms(p: &Probe, sr: u32) -> f64 {
    (p.cb_start as f64 - p.t_origin as f64) / 1e6 + p.frames as f64 / sr as f64 * 1e3
}

fn row(name: &str, v: &mut [f64], note: &str) -> String {
    if v.is_empty() {
        return format!("  {name:<44} (no samples)\n");
    }
    format!(
        "  {name:<44} n={:<5} min {:7.3}  p50 {:7.3}  p95 {:7.3}  max {:7.3} ms  {note}\n",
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
    if let Some(i) = lab_audio::device::default_output() {
        o += &format!("HAL: {}\n", lab_audio::device::describe(&i));
    }
    let ms = |f: &dyn Fn(&Probe) -> f64, ps: &[Probe]| -> Vec<f64> { ps.iter().map(f).collect() };
    for (name, ps) in [
        ("KEY-DOWN (window event stamp -> ...)", &lat.key),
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
            &mut ms(&|p| (p.cb_start as f64 - p.t_ctrl as f64) / 1e6, ps),
            "",
        );
        o += &row(
            "ours = A+B + one buffer (to samples handed over)",
            &mut ms(&|p| ours_ms(p, sr), ps),
            "<- the roadmap number",
        );
        o += &row(
            "presented: stamp -> first frame of buffer at device",
            &mut ms(&|p| (p.cb_host as f64 - p.t_origin as f64) / 1e6, ps),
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
