//! The reth guest on the stateless input (see `input_stateless`).

use input_stateless::{StatelessClient, StatelessGuest};

pub use guest_reth as guest;

#[derive(Default)]
pub struct Reth;

pub type RethClient = StatelessClient<Reth>;

impl StatelessGuest for Reth {
    fn name(&self) -> &'static str {
        "reth"
    }

    fn display_name(&self) -> &'static str {
        "Reth"
    }

    fn run(&self) {
        guest_reth::run();
    }

    fn emits_hints(&self) -> bool {
        true
    }
}
