//! Offline transcoder: reth stateless-validator `.bin` → ethrex input `.bin`.
//!
//! Both describe the same execution: a block plus its `debug_executionWitness`.
//! The ethrex input is the block and that witness, which `input-gen` would
//! otherwise fetch over RPC (the witness needs an archive node), so a reth
//! input carries everything it needs. The stateless witness has no `keys`;
//! ethrex (v30) rebuilds its state from the trie nodes and does not need them.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use alloy_rlp::Encodable;
use anyhow::{anyhow, bail, Context, Result};
use clap::Parser;

use ethrex_common::types::block_execution_witness::{decode_witness_headers, RpcExecutionWitness};
use ethrex_common::types::{Block, ChainConfig};
use ethrex_common::NativeCrypto;
use ethrex_config::networks::Network;
use ethrex_rlp::decode::RLPDecode;
use guest_ethrex::EthrexInput;
use input_core::first_frame;
use input_reth::decode::decode_stateless_input;
use stateless_validator_common::guest::input::ProtocolFork;
use zisk_sdk::ZiskStdin;

#[derive(Parser, Debug)]
#[command(
    version,
    about = "Transcode reth stateless-validator .bin files into ethrex inputs (offline, no RPC)"
)]
struct Cli {
    /// A reth `.bin` file, or a directory of them.
    input: PathBuf,

    /// Output directory for the generated `*_zec_ethrex.bin` files.
    #[arg(short, long)]
    output_dir: PathBuf,

    /// Keep the input file's own name for the output, instead of deriving
    /// `<chain>_<block>_<txs>_<mgas>_zec_ethrex.bin` from block metadata.
    /// Required for corpora whose blocks share metadata (every EEST fixture
    /// is block 1).
    #[arg(long)]
    keep_name: bool,

    /// Where the chain config comes from. `network`: ethrex's built-in
    /// genesis for the chain id, what `input-gen` uses, so real blocks get
    /// the same input. `schema`: that config with the fork activations
    /// rewritten so exactly the input's schema fork is active from genesis,
    /// as the reth guest does; needed for EEST fixtures, whose synthetic
    /// timestamps (12, 24, ...) mean nothing on the network's schedule.
    #[arg(long, value_enum, default_value_t = ChainConfigMode::Network)]
    chain_config: ChainConfigMode,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug, clap::ValueEnum)]
enum ChainConfigMode {
    Network,
    Schema,
}

fn main() -> Result<()> {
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
    // The output name comes from block metadata, so two inputs for the same
    // block would map to one file; refuse rather than silently overwrite.
    let mut claimed: HashSet<PathBuf> = HashSet::new();
    for in_path in &inputs {
        match convert_file(in_path, &cli, &mut claimed) {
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

fn convert_file(in_path: &Path, cli: &Cli, claimed: &mut HashSet<PathBuf>) -> Result<PathBuf> {
    let stdin = ZiskStdin::from_file(in_path)?;
    let buf = stdin.read_data();
    let decoded =
        decode_stateless_input(first_frame(&buf)?).context("decoding the stateless input")?;
    let chain_id = decoded.chain_id;

    // The block, through its RLP.
    let mut rlp = Vec::new();
    decoded.block.encode(&mut rlp);
    let block = Block::decode(&rlp).map_err(|e| anyhow!("decoding the block for ethrex: {e}"))?;
    let number = block.header.number;

    let network =
        Network::try_from(chain_id).map_err(|e| anyhow!("unsupported chain id {chain_id}: {e}"))?;
    let mut chain_config = network
        .get_genesis()
        .context("loading the genesis config")?
        .config;
    if cli.chain_config == ChainConfigMode::Schema {
        activate_schema_fork(&mut chain_config, decoded.fork);
    }

    let witness = decoded.witness;
    let rpc_witness = RpcExecutionWitness {
        state: witness.state.into_iter().map(|b| b.0).collect(),
        keys: witness.keys.into_iter().map(|b| b.0).collect(),
        codes: witness.codes.into_iter().map(|b| b.0).collect(),
        headers: witness.headers.into_iter().map(|b| b.0).collect(),
    };
    let headers = decode_witness_headers(&rpc_witness.headers)
        .map_err(|e| anyhow!("decoding witness headers: {e}"))?;
    let execution_witness = rpc_witness
        .into_execution_witness(chain_config, number, &headers, &NativeCrypto)
        .map_err(|e| anyhow!("converting the execution witness: {e}"))?;

    let filename = if cli.keep_name {
        let stem = in_path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or_else(|| anyhow!("input {} has no usable file stem", in_path.display()))?;
        format!("{stem}.bin")
    } else {
        format!(
            "{}_{}_{}_{}_zec_ethrex.bin",
            network.to_string().to_lowercase(),
            number,
            block.body.transactions.len(),
            block.header.gas_used / 1_000_000,
        )
    };
    let out_path = cli.output_dir.join(filename);
    if !claimed.insert(out_path.clone()) {
        bail!(
            "output {} already written by an earlier input -- name collision; \
             re-run with --keep-name to name outputs after their input files",
            out_path.display()
        );
    }

    let bytes = EthrexInput::new(block, execution_witness)
        .serialize()
        .map_err(|e| anyhow!("serializing the ethrex input: {e}"))?;
    let out = ZiskStdin::new();
    out.write_slice(&bytes);
    out.save(&out_path)
        .with_context(|| format!("write {}", out_path.display()))?;
    Ok(out_path)
}

/// Rewrite the timestamp forks so that `fork` and everything before it are
/// active from genesis and nothing after it is: the chain config the reth
/// guest derives from the schema fork. Block-number forks and the blob
/// schedule are left as the network defines them.
fn activate_schema_fork(config: &mut ChainConfig, fork: ProtocolFork) {
    let time_at = |target| (fork >= target).then_some(0);
    config.shanghai_time = time_at(ProtocolFork::Shanghai);
    config.cancun_time = time_at(ProtocolFork::Cancun);
    config.prague_time = time_at(ProtocolFork::Prague);
    config.osaka_time = time_at(ProtocolFork::Osaka);
    config.bpo1_time = time_at(ProtocolFork::BPO1);
    config.bpo2_time = time_at(ProtocolFork::BPO2);
    config.bpo3_time = None;
    config.bpo4_time = None;
    config.bpo5_time = None;
    config.amsterdam_time = time_at(ProtocolFork::Amsterdam);
}
