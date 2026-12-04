//! The [`ExecutionClient`] for any guest that reads the stateless input.

use anyhow::{Context, Result};
use async_trait::async_trait;
use zisk_sdk::ZiskStdin;

use guest_common::chain::chain_name;
use input_core::{first_frame, BlockStats, ExecutionClient, InputStats, RpcConfig};

use crate::{revision::OUTPUT_SIZE, rpc, summary, BlockInput, InputSummary, Revision};

/// What sets one stateless guest apart from another. [`StatelessClient`]
/// does the rest: fetching, converting, expected outputs and stats.
pub trait StatelessGuest: Send + Sync {
    /// See [`ExecutionClient::name`].
    fn name(&self) -> &'static str;

    /// See [`ExecutionClient::display_name`].
    fn display_name(&self) -> &'static str;

    /// The revision of the stateless input the guest reads.
    fn revision(&self) -> Revision {
        Revision::ForkSchemas
    }

    /// See [`ExecutionClient::run`].
    fn run(&self);

    /// See [`ExecutionClient::emits_hints`].
    fn emits_hints(&self) -> bool;

    /// The `NewPayloadRequest` root the guest commits for `input` (in its
    /// revision), for a guest that merkleizes it differently from its
    /// revision. `None` for the revision's root.
    fn request_root(&self, _input: &[u8]) -> Option<[u8; 32]> {
        None
    }
}

/// Input files hold the stateless input in [`Revision::ForkSchemas`], one
/// `ZiskStdin` frame; [`guest_stdin`](ExecutionClient::guest_stdin) converts
/// it to the guest's revision.
#[derive(Default)]
pub struct StatelessClient<G>(pub G);

impl<G: StatelessGuest> StatelessClient<G> {
    /// The guest's output for `stdin`, given `reference`: the
    /// [`Revision::ForkSchemas`] output for it. A successful one differs at
    /// most in the request root and the schema id; a failure (all zeros) is
    /// the same in every guest, and the input need not even decode.
    fn guest_output(&self, stdin: &ZiskStdin, mut reference: Vec<u8>) -> Result<Vec<u8>> {
        if !is_success_output(&reference) {
            return Ok(reference);
        }
        let buf = stdin.read_data();
        let revision = self.0.revision();
        let input = revision.convert(first_frame(&buf)?)?;
        if let Some((root, schema_id)) = revision.root_and_schema(&input)? {
            reference[..32].copy_from_slice(&root);
            reference[41..].copy_from_slice(&schema_id.to_le_bytes());
        }
        if let Some(root) = self.0.request_root(&input) {
            reference[..32].copy_from_slice(&root);
        }
        Ok(reference)
    }
}

#[async_trait]
impl<G: StatelessGuest> ExecutionClient for StatelessClient<G> {
    fn name(&self) -> &'static str {
        self.0.name()
    }

    fn display_name(&self) -> &'static str {
        self.0.display_name()
    }

    fn input_format(&self) -> &'static str {
        "stateless"
    }

    async fn from_rpc(
        &self,
        config: &RpcConfig,
        block_number: u64,
    ) -> Result<(ZiskStdin, BlockStats)> {
        let input = rpc::fetch_block_input(config, block_number).await?;
        stdin_from_input(&input)
    }

    fn run(&self) {
        self.0.run();
    }

    fn guest_stdin(&self, stdin: ZiskStdin) -> Result<ZiskStdin> {
        if self.0.revision() == Revision::ForkSchemas {
            return Ok(stdin);
        }
        let buf = stdin.read_data();
        let input = self.0.revision().convert(first_frame(&buf)?)?;
        let stdin = ZiskStdin::new();
        stdin.write_slice(&input);
        Ok(stdin)
    }

    /// A valid block's output is a function of the input alone (payload root,
    /// chain id, schema id).
    fn expected_output(&self, stdin: &ZiskStdin) -> Result<Option<Vec<u8>>> {
        let buf = stdin.read_data();
        let reference = summary::expected_output(first_frame(&buf)?)
            .map_err(|err| anyhow::anyhow!("failed to decode the stateless input: {err:?}"))?;
        self.guest_output(stdin, reference).map(Some)
    }

    fn expected_output_from_reference(
        &self,
        stdin: &ZiskStdin,
        reference: Vec<u8>,
    ) -> Result<Vec<u8>> {
        self.guest_output(stdin, reference)
    }

    fn input_stats(&self, stdin: &ZiskStdin) -> Result<Option<InputStats>> {
        let buf = stdin.read_data();
        let summary = InputSummary::decode(first_frame(&buf)?)
            .map_err(|err| anyhow::anyhow!("failed to decode the stateless input: {err:?}"))?;
        Ok(Some(InputStats {
            block_number: summary.block_number,
            tx_count: summary.tx_count,
            gas_used: summary.gas_used,
        }))
    }

    fn emits_hints(&self) -> bool {
        self.0.emits_hints()
    }
}

/// Whether `output` is a successful `StatelessValidationResult`: of its size
/// and not the all-zero failure output.
fn is_success_output(output: &[u8]) -> bool {
    output.len() == OUTPUT_SIZE && output.iter().any(|&b| b != 0)
}

/// Wrap stateless input bytes as a single-frame stdin. The bytes are decoded
/// first so a malformed input fails here, not in the guest.
pub fn stdin_from_bytes(input: &[u8]) -> Result<ZiskStdin> {
    InputSummary::decode(input)
        .map_err(|err| anyhow::anyhow!("invalid stateless input: {err:?}"))?;
    let stdin = ZiskStdin::new();
    stdin.write_slice(input);
    Ok(stdin)
}

/// Stdin plus block stats for an input built by
/// [`crate::block_input::build_block_input`].
pub fn stdin_from_input(input: &BlockInput) -> Result<(ZiskStdin, BlockStats)> {
    let stdin = stdin_from_bytes(&input.stateless_input_bytes)
        .with_context(|| format!("block {}", input.block_number))?;
    Ok((stdin, input.block_stats()))
}

impl BlockInput {
    pub fn block_stats(&self) -> BlockStats {
        BlockStats {
            chain_name: chain_name(self.chain_id),
            block_number: self.block_number,
            tx_count: self.tx_count,
            gas_used: self.gas_used,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_output_is_not_a_success() {
        assert!(!is_success_output(&[0; OUTPUT_SIZE]));
        assert!(!is_success_output(&[1; 3]));
        assert!(is_success_output(&[1; OUTPUT_SIZE]));
    }
}
