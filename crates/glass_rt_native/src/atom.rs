//! `Atom[T]` in native code (`std.sync`): a counted cell `{rc, ti, busy, value}`. `busy` is
//! a spin lock (tasks may run on several threads, ADR-236): every operation holds it while
//! it reads or writes the value. `update`'s function is pure, so the holder never waits
//! for anything while holding it. As on the VM, an update whose function panicked leaves
//! the Atom unusable (`busy` poisoned) until the next `set`.

use crate::alloc;
use crate::panic::{panic_with, Site};
use crate::TypeInfo;
use std::ptr;
use std::sync::atomic::{AtomicI64, Ordering};

#[repr(C)]
pub struct AtomObj {
    pub rc: i64,
    pub ti: *const TypeInfo,
    /// An update is running (or panicked).
    pub busy: i64,
    // the value follows, 8-aligned
}

const HDR: usize = std::mem::size_of::<AtomObj>();

const FREE: i64 = 0;
const HELD: i64 = 1;
const POISONED: i64 = 2;

unsafe fn busy(a: *mut AtomObj) -> &'static AtomicI64 {
    &*(ptr::addr_of_mut!((*a).busy) as *const AtomicI64)
}

/// Takes the lock; `Err` if the Atom is poisoned (then the lock is not taken).
unsafe fn acquire(a: *mut AtomObj) -> Result<(), ()> {
    let b = busy(a);
    loop {
        match b.compare_exchange_weak(FREE, HELD, Ordering::Acquire, Ordering::Relaxed) {
            Ok(_) => return Ok(()),
            Err(POISONED) => return Err(()),
            Err(_) => std::hint::spin_loop(),
        }
    }
}

unsafe fn release(a: *mut AtomObj) {
    busy(a).store(FREE, Ordering::Release);
}

/// An update's function panicked (its task is failing): the Atom stays unusable.
pub unsafe fn poison(a: *mut u8) {
    busy(a as *mut AtomObj).store(POISONED, Ordering::Release);
}

/// Calls a function value: `thunk(code, env, argv, out)` with borrowed arguments.
pub type ClosureThunk = unsafe extern "C" fn(*const u8, *mut u8, *const *const u8, *mut u8);

unsafe fn value(a: *mut AtomObj) -> *mut u8 {
    (a as *mut u8).add(HDR)
}

fn unusable(site: *const Site) -> ! {
    panic_with("R0001", "this Atom is unusable: an earlier update panicked".into(), Vec::new(), site)
}

/// `Atom.new(v)` (`v` borrowed).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_atom_new(v: *mut u8, ti: *const TypeInfo) -> *mut AtomObj {
    let size = (*ti).size as usize;
    let a = alloc::alloc(HDR + size) as *mut AtomObj;
    a.write(AtomObj { rc: 1, ti, busy: 0 });
    ptr::copy_nonoverlapping(v, value(a), size);
    (*ti).dup_at(value(a));
    a
}

#[no_mangle]
pub unsafe extern "C" fn glass_rt_atom_free(a: *mut AtomObj) {
    let ti = (*a).ti;
    if busy(a).load(Ordering::Acquire) == FREE {
        (*ti).drop_at(value(a));
    }
    alloc::free(a.cast(), HDR + (*ti).size as usize);
}

/// `a.get()`: an owned copy to `out`.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_atom_get(a: *mut AtomObj, out: *mut u8, site: *const Site) {
    crate::sched::checkpoint();
    if acquire(a).is_err() {
        unusable(site);
    }
    let ti = (*a).ti;
    ptr::copy_nonoverlapping(value(a), out, (*ti).size as usize);
    (*ti).dup_at(out);
    release(a);
}

/// `a.set(v)` (`v` borrowed).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_atom_set(a: *mut AtomObj, v: *mut u8) {
    crate::sched::checkpoint();
    let ti = (*a).ti;
    // `set` also repairs a poisoned Atom (its value was never valid: nothing to drop).
    let b = busy(a);
    let was = loop {
        match b.compare_exchange_weak(FREE, HELD, Ordering::Acquire, Ordering::Relaxed) {
            Ok(_) => break FREE,
            Err(POISONED) => {
                if b.compare_exchange(POISONED, HELD, Ordering::Acquire, Ordering::Relaxed).is_ok() {
                    break POISONED;
                }
            }
            Err(_) => std::hint::spin_loop(),
        }
    };
    if was == FREE {
        (*ti).drop_at(value(a));
    }
    ptr::copy_nonoverlapping(v, value(a), (*ti).size as usize);
    (*ti).dup_at(value(a));
    release(a);
}

/// `a.update(f)` / `a.update_and_get(f)` (`out` non-null: an owned copy of the new value).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_atom_update(
    a: *mut AtomObj,
    thunk: ClosureThunk,
    code: *const u8,
    env: *mut u8,
    out: *mut u8,
    site: *const Site,
) {
    crate::sched::checkpoint();
    let ti = (*a).ti;
    let size = (*ti).size as usize;
    let mut tmp = vec![0u64; size.div_ceil(8).max(1)];
    let tp = tmp.as_mut_ptr() as *mut u8;
    if acquire(a).is_err() {
        unusable(site);
    }
    crate::sched::set_updating(a.cast());
    let arg: *const u8 = value(a);
    thunk(code, env, &arg, tp);
    crate::sched::set_updating(ptr::null_mut());
    (*ti).drop_at(value(a));
    ptr::copy_nonoverlapping(tp, value(a), size);
    if !out.is_null() {
        ptr::copy_nonoverlapping(tp, out, size);
        (*ti).dup_at(out);
    }
    release(a);
}

/// Show: `Atom.new(value)`, as on the VM.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_show_atom(sb: *mut crate::show::Sb, a: *mut AtomObj) {
    (*sb).push(b"Atom.new(");
    if acquire(a).is_err() {
        (*sb).push(b"<uninit>");
    } else {
        if let Some(show) = (*(*a).ti).show {
            show(sb, value(a));
        }
        release(a);
    }
    (*sb).push(b")");
}
