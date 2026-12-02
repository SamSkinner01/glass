//! The allocator every native Glass executable uses (ADR-206): a thread-caching size-class
//! allocator, never the system `malloc`.
//!
//! * **Size classes.** Requests up to 1 KiB round up to a multiple of 16 bytes (64 classes);
//!   requests up to 256 KiB round up to one of four classes per power of two (at most 25%
//!   waste). Larger requests go straight to `mmap` and are grown with `mremap`.
//! * **Thread caches.** Each thread owns one free list per class and a bump region carved
//!   from 4 MiB chunks it maps itself, so the fast path of `alloc` and `free` is a
//!   thread-local pop or push with no atomics and no locks.
//! * **Sized free.** Callers pass the size back to [`glass_rt_free`] (generated code always
//!   knows it), so blocks carry no header: a 16-byte tree node costs 16 bytes.
//! * **Cross-thread frees are cheap:** a block freed on another thread simply joins that
//!   thread's free list. A free list that grows past a limit (64 KiB of blocks, 8 to 1024
//!   of them) moves whole to a central list for its class, and a thread whose list is
//!   empty takes one from there before carving new blocks. So memory that one thread
//!   allocates and another frees (a request read on a connection thread and freed by a
//!   handler task) circulates instead of piling up.
//! * When a thread exits, its free lists and the rest of its chunk go to a pool of
//!   orphaned heaps, and the next new thread adopts one, so a server that starts a thread
//!   per connection doesn't map a fresh chunk per connection.
//! * Memory from size classes is never returned to the OS (as the Phase 0 spike's stand-in);
//!   large blocks are unmapped when freed.

use std::alloc::{GlobalAlloc, Layout};
use std::cell::UnsafeCell;
use std::ptr;

const SMALL_MAX: usize = 1024;
const MEDIUM_MAX: usize = 256 * 1024;
const NUM_CLASSES: usize = 97;
const CHUNK: usize = 4 << 20;
const PAGE: usize = 4096;

struct Heap {
    free: [*mut u8; NUM_CLASSES],
    /// Blocks in each free list.
    n: [u32; NUM_CLASSES],
    bump: usize,
    end: usize,
    /// Whether the thread-exit hook that donates this heap is registered.
    hooked: bool,
}

impl Heap {
    const fn new() -> Heap {
        Heap { free: [ptr::null_mut(); NUM_CLASSES], n: [0; NUM_CLASSES], bump: 0, end: 0, hooked: false }
    }
}

