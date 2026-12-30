//! The execution-specs stateless input, shared by every guest that reads it.
//!
//! The input is `schema_id (u16 BE) || SSZ(StatelessInput)` in one
//! `ZiskStdin` frame; the output is the 43-byte `StatelessValidationResult`.
//! [`revision`] converts between revisions of the format, and the summary
//! gives the expected output and block facts of an input. Building inputs
//! (from RPC or block data) is the `stateless-builder` crate.
//!
//! A client implements [`StatelessGuest`] and is used as
//! [`StatelessClient<G>`], which implements `ExecutionClient`. A client that
//! is only a prebuilt ELF is a [`PrebuiltGuest`]: data, not code.

mod client;
mod prebuilt;
pub mod revision;
mod summary;

pub use client::{StatelessClient, StatelessGuest};
pub use prebuilt::PrebuiltGuest;
pub use revision::Revision;
pub use summary::{expected_output, InputSummary};
