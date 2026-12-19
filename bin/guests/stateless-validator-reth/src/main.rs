#![no_main]
ziskos::entrypoint!(main);

// TEMPORARY (branch input-2gb, ZisK release test 5.4): the input starts with an extra frame of
// deterministic data, value(i) = i * GOLDEN mod 2^64, that ethproofs-client (branch input-2gb)
// prepends to every block input. Every STRIDE-th u64 (plus the last one) is checked against
// value(i), written to the same index of a heap buffer as large as the frame (past the default
// 512 MB of RAM) and read back. The stride keeps the distinct addresses under the ASM memory
// planner slots (MAX_SLOT_GB). The block input follows as usual. Build with `--ram-2gb`.
const STRIDE: usize = 17;
const GOLDEN: u64 = 0x9E37_79B9_7F4A_7C15;

fn check_extra_frame() {
    let big = ziskos::io::read_slice();
    assert!(big.len() % 8 == 0, "extra frame length must be a multiple of 8");
    let src: &[u64] =
        unsafe { core::slice::from_raw_parts(big.as_ptr() as *const u64, big.len() / 8) };
    let n = src.len();
    assert!(n > 0, "extra frame is empty");
    let mut buf: Vec<u64> = Vec::with_capacity(n);
    let p = buf.as_mut_ptr();
    let last = n - 1;
    let idx = (0..n).step_by(STRIDE).chain((last % STRIDE != 0).then_some(last));
    let mut count = 0u64;
    for i in idx {
        let v = src[i];
        assert!(v == (i as u64).wrapping_mul(GOLDEN), "extra frame: wrong value at u64 {}", i);
        let r = unsafe {
            core::ptr::write_volatile(p.add(i), v);
            core::ptr::read_volatile(p.add(i))
        };
        assert!(r == v, "extra frame: heap copy differs at u64 {}", i);
        count += 1;
    }
    println!(
        "extra frame OK: {} u64, {} checked (stride {}), heap buffer {:#x}..{:#x}",
        n,
        count,
        STRIDE,
        p as usize,
        unsafe { p.add(n) } as usize
    );
}

fn main() {
    check_extra_frame();
    guest_reth::run();
}

// The `critical-section` crate (pulled in through the no_std stateless
// validator dependencies) needs a platform implementation. The guest is
// single-threaded, so acquire/release are no-ops.
#[unsafe(no_mangle)]
fn _critical_section_1_0_acquire() -> u64 {
    0
}

#[unsafe(no_mangle)]
fn _critical_section_1_0_release(_: u64) {}
