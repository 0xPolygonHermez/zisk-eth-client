//! Bridges the v2 `crypto` crate to ZisK, the role `crypto/` plays in the reth
//! and ethrex guests. Upstream's library crates never link ziskos: on the ZisK
//! target `crypto` declares the `guest_zisk_*` / `guest_zkvmcall_*` C symbols
//! below, and each one forwards to a ziskos fcall, syscall or ZisK library
//! routine.
//!
//! Copied from upstream's `bin/zisk/src/main.rs` (`guest_symbols`) at the rev
//! the workspace pins, without the keccak-f cache fcalls: ZisK 1.5 removed
//! them, and `crypto` only references them under its `keccakf-cache` feature,
//! which this guest leaves off.

/// Writes the JUMPDEST bitmap of `bytecode` through ZisK's jump_dest syscall and returns
/// true, or returns false without calling it when a buffer is not 8-aligned: the emulator
/// only debug-asserts the alignment, so a misaligned call runs under ziskemu and then
/// cannot be proved. A `size` of 0 writes nothing.
///
/// # Safety
///
/// `bitmap` is writable for `size.div_ceil(64)` words (the last one is written in full)
/// and `bytecode` is readable for `size` bytes rounded up to a multiple of 8 (the syscall
/// reads whole words).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn guest_zisk_jump_dest(
    bitmap: *mut u64,
    bytecode: *const u8,
    size: usize,
) -> bool {
    if !bitmap.is_aligned() || !bytecode.cast::<u64>().is_aligned() {
        return false;
    }
    ziskos::ziskos_jump_dest!(ptr: bitmap, bytecode, size);
    true
}

/// ziskos's division hint (`fcall_bigint_div`, the one `zkvm_modexp` uses): `a = q·b + r`
/// as the executor computes it, unchecked, q and r written as little-endian limbs and their
/// lengths to `lengths[0]` and `lengths[1]`. ziskos halts when a length is past its buffer;
/// `crypto`'s long MODEXP path checks everything else before using either.
///
/// # Safety
///
/// `a` is readable for `a_len` limbs and `b` for `b_len`, `quotient` is writable for
/// `quotient_len` and `remainder` for `remainder_len`, and `lengths` for two.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn guest_zisk_bigint_div(
    a: *const u64,
    a_len: usize,
    b: *const u64,
    b_len: usize,
    quotient: *mut u64,
    quotient_len: usize,
    remainder: *mut u64,
    remainder_len: usize,
    lengths: *mut usize,
) {
    // SAFETY: guaranteed by the caller.
    let (found_quotient, found_remainder) = unsafe {
        ziskos::zisklib::fcall_bigint_div(
            core::slice::from_raw_parts(a, a_len),
            core::slice::from_raw_parts(b, b_len),
            core::slice::from_raw_parts_mut(quotient, quotient_len),
            core::slice::from_raw_parts_mut(remainder, remainder_len),
        )
    };
    // SAFETY: as above.
    unsafe {
        *lengths = found_quotient;
        *lengths.add(1) = found_remainder;
    }
}

/// ziskos's BN254 Fp2 inverse hint (`fcall_bn254_fp2_inv`, the one its own pairing uses):
/// the executor's inverse of the 8 limbs at `a`, written to `inverse` unchecked; `crypto`'s
/// pairing checks a·a⁻¹ = 1 before using it.
///
/// # Safety
///
/// `a` is readable and `inverse` writable for 8 limbs, and `a` is not zero, ziskos's
/// precondition.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn guest_zisk_bn254_fp2_inverse(a: *const u64, inverse: *mut u64) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        *inverse.cast::<[u64; 8]>() = ziskos::zisklib::fcall_bn254_fp2_inv(&*a.cast::<[u64; 8]>());
    }
}

