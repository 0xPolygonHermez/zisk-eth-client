use std::path::Path;

use anyhow::Result;

use super::InputGenClient;
use crate::{common::StatelessFixture, provider::ProviderKind};

/// Same inputs as reth: RPC blocks and EEST fixtures, written the same way.
impl InputGenClient for input::EthrexClient {
    fn supported_providers(&self) -> &'static [ProviderKind] {
        &[ProviderKind::Eest, ProviderKind::Rpc]
    }

    fn process_fixture(&self, fixture: &StatelessFixture, output_dir: &Path) -> Result<()> {
        input::RethClient.process_fixture(fixture, output_dir)
    }
}
