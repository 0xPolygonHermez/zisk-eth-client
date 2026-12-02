//! ZisK guest for ethrex guest v2: LambdaClass's stateless validator written for
//! zkVMs (`crates/guest-program-v2` in ethrex), pulled in by git rev.
//!
//! It reads the same input as the reth guest (`schema_id || SSZ(StatelessInput)`)
//! and writes the same 43-byte `StatelessValidationResult`, except for the
//! request root (see `summary`).
//!
//! Upstream's crates never link ziskos, so the guest brings the ZisK glue
//! itself: `crypto` (their crypto to ZisK's precompiles, like the
//! other guests' `crypto/`) and `heap` (their allocator; the other guests use
//! ziskos's).

#[cfg(all(target_os = "zkvm", target_vendor = "zisk"))]
mod crypto;
#[cfg(all(target_os = "zkvm", target_vendor = "zisk"))]
mod heap;
mod run;
#[cfg(not(target_os = "zkvm"))]
mod summary;

pub use run::*;
#[cfg(not(target_os = "zkvm"))]
pub use summary::*;

/// Size of the public output.
pub const OUTPUT_SIZE: usize = ethrex_guest_ssz::OUTPUT_SIZE;