/// ziskos's BLS12-381 Fp2 inverse hint (`fcall_bls12_381_fp2_inv`, the one its own pairing
/// uses): the executor's inverse of the 12 limbs at `a`, written to `inverse` unchecked;
/// `crypto`'s tower checks a·a⁻¹ = 1 before using it.
///
/// # Safety
///
/// `a` is readable and `inverse` writable for 12 limbs, and `a` is not zero, ziskos's
/// precondition.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn guest_zisk_bls12_381_fp2_inverse(a: *const u64, inverse: *mut u64) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        *inverse.cast::<[u64; 12]>() =
            ziskos::zisklib::fcall_bls12_381_fp2_inv(&*a.cast::<[u64; 12]>());
    }
}

/// ziskos's BLS12-381 Fp square root hint (`fcall_bls12_381_fp_sqrt`, the one its own map
/// to G1 uses): 7 limbs to `out`, 1 and √a or 0 and √(2a), unchecked; `crypto`'s map checks
/// the root before using it.
///
/// # Safety
///
/// `a` is readable for 6 limbs and `out` writable for 7.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn guest_zisk_bls12_381_fp_sqrt(a: *const u64, out: *mut u64) {
    // ziskos hands the element to the fcall as 8 words, two past its 6 limbs: from a padded
    // copy, those reads stay inside this frame rather than past the caller's array.
    let mut padded = [0u64; 8];
    // SAFETY: guaranteed by the caller; `padded` outlives the call.
    unsafe {
        padded[..6].copy_from_slice(&*a.cast::<[u64; 6]>());
        *out.cast::<[u64; 7]>() =
            ziskos::zisklib::fcall_bls12_381_fp_sqrt(&*padded.as_ptr().cast::<[u64; 6]>());
    }
}

/// ziskos's chained BLAKE2b rounds (`syscalls::syscall_blake2b_rounds_chain`, the one its own
/// `blake2b_compress` uses): `rounds` rounds over `state` with the message `input`, round `r`
/// taking permutation `r mod 10`.
///
/// # Safety
///
/// `state` is writable and `input` readable for 16 limbs, both 8-aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn guest_zisk_blake2b_rounds_chain(
    rounds: u32,
    state: *mut [u64; 16],
    input: *const [u64; 16],
) {
    // SAFETY: guaranteed by the caller.
    unsafe { ziskos::syscalls::syscall_blake2b_rounds_chain(rounds, &mut *state, &*input) };
}

/// ziskos's BLS12-381 Fp2 square root hint (`fcall_bls12_381_fp2_sqrt`, the one its own map
/// to G2 uses): 13 limbs to `out`, 1 and √a or 0 and √(a·ξ), unchecked; `crypto`'s map checks
/// the root before using it.
///
/// # Safety
///
/// `a` is readable for 12 limbs and `out` writable for 13.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn guest_zisk_bls12_381_fp2_sqrt(a: *const u64, out: *mut u64) {
    // ziskos hands the element to the fcall as 16 words, four past its 12 limbs: from a
    // padded copy, those reads stay inside this frame rather than past the caller's array.
    let mut padded = [0u64; 16];
    // SAFETY: guaranteed by the caller; `padded` outlives the call.
    unsafe {
        padded[..12].copy_from_slice(&*a.cast::<[u64; 12]>());
        *out.cast::<[u64; 13]>() =
            ziskos::zisklib::fcall_bls12_381_fp2_sqrt(&*padded.as_ptr().cast::<[u64; 12]>());
    }
}

/// ziskos's secp256k1 GLV hint (`fcall_secp256k1_glv_decompose`, the one its own recovery
/// uses): 10 limbs to `out`, `k1 ‖ k2 ‖ sign1 ‖ sign2` with `±k1 ± k2·λ ≡ k (mod n)`,
/// unchecked; `crypto`'s recovery checks the bounds, the signs and the relation before
/// using it.
///
/// # Safety
///
/// `k` is readable for 4 limbs and `out` writable for 10.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn guest_zisk_secp256k1_glv_hint(k: *const u64, out: *mut u64) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        *out.cast::<[u64; 10]>() =
            ziskos::zisklib::fcall_secp256k1_glv_decompose(&*k.cast::<[u64; 4]>());
    }
}

