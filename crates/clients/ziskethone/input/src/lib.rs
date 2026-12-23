pub use guest_ziskethone as guest;

use input_core::ExecutionClient;

#[derive(Default)]
pub struct ZiskEthOneClient;

impl ExecutionClient for ZiskEthOneClient {
    fn name(&self) -> &'static str {
        "ziskethone"
    }

    fn display_name(&self) -> &'static str {
        "ZiskEthOne"
    }

    /// ziskethone's own container (`ZEG0` magic).
    fn input_format(&self) -> &'static str {
        "zeg0"
    }

    /// Run ziskethone's C++ EVM natively in-process over the block container.
    ///
    /// Mirrors zilkworm's `run()`: the input is read from ziskos's native-input
    /// buffer (the hints harness fills it via `ziskos::set_native_input` before
    /// calling `run`), so the client stays stateless. `ziskos::io::read_slice`
    /// returns the `ZEG0` container bytes, which we hand to the C++ EVM via FFI.
    fn run(&self) {
        let input = ziskos::io::read_slice();
        let block_hash = guest_ziskethone::run(&input);
        let hex: String = block_hash.iter().map(|b| format!("{b:02x}")).collect();
        tracing::info!("ziskethone run complete; execution block hash: 0x{hex}");
    }

    /// `run()` runs the C++ EVM over FFI as a native input checker; it does not
    /// emit ZisK hints. The hints harness rejects this client rather than
    /// writing an empty hints file.
    fn emits_hints(&self) -> bool {
        false
    }
}
