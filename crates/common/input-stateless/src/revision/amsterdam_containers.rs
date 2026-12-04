//! [`Revision::AmsterdamContainers`](super::Revision::AmsterdamContainers).

use anyhow::{anyhow, bail, Result};
use libssz::{SszDecode, SszEncode};
use libssz_derive::{SszDecode, SszEncode};
use libssz_merkle::{HashTreeRoot, Sha2Hasher};
use stateless_validator_common::guest::input::new_payload_request::{
    ExecutionPayloadV3, ExecutionPayloadV4, ExecutionRequestsElectraFulu, ExecutionRequestsGloas,
    NewPayloadRequest, NewPayloadRequestGloas,
};
use stateless_validator_common::guest::input::{ExecutionWitness, StatelessInput};

/// An input in this revision, whatever its fork.
#[derive(SszEncode, SszDecode)]
struct StatelessInputAmsterdam {
    new_payload_request: NewPayloadRequestGloas,
    witness: ExecutionWitness,
    chain_id: u64,
}

/// Only Prague-to-BPO2 and Amsterdam blocks: the forks the committed inputs
/// cover. The schema id is kept.
pub(super) fn convert(input: &[u8]) -> Result<Vec<u8>> {
    let (fork, decoded) = StatelessInput::from_schema_prefixed_ssz(input)
        .map_err(|e| anyhow!("decoding the stateless input: {e:?}"))?;
    let request = match decoded.new_payload_request {
        NewPayloadRequest::ElectraFulu(request) => request,
        NewPayloadRequest::Gloas(_) => return Ok(input.to_vec()),
        _ => bail!("the Amsterdam containers take no {fork:?} input"),
    };
    let p: ExecutionPayloadV3 = request.execution_payload;
    let requests: ExecutionRequestsElectraFulu = request.execution_requests;
    let body = StatelessInputAmsterdam {
        new_payload_request: NewPayloadRequestGloas {
            execution_payload: ExecutionPayloadV4 {
                parent_hash: p.parent_hash,
                fee_recipient: p.fee_recipient,
                state_root: p.state_root,
                receipts_root: p.receipts_root,
                logs_bloom: p.logs_bloom,
                prev_randao: p.prev_randao,
                block_number: p.block_number,
                gas_limit: p.gas_limit,
                gas_used: p.gas_used,
                timestamp: p.timestamp,
                extra_data: p.extra_data,
                base_fee_per_gas: p.base_fee_per_gas,
                block_hash: p.block_hash,
                transactions: p.transactions,
                withdrawals: p.withdrawals,
                blob_gas_used: p.blob_gas_used,
                excess_blob_gas: p.excess_blob_gas,
                block_access_list: Default::default(),
                slot_number: 0,
            },
            versioned_hashes: request.versioned_hashes,
            parent_beacon_block_root: request.parent_beacon_block_root,
            execution_requests: ExecutionRequestsGloas {
                deposits: requests.deposits,
                withdrawals: requests.withdrawals,
                consolidations: requests.consolidations,
                builder_deposits: Default::default(),
                builder_exits: Default::default(),
            },
        },
        witness: decoded.witness,
        chain_id: decoded.chain_id,
    }
    .to_ssz();

    let mut out = Vec::with_capacity(2 + body.len());
    out.extend_from_slice(&input[..2]);
    out.extend_from_slice(&body);
    Ok(out)
}

/// The `NewPayloadRequest` root and schema id of an input in this revision.
pub(super) fn root_and_schema(input: &[u8]) -> Result<([u8; 32], u16)> {
    let (schema_id, body) = input
        .split_first_chunk::<2>()
        .ok_or_else(|| anyhow!("input has no schema id"))?;
    let root = StatelessInputAmsterdam::from_ssz_bytes(body)
        .map_err(|e| anyhow!("decoding the stateless input: {e:?}"))?
        .new_payload_request
        .hash_tree_root(&Sha2Hasher);
    Ok((root, u16::from_be_bytes(*schema_id)))
}

#[cfg(test)]
mod tests {
    use super::super::Revision;
    use input_core::first_frame;

    const INPUTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../inputs/stateless/");

    /// Block 26235156 (BPO2): the root and schema id are the ones zesu's
    /// guest (on the Amsterdam containers) committed for it under ziskemu.
    #[test]
    fn bpo2_matches_zesu() {
        let file =
            std::fs::read(format!("{INPUTS}mainnet_26235156_91_5_zec_stateless.bin")).unwrap();
        let input = first_frame(&file).unwrap();

        let converted = Revision::AmsterdamContainers.convert(input).unwrap();
        assert_eq!(&converted[..2], &[0x14, 0x01]);

        let (root, schema_id) = Revision::AmsterdamContainers
            .root_and_schema(&converted)
            .unwrap()
            .unwrap();
        assert_eq!(schema_id, 0x1401);
        let root_hex: String = root.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            root_hex,
            "ac3ea9528ed86e7107b46e52917157f3a9f4ea1891884dc1035f0776e283bad0"
        );
    }
}
