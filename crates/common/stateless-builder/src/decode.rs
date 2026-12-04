//! The inverse of [`crate::block_input`]: a stateless input back into the
//! block and execution witness it was built from.
//!
//! The payload goes through alloy's engine-API types, the same route the
//! guest takes (`stateless-validator-reth`'s `convert.rs`), so the block
//! this returns is the one the validator executes: its hash is checked
//! against the payload's `block_hash`. Transcoders into other clients'
//! input formats start from here.

use alloy_consensus::{Block, TxEnvelope};
use alloy_primitives::{Address, Bloom, Bytes, B256, U256};
use alloy_rpc_types_debug::ExecutionWitness as RpcExecutionWitness;
use alloy_rpc_types_engine::{
    CancunPayloadFields, ExecutionPayload, ExecutionPayloadSidecar, ExecutionPayloadV1,
    ExecutionPayloadV2, ExecutionPayloadV3, ExecutionPayloadV4, PraguePayloadFields,
};
use anyhow::{ensure, Context, Result};
use stateless_validator_common::{
    guest::{
        input::{
            new_payload_request::{
                ExecutionRequestsElectraFulu, NewPayloadRequest, VersionedHashes, Withdrawals,
            },
            ExecutionWitness, ProtocolFork,
        },
        StatelessInput,
    },
    Sha256Hasher as _, Sha2Hasher, SszEncode, SszList,
};

use crate::block_input::ExecutionRequests;

/// What a stateless input encodes, in the shapes
/// [`crate::block_input::build_block_input_for_fork`] takes, so
/// `build_block_input_for_fork(fork, chain_id, &block, block_access_list, requests, &witness)`
/// reproduces the input bytes.
#[derive(Debug, Clone)]
pub struct DecodedInput {
    pub fork: ProtocolFork,
    pub chain_id: u64,
    pub block: Block<TxEnvelope>,
    /// Raw EIP-7928 block access list; Amsterdam inputs only.
    pub block_access_list: Option<Bytes>,
    /// EIP-7685 execution requests (empty before Prague).
    pub requests: ExecutionRequests,
    /// `keys` is empty: the stateless witness does not carry them.
    pub witness: RpcExecutionWitness,
}

/// Decode `schema_id || SSZ(StatelessInput)`.
pub fn decode_stateless_input(bytes: &[u8]) -> Result<DecodedInput> {
    let (fork, input) = StatelessInput::from_schema_prefixed_ssz(bytes)
        .map_err(|err| anyhow::anyhow!("invalid stateless input: {err:?}"))?;
    let StatelessInput {
        new_payload_request,
        witness,
        chain_id,
    } = input;

    let (payload, sidecar, block_access_list, requests) = to_engine(new_payload_request);
    let expected_hash = payload.block_hash();
    let block: Block<TxEnvelope> = payload
        .try_into_block_with_sidecar(&sidecar)
        .context("rebuilding the block from the execution payload")?;
    let hash = block.header.hash_slow();
    ensure!(
        hash == expected_hash,
        "rebuilt block hashes to {hash}, the payload says {expected_hash}"
    );

    Ok(DecodedInput {
        fork,
        chain_id,
        block,
        block_access_list,
        requests,
        witness: to_rpc_witness(witness),
    })
}

/// The alloy V1 payload from any canonical payload version (all share its fields).
macro_rules! payload_v1 {
    ($p:expr) => {
        ExecutionPayloadV1 {
            parent_hash: B256::from($p.parent_hash),
            fee_recipient: Address::from($p.fee_recipient),
            state_root: B256::from($p.state_root),
            receipts_root: B256::from($p.receipts_root),
            logs_bloom: Bloom::from_slice(&$p.logs_bloom[..]),
            prev_randao: B256::from($p.prev_randao),
            block_number: $p.block_number,
            gas_limit: $p.gas_limit,
            gas_used: $p.gas_used,
            timestamp: $p.timestamp,
            extra_data: Bytes::from($p.extra_data.into_inner()),
            base_fee_per_gas: U256::from_le_bytes($p.base_fee_per_gas),
            block_hash: B256::from($p.block_hash),
            transactions: $p
                .transactions
                .into_iter()
                .map(|tx| Bytes::from(tx.into_inner()))
                .collect(),
        }
    };
}

