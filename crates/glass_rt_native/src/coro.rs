//! Stackful coroutines (§4.12: "native tasks are stackful coroutines on `mmap`ed stacks
//! with guard pages"): a stack, and a context switch that saves the callee-saved registers
//! on the old stack and resumes the new one.
//!
//! x86-64 only; elsewhere tasks run to completion when they are spawned (no interleaving,
//! the same results).

use std::ptr;

/// Reserved per task stack; pages are committed when touched.
pub const STACK_SIZE: usize = 16 << 20;
/// The stack of a test body (deep recursion in a test behaves much as in `main`).
pub const BIG_STACK_SIZE: usize = 256 << 20;
/// The inaccessible page(s) below each stack: running into them is a stack overflow.
pub const GUARD: usize = 64 << 10;

pub struct Stack {
    /// The start of the mapping (the guard).
    pub base: *mut u8,
    pub size: usize,
}

impl Stack {
    pub fn new(size: usize) -> Option<Stack> {
        unsafe {
            let total = size + GUARD;
            let p = libc::mmap(
                ptr::null_mut(),
                total,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE | libc::MAP_STACK,
                -1,
                0,
            );
            if p == libc::MAP_FAILED {
                return None;
            }
            libc::mprotect(p, GUARD, libc::PROT_NONE);
            Some(Stack { base: p as *mut u8, size: total })
        }
    }

    pub fn top(&self) -> *mut u8 {
        unsafe { self.base.add(self.size) }
    }

    /// The usable range, for the stack-overflow handler: `(guard start, top)`.
    pub fn bounds(&self) -> (usize, usize) {
        (self.base as usize, self.top() as usize)
    }

    /// Gives the touched pages back to the OS, keeping the mapping for reuse.
    pub fn discard(&self) {
        unsafe {
            libc::madvise(self.base.add(GUARD).cast(), self.size - GUARD, libc::MADV_DONTNEED);
        }
    }
}

impl Drop for Stack {
    fn drop(&mut self) {
        unsafe {
            libc::munmap(self.base.cast(), self.size);
        }
    }
}

#[cfg(target_arch = "x86_64")]
mod arch {
    /// Saves the callee-saved registers and the stack pointer to `*save`, then resumes the
    /// context whose stack pointer is `to`.
    #[unsafe(naked)]
    pub unsafe extern "C" fn switch(save: *mut *mut u8, to: *mut u8) {
        core::arch::naked_asm!(
            "push rbp",
            "push rbx",
            "push r12",
            "push r13",
            "push r14",
            "push r15",
            "sub rsp, 8",
            "stmxcsr dword ptr [rsp]",
            "fnstcw word ptr [rsp + 4]",
            "mov [rdi], rsp",
            "mov rsp, rsi",
            "ldmxcsr dword ptr [rsp]",
            "fldcw word ptr [rsp + 4]",
            "add rsp, 8",
            "pop r15",
            "pop r14",
            "pop r13",
            "pop r12",
            "pop rbx",
            "pop rbp",
            "ret",
        )
    }

    /// The first code a coroutine runs: `entry(arg)` with `rbx` = arg and `r12` = entry,
    /// on an aligned stack, with no return address (unwinding stops here).
    #[unsafe(naked)]
    unsafe extern "C" fn trampoline() {
        core::arch::naked_asm!("xor ebp, ebp", "mov rdi, rbx", "and rsp, -16", "push 0", "jmp r12")
    }

    /// A stack pointer that [`switch`] resumes as `entry(arg)` on the stack ending at `top`.
    pub unsafe fn init(top: *mut u8, entry: unsafe extern "C" fn(*mut u8) -> !, arg: *mut u8) -> *mut u8 {
        let mut sp = (top as usize & !15) as *mut u64;
        // The frame `switch` pops: mxcsr/fpcw, r15, r14, r13, r12, rbx, rbp, return address.
        let mut push = |v: u64| {
            sp = sp.sub(1);
            *sp = v;
        };
        push(0);
        push(trampoline as *const () as u64);
        push(0); // rbp
        push(arg as u64); // rbx
        push(entry as *const () as u64); // r12
        push(0); // r13
        push(0); // r14
        push(0); // r15
        // The default MXCSR (all exceptions masked, round to nearest) and x87 control word.
        push(0x0000_037f_0000_1f80);
        sp as *mut u8
    }

    pub const SUPPORTED: bool = true;
}

#[cfg(not(target_arch = "x86_64"))]
mod arch {
    pub unsafe fn switch(_save: *mut *mut u8, _to: *mut u8) {
        unreachable!("coroutines need x86-64")
    }

    pub unsafe fn init(_top: *mut u8, _entry: unsafe extern "C" fn(*mut u8) -> !, _arg: *mut u8) -> *mut u8 {
        std::ptr::null_mut()
    }

    pub const SUPPORTED: bool = false;
}

pub use arch::{init, switch, SUPPORTED};
