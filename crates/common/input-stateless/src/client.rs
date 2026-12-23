//! The [`ExecutionClient`] for any guest that reads the stateless input.

use anyhow::Result;
use zisk_sdk::ZiskStdin;

use input_core::{first_frame, ExecutionClient, InputStats};

use crate::{revision::OUTPUT_SIZE, summary, InputSummary, Revision};

/// What sets one stateless guest apart from another. [`StatelessClient`]
/// does the rest: converting inputs, expected outputs and stats.
pub trait StatelessGuest: Send + Sync {
    /// See [`ExecutionClient::name`].
    fn name(&self) -> &'static str;

    /// See [`ExecutionClient::display_name`].
    fn display_name(&self) -> &'static str;

    /// The revision of the stateless input the guest reads.
    fn revision(&self) -> Revision {
        Revision::ForkSchemas
    }

    /// See [`ExecutionClient::run`].
    fn run(&self);

    /// See [`ExecutionClient::emits_hints`].
    fn emits_hints(&self) -> bool;

    /// The `NewPayloadRequest` root the guest commits for `input` (in its
    /// revision), for a guest that merkleizes it differently from its
    /// revision. `None` for the revision's root.
    fn request_root(&self, _input: &[u8]) -> Option<[u8; 32]> {
        None
    }
}

/// Input files hold the stateless input in [`Revision::ForkSchemas`], one
/// `ZiskStdin` frame; [`guest_stdin`](ExecutionClient::guest_stdin) converts
/// it to the guest's revision.
#[derive(Default)]
pub struct StatelessClient<G>(pub G);

impl<G: StatelessGuest> StatelessClient<G> {
    /// The guest's output for `stdin`, given `reference`: the
    /// [`Revision::ForkSchemas`] output for it. A successful one differs at
    /// most in the request root and the schema id; a failure (all zeros) is
    /// the same in every guest, and the input need not even decode.
    fn guest_output(&self, stdin: &ZiskStdin, mut reference: Vec<u8>) -> Result<Vec<u8>> {
        if !is_success_output(&reference) {
            return Ok(reference);
        }
        let buf = stdin.read_data();
        let input = first_frame(&buf)?;
        let converted = self.0.revision().convert(input)?;
        if let Some(converted) = &converted {
            reference[..32].copy_from_slice(&converted.request_root);
            reference[41..].copy_from_slice(&converted.schema_id.to_le_bytes());
        }
        let input = converted.as_ref().map_or(input, |c| &c.input);
        if let Some(root) = self.0.request_root(input) {
            reference[..32].copy_from_slice(&root);
        }
        Ok(reference)
    }
}

impl<G: StatelessGuest> ExecutionClient for StatelessClient<G> {
    fn name(&self) -> &'static str {
        self.0.name()
    }

    fn display_name(&self) -> &'static str {
        self.0.display_name()
    }

    fn input_format(&self) -> &'static str {
        "stateless"
    }

    fn run(&self) {
        self.0.run();
    }

    fn guest_stdin(&self, stdin: ZiskStdin) -> Result<ZiskStdin> {
        let buf = stdin.read_data();
        let Some(converted) = self.0.revision().convert(first_frame(&buf)?)? else {
            return Ok(stdin);
        };
        let stdin = ZiskStdin::new();
        stdin.write_slice(&converted.input);
        Ok(stdin)
    }

    /// A valid block's output is a function of the input alone (payload root,
    /// chain id, schema id).
    fn expected_output(&self, stdin: &ZiskStdin) -> Result<Option<Vec<u8>>> {
        let buf = stdin.read_data();
        let reference = summary::expected_output(first_frame(&buf)?)
            .map_err(|err| anyhow::anyhow!("failed to decode the stateless input: {err:?}"))?;
        self.guest_output(stdin, reference).map(Some)
    }

    fn expected_output_from_reference(
        &self,
        stdin: &ZiskStdin,
        reference: Vec<u8>,
    ) -> Result<Vec<u8>> {
        self.guest_output(stdin, reference)
    }

    fn input_stats(&self, stdin: &ZiskStdin) -> Result<Option<InputStats>> {
        let buf = stdin.read_data();
        let summary = InputSummary::decode(first_frame(&buf)?)
            .map_err(|err| anyhow::anyhow!("failed to decode the stateless input: {err:?}"))?;
        Ok(Some(InputStats {
            block_number: summary.block_number,
            tx_count: summary.tx_count,
            gas_used: summary.gas_used,
        }))
    }

    fn emits_hints(&self) -> bool {
        self.0.emits_hints()
    }
}

