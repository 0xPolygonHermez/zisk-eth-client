//! The global allocator (ziskos's `zisk-custom-alloc`): a bump allocator over ziskos's heap
//! that never releases (upstream's `heap-test` guest rewinds it; this one does not).
//! `ZISK_BUMP_HEAP_POS` always holds the highest address handed out, which ziskemu reports as
//! `RAM USAGE` when the run ends. Every entry point ends in the out-of-memory panic when the
//! heap is spent, never in a null, which `handle_alloc_error` would turn into an abort past
//! the halting hook.

use std::alloc::{GlobalAlloc, Layout};

use ethrex_guest_primitives::heap::{bump, dirty};

unsafe extern "C" {
    /// ziskos's bump position, set to the heap's bottom before `main`: here the highest
    /// address the allocator ever handed out.
    static mut ZISK_BUMP_HEAP_POS: usize;
    static mut ZISK_BUMP_HEAP_TOP: usize;
}

/// The next free address, or 0 before the first allocation, which starts at the bottom.
static mut CURSOR: usize = 0;

struct Heap;

#[global_allocator]
static HEAP: Heap = Heap;

#[cold]
#[inline(never)]
fn out_of_memory() -> ! {
    panic!("OOM limit of heap")
}

/// Hands out a block for `layout` and returns it with the high-water mark before it.
///
/// # Safety
///
/// Single-threaded: nothing else touches the cursor or the mark meanwhile.
unsafe fn take(layout: Layout) -> (*mut u8, usize) {
    // SAFETY: single-threaded, as the caller guarantees.
    unsafe {
        let high = ZISK_BUMP_HEAP_POS;
        let cursor = if CURSOR == 0 { high } else { CURSOR };
        let Some((start, end)) = bump(cursor, layout.size(), layout.align(), ZISK_BUMP_HEAP_TOP)
        else {
            out_of_memory()
        };
        CURSOR = end;
        if end > high {
            ZISK_BUMP_HEAP_POS = end;
        }
        (start as *mut u8, high)
    }
}

// SAFETY: every block is fresh (the cursor only moves up), aligned as asked, and never
// handed out twice.
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the guest is single-threaded.
        unsafe { take(layout).0 }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the guest is single-threaded; the block is writable for its size.
        unsafe {
            let (block, high) = take(layout);
            let reused = dirty(block as usize, layout.size(), high);
            if reused > 0 {
                ziskos::ziskos_memset!(ptr: block, 0, reused);
            }
            block
        }
    }

    unsafe fn dealloc(&self, _: *mut u8, _: Layout) {}

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: the guest is single-threaded; `new_size` with the old alignment is a
        // valid layout by `realloc`'s contract, and the two blocks do not overlap.
        unsafe {
            let (moved, _) = take(Layout::from_size_align_unchecked(new_size, layout.align()));
            ziskos::ziskos_memcpy!(ptr: moved, block, layout.size().min(new_size));
            moved
        }
    }
}
