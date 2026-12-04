//! The prebuilt-ELF clients: one entry each, nothing else to wire. See
//! `docs/adding-a-client.md`.
//!
//! An entry's ELF path is relative to this crate's `CARGO_MANIFEST_DIR`.

use input_stateless::PrebuiltGuest;

pub static PREBUILT: &[PrebuiltGuest] = &[];
