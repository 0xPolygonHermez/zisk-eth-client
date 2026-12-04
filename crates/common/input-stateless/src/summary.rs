//! Block-level facts and the expected output of a stateless input, decoded on
//! the host.

use stateless_validator_common::{
    guest::{
        input::{new_payload_request::NewPayloadRequest, ProtocolFork},
        Error, StatelessInput, StatelessValidationResult,
    },
    HashTreeRoot as _, Sha2Hasher, SszEncode as _,
};

/// The output a successful validation of `input` must produce: the SSZ
/// `StatelessValidationResult` with the payload request root, the chain id
/// and the schema id of the input.
pub fn expected_output(input: &[u8]) -> Result<Vec<u8>, Error> {
    let (fork, input) = StatelessInput::from_schema_prefixed_ssz(input)?;
    Ok(StatelessValidationResult {
        new_payload_request_root: input.new_payload_request.hash_tree_root(&Sha2Hasher),
        successful_validation: true,
        chain_id: input.chain_id,
        schema_id: fork.schema_id(),
    }
    .to_ssz())
}

/// `(block_hash, gas_used, tx_count)` of any `NewPayloadRequest*` variant: the
/// execution payload structs share these fields but not a trait.
macro_rules! payload_facts {
    ($request:expr) => {{
        let payload = &$request.execution_payload;
        (
            payload.block_hash,
            payload.gas_used,
            payload.transactions.len(),
        )
    }};
}

#[derive(Debug, Clone, Copy)]
pub struct InputSummary {
    pub fork: ProtocolFork,
    pub chain_id: u64,
    pub block_number: u64,
    pub block_hash: [u8; 32],
    pub timestamp: u64,
    pub gas_used: u64,
    pub tx_count: usize,
}

impl InputSummary {
    /// Decode the summary from schema-prefixed SSZ input bytes.
    pub fn decode(input: &[u8]) -> Result<Self, Error> {
        let (fork, input) = StatelessInput::from_schema_prefixed_ssz(input)?;
        Ok(Self::from_input(fork, &input))
    }

    pub fn from_input(fork: ProtocolFork, input: &StatelessInput) -> Self {
        let request = &input.new_payload_request;
        let (block_hash, gas_used, tx_count) = match request {
            NewPayloadRequest::Bellatrix(r) => payload_facts!(r),
            NewPayloadRequest::Capella(r) => payload_facts!(r),
            NewPayloadRequest::Deneb(r) => payload_facts!(r),
            NewPayloadRequest::ElectraFulu(r) => payload_facts!(r),
            NewPayloadRequest::Gloas(r) => payload_facts!(r),
        };
        Self {
            fork,
            chain_id: input.chain_id,
            block_number: request.block_number(),
            block_hash,
            timestamp: request.timestamp(),
            gas_used,
            tx_count,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMOKE: &str = include_str!("../../../clients/reth/guest/testdata/guest-smoke.json");

    fn hex_field(name: &str) -> Vec<u8> {
        let json: serde_json::Value = serde_json::from_str(SMOKE).unwrap();
        let hex = json[name].as_str().unwrap();
        (2..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn expected_output_matches_fixture() {
        let input = hex_field("statelessInputBytes");
        let expected = hex_field("statelessOutputBytes");
        assert_eq!(expected_output(&input).unwrap(), expected);
        assert_eq!(InputSummary::decode(&input).unwrap().block_number, 1);
    }
}