/// Engine-API payload and sidecar, plus the fields alloy's conversion does not
/// keep in the block (the raw block access list and the typed requests).
fn to_engine(
    request: NewPayloadRequest,
) -> (
    ExecutionPayload,
    ExecutionPayloadSidecar,
    Option<Bytes>,
    ExecutionRequests,
) {
    match request {
        NewPayloadRequest::Bellatrix(r) => (
            ExecutionPayload::V1(payload_v1!(r.execution_payload)),
            ExecutionPayloadSidecar::none(),
            None,
            ExecutionRequests::default(),
        ),
        NewPayloadRequest::Capella(r) => {
            let p = r.execution_payload;
            let withdrawals = withdrawals(p.withdrawals);
            (
                ExecutionPayload::V2(ExecutionPayloadV2 {
                    payload_inner: payload_v1!(p),
                    withdrawals,
                }),
                ExecutionPayloadSidecar::none(),
                None,
                ExecutionRequests::default(),
            )
        }
        NewPayloadRequest::Deneb(r) => (
            ExecutionPayload::V3(payload_v3(r.execution_payload)),
            ExecutionPayloadSidecar::v3(cancun(r.versioned_hashes, r.parent_beacon_block_root)),
            None,
            ExecutionRequests::default(),
        ),
        NewPayloadRequest::ElectraFulu(r) => {
            let ExecutionRequestsElectraFulu {
                deposits,
                withdrawals,
                consolidations,
            } = r.execution_requests;
            let requests = ExecutionRequests {
                deposits,
                withdrawals,
                consolidations,
                ..Default::default()
            };
            (
                ExecutionPayload::V3(payload_v3(r.execution_payload)),
                ExecutionPayloadSidecar::v4(
                    cancun(r.versioned_hashes, r.parent_beacon_block_root),
                    PraguePayloadFields::new(requests_hash(&requests)),
                ),
                None,
                requests,
            )
        }
        NewPayloadRequest::Gloas(r) => {
            let p = r.execution_payload;
            let requests = r.execution_requests;
            let block_access_list = Bytes::from(p.block_access_list.into_inner());
            let slot_number = p.slot_number;
            let payload = ExecutionPayloadV4 {
                payload_inner: ExecutionPayloadV3 {
                    blob_gas_used: p.blob_gas_used,
                    excess_blob_gas: p.excess_blob_gas,
                    payload_inner: ExecutionPayloadV2 {
                        withdrawals: withdrawals(p.withdrawals),
                        payload_inner: payload_v1!(p),
                    },
                },
                block_access_list: block_access_list.clone(),
                slot_number,
            };
            (
                ExecutionPayload::V4(payload),
                ExecutionPayloadSidecar::v4(
                    cancun(r.versioned_hashes, r.parent_beacon_block_root),
                    PraguePayloadFields::new(requests_hash(&requests)),
                ),
                Some(block_access_list),
                requests,
            )
        }
    }
}

fn payload_v3(
    p: stateless_validator_common::guest::input::new_payload_request::ExecutionPayloadV3,
) -> ExecutionPayloadV3 {
    ExecutionPayloadV3 {
        blob_gas_used: p.blob_gas_used,
        excess_blob_gas: p.excess_blob_gas,
        payload_inner: ExecutionPayloadV2 {
            withdrawals: withdrawals(p.withdrawals),
            payload_inner: payload_v1!(p),
        },
    }
}