/// Whether `output` is a successful `StatelessValidationResult`: of its size
/// and not the all-zero failure output.
fn is_success_output(output: &[u8]) -> bool {
    output.len() == OUTPUT_SIZE && output.iter().any(|&b| b != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_output_is_not_a_success() {
        assert!(!is_success_output(&[0; OUTPUT_SIZE]));
        assert!(!is_success_output(&[1; 3]));
        assert!(is_success_output(&[1; OUTPUT_SIZE]));
    }

    const SMOKE: &str = include_str!("../../../clients/reth/guest/testdata/guest-smoke.json");

    /// A guest on [`Revision::ForkSchemas`] that commits `root` as its request root (`None`:
    /// the revision's), as ethrex does.
    struct Guest(Option<[u8; 32]>);

    impl StatelessGuest for Guest {
        fn name(&self) -> &'static str {
            "test"
        }
        fn display_name(&self) -> &'static str {
            "Test"
        }
        fn run(&self) {}
        fn emits_hints(&self) -> bool {
            false
        }
        fn request_root(&self, _input: &[u8]) -> Option<[u8; 32]> {
            self.0
        }
    }

    const ROOT: [u8; 32] = [7; 32];

    fn stdin(bytes: &[u8]) -> ZiskStdin {
        let stdin = ZiskStdin::new();
        stdin.write_slice(bytes);
        stdin
    }

    /// The execution-specs fixture's input and output.
    fn smoke() -> (Vec<u8>, Vec<u8>) {
        let json: serde_json::Value = serde_json::from_str(SMOKE).unwrap();
        let field = |name: &str| {
            let hex = json[name].as_str().unwrap();
            (2..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                .collect()
        };
        (field("statelessInputBytes"), field("statelessOutputBytes"))
    }

    #[test]
    fn failure_and_malformed_references_are_left_alone() {
        let client = StatelessClient(Guest(Some(ROOT)));
        // The input need not even decode: a failure is the same in every guest.
        let garbage = stdin(&[1, 2, 3]);
        let failure = vec![0; OUTPUT_SIZE];
        assert_eq!(
            client
                .expected_output_from_reference(&garbage, failure.clone())
                .unwrap(),
            failure
        );
        let short = vec![1; OUTPUT_SIZE - 1];
        assert_eq!(
            client
                .expected_output_from_reference(&garbage, short.clone())
                .unwrap(),
            short
        );
    }

    #[test]
    fn the_guests_root_replaces_only_the_root() {
        let (input, reference) = smoke();
        let client = StatelessClient(Guest(Some(ROOT)));
        let expected = client
            .expected_output_from_reference(&stdin(&input), reference.clone())
            .unwrap();
        assert_eq!(expected[..32], ROOT);
        assert_eq!(expected[32..], reference[32..]);
        // A failed validation still commits the root.
        let mut invalid = reference.clone();
        invalid[32] = 0;
        let expected = client
            .expected_output_from_reference(&stdin(&input), invalid.clone())
            .unwrap();
        assert_eq!(expected[..32], ROOT);
        assert_eq!(expected[32..], invalid[32..]);
        // The same from the input alone.
        let from_input = client.expected_output(&stdin(&input)).unwrap().unwrap();
        assert_eq!(from_input[..32], ROOT);
        assert_eq!(from_input[32..], reference[32..]);
    }

    #[test]
    fn a_guest_without_its_own_root_keeps_the_revisions() {
        let (input, reference) = smoke();
        let client = StatelessClient(Guest(None));
        assert_eq!(
            client
                .expected_output_from_reference(&stdin(&input), reference.clone())
                .unwrap(),
            reference
        );
        assert_eq!(
            client.expected_output(&stdin(&input)).unwrap().unwrap(),
            reference
        );
    }
}
