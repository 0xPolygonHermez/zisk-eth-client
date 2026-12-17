//! Offline transcoder: stateless input `.bin` → ziskethone `ZEG0`
//! input `.bin`, without any RPC.
//!
//! The stateless and ziskethone inputs describe the *same* block execution: a block
//! plus its `debug_executionWitness` (state trie nodes, codes, ancestor
//! headers). A committed stateless `.bin` carries all of that, which lets us
//! regenerate ziskethone inputs for blocks too old for a normal RPC to serve
//! state.
//!
//! The one thing it doesn't carry is the set of accounts and slots the block
//! accesses. ZEG0 needs every one of them as a trie leaf, including keys that
//! don't exist (the guest halts on any other access), and the stateless
//! witness carries no key list at all. Online, the prestate tracer supplies
//! them; here we re-execute the block and record every account and slot it
//! accesses.
//!
//! Pipeline:
//!   1. Read the stateless `.bin`'s single ZiskStdin frame: `schema_id || SSZ(StatelessInput)`.
//!   2. `stateless_builder::decode` → alloy block + witness (the guest's own route).
//!   3. Validate the block statelessly with reth (the guest's chain config).
//!   4. Re-execute it under `RecordingDb` + `SlotRecorder` → accessed keys.
//!   5. `rust_input_gen::assemble::sources_from_parts` → `OfflineSources`
//!      (parent + ancestors from `witness.headers`, compiled-in fork schedule).
//!   6. `encode_binary` → ZEG0 bytes → one ZiskStdin frame, matching what the
//!      ziskethone client writes.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{anyhow, bail, Context, Result};
use clap::Parser;
use tracing::warn;
use tracing_subscriber::EnvFilter;

use alloy_consensus::{BlockBody, Header, TxEnvelope};
use alloy_eips::eip2718::{Decodable2718, Encodable2718};
use alloy_primitives::{keccak256, map::B256IndexMap, Address, B256, U256};
use input_core::first_frame;
use reth_chainspec::ChainSpec;
use reth_ethereum_primitives::{Block, TransactionSigned};
use reth_evm::block::BlockExecutor;
use reth_evm::ConfigureEvm;
use reth_evm_ethereum::EthEvmConfig;
use revm::bytecode::{opcode, Bytecode};
use revm::database::State;
use revm::interpreter::interpreter::EthInterpreter;
use revm::interpreter::interpreter_types::Jumps;
use revm::interpreter::Interpreter;
use revm::state::AccountInfo;
use revm::{Database, Inspector};
use rust_input_gen::assemble::{rpc_block, sources_from_parts};
use rust_input_gen::offline::{encode_binary, OfflineSources};
use rust_input_gen::state_root::Accessed;
use stateless::{recover_block, ExecutionWitness, Genesis, StatelessTrie};
use stateless_builder::decode::{decode_stateless_input, DecodedInput};
use stateless_builder::native::chain_config;
use stateless_tries::zeth::SparseState;
use stateless_tries::WitnessDbError;
use stateless_validator_common::guest::input::ProtocolFork;
use zisk_sdk::ZiskStdin;

#[derive(Parser, Debug)]
#[command(
    version,
    about = "Transcode stateless input .bin files into ziskethone ZEG0 inputs (offline, no RPC)"
)]
struct Cli {
    /// A stateless input `.bin` file, or a directory of them.
    input: PathBuf,

    /// Output directory for the generated `*_zec_zeg0.bin` files.
    #[arg(short, long)]
    output_dir: PathBuf,

    /// Chain slug used in the output filename (these inputs are mainnet).
    #[arg(long, default_value = "mainnet")]
    chain: String,

    /// Keep the input file's own name for the output, instead of deriving
    /// `<chain>_<block>_<txs>_<mgas>_zec_zeg0.bin` from block metadata.
    /// Required for corpora whose blocks share metadata — every EEST fixture
    /// is block 1, so the derived name collides across the whole corpus.
    #[arg(long)]
    keep_name: bool,

    /// How to resolve the fork. `auto` reads the block timestamp against the
    /// compiled-in schedule for the input's chain id. `eest-osaka` forces Osaka
    /// with the EEST base-Osaka blob schedule, for fixtures whose synthetic
    /// timestamps (12, 24, ...) carry no mainnet meaning.
    #[arg(long, value_enum, default_value_t = ForkMode::Auto)]
    fork: ForkMode,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug, clap::ValueEnum)]
enum ForkMode {
    /// Derive the fork from the block timestamp via the chain's schedule.
    Auto,
    /// Force Osaka + the EEST base-Osaka blob schedule.
    EestOsaka,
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
    // Two inputs must never resolve to one output path: the metadata-derived
    // name collides for any corpus of same-shaped blocks, and a silent
    // overwrite would look like a clean run that dropped most of the corpus.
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

