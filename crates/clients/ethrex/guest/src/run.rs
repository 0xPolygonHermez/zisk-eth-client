//! Read the stateless input, validate, commit the 43-byte output.

use ethrex_guest_crypto as crypto;
use ethrex_guest_stateless as stateless;

/// Run the stateless validation on the guest input and commit the output.
/// Natively (for the host) it runs the same validation with host crypto.
pub fn run() {
    #[cfg(all(target_os = "zkvm", target_vendor = "zisk", feature = "profiling"))]
    crypto::profile::calibrate();
    #[cfg(all(target_os = "zkvm", target_vendor = "zisk"))]
    install_halting_panic_hook();

    let input = ziskos::io::read_slice();

    #[cfg(all(target_os = "zkvm", target_vendor = "zisk"))]
    let output = stateless::run(&input, &crypto::ZiskCrypto::new());
    #[cfg(not(target_os = "zkvm"))]
    let output = stateless::run(&input, &crypto::HostCrypto);

    ziskos::io::commit_slice(&output);
    #[cfg(all(target_os = "zkvm", target_vendor = "zisk", feature = "profiling"))]
    crypto::profile::report_resumes();

    if output[32] == 1 {
        println!("Block validation succeeded!");
    } else {
        println!("Block validation FAILED!");
    }
}

/// A panic must end the run as a failed execution, with no output. Upstream's
/// guest relies on this: e.g. a failed hint check in `crypto` panics, and must
/// not let the run go on. Rust's default panic path on ZisK ends in `unimp`,
/// which is not a halt, so the hook halts explicitly. (Not `ziskos::abort`: its
/// `j _zisk_exit` only reaches ±1 MiB and fails to link in an ELF this size.)
#[cfg(all(target_os = "zkvm", target_vendor = "zisk"))]
fn install_halting_panic_hook() {
    use std::io::Write;
    std::panic::set_hook(Box::new(|info| {
        // A failed print must not panic again: a nested panic aborts without the halt.
        let _ = writeln!(std::io::stderr(), "{info}");
        // SAFETY: 0xFFFFFFFF is a reserved encoding, which the ZisK transpiler turns into
        // a halt with error; it never returns.
        unsafe { std::arch::asm!(".word 0xFFFFFFFF", options(noreturn)) }
    }));
}
