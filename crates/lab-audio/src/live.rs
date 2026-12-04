//! Live output through cpal (CoreAudio underneath), key events in via an SPSC
//! ring, with per-event and per-callback probes streamed back out the same way.

use crate::clock;
use crate::engine::Engine;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use oqo_io::Key;

#[derive(Clone, Copy)]
pub struct Msg {
    pub t: u64,
    pub key: Key,
    pub down: bool,
}

/// One per callback.
#[derive(Clone, Copy)]
pub struct CbRec {
    /// Host time the HAL says this buffer starts (AudioTimeStamp.mHostTime).
    pub cb_host: u64,
    /// Host time when our callback actually began running.
    pub now_start: u64,
    pub now_end: u64,
    /// cpal's estimate of when the first frame leaves the device.
    pub playback: u64,
    pub frames: u32,
}

/// One per key-down picked up by the callback.
#[derive(Clone, Copy)]
pub struct Hit {
    pub event_t: u64,
    pub cb_host: u64,
    pub now_start: u64,
    pub playback: u64,
    /// Sample offset of the event within this buffer (may exceed it if scheduled later).
    pub offset: u32,
    pub frames: u32,
    /// Index of the first nonzero output sample at/after `offset`, if in this buffer.
    pub first_nonzero: Option<u32>,
}

pub struct Config {
    pub buffer: Option<u32>,
    pub sched: bool,
    /// HAL safety offset in frames (used to size the scheduled lookahead).
    pub safety_frames: u32,
    pub gain: f32,
}

pub struct Live {
    pub stream: cpal::Stream,
    pub events: rtrb::Producer<Msg>,
    pub cbs: rtrb::Consumer<CbRec>,
    pub hits: rtrb::Consumer<Hit>,
    pub device_name: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub requested_buffer: Option<u32>,
}

pub fn start(cfg: &Config, cb_capacity: usize) -> Result<Live, String> {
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
    let channels = sup.channels();
    let config = cpal::StreamConfig {
        channels,
        sample_rate,
        buffer_size: cfg
            .buffer
            .map_or(cpal::BufferSize::Default, cpal::BufferSize::Fixed),
    };

    let (events, mut ev_rx) = rtrb::RingBuffer::<Msg>::new(1024);
    let (mut cb_tx, cbs) = rtrb::RingBuffer::<CbRec>::new(cb_capacity);
    let (mut hit_tx, hits) = rtrb::RingBuffer::<Hit>::new(4096);

    let mut engine = Engine::new(sample_rate);
    let mut mono = vec![0.0f32; 16384]; // allocated here, not in the callback
    let sched = cfg.sched;
    let safety = cfg.safety_frames as f64;
    let gain = cfg.gain;
    let ch = channels as usize;
    let sr = sample_rate as f64;

    let stream = device
        .build_output_stream(
            config,
            move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
                // Allocation here aborts debug builds (assert_no_alloc).
                assert_no_alloc::assert_no_alloc(|| {
                    let now_start = clock::now_ns();
                    let ts = info.timestamp();
                    let cb_host = ts.callback.as_nanos() as u64;
                    let playback = ts.playback.as_nanos() as u64;
                    let frames = data.len() / ch;
                    if frames > mono.len() {
                        data.fill(0.0);
                        return;
                    }
                    // The HAL hands us a buffer whose first frame is presented to the
                    // device at `cb_host`, which is ahead of now by safety offset + one
                    // buffer. Immediate: event lands at sample 0 of this buffer.
                    // Scheduled: event lands at t + (safety + 2 buffers), i.e. at a
                    // fixed latency and an exact sample (no jitter, costs up to a buffer).
                    let lookahead = if sched {
                        ((safety + 2.0 * frames as f64) / sr * 1e9) as u64
                    } else {
                        0
                    };
                    let mut mine = [(0u64, 0u32); 32];
                    let mut n_mine = 0;
                    while let Ok(m) = ev_rx.pop() {
                        let dt = (m.t + lookahead) as i64 - cb_host as i64;
                        let off = if dt <= 0 {
                            0
                        } else {
                            (dt as f64 * sr / 1e9) as u64
                        };
                        engine.push(engine.pos + off, m.key, m.down);
                        if m.down && n_mine < mine.len() {
                            mine[n_mine] = (m.t, off.min(u32::MAX as u64) as u32);
                            n_mine += 1;
                        }
                    }
                    let out = &mut mono[..frames];
                    engine.render(out);
                    for (f, frame) in data.chunks_mut(ch).enumerate() {
                        frame.fill(out[f] * gain);
                    }
                    for &(event_t, offset) in &mine[..n_mine] {
                        let first_nonzero = out
                            .get(offset as usize..)
                            .and_then(|s| s.iter().position(|v| *v != 0.0))
                            .map(|p| p as u32 + offset);
                        let _ = hit_tx.push(Hit {
                            event_t,
                            cb_host,
                            now_start,
                            playback,
                            offset,
                            frames: frames as u32,
                            first_nonzero,
                        });
                    }
                    let _ = cb_tx.push(CbRec {
                        cb_host,
                        now_start,
                        now_end: clock::now_ns(),
                        playback,
                        frames: frames as u32,
                    });
                });
            },
            |e| eprintln!("stream error: {e}"),
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(Live {
        stream,
        events,
        cbs,
        hits,
        device_name: name,
        sample_rate,
        channels,
        requested_buffer: cfg.buffer,
    })
}
