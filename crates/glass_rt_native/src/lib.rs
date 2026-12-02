//! `glass_rt_native`: the runtime every native Glass executable links (PROMPT.md §9,
//! Phase 10). Generated code calls it through the C ABI; `glass_codegen` documents which
//! LLVM types it passes. This file is the ABI contract.
//!
//! # Values
//!
//! | Glass | LLVM | Notes |
//! |---|---|---|
//! | `()` | `i8` | always 0 |
//! | `Bool` | `i1` | one byte in memory |
//! | `Int` / `Float` / `Char` | `i64` / `double` / `i32` | |
//! | `String` | `{i64, i64}` | [`string::GStr`]: up to 15 bytes inline (ADR-207), else a counted [`string::StrObj`] |
//! | `List[T]` | `ptr` | [`list::ListObj`]: count, length, capacity, then the items inline |
//! | `Map[K, V]`, `Set[T]` | `ptr` | [`map::MapObj`], insertion-ordered; null is the empty map |
//! | struct, tuple | LLVM struct | inline, fields in order |
//! | enum | `{i32 tag, [n x iN]}` | inline; a recursive variant's payload is a counted box |
//! | `fn(..) -> R` | `{ptr code, ptr env}` | `env` is null or a counted capture block |
//!
//! # Reference counts
//!
//! Every heap object starts with an `i64` count. Counts are non-atomic (§4.12: task-local
//! data). Statically allocated objects (literals, the empty list) start at [`IMMORTAL`] so
//! counting them is harmless and they are never freed or mutated in place (a count above 1
//! means "shared", so copy-on-write copies them).
//!
//! # Type information
//!
//! Generic runtime operations (list growth and copy-on-write, maps, sets, Show) get a
//! [`TypeInfo`] from generated code describing the element type: its size and functions to
//! duplicate, drop, compare, hash and show a value through a pointer.

#![allow(clippy::missing_safety_doc)]

pub mod alloc;
pub mod atom;
pub mod bridge;
pub mod bytes;
pub mod coro;
pub mod jsonfast;
pub mod list;
pub mod map;
pub mod panic;
pub mod reflect;
pub mod sched;
pub mod servers;
pub mod show;
pub mod start;
pub mod state;
pub mod string;
pub mod testrun;
pub mod text;
/// The reflection blob's format, shared with the code generator.
#[path = "../../glass_codegen/src/typeblob.rs"]
pub mod typeblob;

#[global_allocator]
static GLOBAL: alloc::GlassAlloc = alloc::GlassAlloc;

/// The starting count of static objects: never reaches zero, never looks unique.
pub const IMMORTAL: i64 = 1 << 60;

/// Describes a value type to generic runtime code. Generated as a constant per type.
#[repr(C)]
pub struct TypeInfo {
    /// `sizeof`, as LLVM lays the type out.
    pub size: u64,
    /// The alignment (1, 4 or 8).
    pub align: u64,
    /// [`KIND_GENERIC`], [`KIND_INT`], [`KIND_STRING`], ...: fast paths for common keys.
    pub kind: u64,
    /// Adds one reference to the value at the pointer (null: nothing to count).
    pub dup: Option<unsafe extern "C" fn(*mut u8)>,
    /// Releases the value at the pointer (null: nothing to release).
    pub drop: Option<unsafe extern "C" fn(*mut u8)>,
    /// Structural `==`.
    pub eq: Option<unsafe extern "C" fn(*const u8, *const u8) -> bool>,
    /// Structural hash, consistent with `eq`.
    pub hash: Option<unsafe extern "C" fn(*const u8) -> u64>,
    /// Total order (`sorted`, `min`, `max`): -1, 0 or 1.
    pub cmp: Option<unsafe extern "C" fn(*const u8, *const u8) -> i32>,
    /// Writes the nested (quoted) Show form.
    pub show: Option<unsafe extern "C" fn(*mut show::Sb, *const u8)>,
}

/// Whether tasks may be running Glass code on more than one thread (ADR-236): reference
/// counts are then changed atomically. Set before a task is first made runnable on another
/// worker; cleared by the root task when no task is left. Generated code reads it too.
#[no_mangle]
pub static glass_rt_mt: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

#[inline(always)]
pub fn mt() -> bool {
    glass_rt_mt.load(std::sync::atomic::Ordering::Relaxed) != 0
}

/// Adds a reference to the object whose count is at `rc`.
#[inline(always)]
pub unsafe fn rc_inc(rc: *mut i64) {
    if mt() {
        (*(rc as *const std::sync::atomic::AtomicI64)).fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    } else {
        *rc += 1;
    }
}

/// Drops a reference; true if it was the last (the caller frees the object).
#[inline(always)]
pub unsafe fn rc_dec(rc: *mut i64) -> bool {
    if mt() {
        let old = (*(rc as *const std::sync::atomic::AtomicI64)).fetch_sub(1, std::sync::atomic::Ordering::Release);
        if old == 1 {
            std::sync::atomic::fence(std::sync::atomic::Ordering::Acquire);
            return true;
        }
        false
    } else {
        *rc -= 1;
        *rc == 0
    }
}

pub const KIND_GENERIC: u64 = 0;
pub const KIND_INT: u64 = 1;
pub const KIND_STRING: u64 = 2;
pub const KIND_CHAR: u64 = 3;
pub const KIND_BOOL: u64 = 4;
pub const KIND_FLOAT: u64 = 5;

impl TypeInfo {
    #[inline]
    pub unsafe fn dup_at(&self, p: *mut u8) {
        if let Some(f) = self.dup {
            f(p)
        }
    }

    #[inline]
    pub unsafe fn drop_at(&self, p: *mut u8) {
        if let Some(f) = self.drop {
            f(p)
        }
    }
}

/// A source location for panic reports: an index into the program's source table and a
/// byte span.
#[repr(C)]
pub struct Site {
    pub file: u32,
    pub start: u32,
    pub end: u32,
}
