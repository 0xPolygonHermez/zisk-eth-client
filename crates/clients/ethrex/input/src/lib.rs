//! The ethrex guest v2 on the stateless input (see `input_stateless`).
//!
//! It reads the same revision as reth but commits its own request root (see
//! [`guest_ethrex::request_root`]).

use input_stateless::{StatelessClient, StatelessGuest};

pub use guest_ethrex as guest;

#[derive(Default)]
pub struct Ethrex;

pub type EthrexClient = StatelessClient<Ethrex>;

impl StatelessGuest for Ethrex {
    fn name(&self) -> &'static str {
        "ethrex"
    }

    fn display_name(&self) -> &'static str {
        "Ethrex"
    }

    fn run(&self) {
        guest_ethrex::run();
    }

    /// The guest takes no hints.
    fn emits_hints(&self) -> bool {
        false
    }

    fn request_root(&self, input: &[u8]) -> Option<[u8; 32]> {
        guest_ethrex::request_root(input)
    }
}
