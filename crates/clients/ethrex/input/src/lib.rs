//! Host-side input handling for the ethrex guest v2.
//!
//! The guest reads the reth guest's input (`schema_id || SSZ(StatelessInput)`),
//! so fetching and decoding inputs is [`RethClient`]'s. The only difference is
//! the request root in the output (see [`guest_ethrex`]): expected outputs,
//! whether derived from the input or read from a `.output` sidecar written for
//! reth, get this guest's root.

use anyhow::Result;
use async_trait::async_trait;
use zisk_sdk::ZiskStdin;

use input_core::{first_frame, BlockStats, ExecutionClient, InputStats, RpcConfig};
use input_reth::RethClient;

pub use guest_ethrex as guest;

#[derive(Default)]
pub struct EthrexClient;

#[async_trait]
impl ExecutionClient for EthrexClient {
    fn name(&self) -> &'static str {
        "ethrex"
    }

    fn display_name(&self) -> &'static str {
        "Ethrex"
    }

    async fn from_rpc(
        &self,
        config: &RpcConfig,
        block_number: u64,
    ) -> Result<(ZiskStdin, BlockStats)> {
        RethClient.from_rpc(config, block_number).await
    }

    fn run(&self) {
        guest_ethrex::run();
    }

    fn expected_output(&self, stdin: &ZiskStdin) -> Result<Option<Vec<u8>>> {
        let Some(reference) = RethClient.expected_output(stdin)? else {
            return Ok(None);
        };
        self.expected_output_from_reference(stdin, reference)
            .map(Some)
    }

    fn expected_output_from_reference(
        &self,
        stdin: &ZiskStdin,
        reference: Vec<u8>,
    ) -> Result<Vec<u8>> {
        let buf = stdin.read_data();
        Ok(guest_ethrex::expected_output(first_frame(&buf)?, reference))
    }

    fn input_stats(&self, stdin: &ZiskStdin) -> Result<Option<InputStats>> {
        RethClient.input_stats(stdin)
    }

    /// The guest takes no hints.
    fn emits_hints(&self) -> bool {
        false
    }
}
