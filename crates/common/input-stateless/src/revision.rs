//! Revisions of the stateless input, and conversion between them.
//!
//! Every revision is `schema_id (u16 BE) || SSZ(StatelessInput)`, and every
//! output is the 43-byte `StatelessValidationResult`. Revisions can differ in
//! the schema ids they accept and in the shape of `NewPayloadRequest`, which
//! changes both the encoding and its root (output bytes 0..32).
//!
//! Inputs are built and committed in [`Revision::ForkSchemas`]; a guest on
//! another revision gets them converted with [`Revision::convert`].

use anyhow::Result;

mod amsterdam_containers;
mod current_fork_schema;

pub use current_fork_schema::{AMSTERDAM_SCHEMA_ID, CURRENT_FORK_SCHEMA_ID};

/// Size of the public output: request root (32) | valid (1) | chain id
/// (u64 LE) | schema id (u16 LE).
pub const OUTPUT_SIZE: usize = 43;

/// A revision of the stateless input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Revision {
    /// tests-zkevm v21.0.7: one schema id per fork (`0x1401` for BPO2), with
    /// the fork's own `NewPayloadRequest` shape. The revision inputs are built
    /// and committed in.
    ForkSchemas,
    /// execution-specs `projects/zkevm`: `0x0001` for a block of the chain's
    /// current fork and `0x1501` for Amsterdam. Before Amsterdam the
    /// `ExecutionRequests` has the five Gloas lists, the builder ones empty.
    /// Amsterdam inputs are the same as in [`Revision::ForkSchemas`].
    CurrentForkSchema,
    /// One schema id per fork, as [`Revision::ForkSchemas`], but always the
    /// Amsterdam containers: before Amsterdam the payload also carries an
    /// empty `block_access_list` and a zero `slot_number`, and the
    /// `ExecutionRequests` the five Gloas lists. The fork id only picks the
    /// rules.
    AmsterdamContainers,
}

impl Revision {
    /// Convert a [`Revision::ForkSchemas`] input to this revision.
    pub fn convert(self, input: &[u8]) -> Result<Vec<u8>> {
        match self {
            Self::ForkSchemas => Ok(input.to_vec()),
            Self::CurrentForkSchema => current_fork_schema::convert(input),
            Self::AmsterdamContainers => amsterdam_containers::convert(input),
        }
    }

    /// The request root and schema id a guest of this revision commits for
    /// `input` (already in this revision), when they differ from
    /// [`Revision::ForkSchemas`]' (`None` there). The rest of the output is
    /// the same in every revision.
    pub fn root_and_schema(self, input: &[u8]) -> Result<Option<([u8; 32], u16)>> {
        match self {
            Self::ForkSchemas => Ok(None),
            Self::CurrentForkSchema => current_fork_schema::root_and_schema(input).map(Some),
            Self::AmsterdamContainers => amsterdam_containers::root_and_schema(input).map(Some),
        }
    }
}
