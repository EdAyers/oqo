//! Raw multitouch via the private `MultitouchSupport.framework`, loaded with
//! `dlopen` (no link-time dependency, no header). Frames are converted to
//! `oqo_io::TouchFrame` inside the callback.

use crate::clock;
use oqo_io::{InputEvent, Nanos, Touch, TouchFrame, TouchPhase};
use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, OnceLock};

/// Layout of the framework's per-finger struct (96 bytes, stable since ~10.6).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RawTouch {
    pub frame: i32,
    pub timestamp: f64,
    pub identifier: i32,
    /// 1 not tracking, 2 starting, 3 hovering, 4 making contact, 5 touching,
    /// 6 breaking contact, 7 lingering, 8 leaving.
    pub state: i32,
    pub finger_number: i32,
    pub hand_id: i32,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    /// "total": summed capacitance, reported as `size`.
    pub total: f32,
    pub pressure: f32,
    pub angle: f32,
    pub major: f32,
    pub minor: f32,
    pub mm_x: f32,
    pub mm_y: f32,
    pub mm_vx: f32,
    pub mm_vy: f32,
    pub field14: i32,
    pub field15: i32,
    pub density: f32,
}
const _: () = assert!(size_of::<RawTouch>() == 96);

/// Turns raw frames into `TouchFrame`s: assigns phases, emits the `Ended`
/// frame for lifted fingers, then one empty frame after the last lift.
pub struct Converter {
    pressure_scale: f32,
    live: HashMap<u32, Touch>,
}

impl Converter {
    pub fn new(pressure_scale: f32) -> Self {
        Self {
            pressure_scale,
            live: HashMap::new(),
        }
    }

    /// 0, 1 or 2 frames (2 = Ended frame followed by the empty frame).
    pub fn convert(&mut self, t: Nanos, raw: &[RawTouch]) -> Vec<TouchFrame> {
        let mut touches = Vec::with_capacity(raw.len());
        let mut seen = Vec::with_capacity(raw.len());
        for r in raw.iter().filter(|r| r.state == 4 || r.state == 5) {
            let id = r.identifier as u32;
            let phase = if self.live.contains_key(&id) {
                TouchPhase::Touching
            } else {
                TouchPhase::Began
            };
            let touch = Touch {
                id,
                phase,
                x: r.x,
                y: r.y,
                pressure: r.pressure / self.pressure_scale,
                size: r.total,
                angle: r.angle,
                major: r.major,
                minor: r.minor,
            };
            self.live.insert(id, touch);
            seen.push(id);
            touches.push(touch);
        }
        let had_live = !self.live.is_empty();
        let mut gone: Vec<u32> = self
            .live
            .keys()
            .copied()
            .filter(|id| !seen.contains(id))
            .collect();
        gone.sort_unstable();
        for id in gone {
            let mut last = self.live.remove(&id).unwrap();
            last.phase = TouchPhase::Ended;
            touches.push(last);
        }
        if touches.is_empty() {
            return Vec::new();
        }
        let mut out = vec![TouchFrame { t, touches }];
        if had_live && self.live.is_empty() {
            out.push(TouchFrame {
                t,
                touches: Vec::new(),
            });
        }
        out
    }
}

type FrameCb = extern "C" fn(*mut c_void, *const RawTouch, c_int, f64, c_int) -> c_int;

struct Sink {
    tx: Sender<InputEvent>,
    conv: Converter,
}
static SINK: OnceLock<Mutex<Sink>> = OnceLock::new();

extern "C" fn on_frame(
    _dev: *mut c_void,
    touches: *const RawTouch,
    n: c_int,
    ts: f64,
    _f: c_int,
) -> c_int {
    let Some(sink) = SINK.get() else { return 0 };
    let raw: &[RawTouch] = if touches.is_null() || n <= 0 {
        &[]
    } else {
        // SAFETY: the framework passes `n` contiguous fingers valid for this call.
        unsafe { std::slice::from_raw_parts(touches, n as usize) }
    };
    let t = clock::on_host_clock((ts * 1e9) as u64);
    let mut s = sink.lock().unwrap();
    for f in s.conv.convert(t, raw) {
        let _ = s.tx.send(InputEvent::Touch(f));
    }
    0
}

