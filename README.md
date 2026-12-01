# ZisK Ethereum Client

An experimental Ethereum execution client built for the [ZisK zkVM](https://github.com/0xPolygonHermez/zisk).

This project enables **stateless block validation** to run, verifying Ethereum blocks without maintaining full blockchain state by using execution witnesses. The validation runs inside the ZisK zkVM, allowing blocks to be proven in real-time.

## Project Structure

```
zisk-eth-client/
├── bin/
│   ├── guests/                          # zkVM guest programs (committed ELFs under elf/)
│   │   ├── stateless-validator-reth/
│   │   ├── stateless-validator-ethrex/
│   │   └── stateless-validator-ziskethone/
│   ├── host/                            # Benchmark runner for guest programs
│   ├── input-gen/                       # Thin wrapper around `host::input_gen`
│   └── hints-gen/                       # Thin wrapper around `host::hints_gen`
├── crates/
│   ├── clients/<client>/{guest,input}/  # Per-client validation library and input generation
│   ├── common/                          # Client-agnostic code (`input-core`, `guest-common`)
│   └── input/                           # Aggregator over the per-client input crates
├── tools/                               # Offline input transcoders (see Tools)
└── third_party/ziskethone                # C++ (evmone) guest, git submodule
```

The `input-gen` and `hints-gen` binaries are thin wrappers over library
modules in `bin/host` (`host::input_gen`, `host::hints_gen`), so the same
logic can also be invoked programmatically from `host` itself.

## Quick Start

### Prerequisites

- [Rust](https://www.rust-lang.org/tools/install) (latest stable)
- [zisk](https://0xpolygonhermez.github.io/zisk/getting_started/installation.html)
- Ethereum RPC endpoint (Infura, Alchemy, or your own node) for input generation

### Clone

`third_party/ziskethone` is a Cargo `path` dependency, so cargo cannot load the
workspace until the submodules are present:

```bash
git clone --recurse-submodules https://github.com/0xPolygonHermez/zisk-eth-client.git
```

Already cloned without them? Initialize them in place:

```bash
git submodule update --init --recursive
```

That is the whole bootstrap. Rebuilding the ziskethone C++ guest's ELF needs a
cross-toolchain too, but that installs itself on demand — see
[`crates/clients/ziskethone/guest/README.md`](crates/clients/ziskethone/guest/README.md)
for its prerequisites and the rebuild command.

### Build the Guest Program

To build the Reth stateless validator guest program:

```bash
cd bin/guests/stateless-validator-reth
cargo-zisk build --release
```

The ELF binary will be located at `target/elf/riscv64ima-zisk-zkvm-elf/release/zec-reth`.
The committed copy the host embeds is `elf/zec-reth.elf`; replace it after a rebuild.

### Execute the Program in ZisK

Some input files are available in the `bin/guests/stateless-validator-reth/inputs/` folder for testing.

Run the block validation:

```bash
cd bin/guests/stateless-validator-reth
ziskemu -e elf/zec-reth.elf -i inputs/<input_file>.bin
```
You can also generate your own inputs using the `input-gen` tool.

### Input Format

The reth guest consumes the [execution-specs](https://github.com/ethereum/execution-specs)
stateless input (tests-zkevm v21.0.7): `schema_id || SSZ(StatelessInput)` as a
single ZisK stdin frame, and writes the 43-byte SSZ `StatelessValidationResult`.
EEST stateless fixtures are therefore run verbatim. A `<name>.output` sidecar
next to an input holds the expected result; the host checks it when present.
The schema fork is derived from the chain id and the block timestamp, so the
guest needs no chain config.

### Generate an Input File

```bash
cargo run --release --bin input-gen -- rpc -u <RPC_URL>
```

Fetches the latest block from the RPC endpoint and writes a serialized input file (`<chain>_<block>_<txs>_<mgas>_zec_reth.bin`) under `reth-inputs/`. See [input-gen](#input-gen) for all options.

### Generate Prover Hints

```bash
RUSTFLAGS="--cfg zisk_hints" cargo build --release -p hints-gen
./target/release/hints-gen -f reth-inputs/
```

For each `foo.bin`, a `foo.hints` file is written to `reth-hints/` (per-client default; override with `-o`). See [hints-gen](#hints-gen) for details.

## Binaries

### host

Run the Ethereum stateless validator guest against `.bin` inputs.

```bash
host [EXECUTION_OPTIONS] stateless-validator -i <INPUT_FOLDER> [OPTIONS]
```

**Top-level execution flags** (apply to any guest program subcommand):

| Option | Description | Default |
|---|---|---|
| `-a, --action <ACTION>` | Action to perform: `execute`, `verify-constraints`, `prove` | `execute` |
| `-f, --force-rerun` | Re-run even if results already exist | `false` |
| `-o, --output-folder <PATH>` | Output folder for benchmark results | None |
| `-k, --proving-key <PATH>` | Path to the proving key file | Required for `verify-constraints`/`prove`. Defaults to installed one |
| `-l, --emulator` | Use emulator backend instead of assembly | `false` |
| `--unlock-mapped-memory` | Use the assembly backend with mapped memory unlocked (mutually exclusive with `--emulator`) | `false` |
| `--gpu` | Use GPU acceleration (verify-constraints / prove only) | `false` |
| `-v, --verbose` | Increase log verbosity (`-v` = debug, `-vv` = trace) | — |

**`stateless-validator` options:**

| Option | Description | Default |
|---|---|---|
| `-i, --input-folder <PATH>` | Folder containing `.bin` inputs (required unless `--hints` is given) | — |
| `-c, --client <CLIENT>` | Execution client: `reth`, `ethrex`, `ziskethone` (host built with `--features ziskethone`) | `reth` |
| `--chain <CHAIN>` | Chain of the inputs: `mainnet`, `sepolia`. Selects the ziskethone ELF (its chain is compile-time); reth and ethrex read the chain from the input | `mainnet` |
| `--include <PATTERN>` | Only process inputs whose name contains the pattern (repeatable) | — |
| `--exclude <PATTERN>` | Skip inputs whose name contains the pattern (repeatable) | — |
| `--hints <PATH>` | Run against a pre-generated `.hints` file/folder (mutually exclusive with `--input-folder`) | — |
| `--gen-hints` | Generate `.hints` files inline before running (requires `RUSTFLAGS="--cfg zisk_hints"`) | `false` |
| `--hints-out <PATH>` | Output directory for `--gen-hints` (defaults next to inputs) | — |

```bash
# Execute (default action)
host stateless-validator -i reth-inputs/ -c reth

# Prove
host --action prove stateless-validator -i reth-inputs/ -c reth

# Filter inputs
host stateless-validator -i reth-inputs/ --include eip4844
```

### input-gen

Generates serialized `.bin` inputs from RPC or EEST fixtures (`reth` and `ethrex`). Full options, support matrix, and output-naming details: see [bin/input-gen/README.md](bin/input-gen/README.md).

### hints-gen

Runs the guest **natively** on existing `.bin` inputs to capture per-block hints for the ZisK prover. Requires `RUSTFLAGS="--cfg zisk_hints"`. Full options and examples: see [bin/hints-gen/README.md](bin/hints-gen/README.md).

## Tools

Offline transcoders between the clients' input formats, under `tools/`. They
exist because `debug_executionWitness` needs an archive node, so an input
already captured for one client is the only way to get the same block for
another.

| Tool | From → To | Needs |
|---|---|---|
| `reth-to-ethrex` | reth stateless input → ethrex input | nothing |
| `reth-to-ziskethone` | reth stateless input → ziskethone ZEG0 input | nothing (re-executes the block with reth to learn the accessed keys) |
| `ziskethone-to-reth` | ziskethone ZEG0 input → reth stateless input | `eth_getBlockByNumber` from any full node (the block header) |
| `migrate-reth-input` | pre-stateless reth input (bincode) → reth stateless input | nothing; one-shot, delete when no legacy inputs remain |

Each takes a file or a directory and `-o <output_dir>`; `--help` lists the rest.

## Using a Local ZisK Build

The standard `cargo-zisk` installation fetches the latest published version. If you need to test unreleased features or patches, build ZisK locally from source:

```bash
# Clone and build ZisK
git clone https://github.com/0xPolygonHermez/zisk
cd zisk && cargo build --release
```

Then use the local binaries instead of the installed ones:

```bash
# Build guest with local cargo-zisk
/path/to/zisk/target/release/cargo-zisk build --release

# Execute with local ziskemu
/path/to/zisk/target/release/ziskemu -e <elf> -i <input>
```

## Components

| Component | Description |
|-----------|-------------|
| [**stateless-validator-reth**](bin/guests/stateless-validator-reth/) | zkVM guest program that validates Ethereum blocks statelessly via reth |
| [**stateless-validator-ethrex**](bin/guests/stateless-validator-ethrex/) | zkVM guest program that validates Ethereum blocks statelessly via ethrex |
| [**host**](bin/host/) | Benchmark runner for executing/proving guest programs; also hosts shared input-gen / hints-gen libraries |
| [**input-gen**](bin/input-gen/) | Generate inputs from RPC endpoints or EEST test fixtures (reth + ethrex) |
| [**hints-gen**](bin/hints-gen/) | Run guests natively against `.bin` inputs to capture prover hints |
| [**guest-reth**](crates/clients/reth/guest/) | Core reth validation library: crypto, validation logic, input types |
| [**guest-ethrex**](crates/clients/ethrex/guest/) | Core ethrex validation library: crypto, validation logic, input types |
| [**input-core**](crates/common/input-core/) | Client-agnostic core: the `ExecutionClient` trait, `RpcConfig`, `BlockStats`, and native hints generation |
| [**input-reth**](crates/clients/reth/input/) / [**input-ethrex**](crates/clients/ethrex/input/) / [**input-ziskethone**](crates/clients/ziskethone/input/) | Per-client input generation (RPC data fetching), each depending only on its own guest crate and RPC deps |
| [**input**](crates/input/) | Thin aggregator over `input-core` + the per-client crates; re-exports the `Client` enum and `create_client()`, feature-gated per client (`reth`/`ethrex`/`ziskethone`, all on by default) |

## Supported Chains

- Ethereum Mainnet
- Sepolia
- Holesky
- Hoodi

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT License](LICENSE-MIT) at your option.
