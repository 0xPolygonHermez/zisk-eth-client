# Nethermind guest

`elf/zec-nethermind.elf` is Nethermind's stateless ZisK guest
(`Nethermind.Stateless.ZiskGuest`, C#), compiled to RISC-V with bflat. The host
embeds it; using it needs no .NET toolchain.

It reads the stateless input at a newer spec revision than the committed
inputs (`inputs/stateless/`), so the host converts each one. To write a
converted input for `ziskemu`:

```bash
cargo run --release -p input-gen --bin guest-input -- -c nethermind <stateless-input.bin> <out.bin>
```

## Rebuilding the ELF

```bash
bin/guests/stateless-validator-nethermind/build-elf.sh
```

Needs Docker and git. The script pins the Nethermind commit and the
`bflat-libziskos` commit, and takes the ZisK commit from `Cargo.lock`.
`bflat-libziskos-zisk-1.5.patch` moves the runtime to the ZisK 1.5 memory map,
until Nethermind publishes a runtime for the repo's ZisK version.

## License

Unlike the rest of this repository (MIT / Apache-2.0), the ELF is licensed
under the **GNU LGPL-3.0** ([`elf/LICENSE-LGPL`](elf/LICENSE-LGPL), which
builds on [`elf/LICENSE-GPL`](elf/LICENSE-GPL)): it is a build of Nethermind's
LGPL-3.0 code. It also contains the .NET runtime and BouncyCastle (MIT) and
ZiskOS (MIT / Apache-2.0).

Its corresponding source is the Nethermind commit pinned in `build-elf.sh`
(https://github.com/NethermindEth/nethermind), the pinned `bflat-libziskos`
commit (https://github.com/nethermindeth/bflat-libziskos) with the patch in
this directory, and ZisK at the commit in `Cargo.lock`. `build-elf.sh`
rebuilds the ELF from them, including relinking against a modified Nethermind.
