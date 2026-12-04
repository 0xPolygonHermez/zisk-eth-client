//! The execution-specs stateless input, shared by every guest that reads it.
//!
//! The input is `schema_id (u16 BE) || SSZ(StatelessInput)` in one
//! `ZiskStdin` frame; the output is the 43-byte `StatelessValidationResult`.
//! [`revision`] converts between revisions of the format, and the summary
//! gives the expected output and block facts of an input. Building inputs
//! (from RPC or block data) is the `stateless-builder` crate.
//!
//! A client implements [`StatelessGuest`] and is used as
//! [`StatelessClient<G>`], which implements `ExecutionClient`.

mod client;
pub mod revision;
mod summary;

pub use client::{StatelessClient, StatelessGuest};
pub use revision::Revision;
pub use summary::{expected_output, InputSummary};
