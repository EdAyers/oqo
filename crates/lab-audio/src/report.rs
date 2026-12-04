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
        "  {name:<34} min {:7.3}  p50 {:7.3}  p95 {:7.3}  max {:7.3} ms   {note}\n",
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
    let mut wake = Vec::new();
    let mut place = Vec::new();
    let mut handoff = Vec::new();
    let mut ours = Vec::new();
    let mut presented = Vec::new();
    let mut analog = Vec::new();
    let mut mismatch = 0;
    let mut checked = 0;
    let dev_after = p.info.map_or(0.0, |i| {
        (i.device_latency.unwrap_or(0) + i.stream_latency.unwrap_or(0)) as f64 / sr * 1e3
    });
    for h in hits {
        let place_ms = h.offset as f64 / sr * 1e3;
        let buf_ms = h.frames as f64 / sr * 1e3;
        let a = ms(h.now_start as f64 - h.event_t as f64);
        let c = ms(h.cb_host as f64 - h.now_start as f64);
        wake.push(a);
        place.push(place_ms);
        handoff.push(c);
        ours.push(a + place_ms + buf_ms);
        presented.push(a + place_ms + c);
        analog.push(a + place_ms + c + dev_after);
        if h.offset < h.frames {
            checked += 1;
            if h.first_nonzero != Some(h.offset) {
                mismatch += 1;
            }
        }
    }
    o += &format!(
        "\nkey -> sound, {} events (event stamped with mach time when pushed into the ring):\n",
        hits.len()
    );
    o += &row(
        "A  event -> callback running",
        &mut wake,
        "now_start - t_event: ring wait, ~U(0,buffer) immediate",
    );
    o += &row(
        "B  callback -> onset sample",
        &mut place,
        "offset within buffer (0 immediate)",
    );
    o += &row(
        "C  callback -> presented to device",
        &mut handoff,
        "cb_host - now_start; ~ HAL safety offset + 1 buffer",
    );
    o += &row(
        "OURS = A+B+1 buffer",
        &mut ours,
        "event -> our samples fully handed over; the <10ms figure",
    );
    o += &row(
        "A+B+C  presented to device",
        &mut presented,
        "adds the HAL safety offset",
    );
    o += &row(
        "A+B+C+D  to analog out",
        &mut analog,
        "D = device + stream latency (HAL-reported, not measured)",
    );
    o += &format!(
        "  onset at the requested sample in {}/{} hits\n",
        checked - mismatch,
        checked
    );
    if let Some(i) = p.info {
        let f = |x: Option<u32>| x.unwrap_or(0) as f64 / sr * 1e3;
        o += &format!(
            "  HAL parts: safety {:.2} + buffer {:.2} = {:.2} ms (compare C p50); D = device {:.2} + stream {:.2} = {:.2} ms\n",
            f(i.safety_offset),
            nominal,
            f(i.safety_offset) + nominal,
            f(i.device_latency),
            f(i.stream_latency),
            f(i.device_latency) + f(i.stream_latency)
        );
    }
    o
}
