//! The request root this guest commits, computed on the host.
//!
//! Validity, chain id and schema id match every guest on the same revision;
//! the 32-byte request root may not: for schema 0x1401 (BPO2, current mainnet)
//! the v2 merkleizes the `NewPayloadRequest` with an older eth-act shape.

use ethrex_guest_crypto as crypto;
use ethrex_guest_ssz as ssz;
use ethrex_guest_stateless as stateless;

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
