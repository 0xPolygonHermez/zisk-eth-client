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

    /// Mainnet block 26235156 (schema 0x1401, BPO2).
    fn mainnet_bpo2() -> Vec<u8> {
        let framed = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../inputs/stateless/mainnet_26235156_91_5_zec_stateless.bin"
        ))
        .unwrap();
        // A ZiskStdin frame: a little-endian u64 length, then the bytes.
        let len = u64::from_le_bytes(framed[..8].try_into().unwrap()) as usize;
        framed[8..8 + len].to_vec()
    }

    /// The v2 ZisK ELF's output root for that block (`ziskemu`, ethrex 6084404): pins the 0x1401
    /// merkleization, which no spec fixture covers, against an upstream change.
    const MAINNET_BPO2_ROOT: &str =
        "9661a4e4cdf6b5f38de836fe3295d334fdc8bb6869b92e0addc027e573f99391";
    /// The spec-conformant root of that block, which reth commits.
    const MAINNET_BPO2_SPEC_ROOT: &str =
        "b8b9cc1080c8d5cb975634ed78b8e635bfdb95e8e0c5407be24df2d7fcc4c9bd";

    #[test]
    fn amsterdam_root_matches_the_spec() {
        let (input, output) = spec_fixture();
        assert_eq!(input[..2], [0x15, 0x01]);
        assert_eq!(request_root(&input).unwrap()[..], output[..32]);
    }

    #[test]
    fn bpo2_root_matches_the_guest() {
        let input = mainnet_bpo2();
        assert_eq!(input[..2], [0x14, 0x01]);
        let root = request_root(&input).unwrap();
        assert_eq!(root[..], hex(MAINNET_BPO2_ROOT)[..]);
        assert_ne!(root[..], hex(MAINNET_BPO2_SPEC_ROOT)[..]);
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
}
