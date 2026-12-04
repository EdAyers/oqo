//! The platform edge: the only code that sees macOS types. Everything it
//! hands out is an `oqo_io` type (or plain data). Liftable into the real app.

pub mod clock;
pub mod keys;
pub mod touch;