/// ZisK's own `zkvm_bls12_g1_msm`, the assembly routine in its library
/// (`ziskasm/zisklib/zkvm/bls12_381.zisk`) rather than ziskos's Rust export of that name: the
/// transpiler replaces the `csrs` with a tail jump into the routine, which returns to the
/// caller. The routine checks each point's field, curve and subgroup membership and makes no
/// fcall.
///
/// # Safety
///
/// `pairs` is readable for `num_pairs` pairs and `result` writable.
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn guest_zkvmcall_bls12_g1_msm(
    pairs: *const zkvm_interface::zkvm_bls12_381_g1_msm_pair,
    num_pairs: usize,
    result: *mut zkvm_interface::zkvm_bls12_381_g1_point,
) -> zkvm_interface::zkvm_status {
    core::arch::naked_asm!(
        "csrs {id}, x0",
        "ret",
        id = const zisk_definitions::zkvmcall_id("zkvm_bls12_g1_msm"),
    )
}

/// ZisK's own `zkvm_bls12_g1_add`, the assembly routine in its library
/// (`ziskasm/zisklib/zkvm/bls12_381.zisk`) rather than ziskos's Rust export of that name: the
/// transpiler replaces the `csrs` with a tail jump into the routine, which returns to the
/// caller. The routine checks each point's field and curve membership and makes no fcall.
///
/// # Safety
///
/// `p1` and `p2` are readable and `result` writable.
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn guest_zkvmcall_bls12_g1_add(
    p1: *const zkvm_interface::zkvm_bls12_381_g1_point,
    p2: *const zkvm_interface::zkvm_bls12_381_g1_point,
    result: *mut zkvm_interface::zkvm_bls12_381_g1_point,
) -> zkvm_interface::zkvm_status {
    core::arch::naked_asm!(
        "csrs {id}, x0",
        "ret",
        id = const zisk_definitions::zkvmcall_id("zkvm_bls12_g1_add"),
    )
}

/// ZisK's own `zkvm_bn254_g1_mul`, the assembly routine in its library
/// (`ziskasm/zisklib/zkvm/bn254.zisk`): the transpiler replaces the `csrs` with a tail jump
/// into the routine, which returns to the caller. The routine checks the point's field and
/// curve membership, reduces the scalar modulo the group order, and makes no fcall.
///
/// # Safety
///
/// `point` and `scalar` are readable and `result` writable.
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn guest_zkvmcall_bn254_g1_mul(
    point: *const zkvm_interface::zkvm_bn254_g1_point,
    scalar: *const zkvm_interface::zkvm_bn254_scalar,
    result: *mut zkvm_interface::zkvm_bn254_g1_point,
) -> zkvm_interface::zkvm_status {
    core::arch::naked_asm!(
        "csrs {id}, x0",
        "ret",
        id = const zisk_definitions::zkvmcall_id("zkvm_bn254_g1_mul"),
    )
}

/// ZisK's own `zkvm_bn254_g1_add`, the assembly routine in its library
/// (`ziskasm/zisklib/zkvm/bn254.zisk`): the transpiler replaces the `csrs` with a tail jump
/// into the routine, which returns to the caller. The routine checks each point's field and
/// curve membership and makes no fcall.
///
/// # Safety
///
/// `p1` and `p2` are readable and `result` writable.
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn guest_zkvmcall_bn254_g1_add(
    p1: *const zkvm_interface::zkvm_bn254_g1_point,
    p2: *const zkvm_interface::zkvm_bn254_g1_point,
    result: *mut zkvm_interface::zkvm_bn254_g1_point,
) -> zkvm_interface::zkvm_status {
    core::arch::naked_asm!(
        "csrs {id}, x0",
        "ret",
        id = const zisk_definitions::zkvmcall_id("zkvm_bn254_g1_add"),
    )
}

