//! Clients that are only a prebuilt guest ELF on the stateless input.

use zisk_sdk::GuestProgram;

use crate::{Revision, StatelessGuest};

/// A client that is only an ELF built outside this workspace (another
/// language or toolchain): committed under
/// `bin/guests/stateless-validator-<name>/elf/` and rebuilt by its
/// `build-elf.sh`. Its guest reads the stateless input at `revision`; it has
/// no native run and takes no hints.
#[derive(Debug)]
pub struct PrebuiltGuest {
    /// The `--client` value, and the guest's folder name.
    pub name: &'static str,
    pub display_name: &'static str,
    pub revision: Revision,
    pub elf: GuestProgram,
}

impl StatelessGuest for &'static PrebuiltGuest {
    fn name(&self) -> &'static str {
        self.name
    }

    fn display_name(&self) -> &'static str {
        self.display_name
    }

    fn revision(&self) -> Revision {
        self.revision
    }

    /// Prebuilt guests are not Rust: there is no native run.
    fn run(&self) {
        unimplemented!("the {} guest is prebuilt; it has no native run", self.name);
    }

    fn emits_hints(&self) -> bool {
        false
    }
}
