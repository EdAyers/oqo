//! Latency report: turns the callback/hit probes into a breakdown.

use crate::device::OutputInfo;
use crate::live::{CbRec, Hit};

pub fn pct(v: &mut [f64], p: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[((v.len() - 1) as f64 * p).round() as usize]
}

fn row(name: &str, v: &mut [f64], note: &str) -> String {
    format!(
        "  {name:<34} min {:6.2}  p50 {:6.2}  p95 {:6.2}  max {:6.2} ms   {note}\n",
        pct(v, 0.0),
        pct(v, 0.5),
        pct(v, 0.95),
        pct(v, 1.0)
    )
}

pub struct Params<'a> {
    pub device: &'a str,
    pub sr: u32,
    pub requested_buffer: Option<u32>,
    pub sched: bool,
    pub load: usize,
    pub secs: f64,
    pub info: Option<&'a OutputInfo>,
}

pub fn build(p: &Params, cbs: &[CbRec], hits: &[Hit]) -> String {
    let ms = |ns: f64| ns / 1e6;
    let sr = p.sr as f64;
    let mut o = String::new();
    let frames = cbs.iter().map(|c| c.frames).max().unwrap_or(0);
    let nominal = frames as f64 / sr * 1e3;
    o += &format!(
        "device: {}\nsample rate {} Hz, buffer requested {:?}, observed {} frames = {:.2} ms, placement: {}, load threads: {}, {:.0}s\n",
        p.device,
        p.sr,
        p.requested_buffer,
        frames,
        nominal,
        if p.sched {
            "scheduled (+1 buffer, sample-exact)"
        } else {
            "immediate (start of next buffer)"
        },
        p.load,
        p.secs
    );
    if let Some(i) = p.info {
        o += &format!("HAL: {}\n", crate::device::describe(i));
    }

    // Callback health.
    let mut gaps = Vec::new();
    let mut dur = Vec::new();
    let mut late = Vec::new();
    for w in cbs.windows(2) {
        gaps.push(ms((w[1].cb_host - w[0].cb_host) as f64));
    }
    for c in cbs {
        dur.push(ms((c.now_end - c.now_start) as f64));
        late.push(ms(c.now_start as f64 - c.cb_host as f64));
    }
    let xruns = gaps.iter().filter(|&&g| g > nominal * 1.5).count();
    o += &format!(
        "\ncallbacks: {}  gaps >1.5x nominal (likely xruns): {xruns}\n",
        cbs.len()
    );
    o += &row(
        "host-time gap between callbacks",
        &mut gaps,
        &format!("nominal {nominal:.2}"),
    );
    o += &row(
        "callback run time",
        &mut dur,
        &format!("budget {nominal:.2}"),
    );
    o += &row(
        "callback start - HAL host time",
        &mut late,
        "negative = we run before the buffer's time",
    );

    // Key → sound.
    let mut wait = Vec::new();
    let mut run = Vec::new();
    let mut place = Vec::new();
    let mut to_dac = Vec::new();
    let mut total_sw = Vec::new();
    let mut total = Vec::new();
    let mut mismatch = 0;
    for h in hits {
        let place_ms = h.offset as f64 / sr * 1e3;
        let buf_ms = h.frames as f64 / sr * 1e3;
        let w = ms(h.cb_host as f64 - h.event_t as f64);
        wait.push(w);
        run.push(ms(h.now_start as f64 - h.event_t as f64));
        place.push(place_ms);
        let d = ms(h.playback as f64 - h.cb_host as f64);
        to_dac.push(d);
        total_sw.push(w + place_ms + buf_ms);
        total.push(w + place_ms + d);
        if h.first_nonzero != Some(h.offset) {
            mismatch += 1;
        }
    }
    o += &format!(
        "\nkey -> sound, {} events (event stamped with mach time when pushed into the ring):\n",
        hits.len()
    );
    o += &row(
        "A  event -> HAL buffer start",
        &mut wait,
        "cb_host - t_event (queue wait)",
    );
    o += &row(
        "   event -> callback actually running",
        &mut run,
        "now_start - t_event",
    );
    o += &row(
        "B  buffer start -> onset sample",
        &mut place,
        "offset in buffer (0 immediate)",
    );
    o += &row(
        "C  buffer start -> leaves device",
        &mut to_dac,
        "cpal: buffer + device latency + safety offset",
    );
    o += &row(
        "software total = A+B+1 buffer",
        &mut total_sw,
        "EXCLUDES device latency + safety offset",
    );
    o += &row(
        "full total = A+B+C",
        &mut total,
        "to the device output stream; excludes DAC/speaker/air",
    );
    o += &format!(
        "  onset placed at the requested sample in {}/{} hits (mismatch {mismatch})\n",
        hits.len() - mismatch,
        hits.len()
    );
    if let Some(i) = p.info {
        let f = |x: Option<u32>| x.unwrap_or(0) as f64 / sr * 1e3;
        o += &format!(
            "  device parts: latency {:.2} ms + safety {:.2} ms (+ stream {:.2} ms) = {:.2} ms; cpal C should be ~ buffer {:.2} + device latency + safety = {:.2} ms\n",
            f(i.device_latency),
            f(i.safety_offset),
            f(i.stream_latency),
            f(i.device_latency) + f(i.safety_offset) + f(i.stream_latency),
            nominal,
            nominal + f(i.device_latency) + f(i.safety_offset)
        );
    }
    o
}
