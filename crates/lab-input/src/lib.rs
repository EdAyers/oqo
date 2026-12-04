//! Input lab: raw trackpad + keyboard capture, record and replay.
//! Throwaway prototype except `edge`, which is written to be lifted.

pub mod edge;
pub mod rollover;
pub mod summary;
pub mod synth;
pub mod view;

use oqo_io::{InputEvent, read_log};
use std::io::{self, BufReader};
use std::path::Path;

pub fn load_log(path: &Path) -> io::Result<Vec<InputEvent>> {
    read_log(BufReader::new(std::fs::File::open(path)?))?.collect()
}
