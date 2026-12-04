//! Direct CoreAudio HAL queries for the default output device: the numbers
//! cpal doesn't break out (device latency, safety offset, stream latency,
//! transport type, supported buffer range). Read-only; non-realtime.

use std::ffi::c_void;

#[repr(C)]
struct Addr {
    selector: u32,
    scope: u32,
    element: u32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct ValueRange {
    min: f64,
    max: f64,
}

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyData(
        id: u32,
        addr: *const Addr,
        qsize: u32,
        q: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
}

const fn fourcc(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

const SYSTEM_OBJECT: u32 = 1;
const GLOBAL: u32 = fourcc(b"glob");
const OUTPUT: u32 = fourcc(b"outp");

fn get<T: Default + Copy>(id: u32, selector: u32, scope: u32) -> Option<T> {
    let addr = Addr {
        selector,
        scope,
        element: 0,
    };
    let mut v = T::default();
    let mut size = size_of::<T>() as u32;
    // SAFETY: `v` is a valid out buffer of `size` bytes; addr outlives the call.
    let st = unsafe {
        AudioObjectGetPropertyData(
            id,
            &addr,
            0,
            std::ptr::null(),
            &mut size,
            &mut v as *mut T as *mut c_void,
        )
    };
    (st == 0).then_some(v)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    BuiltIn,
    Bluetooth,
    Usb,
    AirPlay,
    Virtual,
    Other(u32),
}

impl Transport {
    pub fn is_bluetooth(self) -> bool {
        self == Transport::Bluetooth
    }
}

#[derive(Debug, Clone)]
pub struct OutputInfo {
    pub id: u32,
    pub transport: Option<Transport>,
    pub sample_rate: Option<f64>,
    pub buffer_frames: Option<u32>,
    pub buffer_range: Option<(u32, u32)>,
    /// kAudioDevicePropertyLatency (output scope), frames.
    pub device_latency: Option<u32>,
    /// kAudioDevicePropertySafetyOffset (output scope), frames.
    pub safety_offset: Option<u32>,
    /// kAudioStreamPropertyLatency of the first output stream, frames.
    pub stream_latency: Option<u32>,
}

pub fn default_output() -> Option<OutputInfo> {
    let id: u32 = get(SYSTEM_OBJECT, fourcc(b"dOut"), GLOBAL).filter(|&i| i != 0)?;
    let transport = get::<u32>(id, fourcc(b"tran"), GLOBAL).map(|t| match &t.to_be_bytes() {
        b"bltn" => Transport::BuiltIn,
        b"blue" | b"blea" => Transport::Bluetooth,
        b"usb " => Transport::Usb,
        b"airp" => Transport::AirPlay,
        b"virt" => Transport::Virtual,
        _ => Transport::Other(t),
    });
    let stream: Option<u32> = get(id, fourcc(b"stm#"), OUTPUT); // first stream id only
    Some(OutputInfo {
        id,
        transport,
        sample_rate: get(id, fourcc(b"nsrt"), GLOBAL),
        buffer_frames: get(id, fourcc(b"fsiz"), GLOBAL),
        buffer_range: get::<ValueRange>(id, fourcc(b"fsz#"), GLOBAL)
            .map(|r| (r.min as u32, r.max as u32)),
        device_latency: get(id, fourcc(b"ltnc"), OUTPUT),
        safety_offset: get(id, fourcc(b"saft"), OUTPUT),
        stream_latency: stream.and_then(|s| get(s, fourcc(b"ltnc"), GLOBAL)),
    })
}

pub fn describe(i: &OutputInfo) -> String {
    format!(
        "device id {} transport {:?} rate {:?} Hz, current buffer {:?}, range {:?}, \
         device latency {:?}, safety offset {:?}, stream latency {:?} (frames)",
        i.id,
        i.transport,
        i.sample_rate,
        i.buffer_frames,
        i.buffer_range,
        i.device_latency,
        i.safety_offset,
        i.stream_latency
    )
}
