//! Types-only sketch of the oqo module contract (`docs/modules.md`).
//! No engine here: just the shapes, the param mapping maths and a descriptor
//! validator, so the contract is checked by the compiler and by tests.

pub mod module;
pub mod note;
pub mod param;
pub mod proto;

pub use module::*;
pub use note::*;
pub use param::*;
pub use proto::*;
