//! One-shot migrator: pre-stateless reth `.bin` inputs → canonical stateless
//! inputs (`schema_id || SSZ(StatelessInput)` in one ZiskStdin frame, plus the
//! `.output` sidecar), offline.
//!
//! The old input is two ZiskStdin frames, each bincode (standard config):
//!   1. `RethInputPublic { block: Vec<u8> (RLP), chain_config (alloy bincode
//!      compat), public_keys }` — only the block and the chain id are read.
//!   2. `RethInputWitness { witness: ExecutionWitness }` — the same four
//!      byte lists the stateless witness carries (`keys` are dropped).
//!
//! The EIP-7685 requests, which the old format never carried, are recovered
//! by native re-execution, as `input-gen rpc` does. Pre-Amsterdam blocks
//! only: the block access list is not recoverable either without execution,
//! and native execution supplies it too, but none of the legacy corpus is
//! Amsterdam.
//!
//! Delete this directory once the committed inputs are migrated.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use alloy_consensus::{Block, TxEnvelope};
use alloy_eips::eip7685::EMPTY_REQUESTS_HASH;
use alloy_rlp::Decodable;
use alloy_rpc_types_debug::ExecutionWitness;
use anyhow::{anyhow, bail, ensure, Context, Result};
use clap::Parser;
use serde::Deserialize;
use tracing::info;
use tracing_subscriber::EnvFilter;

use input_reth::block_input::{self, ExecutionRequests};
use input_reth::native;
use input_reth::RethClient;

#[derive(Parser, Debug)]
#[command(
    version,
    about = "Migrate pre-stateless reth .bin inputs to the canonical SSZ stateless input (offline)"
)]
struct Cli {
    /// A legacy reth `.bin` file, or a directory of them.
    input: PathBuf,

    /// Output directory. Files keep their names; a `.output` sidecar with the
    /// expected `StatelessValidationResult` is written next to each.
    #[arg(short, long)]
    output_dir: PathBuf,
}

/// The head of the legacy public frame. bincode reads fields in order and
/// ignores what follows, so the chain config's first field (`chain_id`) is
/// the last thing decoded.
#[derive(Deserialize)]
struct LegacyPublicHead {
    block_rlp: Vec<u8>,
    chain_id: u64,
}

#[derive(Deserialize)]
struct LegacyWitness {
    witness: ExecutionWitness,
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse()?))
        .init();
    let cli = Cli::parse();
    fs::create_dir_all(&cli.output_dir)
        .with_context(|| format!("creating output dir {}", cli.output_dir.display()))?;

    let inputs: Vec<PathBuf> = if cli.input.is_dir() {
        let mut v: Vec<_> = fs::read_dir(&cli.input)?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("bin"))
            .collect();
        v.sort();
        v
    } else {
        vec![cli.input.clone()]
    };

    let mut failures = 0usize;
    let mut claimed: HashSet<PathBuf> = HashSet::new();
    for in_path in &inputs {
        match convert_file(in_path, &cli.output_dir, &mut claimed) {
            Ok(out) => println!("ok  {} -> {}", in_path.display(), out.display()),
            Err(e) => {
                failures += 1;
                eprintln!("err {}: {e:#}", in_path.display());
            }
        }
    }
    if failures > 0 {
        bail!("{failures}/{} file(s) failed", inputs.len());
    }
    Ok(())
}

/// The length-prefixed frames of a raw ZiskStdin buffer (8-byte LE length,
/// payload, padding to 8 bytes).
fn frames(mut buf: &[u8]) -> Result<Vec<&[u8]>> {
    let mut out = Vec::new();
    while !buf.is_empty() {
        let len = u64::from_le_bytes(
            buf.get(..8)
                .and_then(|s| s.try_into().ok())
                .context("truncated frame length")?,
        ) as usize;
        let payload = buf
            .get(8..8 + len)
            .with_context(|| format!("truncated frame: claims {len} bytes"))?;
        out.push(payload);
        let padded = (8 + len).div_ceil(8) * 8;
        buf = buf.get(padded..).unwrap_or_default();
    }
    Ok(out)
}

fn convert_file(in_path: &Path, out_dir: &Path, claimed: &mut HashSet<PathBuf>) -> Result<PathBuf> {
    let raw = fs::read(in_path).with_context(|| format!("reading {}", in_path.display()))?;
    let frames = frames(&raw)?;
    ensure!(
        frames.len() == 2,
        "expected the two legacy frames (public, witness), found {}",
        frames.len()
    );
    let config = bincode::config::standard();
    let (head, _): (LegacyPublicHead, usize) = bincode::serde::decode_from_slice(frames[0], config)
        .context("decoding the legacy public frame")?;
    let (legacy, _): (LegacyWitness, usize) = bincode::serde::decode_from_slice(frames[1], config)
        .context("decoding the legacy witness frame")?;

    let block: Block<TxEnvelope> =
        Block::decode(&mut head.block_rlp.as_slice()).context("decoding the block RLP")?;
    let chain_id = head.chain_id;
    let number = block.header.number;
    let fork = block_input::fork_at(chain_id, block.header.timestamp)?;
    ensure!(
        block.header.block_access_list_hash.is_none(),
        "block {number} is an Amsterdam block; the legacy corpus has none"
    );

    let witness = ExecutionWitness {
        keys: Vec::new(),
        ..legacy.witness
    };

    // Requests: only recoverable by executing the block.
    let has_requests = block
        .header
        .requests_hash
        .is_some_and(|hash| hash != EMPTY_REQUESTS_HASH);
    let requests = if has_requests {
        let executed = native::execute_block(chain_id, fork, &block, &witness)
            .with_context(|| format!("re-executing block {number} natively"))?;
        info!("block {number} re-executed natively to recover its requests");
        executed.requests
    } else {
        ExecutionRequests::default()
    };

    let input = block_input::build_block_input(chain_id, &block, None, requests, &witness)?;

    let out_path = out_dir.join(
        in_path
            .file_name()
            .ok_or_else(|| anyhow!("input {} has no file name", in_path.display()))?,
    );
    if !claimed.insert(out_path.clone()) {
        bail!(
            "output {} already written by an earlier input",
            out_path.display()
        );
    }
    let (stdin, _) = RethClient
        .stdin_from_input(&input)
        .context("building the reth ZiskStdin")?;
    stdin
        .save(&out_path)
        .with_context(|| format!("writing {}", out_path.display()))?;
    fs::write(
        out_path.with_extension("output"),
        &input.stateless_output_bytes,
    )
    .with_context(|| format!("writing {}", out_path.with_extension("output").display()))?;
    Ok(out_path)
}
