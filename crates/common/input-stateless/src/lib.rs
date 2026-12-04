//! The execution-specs stateless input, shared by every guest that reads it.
//!
//! The input is `schema_id (u16 BE) || SSZ(StatelessInput)` in one
//! `ZiskStdin` frame; the output is the 43-byte `StatelessValidationResult`.
//! [`block_input`] builds inputs from block data, [`rpc`] fetches that data
//! from an execution-layer node (re-executing natively when the EIP-7685
//! requests are needed), [`decode`] turns an input back into block and
//! witness, and [`revision`] converts between revisions of the format.
//!
//! A client implements [`StatelessGuest`] and is used as
//! [`StatelessClient<G>`], which implements `ExecutionClient`.

pub mod block_input;
mod client;
pub mod decode;
pub mod native;
pub mod revision;
pub mod rpc;
mod summary;

pub use block_input::BlockInput;
pub use client::{stdin_from_bytes, stdin_from_input, StatelessClient, StatelessGuest};
pub use input_core::RpcConfig;
pub use revision::Revision;
pub use summary::{expected_output, InputSummary};
