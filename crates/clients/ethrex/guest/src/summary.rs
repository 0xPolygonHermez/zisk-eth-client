//! The output this guest must produce, computed on the host.
//!
//! Validity, chain id and schema id match the reth guest's output; the
//! 32-byte request root may not: for schema 0x1401 (BPO2, current mainnet) the
//! v2 merkleizes the `NewPayloadRequest` with an older eth-act shape. So the
//! expected output is reth's (or an EEST fixture's) with this guest's root.

use ethrex_guest_crypto as crypto;
use ethrex_guest_ssz as ssz;
use ethrex_guest_stateless as stateless;

use crate::OUTPUT_SIZE;

/// The `NewPayloadRequest` root this guest commits for `input`, or `None` when
/// it cannot decode the input (it then outputs the all-zero sentinel).
pub fn request_root(input: &[u8]) -> Option<[u8; 32]> {
    let (schema_id, body) = input.split_first_chunk::<2>()?;
    let fork = match u16::from_be_bytes(*schema_id) {
        stateless::AMSTERDAM_SCHEMA_ID => ssz::PayloadFork::Gloas,
        stateless::BPO2_SCHEMA_ID => ssz::PayloadFork::ElectraFulu,
        _ => return None,
    };
    let input = ssz::decode_stateless_input_as(body, fork).ok()?;
    Some(ssz::new_payload_request_root(&input.new_payload_request, &crypto::HostCrypto).0)
}

/// `reference`, the output a spec-conformant guest (reth, or an EEST fixture)
/// gives for `input`, with this guest's request root in place of the reference's.
/// A reference that is the sentinel or not 43 bytes is returned unchanged.
pub fn expected_output(input: &[u8], mut reference: Vec<u8>) -> Vec<u8> {
    if reference.len() != OUTPUT_SIZE || reference.iter().all(|&byte| byte == 0) {
        return reference;
    }
    if let Some(root) = request_root(input) {
        reference[..32].copy_from_slice(&root);
    }
    reference
}
