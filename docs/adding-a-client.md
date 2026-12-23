# Adding an execution client

Adding a client means creating its **guest program** (which produces the ELF the
prover runs) and its **host code** (fetches blocks over RPC and wires up the
CLI). The example below adds a client named `geth`; `reth` and `ethrex` are
working references (both read the stateless input).

The CI and the bench need no edits for any client: they run every client
`host list-clients` prints.

## Prebuilt client — an ELF on the stateless input

Use this when the guest is built outside this workspace (another language or
toolchain) and reads the stateless input. It is data, not code:

1. **`bin/guests/stateless-validator-geth/`** — the ELF at `elf/zec-geth.elf`,
   a `build-elf.sh` that rebuilds it from pinned sources, and a README (with
   its licence if it differs from this repository's).
2. **`crates/input/src/prebuilt.rs`** — one entry in `PREBUILT`:
   ```rust
   PrebuiltGuest {
       name: "geth",
       display_name: "Geth",
       revision: Revision::ForkSchemas,
       elf: load_program!("zec-geth", "../../bin/guests/stateless-validator-geth/elf/zec-geth.elf"),
   },
   ```
   If the guest reads another revision of the input, add it to
   `input_stateless::Revision`: a variant, and an arm in `convert` that builds
   its `NewPayloadRequest`; the encoding and the root the guest commits follow.

Nothing else: the host, input-gen and CI pick it up from the list. A client
with code of its own (a native run, hints, another input format) follows the
two patterns below. Their host code (the second half) is identical either way.

## Guest program — Pattern A: Rust guest compiled by `cargo-zisk`

Use this when the guest is written in Rust (like `reth` and `ethrex`).

1. **`crates/clients/geth/guest/`** — the validation library. Start from
   `crates/clients/reth/guest/`: rename the crate in `Cargo.toml` and adapt the
   validation logic. Expose a serializable input type (e.g. `GethInput`). Then
   add it to `[workspace.dependencies]` in the root `Cargo.toml` (the
   `crates/clients/*/*` glob already makes it a workspace member):
   ```toml
   guest-geth = { path = "crates/clients/geth/guest" }
   ```
2. **`bin/guests/stateless-validator-geth/`** — the zkVM binary (its own nested
   workspace). Start from `bin/guests/stateless-validator-reth/`, depend on
   `guest-geth`, and set the package name to `zec-geth`.
3. **`bin/host/build.rs`** — register the guest so `cargo-zisk` builds its ELF
   (this is what lets `load_program!("zec-geth")` resolve):
   ```rust
   build_program("../guests/stateless-validator-geth");
   ```
4. **`bin/host/src/elfs.rs`** — expose the ELF:
   ```rust
   pub const ELF_GETH: GuestProgram = load_program!("zec-geth");
   ```

## Guest program — Pattern B: externally-built ELF embedded via a crate

Use this when the ELF is produced by a non-`cargo-zisk` build — e.g. a C++ guest
compiled with cmake. `ziskethone` is the in-repo example: its ELF is committed
under `bin/guests/stateless-validator-ziskethone/elf/` and embedded with
`load_program!`, and its `build.rs` rebuilds it only under the
`ziskethone-rebuild-guest` feature, so using the client needs no external
toolchain.

1. **`crates/clients/geth/guest/`** — a crate that builds and embeds the ELF. Its
   `build.rs` runs the external build; `src/lib.rs` exposes:
   ```rust
   pub const ELF: GuestProgram = load_program!("geth_guest");
   pub fn run() { /* FFI into the native build; used for hint generation */ }
   ```
   It usually also re-exports a block-fetch helper for the input client. Add it
   to `[workspace.dependencies]` in the root `Cargo.toml`:
   ```toml
   guest-geth = { path = "crates/clients/geth/guest" }
   ```
   (No `bin/host/build.rs` change — this crate's own `build.rs` produces the ELF.)
2. **`bin/host/Cargo.toml`** — depend on the crate, for the re-export below:
   ```toml
   guest-geth.workspace = true
   ```
3. **`bin/host/src/elfs.rs`** — re-export the ELF:
   ```rust
   pub use guest_geth::ELF as ELF_GETH;
   ```

## ZisK version

All clients use the ZisK version pinned in the root `Cargo.toml`. An ELF only
runs on the ZisK version it was built for (memory map, prover and proving keys
all change between versions), so every ZisK bump rebuilds every client's ELF
in the same commit.

Rule: **we must be able to rebuild every client's ELF ourselves, from pinned
sources.** A ZisK bump must never wait on a third party. If a client's
ZisK-specific parts (linker script, entry point, `ziskos` build) come from an
external package, keep a fork we can build for the new version, and switch
back to the upstream package once it supports that version.

## Host (fetches block data over RPC and wires up the CLI)

Identical for both patterns. Each client's guest and input crates live together
under `crates/clients/<client>/{guest,input}`. The `input` crate is a thin,
feature-gated aggregator that re-exports whichever clients are enabled.

1. **`crates/clients/geth/input/`** (new crate). What goes in it depends on the
   input format the guest reads:
   - **The stateless input** (execution-specs `stateless_ssz.py`, like reth and
     ethrex): implement `StatelessGuest` and use
     `StatelessClient`, which does fetching, input files, expected outputs and
     input-gen. The guest reads them at its spec `revision()` (converted from
     the committed inputs when it differs):
     ```rust
     use input_stateless::{StatelessClient, StatelessGuest};

     #[derive(Default)]
     pub struct Geth;
     pub type GethClient = StatelessClient<Geth>;

     impl StatelessGuest for Geth {
         fn name(&self) -> &'static str { "geth" }
         fn display_name(&self) -> &'static str { "Geth" }
         fn run(&self) { guest_geth::run() }
         fn emits_hints(&self) -> bool { true }
     }
     ```
     Its `Cargo.toml` depends on `input-stateless.workspace = true` and the
     guest crate.
   - **Another format** (like ziskethone's `zeg0`): `impl ExecutionClient`
     from `input_core` directly, with `name()`, `display_name()`,
     `input_format()` (names the files and `inputs/<format>/`) and `run()`.
     Building its inputs from RPC goes in input-gen (step 6).
2. Root `Cargo.toml` `[workspace.dependencies]` — add the new crate (the
   `crates/clients/*/*` glob already makes it a workspace member):
   ```toml
   input-geth = { path = "crates/clients/geth/input" }
   ```
3. **`crates/input/Cargo.toml`** — add it as an optional dependency and a new
   feature, then add that feature to `default`:
   ```toml
   input-geth = { workspace = true, optional = true }

   [features]
   default = [..., "geth"]
   geth = ["dep:input-geth"]
   ```
4. **`crates/input/src/client.rs`** — add a `#[cfg(feature = "geth")] Geth`
   variant to the `Client` enum, then add the matching `create_client` arm:
   ```rust
   #[cfg(feature = "geth")]
   Client::Geth => Box::new(input_geth::GethClient::default()),
   ```
5. **`crates/input/src/lib.rs`** — re-export the client:
   ```rust
   #[cfg(feature = "geth")]
   pub use input_geth::GethClient;
   ```
6. **`crates/input-gen/src/client/mod.rs`** — add the `create_client` arm:
   ```rust
   Client::Geth => Box::new(input::GethClient::default()),
   ```
   A stateless client needs nothing else for input-gen. Another format also
   needs an `impl InputGenClient` with its `from_rpc` (see `ziskethone.rs`
   there).
7. **`bin/host/src/main.rs`** — map the client to its ELF:
   ```rust
   Client::Geth => ELF_GETH,
   ```

Adding the `Client::Geth` variant makes the build fail until both `create_client`
arms and the `main.rs` ELF match are updated; the compiler errors point you to
each spot.

## Generate inputs and hints, then run

```bash
# 1. Build the guest ELF.
#    Pattern A: cd bin/guests/stateless-validator-geth && cargo-zisk build --release
#    Pattern B: run your client's own build (e.g. crates/clients/geth/guest/build-elf.sh)

# 2. Generate input files from an RPC endpoint → stateless-inputs/ (default
#    <format>-inputs). A stateless client can skip this: inputs/stateless/ has
#    committed ones.
cargo run --release --bin input-gen -- -c geth rpc -u <RPC_URL> -b <block>

# 3. Generate prover hints for those inputs (writes a .hints next to each .bin).
RUSTFLAGS="--cfg zisk_hints" cargo build --release -p hints-gen
./target/release/hints-gen -f stateless-inputs/

# 4. Run the stateless validator (default inputs: inputs/<format>/).
cargo build -p host
host stateless-validator -c geth -i stateless-inputs/
```
