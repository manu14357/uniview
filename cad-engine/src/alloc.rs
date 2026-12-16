//! Global allocator for the engine.
//!
//! Reading and compiling a drawing makes millions of small, short-lived
//! allocations. The default WebAssembly allocator searches and merges free
//! blocks for each of them, which took a tenth to a third of the time on large
//! drawings. Here small blocks come from one free list per size class, so
//! allocating and freeing are a few instructions. Larger blocks, and the
//! chunks the small ones are cut from, go to dlmalloc.
//!
//! dlmalloc is also the default, but there it grows the WebAssembly memory by
//! only what one request needs. Browsers take up to half a millisecond for
//! each growth, thousands of them for a large drawing, so here the memory
//! grows in steps that get larger with it.

use std::alloc::{GlobalAlloc, Layout};
use std::cell::UnsafeCell;
use std::ptr::null_mut;

const GRAIN: usize = 16;
/// Largest block served from a free list.
const SMALL: usize = 512;
const CLASSES: usize = SMALL / GRAIN;
const FIRST_CHUNK: usize = 64 * 1024;
const LAST_CHUNK: usize = 1024 * 1024;

const PAGE: usize = 64 * 1024;
const SMALLEST_GROWTH: usize = 16 * 1024 * 1024;
const LARGEST_GROWTH: usize = 256 * 1024 * 1024;

/// Source of WebAssembly memory for dlmalloc.
struct Pages;

unsafe impl dlmalloc::Allocator for Pages {
    fn alloc(&self, size: usize) -> (*mut u8, usize, u32) {
        use core::arch::wasm32::{memory_grow, memory_size};
        let needed = size.div_ceil(PAGE);
        let current = memory_size(0);
        let step = (current / 2).clamp(SMALLEST_GROWTH / PAGE, LARGEST_GROWTH / PAGE);
        // Near the 4 GiB limit only the exact amount may still fit.
        for pages in [needed.max(step), needed] {
            let before = memory_grow(0, pages);
            if before != usize::MAX {
                return ((before * PAGE) as *mut u8, pages * PAGE, 0);
            }
        }
        (null_mut(), 0, 0)
    }
    fn remap(&self, _: *mut u8, _: usize, _: usize, _: bool) -> *mut u8 {
        null_mut()
    }
    fn free_part(&self, _: *mut u8, _: usize, _: usize) -> bool {
        false
    }
    fn free(&self, _: *mut u8, _: usize) -> bool {
        false
    }
    fn can_release_part(&self, _: u32) -> bool {
        false
    }
    fn allocates_zeros(&self) -> bool {
        true
    }
    fn page_size(&self) -> usize {
        PAGE
    }
}

struct Free {
    next: *mut Free,
}

struct State {
    free: [*mut Free; CLASSES],
    next: usize,
    end: usize,
    chunk: usize,
    large: dlmalloc::Dlmalloc<Pages>,
}

pub struct SmallBlocks(UnsafeCell<State>);

// The engine is built without threads, so nothing else can touch the state.
#[cfg(all(target_arch = "wasm32", not(target_feature = "atomics")))]
unsafe impl Sync for SmallBlocks {}

impl SmallBlocks {
    pub const fn new() -> Self {
        Self(UnsafeCell::new(State {
            free: [null_mut(); CLASSES],
            next: 0,
            end: 0,
            chunk: FIRST_CHUNK,
            large: dlmalloc::Dlmalloc::new_with_allocator(Pages),
        }))
    }
}

#[inline(always)]
fn is_small(size: usize, align: usize) -> bool {
    // A size of zero never reaches a global allocator.
    size <= SMALL && align <= GRAIN
}

#[inline(always)]
fn class_of(size: usize) -> usize {
    (size - 1) / GRAIN
}

impl State {
    #[cold]
    #[inline(never)]
    unsafe fn refill(&mut self, size: usize) -> *mut u8 {
        let chunk = self.large.malloc(self.chunk, GRAIN);
        if chunk.is_null() {
            return null_mut();
        }
        self.next = chunk as usize + size;
        self.end = chunk as usize + self.chunk;
        self.chunk = (self.chunk * 2).min(LAST_CHUNK);
        chunk
    }
}

unsafe impl GlobalAlloc for SmallBlocks {
    #[inline]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let state = &mut *self.0.get();
        if !is_small(layout.size(), layout.align()) {
            return state.large.malloc(layout.size(), layout.align());
        }
        let class = class_of(layout.size());
        let block = state.free[class];
        if !block.is_null() {
            state.free[class] = (*block).next;
            return block.cast();
        }
        let size = (class + 1) * GRAIN;
        let block = state.next;
        if state.end - block >= size {
            state.next = block + size;
            return block as *mut u8;
        }
        state.refill(size)
    }

    #[inline]
    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        let state = &mut *self.0.get();
        if !is_small(layout.size(), layout.align()) {
            return state.large.free(block, layout.size(), layout.align());
        }
        let class = class_of(layout.size());
        let block: *mut Free = block.cast();
        (*block).next = state.free[class];
        state.free[class] = block;
    }

    #[inline]
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if !is_small(layout.size(), layout.align()) {
            return (*self.0.get()).large.calloc(layout.size(), layout.align());
        }
        let block = self.alloc(layout);
        if !block.is_null() {
            block.write_bytes(0, layout.size());
        }
        block
    }

    #[inline]
    unsafe fn realloc(&self, block: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let (was_small, stays_small) = (
            is_small(layout.size(), layout.align()),
            is_small(new_size, layout.align()),
        );
        if !was_small && !stays_small {
            return (*self.0.get())
                .large
                .realloc(block, layout.size(), layout.align(), new_size);
        }
        if was_small && stays_small && class_of(layout.size()) == class_of(new_size) {
            return block;
        }
        let moved = self.alloc(Layout::from_size_align_unchecked(new_size, layout.align()));
        if !moved.is_null() {
            moved.copy_from_nonoverlapping(block, layout.size().min(new_size));
            self.dealloc(block, layout);
        }
        moved
    }
}