/// ZisK's own `zkvm_keccak256`, the assembly routine in its library
/// (`ziskasm/zisklib/zkvm/keccak.zisk`) rather than ziskos's Rust export of that name: the
/// transpiler replaces the `csrs` with a tail jump into the routine, which returns to the
/// caller. The routine moves bytes with the DMA precompiles, permutes with the keccak-f
/// precompile, and makes no fcall.
///
/// # Safety
///
/// `data` is readable for `len` bytes and `output` writable.
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn guest_zkvmcall_keccak256(
    data: *const u8,
    len: usize,
    output: *mut zkvm_interface::zkvm_keccak256_hash,
) -> zkvm_interface::zkvm_status {
    core::arch::naked_asm!(
        "csrs {id}, x0",
        "ret",
        id = const zisk_definitions::zkvmcall_id("zkvm_keccak256"),
    )
}

/// ZisK's own `zkvm_sha256`, the assembly routine in its library
/// (`ziskasm/zisklib/zkvm/sha256.zisk`) rather than ziskos's Rust export of that name: the
/// transpiler replaces the `csrs` with a tail jump into the routine, which returns to the
/// caller. The routine moves bytes with the DMA precompiles, compresses with the SHA-256
/// precompile, and makes no fcall.
///
/// # Safety
///
/// `data` is readable for `len` bytes and `output` writable.
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn guest_zkvmcall_sha256(
    data: *const u8,
    len: usize,
    output: *mut zkvm_interface::zkvm_sha256_hash,
) -> zkvm_interface::zkvm_status {
    core::arch::naked_asm!(
        "csrs {id}, x0",
        "ret",
        id = const zisk_definitions::zkvmcall_id("zkvm_sha256"),
    )
}

/// Opens the report tag whose name is at `name` (ziskos's `profile_report_start!`, which
/// takes an identifier where the library crates hold names): the emulator aggregates
/// every cost between it and the matching end under that name in its `-X` report.
///
/// # Safety
///
/// `name` points to a `&str`'s pointer and length, readable while the marker runs.
#[cfg(feature = "profiling")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn guest_zisk_profile_start(name: *const [usize; 2]) {
    ziskos::ziskos_syscall!(
        ziskos::SYSCALL_PROFILE_ID,
        ziskos::PROFILE_REPORT_START_COST_ID,
        name as usize
    );
}

/// Closes the report tag whose name is at `name` (`profile_report_end!`).
///
/// # Safety
///
/// As for [`guest_zisk_profile_start`].
#[cfg(feature = "profiling")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn guest_zisk_profile_end(name: *const [usize; 2]) {
    ziskos::ziskos_syscall!(
        ziskos::SYSCALL_PROFILE_ID,
        ziskos::PROFILE_REPORT_END_COST_ID,
        name as usize
    );
}

/// Closes the report tag at `end` and opens the one at `start` in consecutive steps: one
/// step between two separate markers would count in neither tag, and tags change at
/// every scope.
///
/// # Safety
///
/// As for [`guest_zisk_profile_start`], for both names.
#[cfg(feature = "profiling")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn guest_zisk_profile_switch(
    end: *const [usize; 2],
    start: *const [usize; 2],
) {
    // SAFETY: two profile markers, each the `csrs`/`addi` pair the transpiler turns into
    // one profile operation; they read the names and change nothing else.
    unsafe {
        core::arch::asm!(
            "csrs {port}, {end}",
            "addi x0, x0, {end_id}",
            "csrs {port}, {start}",
            "addi x0, x0, {start_id}",
            port = const ziskos::SYSCALL_PROFILE_ID,
            end = in(reg) end,
            start = in(reg) start,
            end_id = const ziskos::PROFILE_REPORT_END_COST_ID,
            start_id = const ziskos::PROFILE_REPORT_START_COST_ID,
            options(nostack)
        );
    }
}
