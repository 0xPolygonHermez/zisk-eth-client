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

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        let s = s.trim_start_matches("0x");
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    /// An execution-specs fixture (schema 0x1501): its input and the output the spec gives.
    fn spec_fixture() -> (Vec<u8>, Vec<u8>) {
        let json: serde_json::Value = serde_json::from_str(include_str!(
            "../../../reth/guest/testdata/guest-smoke.json"
        ))
        .unwrap();
        let field = |name: &str| hex(json[name].as_str().unwrap());
        (field("statelessInputBytes"), field("statelessOutputBytes"))
    }

    /// Mainnet block 26235156 (schema 0x1401, BPO2) and reth's output for it.
    fn mainnet_bpo2() -> (Vec<u8>, Vec<u8>) {
        let dir = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../bin/guests/stateless-validator-reth/inputs"
        );
        let framed = std::fs::read(format!("{dir}/mainnet_26235156_91_5_zec_reth.bin")).unwrap();
        // A ZiskStdin frame: a little-endian u64 length, then the bytes.
        let len = u64::from_le_bytes(framed[..8].try_into().unwrap()) as usize;
        let reference =
            std::fs::read(format!("{dir}/mainnet_26235156_91_5_zec_reth.output")).unwrap();
        (framed[8..8 + len].to_vec(), reference)
    }

    /// The v2 ZisK ELF's output root for that block (`ziskemu`, ethrex 6084404): pins the 0x1401
    /// merkleization, which no spec fixture covers, against an upstream change.
    const MAINNET_BPO2_ROOT: &str =
        "9661a4e4cdf6b5f38de836fe3295d334fdc8bb6869b92e0addc027e573f99391";

    #[test]
    fn amsterdam_root_matches_the_spec() {
        let (input, output) = spec_fixture();
        assert_eq!(input[..2], [0x15, 0x01]);
        assert_eq!(request_root(&input).unwrap()[..], output[..32]);
    }

    #[test]
    fn bpo2_root_matches_the_guest() {
        let (input, reference) = mainnet_bpo2();
        assert_eq!(input[..2], [0x14, 0x01]);
        let root = request_root(&input).unwrap();
        assert_eq!(root[..], hex(MAINNET_BPO2_ROOT)[..]);
        // This is the root that differs from the spec-conformant one reth commits.
        assert_ne!(root[..], reference[..32]);
    }

    #[test]
    fn no_root_for_an_input_it_cannot_decode() {
        let (input, _) = spec_fixture();
        assert_eq!(request_root(&[]), None);
        assert_eq!(request_root(&[0x15]), None);
        // An unknown schema id, and a known one with a body of the other shape.
        assert_eq!(
            request_root(&[&[0x11, 0x01][..], &input[2..]].concat()),
            None
        );
        assert_eq!(
            request_root(&[&[0x14, 0x01][..], &input[2..]].concat()),
            None
        );
        assert_eq!(request_root(&input[..input.len() / 2]), None);
    }

    #[test]
    fn expected_output_swaps_in_the_root_only() {
        let (input, reference) = mainnet_bpo2();
        let expected = expected_output(&input, reference.clone());
        assert_eq!(expected[..32], hex(MAINNET_BPO2_ROOT)[..]);
        assert_eq!(expected[32..], reference[32..]);

        // A failed validation still commits the root.
        let mut failed = reference.clone();
        failed[32] = 0;
        let expected = expected_output(&input, failed.clone());
        assert_eq!(expected[..32], hex(MAINNET_BPO2_ROOT)[..]);
        assert_eq!(expected[32..], failed[32..]);
    }

    #[test]
    fn expected_output_keeps_the_sentinel_and_malformed_references() {
        let (input, reference) = mainnet_bpo2();
        let sentinel = vec![0u8; OUTPUT_SIZE];
        assert_eq!(expected_output(&input, sentinel.clone()), sentinel);
        let short = reference[..OUTPUT_SIZE - 1].to_vec();
        assert_eq!(expected_output(&input, short.clone()), short);
        // An input it cannot decode leaves the reference's root.
        assert_eq!(expected_output(&[0x11, 0x01], reference.clone()), reference);
    }
}
