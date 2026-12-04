use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{anyhow, Result};
use guest_common::chain::chain_name;
use input::{BlockStats, RpcConfig};
use zisk_sdk::ZiskStdin;

use super::InputGenClient;
use crate::provider::ProviderKind;

/// Default ancestor depth for the PreviousBlocks section. The EVM BLOCKHASH
/// opcode reaches back 256, matching `rust-input-gen`'s CLI default.
const DEFAULT_ANCESTORS: u64 = 256;

// ziskethone has no EEST fixture format; RPC only.
#[async_trait::async_trait]
impl InputGenClient for input::ZiskEthOneClient {
    async fn from_rpc(
        &self,
        config: &RpcConfig,
        block_number: u64,
    ) -> Result<(ZiskStdin, BlockStats)> {
        if !config.headers.is_empty() {
            static WARNED: AtomicBool = AtomicBool::new(false);
            if !WARNED.swap(true, Ordering::Relaxed) {
                tracing::warn!(
                    "--rpc-headers is not honored by the ziskethone client; ignoring {} header(s)",
                    config.headers.len()
                );
            }
        }

        let (bytes, s) = rust_input_gen::live::fetch_and_build_with_stats(
            &config.url,
            block_number,
            DEFAULT_ANCESTORS,
        )
        .await
        .map_err(|e| anyhow!("ziskethone input generation failed: {e}"))?;

        let stdin = ZiskStdin::new();
        stdin.write_slice(&bytes);

        let stats = BlockStats {
            chain_name: chain_name(s.chain_id),
            block_number: s.block_number,
            tx_count: s.tx_count,
            gas_used: s.gas_used,
        };

        Ok((stdin, stats))
    }

    fn supported_providers(&self) -> &'static [ProviderKind] {
        &[ProviderKind::Rpc]
    }
}
