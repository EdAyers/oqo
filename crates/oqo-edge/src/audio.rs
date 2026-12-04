//! Audio output: a cpal stream whose callback hands planar stereo buffers to
//! the app's render function. The callback runs under `assert_no_alloc`
//! (the binary installs `AllocDisabler`; allocating there aborts).

use crate::clock;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

/// Timing of one callback, host clock nanoseconds (same clock as input stamps).
#[derive(Clone, Copy, Debug)]
pub struct CallbackInfo {
    /// The callback actually started running.
    pub started: u64,
    /// HAL host time at which the buffer's first frame is presented to the device.
    pub presented: u64,
}

pub struct AudioOut {
    _stream: cpal::Stream,
    pub device_name: String,
    pub sample_rate: u32,
    pub buffer: u32,
}

/// Sample rate of the default output device (so the app can build its engine
/// before the stream exists).
pub fn default_rate() -> Result<u32, String> {
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or("no output device")?;
    let sup = device.default_output_config().map_err(|e| e.to_string())?;
    Ok(sup.sample_rate())
}

/// Opens the default output at `buffer` frames and starts it. `render(l, r,
/// info)` fills equal-length planar buffers; `gain` is applied by the edge.
pub fn start(
    buffer: u32,
    gain: f32,
    mut render: impl FnMut(&mut [f32], &mut [f32], CallbackInfo) + Send + 'static,
) -> Result<AudioOut, String> {
    clock::now(); // init the timebase off the audio thread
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
    // scratch lives here, never allocated in the callback
    let mut l = vec![0.0f32; 16384];
    let mut r = vec![0.0f32; 16384];
    let stream = device
        .build_output_stream(
            config,
            move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
                assert_no_alloc::assert_no_alloc(|| {
                    let started = clock::now().0;
                    let presented = info.timestamp().callback.as_nanos() as u64;
                    let frames = data.len() / channels;
                    if frames > l.len() {
                        data.fill(0.0);
                        return;
                    }
                    let (lb, rb) = (&mut l[..frames], &mut r[..frames]);
                    render(lb, rb, CallbackInfo { started, presented });
                    for (f, frame) in data.chunks_mut(channels).enumerate() {
                        frame[0] = lb[f] * gain;
                        if channels > 1 {
                            frame[1] = rb[f] * gain;
                            frame[2..].fill(0.0);
                        }
                    }
                });
            },
            |e| eprintln!("stream error: {e}"),
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(AudioOut {
        _stream: stream,
        device_name: name,
        sample_rate,
        buffer,
    })
}
