//! Builds the stateless input and decodes it back. The input itself (its
//! revisions, expected output, and the client for guests that read it) is
//! `input_stateless`.
//!
//! [`block_input`] builds inputs from block data, [`rpc`] fetches that data
//! from an execution-layer node (re-executing natively with reth when the
//! EIP-7685 requests are needed), and [`decode`] turns an input back into
//! block and witness.

pub mod block_input;
pub mod decode;
pub mod native;
pub mod rpc;

use anyhow::{Context, Result};
use zisk_sdk::ZiskStdin;

use guest_common::chain::chain_name;
use input_core::BlockStats;
use input_stateless::InputSummary;

pub use block_input::BlockInput;
pub use input_core::RpcConfig;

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
/// [`block_input::build_block_input`].
pub fn stdin_from_input(input: &BlockInput) -> Result<(ZiskStdin, BlockStats)> {
    let stdin = stdin_from_bytes(&input.stateless_input_bytes)
        .with_context(|| format!("block {}", input.block_number))?;
    Ok((stdin, input.block_stats()))
}

/// Fetch a block over RPC and build its stateless input.
pub async fn from_rpc(config: &RpcConfig, block_number: u64) -> Result<(ZiskStdin, BlockStats)> {
    let input = rpc::fetch_block_input(config, block_number).await?;
    stdin_from_input(&input)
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
