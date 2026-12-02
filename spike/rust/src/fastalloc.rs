//! SENSITIVITY EXPERIMENT ONLY (cargo feature `fastalloc`); the main results use the system
//! allocator (glibc malloc).
//!
//! Glass plans to link mimalloc (§9 `glass_runtime`), which can't be downloaded here. This is
//! a stand-in with the same fast-path shape as mimalloc: thread-local free lists per size
//! class (8-byte granularity up to 1 KiB), refilled by bumping through 1 MiB chunks, so a
//! malloc or free of a small block is a handful of instructions with no header and no lock.
//! It is *optimistic*: it never returns memory to the OS, a block freed on another thread
//! simply joins that thread's free list, and there's no per-page bookkeeping. Treat its
//! numbers as an upper bound on what a fast allocator buys, not as mimalloc's numbers.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ptr::null_mut;

const MAX_SMALL: usize = 1024;
const CLASSES: usize = MAX_SMALL / 8 + 1;
const CHUNK: usize = 1 << 20;

struct Local {
    free: [Cell<*mut u8>; CLASSES],
    bump: Cell<*mut u8>,
    end: Cell<*mut u8>,
}

thread_local! {
    static LOCAL: Local = const {
        Local {
            free: [const { Cell::new(null_mut()) }; CLASSES],
            bump: Cell::new(null_mut()),
            end: Cell::new(null_mut()),
        }
    };
}

pub struct FastAlloc;

#[inline(always)]
fn small(l: &Layout) -> Option<usize> {
    let size = l.size().max(8);
    if size <= MAX_SMALL && l.align() <= 8 { Some((size + 7) >> 3) } else { None }
}

unsafe impl GlobalAlloc for FastAlloc {
    #[inline]
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let Some(c) = small(&l) else { return unsafe { System.alloc(l) } };
        LOCAL.with(|t| unsafe {
            let head = t.free[c].get();
            if !head.is_null() {
                t.free[c].set(*(head as *mut *mut u8));
                return head;
            }
            let sz = c << 3;
            let mut p = t.bump.get();
            if p.is_null() || (t.end.get() as usize) - (p as usize) < sz {
                p = System.alloc(Layout::from_size_align_unchecked(CHUNK, 4096));
                if p.is_null() {
                    return p;
                }
                t.end.set(p.add(CHUNK));
            }
            t.bump.set(p.add(sz));
            p
        })
    }

    #[inline]
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        let Some(c) = small(&l) else { return unsafe { System.dealloc(p, l) } };
        LOCAL.with(|t| unsafe {
            *(p as *mut *mut u8) = t.free[c].get();
            t.free[c].set(p);
        })
    }

    #[inline]
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new_size: usize) -> *mut u8 {
        let new_l = unsafe { Layout::from_size_align_unchecked(new_size, l.align()) };
        match (small(&l), small(&new_l)) {
            (None, None) => unsafe { System.realloc(p, l, new_size) },
            (Some(a), Some(b)) if a == b => p,
            _ => unsafe {
                let q = self.alloc(new_l);
                if !q.is_null() {
                    std::ptr::copy_nonoverlapping(p, q, l.size().min(new_size));
                    self.dealloc(p, l);
                }
                q
            },
        }
    }
}

#[global_allocator]
static GLOBAL: FastAlloc = FastAlloc;