fn withdrawals(list: Withdrawals) -> Vec<alloy_eips::eip4895::Withdrawal> {
    list.into_iter()
        .map(|w| alloy_eips::eip4895::Withdrawal {
            index: w.index,
            validator_index: w.validator_index,
            address: Address::from(w.address),
            amount: w.amount,
        })
        .collect()
}

fn cancun(
    versioned_hashes: VersionedHashes,
    parent_beacon_block_root: [u8; 32],
) -> CancunPayloadFields {
    CancunPayloadFields::new(
        B256::from(parent_beacon_block_root),
        versioned_hashes.into_iter().map(B256::from).collect(),
    )
}

/// EIP-7685 `type || records` blob of a request list, `None` when empty.
fn request_blob<T: SszEncode>(request_type: u8, requests: &[T]) -> Option<Vec<u8>> {
    if requests.is_empty() {
        return None;
    }
    let mut buf = vec![request_type];
    requests.iter().for_each(|r| r.ssz_append(&mut buf));
    Some(buf)
}

/// The EIP-7685 requests hash: `sha256(sha256(blob_0) || sha256(blob_1) || ...)`
/// over the non-empty typed blobs in type order.
pub fn requests_hash(requests: &ExecutionRequests) -> B256 {
    let hasher = Sha2Hasher;
    let blobs = [
        request_blob(0x00, &requests.deposits),
        request_blob(0x01, &requests.withdrawals),
        request_blob(0x02, &requests.consolidations),
        request_blob(0x03, &requests.builder_deposits),
        request_blob(0x04, &requests.builder_exits),
    ];
    let mut acc = Vec::with_capacity(32 * blobs.len());
    for blob in blobs.into_iter().flatten() {
        acc.extend_from_slice(&hasher.hash(&blob));
    }
    B256::from(hasher.hash(&acc))
}

fn to_rpc_witness(witness: ExecutionWitness) -> RpcExecutionWitness {
    fn bytes<const M: usize>(items: impl IntoIterator<Item = SszList<u8, M>>) -> Vec<Bytes> {
        items
            .into_iter()
            .map(|item| Bytes::from(item.into_inner()))
            .collect()
    }
    RpcExecutionWitness {
        state: bytes(witness.state),
        codes: bytes(witness.codes),
        keys: Vec::new(),
        headers: bytes(witness.headers),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block_input::build_block_input_for_fork;
    use alloy_eips::eip7685::Requests;

    fn smoke_input() -> Vec<u8> {
        let json: serde_json::Value = serde_json::from_str(include_str!(
            "../../../clients/reth/guest/testdata/guest-smoke.json"
        ))
        .unwrap();
        let hex = json["statelessInputBytes"].as_str().unwrap();
        (2..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn decode_then_encode_round_trips() {
        let bytes = smoke_input();
        let decoded = decode_stateless_input(&bytes).unwrap();
        assert_eq!(decoded.block.header.number, 1);
        let rebuilt = build_block_input_for_fork(
            decoded.fork,
            decoded.chain_id,
            &decoded.block,
            decoded.block_access_list.clone(),
            decoded.requests.clone(),
            &decoded.witness,
        )
        .unwrap();
        assert_eq!(rebuilt.stateless_input_bytes, bytes);
    }

    #[test]
    fn requests_hash_matches_alloy() {
        let deposit = crate::block_input::DepositRequest {
            pubkey: [1; 48],
            withdrawal_credentials: [2; 32],
            amount: 32_000_000_000,
            signature: [3; 96],
            index: 7,
        };
        let requests = ExecutionRequests {
            deposits: vec![deposit.clone(), deposit.clone()].into(),
            ..Default::default()
        };
        let mut blob = vec![0x00];
        blob.extend(deposit.to_ssz());
        blob.extend(deposit.to_ssz());
        let expected = Requests::new(vec![Bytes::from(blob)]).requests_hash();
        assert_eq!(requests_hash(&requests), expected);
        assert_eq!(
            requests_hash(&ExecutionRequests::default()),
            Requests::default().requests_hash()
        );
    }
}
