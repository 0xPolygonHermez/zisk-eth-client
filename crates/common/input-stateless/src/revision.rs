//! Revisions of the stateless input, and conversion between them.
//!
//! Every revision is `schema_id (u16 BE) || SSZ(StatelessInput)`, and every
//! output is the 43-byte `StatelessValidationResult`. Before Amsterdam, whose
//! input is the same in all of them, revisions differ in the schema id and in
//! the shape of `NewPayloadRequest`, which changes both the encoding and its
//! root (output bytes 0..32).
//!
//! Inputs are built and committed in [`Revision::ForkSchemas`]; a guest on
//! another revision gets them converted with [`Revision::convert`].

use anyhow::{anyhow, bail, Result};
use libssz::SszEncode;
use libssz_derive::{HashTreeRoot, SszEncode};
use libssz_merkle::{HashTreeRoot, Sha2Hasher};
use stateless_validator_common::guest::input::new_payload_request::{
    ExecutionPayloadV3, ExecutionPayloadV4, ExecutionRequestsElectraFulu, ExecutionRequestsGloas,
    Hash32, NewPayloadRequest, NewPayloadRequestGloas, VersionedHashes,
};
use stateless_validator_common::guest::input::{ExecutionWitness, StatelessInput};

/// Size of the public output: request root (32) | valid (1) | chain id
/// (u64 LE) | schema id (u16 LE).
pub const OUTPUT_SIZE: usize = 43;

/// Schema id [`Revision::CurrentForkSchema`] gives a block of the chain's
/// current fork.
const CURRENT_FORK_SCHEMA_ID: u16 = 0x0001;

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
    CurrentForkSchema,
    /// One schema id per fork, as [`Revision::ForkSchemas`], but always the
    /// Amsterdam containers: before Amsterdam the payload also carries an
    /// empty `block_access_list` and a zero `slot_number`, and the
    /// `ExecutionRequests` the five Gloas lists. The fork id only picks the
    /// rules.
    AmsterdamContainers,
}

/// An input in another revision, and what a guest of that revision commits for
/// it. The rest of the output is the same in every revision.
#[derive(Debug)]
pub struct Converted {
    pub input: Vec<u8>,
    pub request_root: [u8; 32],
    pub schema_id: u16,
}

impl Revision {
    /// Convert a [`Revision::ForkSchemas`] input to this revision. `None` when
    /// it is the same in both. Only Prague-to-BPO2 and Amsterdam blocks, the
    /// forks the committed inputs cover.
    pub fn convert(self, input: &[u8]) -> Result<Option<Converted>> {
        if self == Self::ForkSchemas {
            return Ok(None);
        }
        let (fork, decoded) = StatelessInput::from_schema_prefixed_ssz(input)
            .map_err(|e| anyhow!("decoding the stateless input: {e:?}"))?;
        let request = match decoded.new_payload_request {
            NewPayloadRequest::ElectraFulu(request) => request,
            NewPayloadRequest::Gloas(_) => return Ok(None),
            _ => bail!("{self:?} has no {fork:?} input"),
        };
        let (witness, chain_id) = (decoded.witness, decoded.chain_id);
        let execution_requests = gloas_requests(request.execution_requests);
        Ok(Some(match self {
            Self::ForkSchemas => unreachable!("returned above"),
            Self::CurrentForkSchema => encode(
                CURRENT_FORK_SCHEMA_ID,
                NewPayloadRequestCurrent {
                    execution_payload: request.execution_payload,
                    versioned_hashes: request.versioned_hashes,
                    parent_beacon_block_root: request.parent_beacon_block_root,
                    execution_requests,
                },
                witness,
                chain_id,
            ),
            Self::AmsterdamContainers => encode(
                fork.schema_id(),
                NewPayloadRequestGloas {
                    execution_payload: amsterdam_payload(request.execution_payload),
                    versioned_hashes: request.versioned_hashes,
                    parent_beacon_block_root: request.parent_beacon_block_root,
                    execution_requests,
                },
                witness,
                chain_id,
            ),
        }))
    }
}

/// `NewPayloadRequestElectraFulu` with the Gloas requests.
#[derive(HashTreeRoot, SszEncode)]
#[ssz(progressive_container)]
struct NewPayloadRequestCurrent {
    execution_payload: ExecutionPayloadV3,
    versioned_hashes: VersionedHashes,
    parent_beacon_block_root: Hash32,
    execution_requests: ExecutionRequestsGloas,
}

/// `StatelessInput` with a `NewPayloadRequest` of shape `R`.
#[derive(SszEncode)]
struct Input<R: SszEncode> {
    new_payload_request: R,
    witness: ExecutionWitness,
    chain_id: u64,
}

fn encode<R: SszEncode + HashTreeRoot>(
    schema_id: u16,
    new_payload_request: R,
    witness: ExecutionWitness,
    chain_id: u64,
) -> Converted {
    let request_root = new_payload_request.hash_tree_root(&Sha2Hasher);
    let mut input = schema_id.to_be_bytes().to_vec();
    Input {
        new_payload_request,
        witness,
        chain_id,
    }
    .ssz_append(&mut input);
    Converted {
        input,
        request_root,
        schema_id,
    }
}

/// The five Gloas lists, the builder ones empty.
fn gloas_requests(requests: ExecutionRequestsElectraFulu) -> ExecutionRequestsGloas {
    ExecutionRequestsGloas {
        deposits: requests.deposits,
        withdrawals: requests.withdrawals,
        consolidations: requests.consolidations,
        builder_deposits: Default::default(),
        builder_exits: Default::default(),
    }
}

/// The Amsterdam payload, with an empty block access list and slot 0.
fn amsterdam_payload(p: ExecutionPayloadV3) -> ExecutionPayloadV4 {
    ExecutionPayloadV4 {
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use input_core::first_frame;

    /// Convert mainnet block 26235156 (BPO2) and check the schema id, and the
    /// root against the one the revision's guest committed under ziskemu.
    fn check_bpo2(revision: Revision, schema_id: u16, root: &str) {
        let file = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../inputs/stateless/mainnet_26235156_91_5_zec_stateless.bin"
        ))
        .unwrap();
        let converted = revision
            .convert(first_frame(&file).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(converted.schema_id, schema_id);
        assert_eq!(converted.input[..2], schema_id.to_be_bytes());
        let hex: String = converted
            .request_root
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(hex, root);
    }

    #[test]
    fn current_fork_schema_matches_nethermind() {
        check_bpo2(
            Revision::CurrentForkSchema,
            0x0001,
            "ce97332a8c72386b85d3d3425d7dcef050a8212967153b3f45880c8985174d65",
        );
    }

    #[test]
    fn amsterdam_containers_match_zesu() {
        check_bpo2(
            Revision::AmsterdamContainers,
            0x1401,
            "ac3ea9528ed86e7107b46e52917157f3a9f4ea1891884dc1035f0776e283bad0",
        );
    }

    #[test]
    fn amsterdam_inputs_are_the_same_in_every_revision() {
        let json: serde_json::Value = serde_json::from_str(include_str!(
            "../../../clients/reth/guest/testdata/guest-smoke.json"
        ))
        .unwrap();
        let hex = json["statelessInputBytes"].as_str().unwrap();
        let input: Vec<u8> = (2..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect();
        for revision in [
            Revision::ForkSchemas,
            Revision::CurrentForkSchema,
            Revision::AmsterdamContainers,
        ] {
            assert!(revision.convert(&input).unwrap().is_none());
        }
    }
}
