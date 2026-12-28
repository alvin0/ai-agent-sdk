// V8 can charge the entire replacement buffer to GC on each memory.grow.
#[cfg(target_arch = "wasm32")]
pub(crate) fn prepare(input_bytes: usize) {
    use std::{arch::wasm32::memory_size, cell::Cell, hint::black_box};

    const PAGE: usize = 65_536;
    const MIB: usize = 16 * PAGE;
    thread_local! {
        static PAGES: Cell<usize> = const { Cell::new(0) };
    }

    let pages = memory_size::<0>();
    if pages < 96 || pages == PAGES.get() {
        return;
    }
    // A bulk restore decodes all rows before the next entry point.
    let bytes = if input_bytes >= 32 * MIB {
        input_bytes.saturating_add(input_bytes / 4).min(96 * MIB)
    } else {
        // Leave room for allocator metadata within the page budget.
        let divisor = if pages < 512 { 5 } else { 4 };
        (pages / divisor * PAGE).min(24 * MIB) - 64
    };
    // Return a contiguous block to dlmalloc. A tight isolate can refuse the extra space.
    let mut block = Vec::<u8>::new();
    if block.try_reserve_exact(bytes).is_ok() {
        black_box(block);
    }
    PAGES.set(memory_size::<0>());
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn prepare(_input_bytes: usize) {}