    let header = &decoded.block.header;
    let (number, tx_count, gas_used) = (
        header.number,
        decoded.block.body.transactions.len(),
        header.gas_used,
    );

    let sources = build_sources(decoded, cli.fork).context("assemble OfflineSources")?;
    let zeg0 = encode_binary(&sources).context("encode ZEG0 container")?;

    let filename = if cli.keep_name {
        let stem = in_path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or_else(|| anyhow!("input {} has no usable file stem", in_path.display()))?;
        format!("{stem}.bin")
    } else {
        format!(
            "{}_{}_{}_{}_zec_zeg0.bin",
            cli.chain.to_lowercase(),
            number,
            tx_count,
            gas_used / 1_000_000,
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

    let out = ZiskStdin::new();
    out.write_slice(&zeg0);
    out.save(&out_path)
        .with_context(|| format!("write {}", out_path.display()))?;
    Ok(out_path)
}

fn build_sources(decoded: DecodedInput, fork: ForkMode) -> Result<OfflineSources> {
    let DecodedInput {
        fork: schema_fork,
        chain_id,
        block,
        witness,
        ..
    } = decoded;
    let (senders, accessed) = accessed_keys(schema_fork, chain_id, &block, witness.clone())?;

    let BlockBody {
        transactions,
        withdrawals,
        ..
    } = block.body;
    let txs = transactions.into_iter().zip(senders);
    let current = rpc_block(block.header, txs, withdrawals.map(|w| w.into_inner()));

    // The submodule's witness format and reth's are field-identical. `keys`
    // is empty: the stateless witness carries none, which is why the block is
    // re-executed above.
    let witness = rust_input_gen::rpc::ExecutionWitness {
        state: witness.state,
        codes: witness.codes,
        keys: witness.keys,
        headers: witness.headers,
    };
    let mut sources = sources_from_parts(chain_id, current, witness, accessed)?;

    match fork {
        ForkMode::EestOsaka => {
            // EEST base-Osaka. The fixtures' timestamps are synthetic (12, 24, ...)
            // so the mainnet schedule would read them as pre-Cancun and, since the
            // headers are Prague-shaped, emit fork_id = FORK_PRAGUE -- running
            // Osaka tests under Prague EVM rules (wrong MODEXP gas, no CLZ, no
            // P256VERIFY). Fraction 5_007_716 is EEST base-Osaka's, per
            // eest-witness-gen's manifest; target/max stay 0 so the guest skips
            // its excess_blob_gas re-derivation, matching what that canonical
            // manifest path emits (it carries no target/max fields at all).
            sources.is_osaka = true;
            sources.blob_base_fee_update_fraction = 5_007_716;
            sources.target_blob_gas_per_block = 0;
            sources.max_blob_gas_per_block = 0;
        }
        ForkMode::Auto => {
            // The input's schema fork is what the reth guest ran under; the
            // ziskethone guest derives its fork from the timestamp instead.
            // They disagree for synthetic timestamps (EEST), so say so.
            let schema_is_osaka = schema_fork >= ProtocolFork::Osaka;
            if schema_is_osaka != sources.is_osaka {
                warn!(
                    block = sources.current.header.number,
                    ?schema_fork,
                    timestamp_is_osaka = sources.is_osaka,
                    "schema fork and timestamp-derived fork disagree; consider --fork eest-osaka"
                );
            }
        }
    }
    Ok(sources)
}

/// Validate `block` statelessly under the guest's chain config, then
/// re-execute it recording every account and slot it accesses. Returns the
/// transaction senders and the accessed keys.
fn accessed_keys(
    fork: ProtocolFork,
    chain_id: u64,
    block: &alloy_consensus::Block<TxEnvelope>,
    witness: ExecutionWitness,
) -> Result<(Vec<Address>, Accessed)> {
    let chain_spec = Arc::new(ChainSpec::from(Genesis {
        config: chain_config(fork, chain_id),
        ..Default::default()
    }));
    let evm_config = EthEvmConfig::new(chain_spec.clone());

    // reth's transaction type is the alloy envelope without the blob sidecar
    // variant; round-trip through the 2718 encoding to convert.
    let transactions = block
        .body
        .transactions
        .iter()
        .enumerate()
        .map(|(i, tx)| {
            TransactionSigned::decode_2718(&mut tx.encoded_2718().as_slice())
                .with_context(|| format!("re-decoding transaction #{i}"))
        })
        .collect::<Result<Vec<_>>>()?;
    let reth_block = Block {
        header: block.header.clone(),
        body: BlockBody {
            transactions,
            ommers: block.body.ommers.clone(),
            withdrawals: block.body.withdrawals.clone(),
        },
    };

    let block = recover_block(reth_block, &*chain_spec)
        .map_err(|e| anyhow!("recovering transaction senders: {e}"))?;
    stateless::stateless_validation_recovered_with_trie::<SparseState, _, _>(
        block.clone(),
        witness.clone(),
        chain_spec,
        evm_config.clone(),
    )
    .map_err(|e| anyhow!("reth stateless validation failed: {e}"))?;

    // Ancestor hashes for BLOCKHASH, and the parent's state root.
    let mut block_hashes = BTreeMap::new();
    let mut parent_state_root = None;
    for raw in &witness.headers {
        let header: Header = alloy_rlp::decode_exact(raw.as_ref())
            .map_err(|e| anyhow!("decoding an ancestor header: {e}"))?;
        let hash = keccak256(raw);
        if hash == block.header().parent_hash {
            parent_state_root = Some(header.state_root);
        }
        block_hashes.insert(header.number, hash);
    }
    let parent_state_root = parent_state_root.context("parent header not in witness.headers")?;

    let (trie, bytecode) = SparseState::new(witness, parent_state_root)
        .map_err(|e| anyhow!("building the pre-state trie: {e}"))?;
    let bytecode = bytecode
        .into_iter()
        .map(|(hash, code)| (hash, Bytecode::new_raw(code)))
        .collect();
    let mut state = State::builder()
        .with_database(RecordingDb {
            trie: &trie,
            bytecode,
            block_hashes,
            accessed: Accessed::new(),
        })
        .with_bundle_update()
        .build();

    // The database sees every account and every slot revm loads from it; the
    // inspector adds the SLOADs/SSTOREs revm answers itself — the storage of a
    // contract created in this block, which revm knows starts empty — since the
    // guest needs every slot it loads as a leaf.
    let mut recorder = SlotRecorder::default();
    let evm_env = evm_config
        .evm_env(block.header())
        .map_err(|e| anyhow!("{e}"))?;
    let evm = evm_config.evm_with_env_and_inspector(&mut state, evm_env, &mut recorder);
    let ctx = evm_config
        .context_for_block(block.sealed_block())
        .map_err(|e| anyhow!("{e}"))?;
    evm_config
        .create_executor(evm, ctx)
        .execute_block(block.transactions_recovered())
        .map_err(|e| anyhow!("re-execution failed: {e}"))?;

    let mut accessed = std::mem::take(&mut state.database.accessed);
    for (addr, slots) in recorder.0 {
        accessed.entry(addr).or_default().extend(slots);
    }
    Ok((block.senders().to_vec(), accessed))
}

/// Records the (address, slot) of every SLOAD and SSTORE.
#[derive(Default)]
struct SlotRecorder(Accessed);

impl<CTX> Inspector<CTX, EthInterpreter> for SlotRecorder {
    fn step(&mut self, interp: &mut Interpreter<EthInterpreter>, _context: &mut CTX) {
        let op = interp.bytecode.opcode();
        if op != opcode::SLOAD && op != opcode::SSTORE {
            return;
        }
        // The slot is on top of the stack for both.
        if let Ok(slot) = interp.stack.peek(0) {
            self.0
                .entry(interp.input.target_address)
                .or_default()
                .insert(B256::from(slot));
        }
    }
}

/// revm `Database` over the witness trie that records every key it serves.
/// Otherwise the stateless crate's own `WitnessDatabase`, which is private.
#[derive(Debug)]
struct RecordingDb<'a> {
    trie: &'a SparseState,
    bytecode: B256IndexMap<Bytecode>,
    block_hashes: BTreeMap<u64, B256>,
    accessed: Accessed,
}

impl Database for RecordingDb<'_> {
    type Error = WitnessDbError;

    fn basic(&mut self, address: Address) -> Result<Option<AccountInfo>, Self::Error> {
        self.accessed.entry(address).or_default();
        Ok(self.trie.account(address)?.map(|account| AccountInfo {
            balance: account.balance,
            nonce: account.nonce,
            code_hash: account.code_hash,
            code: None,
            account_id: None,
        }))
    }

    fn storage(&mut self, address: Address, slot: U256) -> Result<U256, Self::Error> {
        self.accessed
            .entry(address)
            .or_default()
            .insert(B256::from(slot));
        self.trie.storage(address, slot)
    }

    fn code_by_hash(&mut self, code_hash: B256) -> Result<Bytecode, Self::Error> {
        self.bytecode.get(&code_hash).cloned().ok_or_else(|| {
            WitnessDbError::TrieWitness(format!("bytecode for {code_hash} not found"))
        })
    }

    fn block_hash(&mut self, number: u64) -> Result<B256, Self::Error> {
        self.block_hashes
            .get(&number)
            .copied()
            .ok_or(WitnessDbError::StateNotFound(number))
    }
}
