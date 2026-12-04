//! Platform edges of the gesture lab (window keys, cursor). Raw platform
//! types (winit key codes, CoreGraphics) never leave this module; callers
//! get `oqo_io` types. Multitouch comes from `lab_input::edge::touch`.

pub mod cursor;
pub mod haptic;
pub mod keys;