unsafe extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(h: *mut c_void, name: *const c_char) -> *mut c_void;
    fn CFArrayGetCount(a: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(a: *const c_void, i: isize) -> *const c_void;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {}

const FRAMEWORK: &CStr =
    c"/System/Library/PrivateFrameworks/MultitouchSupport.framework/MultitouchSupport";

/// Looks up `name` as a function pointer of type `F`.
///
/// # Safety
/// `F` must be the `extern "C" fn` type matching the symbol's real signature.
unsafe fn sym<F: Copy>(h: *mut c_void, name: &CStr) -> Result<F, String> {
    assert_eq!(size_of::<F>(), size_of::<*mut c_void>());
    // SAFETY: h is a live handle, name is NUL-terminated.
    let p = unsafe { dlsym(h, name.as_ptr()) };
    if p.is_null() {
        Err(format!("missing symbol {}", name.to_string_lossy()))
    } else {
        // SAFETY: F is pointer-sized (asserted) and matches the symbol per the caller.
        Ok(unsafe { std::mem::transmute_copy(&p) })
    }
}

type ListFn = extern "C" fn() -> *const c_void;
type BuiltinFn = extern "C" fn(*mut c_void) -> c_int;
type DimsFn = extern "C" fn(*mut c_void, *mut c_int, *mut c_int) -> c_int;
type RegFn = extern "C" fn(*mut c_void, FrameCb);
type StartFn = extern "C" fn(*mut c_void, c_int) -> c_int;

#[derive(Debug, Clone)]
pub struct DeviceInfo {
    pub builtin: bool,
    /// Sensor surface in millimetres.
    pub width_mm: f32,
    pub height_mm: f32,
}

/// Enumerates devices without starting them.
pub fn devices() -> Result<Vec<DeviceInfo>, String> {
    Ok(open()?.into_iter().map(|(_, i)| i).collect())
}

fn open() -> Result<Vec<(*mut c_void, DeviceInfo)>, String> {
    // SAFETY: path is NUL-terminated; mode RTLD_NOW = 2.
    let h = unsafe { dlopen(FRAMEWORK.as_ptr(), 2) };
    if h.is_null() {
        return Err("cannot load MultitouchSupport.framework".into());
    }
    // SAFETY: signatures from reverse-engineered headers (see the type aliases).
    let (list, builtin, dims) = unsafe {
        (
            sym::<ListFn>(h, c"MTDeviceCreateList")?,
            sym::<BuiltinFn>(h, c"MTDeviceIsBuiltIn")?,
            sym::<DimsFn>(h, c"MTDeviceGetSensorSurfaceDimensions")?,
        )
    };
    let arr = list();
    if arr.is_null() {
        return Err("MTDeviceCreateList returned null".into());
    }
    // SAFETY: arr is a CFArray of device refs.
    let n = unsafe { CFArrayGetCount(arr) };
    let mut out = Vec::new();
    for i in 0..n {
        // SAFETY: i < n.
        let dev = unsafe { CFArrayGetValueAtIndex(arr, i) } as *mut c_void;
        let (mut w, mut hh) = (0, 0);
        dims(dev, &mut w, &mut hh);
        out.push((
            dev,
            DeviceInfo {
                builtin: builtin(dev) != 0,
                width_mm: w as f32 / 100.0,
                height_mm: hh as f32 / 100.0,
            },
        ));
    }
    Ok(out)
}

/// Starts frame delivery from the built-in trackpad (or all devices if none
/// is flagged built-in). Returns what was started. `pressure_scale` divides
/// the raw pressure field (1.0 = raw passthrough, pending calibration).
pub fn start(tx: Sender<InputEvent>, pressure_scale: f32) -> Result<Vec<DeviceInfo>, String> {
    let mut devs = open()?;
    if devs.iter().any(|(_, i)| i.builtin) {
        devs.retain(|(_, i)| i.builtin);
    }
    if devs.is_empty() {
        return Err("no multitouch devices".into());
    }
    let _ = SINK.set(Mutex::new(Sink {
        tx,
        conv: Converter::new(pressure_scale),
    }));
    // SAFETY: handle was opened in `open`.
    let h = unsafe { dlopen(FRAMEWORK.as_ptr(), 2) };
    // SAFETY: as above.
    let (reg, start) = unsafe {
        (
            sym::<RegFn>(h, c"MTRegisterContactFrameCallback")?,
            sym::<StartFn>(h, c"MTDeviceStart")?,
        )
    };
    for (dev, _) in &devs {
        reg(*dev, on_frame);
        start(*dev, 0);
    }
    Ok(devs.into_iter().map(|(_, i)| i).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(id: i32, state: i32, x: f32) -> RawTouch {
        RawTouch {
            identifier: id,
            state,
            x,
            y: 0.5,
            pressure: 50.0,
            ..Default::default()
        }
    }

    #[test]
    fn phases_and_trailing_empty_frame() {
        let mut c = Converter::new(100.0);
        let f = c.convert(Nanos(1), &[raw(7, 4, 0.1)]);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].touches[0].phase, TouchPhase::Began);
        assert_eq!(f[0].touches[0].pressure, 0.5);
        let f = c.convert(Nanos(2), &[raw(7, 5, 0.2), raw(8, 4, 0.9)]);
        assert_eq!(f[0].touches[0].phase, TouchPhase::Touching);
        assert_eq!(f[0].touches[1].phase, TouchPhase::Began);
        // 7 lifts (state 6 is not a live contact), 8 stays.
        let f = c.convert(Nanos(3), &[raw(7, 6, 0.2), raw(8, 5, 0.9)]);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].touches.len(), 2);
        assert_eq!(f[0].touches[1].phase, TouchPhase::Ended);
        assert_eq!(f[0].touches[1].id, 7);
        // Last finger lifts: Ended frame, then one empty frame.
        let f = c.convert(Nanos(4), &[]);
        assert_eq!(f.len(), 2);
        assert_eq!(f[0].touches[0].phase, TouchPhase::Ended);
        assert!(f[1].touches.is_empty());
        // Idle empties are suppressed; hovering is not a contact.
        assert!(c.convert(Nanos(5), &[]).is_empty());
        assert!(c.convert(Nanos(6), &[raw(9, 3, 0.5)]).is_empty());
    }
}
