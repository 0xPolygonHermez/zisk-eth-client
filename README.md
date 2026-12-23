# ZisK Ethereum Client

An experimental Ethereum execution client built for the [ZisK zkVM](https://github.com/0xPolygonHermez/zisk).

This project enables **stateless block validation** to run, verifying Ethereum blocks without maintaining full blockchain state by using execution witnesses. The validation runs inside the ZisK zkVM, allowing blocks to be proven in real-time.

## Project Structure

```
zisk-eth-client/
├── bin/
│   ├── guests/                          # zkVM guest programs (committed ELFs under elf/)
│   │   ├── stateless-validator-reth/
│   │   ├── stateless-validator-ethrex/  # ethrex guest v2
│   │   ├── stateless-validator-nethermind/  # Nethermind's C# guest (prebuilt ELF)
│   │   ├── stateless-validator-zesu/    # Consensys' zesu, Zig (prebuilt ELF)
│   │   └── stateless-validator-ziskethone/
│   ├── host/                            # Benchmark runner for guest programs
│   ├── input-gen/                       # Thin wrapper around `host::input_gen`
│   └── hints-gen/                       # Thin wrapper around `host::hints_gen`
├── crates/
│   ├── clients/<client>/{guest,input}/  # Per-client validation library and input generation
│   ├── common/                          # Client-agnostic code (`input-core`, `input-stateless`, `stateless-builder`, `guest-common`)
│   └── input/                           # Aggregator over the per-client input crates
├── inputs/<format>/                     # Committed test inputs: `stateless/` (reth, ethrex, nethermind, zesu), `zeg0/` (ziskethone)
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

Some input files are available in `inputs/stateless/` for testing (the
stateless input, read by reth, ethrex, nethermind and zesu).

Run the block validation:

```bash
ziskemu -e bin/guests/stateless-validator-reth/elf/zec-reth.elf -i inputs/stateless/<input_file>.bin
```
You can also generate your own inputs using the `input-gen` tool.

### Input Format

The reth guest consumes the [execution-specs](https://github.com/ethereum/execution-specs)
stateless input (tests-zkevm v21.0.7): `schema_id || SSZ(StatelessInput)` as a
single ZisK stdin frame, and writes the 43-byte SSZ `StatelessValidationResult`.
EEST stateless fixtures are therefore run verbatim. The host checks every
run's output: against a `<name>.output` sidecar when there is one (EEST
fixtures, whose expected result can be a rejection), otherwise against the
output it computes from the input (a valid block).
The schema fork is derived from the chain id and the block timestamp, so the
guest needs no chain config.

### Generate an Input File

```bash
cargo run --release --bin input-gen -- rpc -u <RPC_URL>
```

Fetches the latest block from the RPC endpoint and writes a serialized input file (`<chain>_<block>_<txs>_<mgas>_zec_stateless.bin`) under `stateless-inputs/`. See [input-gen](#input-gen) for all options.

### Generate Prover Hints

```bash
RUSTFLAGS="--cfg zisk_hints" cargo build --release -p hints-gen
./target/release/hints-gen -f stateless-inputs/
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
| `-i, --input-folder <PATH>` | Folder containing `.bin` inputs (not with `--hints`) | `inputs/<format>/` |
| `-c, --client <CLIENT>` | Execution client: `reth`, `ethrex`, `nethermind`, `zesu`, `ziskethone` (host built with `--features ziskethone`); `host list-clients` lists them | `reth` |
| `--chain <CHAIN>` | Chain of the inputs: `mainnet`, `sepolia`. Selects the ziskethone ELF (its chain is compile-time); the others read the chain from the input | `mainnet` |
| `--include <PATTERN>` | Only process inputs whose name contains the pattern (repeatable) | — |
| `--exclude <PATTERN>` | Skip inputs whose name contains the pattern (repeatable) | — |
| `--hints <PATH>` | Run against a pre-generated `.hints` file/folder (mutually exclusive with `--input-folder`) | — |
| `--gen-hints` | Generate `.hints` files inline before running (requires `RUSTFLAGS="--cfg zisk_hints"`) | `false` |
| `--hints-out <PATH>` | Output directory for `--gen-hints` (defaults next to inputs) | — |

```bash
# Execute (default action)
host stateless-validator -i stateless-inputs/ -c reth

# Prove
host --action prove stateless-validator -i stateless-inputs/ -c reth

# Filter inputs
host stateless-validator -i stateless-inputs/ --include eip4844
```

### input-gen

Generates serialized `.bin` inputs from RPC or EEST fixtures (the stateless input for `reth`, `ethrex`, `nethermind` and `zesu`; `zeg0` for `ziskethone`). Full options, support matrix, and output-naming details: see [bin/input-gen/README.md](bin/input-gen/README.md).

### hints-gen

Runs the guest **natively** on existing `.bin` inputs to capture per-block hints for the ZisK prover. Requires `RUSTFLAGS="--cfg zisk_hints"`. Full options and examples: see [bin/hints-gen/README.md](bin/hints-gen/README.md).

## Tools

Offline transcoders between the clients' input formats, under `tools/`. They
exist because `debug_executionWitness` needs an archive node, so an input
already captured for one client is the only way to get the same block for
another.

| Tool | From → To | Needs |
|---|---|---|
| `stateless-to-zeg0` | stateless input → ziskethone ZEG0 input | nothing (re-executes the block with reth to learn the accessed keys) |
| `zeg0-to-stateless` | ziskethone ZEG0 input → stateless input | `eth_getBlockByNumber` from any full node (the block header) |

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
| [**stateless-validator-ethrex**](bin/guests/stateless-validator-ethrex/) | zkVM guest program running ethrex guest v2 (ethrex `crates/guest-program-v2`, by git rev) |
| [**stateless-validator-nethermind**](bin/guests/stateless-validator-nethermind/) | Nethermind's stateless guest (C#, compiled with bflat), a prebuilt ELF rebuilt with `build-elf.sh`; LGPL-3.0. Reads the stateless input at a newer spec revision, converted by the host |
| [**stateless-validator-zesu**](bin/guests/stateless-validator-zesu/) | Consensys' zesu (Zig), a prebuilt ELF rebuilt with `build-elf.sh`. Reads the stateless input with the Amsterdam containers for every fork, converted by the host |
| [**host**](bin/host/) | Benchmark runner for executing/proving guest programs; also hosts shared input-gen / hints-gen libraries |
| [**input-gen**](bin/input-gen/) | Generate inputs from RPC endpoints or EEST test fixtures (stateless input and zeg0) |
| [**hints-gen**](bin/hints-gen/) | Run guests natively against `.bin` inputs to capture prover hints |
| [**guest-reth**](crates/clients/reth/guest/) | Core reth validation library: crypto, validation logic, input types |
| [**guest-ethrex**](crates/clients/ethrex/guest/) | ethrex guest v2's ZisK glue (crypto bridge, allocator) and its expected output |
| [**input-core**](crates/common/input-core/) | Client-agnostic core: the `ExecutionClient` trait, `RpcConfig`, `BlockStats`, and native hints generation |
| [**input-stateless**](crates/common/input-stateless/) | The execution-specs stateless input: its spec revisions, expected output and block facts, and `StatelessClient`, the `ExecutionClient` for every guest that reads it. No reth dependency |
| [**stateless-builder**](crates/common/stateless-builder/) | Builds stateless inputs from RPC (re-executing with reth for what the RPC lacks) and decodes them back; used by input-gen and the tools |
| [**input-reth**](crates/clients/reth/input/) / [**input-ethrex**](crates/clients/ethrex/input/) / [**input-ziskethone**](crates/clients/ziskethone/input/) | Per-client glue: a `StatelessGuest` impl for the stateless clients, ziskethone's native run |
| [**input**](crates/input/) | The client registry: `Client` (the clients with code of their own, feature-gated: `reth`/`ethrex`/`ziskethone`, plus every prebuilt-ELF client in `PREBUILT`), `create_client()`, and `list_clients()` (`host list-clients`), which CI reads |

## Supported Chains

- Ethereum Mainnet
- Sepolia
- Holesky
- Hoodi

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT License](LICENSE-MIT) at your option.
