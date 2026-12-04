//! The prebuilt-ELF clients: one entry each, nothing else to wire. See
//! `docs/adding-a-client.md`.
//!
//! An entry's ELF path is relative to this crate's `CARGO_MANIFEST_DIR`.

use input_stateless::{PrebuiltGuest, Revision};
use zisk_sdk::load_program;

pub static PREBUILT: &[PrebuiltGuest] = &[
    PrebuiltGuest {
        name: "nethermind",
        display_name: "Nethermind",
        revision: Revision::CurrentForkSchema,
        elf: load_program!(
            "zec-nethermind",
            "../../bin/guests/stateless-validator-nethermind/elf/zec-nethermind.elf"
        ),
    },
    PrebuiltGuest {
        name: "zesu",
        display_name: "Zesu",
        revision: Revision::AmsterdamContainers,
        elf: load_program!(
            "zec-zesu",
            "../../bin/guests/stateless-validator-zesu/elf/zec-zesu.elf"
        ),
    },
];
