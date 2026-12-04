# zesu guest

`elf/zec-zesu.elf` is [zesu](https://github.com/Consensys/zesu) (Consensys'
stateless EVM block executor, written in Zig), built as a ZisK guest by
[zesu-zkvm](https://github.com/Consensys-Incorporated/zesu-zkvm)'s ZisK
target. The host embeds it; using it needs no Zig toolchain.

It reads the stateless input with the Amsterdam containers for every fork
(the fork comes from the schema id), so the host converts each committed
input (`inputs/stateless/`). To write a converted input for `ziskemu`:

```bash
cargo run --release -p input-gen --bin guest-input -- -c zesu <stateless-input.bin> <out.bin>
```

## Rebuilding the ELF

```bash
bin/guests/stateless-validator-zesu/build-elf.sh
```

Needs git, curl and the ZisK Rust toolchain; it downloads its own Zig. The
script pins the zesu and zesu-zkvm commits, and takes the ZisK commit from
`Cargo.lock`. `zesu-zkvm-zisk-1.5.patch` moves zesu-zkvm's linker script and
host to the ZisK 1.5 memory map, until zesu-zkvm targets the repo's ZisK
version.

zesu, zesu-zkvm and ZiskOS are MIT / Apache-2.0, like this repository.
