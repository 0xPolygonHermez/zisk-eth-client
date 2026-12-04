//! [`Revision::CurrentForkSchema`](super::Revision::CurrentForkSchema).

use anyhow::{anyhow, bail, Result};
use libssz::{SszDecode, SszEncode};
use libssz_derive::{HashTreeRoot, SszDecode, SszEncode};
use libssz_merkle::{HashTreeRoot, Sha2Hasher};
use stateless_validator_common::guest::input::new_payload_request::{
    ExecutionPayloadV3, ExecutionRequestsElectraFulu, ExecutionRequestsGloas, Hash32,
    NewPayloadRequest, NewPayloadRequestElectraFulu, VersionedHashes,
};
use stateless_validator_common::guest::input::{ExecutionWitness, StatelessInput};

/// Schema id of a block of the chain's current fork.
pub const CURRENT_FORK_SCHEMA_ID: u16 = 0x0001;
/// Schema id of an Amsterdam block, the same in every revision.
pub const AMSTERDAM_SCHEMA_ID: u16 = 0x1501;

/// `NewPayloadRequestElectraFulu` with the Gloas requests.
#[derive(HashTreeRoot, SszEncode, SszDecode)]
#[ssz(progressive_container)]
struct NewPayloadRequestCurrent {
    execution_payload: ExecutionPayloadV3,
    versioned_hashes: VersionedHashes,
    parent_beacon_block_root: Hash32,
    execution_requests: ExecutionRequestsGloas,
}

#[derive(SszEncode, SszDecode)]
struct StatelessInputCurrent {
    new_payload_request: NewPayloadRequestCurrent,
    witness: ExecutionWitness,
    chain_id: u64,
}

/// Only Prague-to-BPO2 and Amsterdam blocks: the forks the committed inputs
/// cover and the current-fork schema can express without guessing.
pub(super) fn convert(input: &[u8]) -> Result<Vec<u8>> {
    let (fork, decoded) = StatelessInput::from_schema_prefixed_ssz(input)
        .map_err(|e| anyhow!("decoding the stateless input: {e:?}"))?;
    let StatelessInput {
        new_payload_request,
        witness,
        chain_id,
    } = decoded;

    let request = match new_payload_request {
        NewPayloadRequest::ElectraFulu(request) => request,
        NewPayloadRequest::Gloas(_) => return Ok(input.to_vec()),
        _ => bail!("the current-fork schema has no {fork:?} input"),
    };
    let body = StatelessInputCurrent {
        new_payload_request: current_request(request),
        witness,
        chain_id,
    }
    .to_ssz();

    let mut out = Vec::with_capacity(2 + body.len());
    out.extend_from_slice(&CURRENT_FORK_SCHEMA_ID.to_be_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

fn current_request(request: NewPayloadRequestElectraFulu) -> NewPayloadRequestCurrent {
    let requests: ExecutionRequestsElectraFulu = request.execution_requests;
    NewPayloadRequestCurrent {
        execution_payload: request.execution_payload,
        versioned_hashes: request.versioned_hashes,
        parent_beacon_block_root: request.parent_beacon_block_root,
        execution_requests: ExecutionRequestsGloas {
            deposits: requests.deposits,
            withdrawals: requests.withdrawals,
            consolidations: requests.consolidations,
            builder_deposits: Default::default(),
            builder_exits: Default::default(),
        },
    }
}

/// The `NewPayloadRequest` root and schema id of an input in this revision.
pub(super) fn root_and_schema(input: &[u8]) -> Result<([u8; 32], u16)> {
    let (schema_id, body) = input
        .split_first_chunk::<2>()
        .ok_or_else(|| anyhow!("input has no schema id"))?;
    let schema_id = u16::from_be_bytes(*schema_id);
    let root = match schema_id {
        CURRENT_FORK_SCHEMA_ID => StatelessInputCurrent::from_ssz_bytes(body)
            .map_err(|e| anyhow!("decoding the stateless input: {e:?}"))?
            .new_payload_request
            .hash_tree_root(&Sha2Hasher),
        AMSTERDAM_SCHEMA_ID => StatelessInput::from_schema_prefixed_ssz(input)
            .map_err(|e| anyhow!("decoding the stateless input: {e:?}"))?
            .1
            .new_payload_request
            .hash_tree_root(&Sha2Hasher),
        other => bail!("schema id 0x{other:04x} is not in the current-fork schema"),
    };
    Ok((root, schema_id))
}

#[cfg(test)]
mod tests {
    use super::super::Revision;
    use super::*;
    use input_core::first_frame;

    const INPUTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../inputs/stateless/");

    /// Block 26235156 (BPO2): the root and schema id are the ones Nethermind's
    /// guest (on the current-fork schema) committed for it under ziskemu.
    #[test]
    fn bpo2_matches_nethermind() {
        let file =
            std::fs::read(format!("{INPUTS}mainnet_26235156_91_5_zec_stateless.bin")).unwrap();
        let input = first_frame(&file).unwrap();
        assert_eq!(&input[..2], &[0x14, 0x01]);

        let converted = Revision::CurrentForkSchema.convert(input).unwrap();
        assert_eq!(&converted[..2], &CURRENT_FORK_SCHEMA_ID.to_be_bytes());

        let (root, schema_id) = Revision::CurrentForkSchema
            .root_and_schema(&converted)
            .unwrap()
            .unwrap();
        assert_eq!(schema_id, CURRENT_FORK_SCHEMA_ID);
        let root_hex: String = root.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            root_hex,
            "ce97332a8c72386b85d3d3425d7dcef050a8212967153b3f45880c8985174d65"
        );
    }
}
