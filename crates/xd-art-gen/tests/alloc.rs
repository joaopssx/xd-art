//! Counts heap allocations to check that sampling noise allocates nothing.
//!
//! Its own test binary because it replaces the global allocator; the counter is per
//! thread so other tests running at the same time do not matter.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use xd_art_gen::noise::simplex::Simplex;

struct Counting;

thread_local! {
    static COUNT: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: forwards to the system allocator unchanged and only bumps a thread local
// counter, which does not allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        COUNT.with(|c| c.set(c.get() + 1));
        // SAFETY: same contract as the caller's.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: same contract as the caller's.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        COUNT.with(|c| c.set(c.get() + 1));
        // SAFETY: same contract as the caller's.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

#[test]
fn sampling_noise_does_not_allocate() {
    let n = Simplex::new(5);
    // The gradient tables are made on first use.
    let warm = n.noise2(0.3, 0.7) + n.noise3(0.1, 0.2, 0.3) + n.noise4(0.1, 0.2, 0.3, 0.4);
    let before = COUNT.with(Cell::get);
    let mut sum = warm;
    for i in 0..10_000 {
        let x = f64::from(i) * 0.013;
        sum += n.noise2(x, -x) + n.noise3(x, 0.5, x) + n.noise4(x, x, 0.25, -x);
    }
    assert_eq!(COUNT.with(Cell::get) - before, 0, "{sum}");
}
