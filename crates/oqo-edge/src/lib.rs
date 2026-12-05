//! The platform edge: the only crate that sees macOS / winit / cpal / wgpu
//! surface types. Everything it hands out is an `oqo_io` type (keys, touches),
//! plain data (audio buffers, callback timestamps) or an `oqo-gfx` scene.
//! Lifted from the gesture lab, `lab-input` and `lab-audio` edges.

pub mod audio;
pub mod clock;
pub mod cursor;
pub mod hal;
pub mod haptic;
pub mod keys;
pub mod kiosk;
pub mod thread;
pub mod touch;
pub mod window;
