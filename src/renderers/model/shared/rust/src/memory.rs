//! WebAssembly memory that grows in large steps.
//!
//! The standard allocator asks for 64 KB at a time. Each time, Windows takes
//! longer the larger the memory is already: a file that needs 2 GB spent 20
//! seconds on that alone.

use std::alloc::{GlobalAlloc, Layout, System};
use std::arch::wasm32::memory_size;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

const PAGE: usize = 1 << 16;
const LEAST: usize = 1 << 20;
const MOST: usize = 1 << 28;

struct Growing {
    /// Pages that the memory had after it was last looked at.
    pages: AtomicUsize,
}

#[global_allocator]
static MEMORY: Growing = Growing { pages: AtomicUsize::new(0) };

impl Growing {
    /// When the memory had to grow, lets it grow by a quarter more. What is
    /// given back at once is there for what is asked for next.
    fn after(&self, found: *mut u8) -> *mut u8 {
        let pages = memory_size::<0>();
        if pages != self.pages.load(Relaxed) {
            let more = (pages * PAGE / 4).clamp(LEAST, MOST);
            let layout = Layout::from_size_align(more, 8).expect("a valid size");
            // SAFETY: the layout is not empty, and the same for both.
            unsafe {
                let room = System.alloc(layout);
                if !room.is_null() {
                    System.dealloc(room, layout);
                }
            }
            self.pages.store(memory_size::<0>(), Relaxed);
        }
        found
    }
}

// SAFETY: everything is passed on to the standard allocator.
unsafe impl GlobalAlloc for Growing {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.after(System.alloc(layout))
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        self.after(System.alloc_zeroed(layout))
    }

    unsafe fn realloc(&self, old: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        self.after(System.realloc(old, layout, size))
    }

    unsafe fn dealloc(&self, old: *mut u8, layout: Layout) {
        System.dealloc(old, layout);
    }
}