/// Whether to count blocks (`GLASS_RT_LEAKS`), on every thread.
static COUNTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LIVE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Starts counting allocated minus freed blocks (for `GLASS_RT_LEAKS`).
pub fn count_blocks() {
    COUNTING.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// Stops counting `n` blocks that runtime threads keep for their lifetime (thread
/// handles, names), so they don't show as leaks.
pub fn exclude(n: isize) {
    LIVE.fetch_sub(n, std::sync::atomic::Ordering::SeqCst);
}

/// Registers the calling thread's exit hook now (it may allocate), so the blocks it keeps
/// are counted at thread start, not in the middle of the program.
pub fn warm_up() {
    unsafe {
        let p = alloc(16);
        free(p, 16);
    }
}

#[inline(always)]
fn count(d: isize) {
    if COUNTING.load(std::sync::atomic::Ordering::Relaxed) {
        LIVE.fetch_add(d, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The free lists and chunk tail of a thread that exited.
#[derive(Clone, Copy)]
struct Orphan {
    free: [*mut u8; NUM_CLASSES],
    n: [u32; NUM_CLASSES],
    bump: usize,
    end: usize,
}

const MAX_ORPHANS: usize = 256;

/// Orphaned heaps, behind a spin lock (the allocator can't use a lock that allocates).
struct Orphans {
    lock: std::sync::atomic::AtomicBool,
    n: UnsafeCell<usize>,
    heaps: UnsafeCell<[Orphan; MAX_ORPHANS]>,
}

unsafe impl Sync for Orphans {}

static ORPHANS: Orphans = Orphans {
    lock: std::sync::atomic::AtomicBool::new(false),
    n: UnsafeCell::new(0),
    heaps: UnsafeCell::new([Orphan { free: [ptr::null_mut(); NUM_CLASSES], n: [0; NUM_CLASSES], bump: 0, end: 0 }; MAX_ORPHANS]),
};

fn with_orphans<R>(f: impl FnOnce(&mut usize, &mut [Orphan; MAX_ORPHANS]) -> R) -> R {
    use std::sync::atomic::Ordering;
    while ORPHANS.lock.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
        std::hint::spin_loop();
    }
    let r = unsafe { f(&mut *ORPHANS.n.get(), &mut *ORPHANS.heaps.get()) };
    ORPHANS.lock.store(false, Ordering::Release);
    r
}

/// Gives the exiting thread's heap to the pool (a full pool keeps it mapped but unused).
struct Donor;

impl Drop for Donor {
    fn drop(&mut self) {
        let _ = HEAP.try_with(|h| unsafe {
            let h = &mut *h.get();
            let o = Orphan { free: h.free, n: h.n, bump: h.bump, end: h.end };
            with_orphans(|n, heaps| {
                if *n < MAX_ORPHANS {
                    heaps[*n] = o;
                    *n += 1;
                }
            });
            // Anything this thread still allocates while exiting starts from nothing.
            h.free = [ptr::null_mut(); NUM_CLASSES];
            h.n = [0; NUM_CLASSES];
            h.bump = 0;
            h.end = 0;
        });
    }
}

thread_local! {
    static DONOR: Donor = const { Donor };
}

/// How many blocks of class `c` a thread's free list holds before it moves to the
/// central list: 64 KiB worth, 8 to 1024 blocks.
const fn limit_of(c: usize) -> u32 {
    let n = (64 * 1024) / class_size(c);
    if n < 8 {
        8
    } else if n > 1024 {
        1024
    } else {
        n as u32
    }
}

const LIMITS: [u32; NUM_CLASSES] = {
    let mut a = [0u32; NUM_CLASSES];
    let mut c = 1;
    while c < NUM_CLASSES {
        a[c] = limit_of(c);
        c += 1;
    }
    a
};

/// A class's central list: a stack of full free lists (`LIMITS[c]` blocks each), linked
/// through each list's first block (its second word), behind a spin lock.
struct Central {
    lock: std::sync::atomic::AtomicBool,
    head: std::sync::atomic::AtomicPtr<u8>,
}

static CENTRAL: [Central; NUM_CLASSES] = [const { Central { lock: std::sync::atomic::AtomicBool::new(false), head: std::sync::atomic::AtomicPtr::new(ptr::null_mut()) } }; NUM_CLASSES];

fn with_central<R>(c: usize, f: impl FnOnce(&std::sync::atomic::AtomicPtr<u8>) -> R) -> R {
    use std::sync::atomic::Ordering;
    let cl = &CENTRAL[c];
    while cl.lock.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
        std::hint::spin_loop();
    }
    let r = f(&cl.head);
    cl.lock.store(false, Ordering::Release);
    r
}

/// Moves a full free list of class `c` to the central list.
#[cold]
#[inline(never)]
unsafe fn give(c: usize, list: *mut u8) {
    use std::sync::atomic::Ordering;
    with_central(c, |head| {
        *(list.add(8) as *mut *mut u8) = head.load(Ordering::Relaxed);
        head.store(list, Ordering::Relaxed);
    });
}

/// Takes a full free list of class `c` from the central list, if there is one.
unsafe fn take(c: usize) -> *mut u8 {
    use std::sync::atomic::Ordering;
    if CENTRAL[c].head.load(Ordering::Relaxed).is_null() {
        return ptr::null_mut();
    }
    with_central(c, |head| {
        let l = head.load(Ordering::Relaxed);
        if !l.is_null() {
            head.store(*(l.add(8) as *mut *mut u8), Ordering::Relaxed);
        }
        l
    })
}

/// A new thread's first refill: registers the exit hook and adopts an orphaned heap.
#[cold]
unsafe fn first_refill(h: *mut Heap) {
    (*h).hooked = true;
    // Registering the destructor may allocate (and come back here: `hooked` is set).
    let _ = DONOR.try_with(|_| ());
    let Some(o) = with_orphans(|n, heaps| {
        if *n == 0 {
            None
        } else {
            *n -= 1;
            Some(heaps[*n])
        }
    }) else {
        return;
    };
    let h = &mut *h;
    for c in 0..NUM_CLASSES {
        if o.free[c].is_null() {
            continue;
        }
        h.n[c] += o.n[c];
        if h.free[c].is_null() {
            h.free[c] = o.free[c];
        } else {
            // Blocks other threads freed here before this thread allocated: few.
            let mut tail = h.free[c];
            while !(*(tail as *mut *mut u8)).is_null() {
                tail = *(tail as *mut *mut u8);
            }
            *(tail as *mut *mut u8) = o.free[c];
        }
    }
    if h.end == 0 {
        h.bump = o.bump;
        h.end = o.end;
    }
}

/// Blocks allocated minus blocks freed since [`count_blocks`], on every thread (large
/// blocks included).
pub fn live_blocks() -> isize {
    LIVE.load(std::sync::atomic::Ordering::SeqCst)
}

thread_local! {
    static HEAP: UnsafeCell<Heap> = const { UnsafeCell::new(Heap::new()) };
}

/// The class of a request of `size` bytes (`1..=MEDIUM_MAX`).
#[inline(always)]
fn class_of(size: usize) -> usize {
    if size <= SMALL_MAX {
        (size + 15) >> 4
    } else {
        let s = size - 1;
        let lg = (usize::BITS - 1 - s.leading_zeros()) as usize;
        let quarter = (s >> (lg - 2)) & 3;
        65 + (lg - 10) * 4 + quarter
    }
}

/// The block size of class `c`.
#[inline(always)]
const fn class_size(c: usize) -> usize {
    if c <= 64 {
        c << 4
    } else {
        let k = c - 65;
        let lg = 10 + k / 4;
        (5 + k % 4) << (lg - 2)
    }
}

#[cold]
fn out_of_memory(size: usize) -> ! {
    let msg = format!("glass: out of memory (requesting {size} bytes)\n");
    unsafe {
        libc::write(2, msg.as_ptr().cast(), msg.len());
        libc::abort();
    }
}

fn map(size: usize) -> *mut u8 {
    let p = unsafe {
        libc::mmap(ptr::null_mut(), size, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS, -1, 0)
    };
    if p == libc::MAP_FAILED {
        out_of_memory(size);
    }
    p.cast()
}

/// Blocks this large or larger are backed by 2 MiB pages where the system allows it.
const HUGE_MIN: usize = 4 << 20;

/// Asks for 2 MiB pages for the block `p` of `size` bytes, if it is at least [`HUGE_MIN`]
/// (ADR-256). A big list or map is read at random places (a sort, a lookup), and with 4 KiB
/// pages nearly every such read also misses the TLB. Under the common `madvise` setting of
/// transparent huge pages, nothing gets them unless asked. The cost is at most one partly
/// used 2 MiB page per block. A refusal (THP off, an old kernel) changes nothing.
fn huge(p: *mut u8, size: usize) -> *mut u8 {
    if size >= HUGE_MIN {
        unsafe { libc::madvise(p.cast(), round_page(size), libc::MADV_HUGEPAGE) };
    }
    p
}

#[inline(always)]
fn round_page(size: usize) -> usize {
    (size + PAGE - 1) & !(PAGE - 1)
}

#[cold]
#[inline(never)]
unsafe fn refill(h: *mut Heap, c: usize) -> *mut u8 {
    if !(*h).hooked {
        first_refill(h);
        let p = (*h).free[c];
        if !p.is_null() {
            (*h).free[c] = *(p as *mut *mut u8);
            (*h).n[c] -= 1;
            return p;
        }
    }
    let l = take(c);
    if !l.is_null() {
        (*h).free[c] = *(l as *mut *mut u8);
        (*h).n[c] = LIMITS[c] - 1;
        return l;
    }
    let size = class_size(c);
    let h = &mut *h;
    if h.bump + size > h.end {
        // Hand the tail of the old chunk to the small free lists, then map a new chunk.
        while h.end - h.bump >= 16 {
            let rest = (h.end - h.bump).min(SMALL_MAX) & !15;
            let rc = class_of(rest);
            let block = h.bump as *mut u8;
            *(block as *mut *mut u8) = h.free[rc];
            h.free[rc] = block;
            h.n[rc] += 1;
            h.bump += class_size(rc);
        }
        let chunk = map(CHUNK) as usize;
        h.bump = chunk;
        h.end = chunk + CHUNK;
    }
    let p = h.bump as *mut u8;
    h.bump += size;
    p
}

/// Allocates `size` bytes, 16-byte aligned. Never returns null (aborts when out of memory).
#[inline]
pub unsafe fn alloc(size: usize) -> *mut u8 {
    let size = size.max(1);
    count(1);
    if size > MEDIUM_MAX {
        return huge(map(round_page(size)), size);
    }
    let c = class_of(size);
    HEAP.with(|h| {
        let h = h.get();
        let p = (*h).free[c];
        if !p.is_null() {
            (*h).free[c] = *(p as *mut *mut u8);
            (*h).n[c] -= 1;
            p
        } else {
            refill(h, c)
        }
    })
}

/// Frees a block from [`alloc`]; `size` must be the size it was allocated with.
#[inline]
pub unsafe fn free(p: *mut u8, size: usize) {
    let size = size.max(1);
    count(-1);
    if size > MEDIUM_MAX {
        libc::munmap(p.cast(), round_page(size));
        return;
    }
    let c = class_of(size);
    HEAP.with(|h| {
        let h = h.get();
        *(p as *mut *mut u8) = (*h).free[c];
        (*h).free[c] = p;
        (*h).n[c] += 1;
        if (*h).n[c] >= LIMITS[c] {
            give(c, p);
            (*h).free[c] = ptr::null_mut();
            (*h).n[c] = 0;
        }
    })
}

/// Resizes a block from [`alloc`], keeping the first `min(old, new)` bytes.
pub unsafe fn realloc(p: *mut u8, old: usize, new: usize) -> *mut u8 {
    let (o, n) = (old.max(1), new.max(1));
    if o > MEDIUM_MAX && n > MEDIUM_MAX {
        let q = libc::mremap(p.cast(), round_page(o), round_page(n), libc::MREMAP_MAYMOVE);
        if q == libc::MAP_FAILED {
            out_of_memory(n);
        }
        if o < HUGE_MIN {
            return huge(q.cast(), n);
        }
        return q.cast();
    }
    if o <= MEDIUM_MAX && n <= MEDIUM_MAX && class_of(o) == class_of(n) {
        return p;
    }
    let q = alloc(n);
    ptr::copy_nonoverlapping(p, q, o.min(n));
    free(p, o);
    q
}

/// The usable size of a block of `size` bytes (its class size): lists grow into it.
pub fn usable_size(size: usize) -> usize {
    let size = size.max(1);
    if size > MEDIUM_MAX {
        round_page(size)
    } else {
        class_size(class_of(size))
    }
}

#[no_mangle]
pub unsafe extern "C" fn glass_rt_alloc(size: u64) -> *mut u8 {
    alloc(size as usize)
}

#[no_mangle]
pub unsafe extern "C" fn glass_rt_free(p: *mut u8, size: u64) {
    free(p, size as usize)
}

/// The Rust side of the runtime allocates through the same heaps.
pub struct GlassAlloc;

unsafe impl GlobalAlloc for GlassAlloc {
    #[inline]
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if l.align() <= 16 {
            alloc(l.size())
        } else {
            // Page-aligned mappings cover any alignment Rust's std asks for.
            map(round_page(l.size().max(l.align())))
        }
    }

    #[inline]
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if l.align() <= 16 {
            free(p, l.size())
        } else {
            libc::munmap(p.cast(), round_page(l.size().max(l.align())));
        }
    }

    #[inline]
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        if l.align() <= 16 {
            realloc(p, l.size(), new)
        } else {
            let q = self.alloc(Layout::from_size_align_unchecked(new, l.align()));
            ptr::copy_nonoverlapping(p, q, l.size().min(new));
            self.dealloc(p, l);
            q
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_round_up_and_cover_every_size() {
        let mut last = 0;
        for size in 1..=MEDIUM_MAX {
            let c = class_of(size);
            assert!(c < NUM_CLASSES);
            let cs = class_size(c);
            assert!(cs >= size, "size {size} class {c} holds {cs}");
            assert!(c >= last);
            last = c;
            if size > SMALL_MAX {
                assert!(cs - size < size / 4 + 16, "too much waste at {size}");
            }
        }
        assert_eq!(class_of(MEDIUM_MAX), NUM_CLASSES - 1);
    }

    #[test]
    fn alloc_free_reuse_and_realloc() {
        unsafe {
            let a = alloc(24);
            free(a, 24);
            let b = alloc(20);
            assert_eq!(a, b, "same class reuses the block");
            *b = 7;
            let c = realloc(b, 20, 5000);
            assert_eq!(*c, 7);
            let d = realloc(c, 5000, 1 << 20);
            assert_eq!(*d, 7);
            let e = realloc(d, 1 << 20, 4 << 20);
            assert_eq!(*e, 7);
            free(e, 4 << 20);
        }
    }
}
