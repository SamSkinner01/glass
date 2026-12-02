//! The LLVM-C functions the backend uses, declared by hand for LLVM 22 (the cached
//! `llvm-sys` targets LLVM 23), and the one entry point that turns LLVM IR text into an
//! object file: parse, verify, run the new pass manager's `default<On>` pipeline, and emit
//! with the target machine.

use std::ffi::{c_char, c_void, CStr, CString};
use std::path::Path;
use std::ptr;

type LLVMContextRef = *mut c_void;
type LLVMModuleRef = *mut c_void;
type LLVMMemoryBufferRef = *mut c_void;
type LLVMTargetRef = *mut c_void;
type LLVMTargetMachineRef = *mut c_void;
type LLVMTargetDataRef = *mut c_void;
type LLVMPassBuilderOptionsRef = *mut c_void;
type LLVMErrorRef = *mut c_void;
type LLVMBool = i32;

const LLVM_RETURN_STATUS_ACTION: i32 = 2;
const LLVM_CODEGEN_LEVEL_LESS: i32 = 1;
const LLVM_CODEGEN_LEVEL_AGGRESSIVE: i32 = 3;
const LLVM_RELOC_PIC: i32 = 2;
const LLVM_CODE_MODEL_DEFAULT: i32 = 0;
const LLVM_OBJECT_FILE: i32 = 1;

extern "C" {
    fn LLVMContextCreate() -> LLVMContextRef;
    fn LLVMContextDispose(c: LLVMContextRef);
    fn LLVMCreateMemoryBufferWithMemoryRangeCopy(data: *const c_char, len: usize, name: *const c_char) -> LLVMMemoryBufferRef;
    fn LLVMDisposeMemoryBuffer(b: LLVMMemoryBufferRef);
    fn LLVMParseIRInContext2(c: LLVMContextRef, buf: LLVMMemoryBufferRef, out: *mut LLVMModuleRef, msg: *mut *mut c_char) -> LLVMBool;
    fn LLVMDisposeModule(m: LLVMModuleRef);
    fn LLVMDisposeMessage(m: *mut c_char);
    fn LLVMVerifyModule(m: LLVMModuleRef, action: i32, msg: *mut *mut c_char) -> LLVMBool;
    fn LLVMSetTarget(m: LLVMModuleRef, triple: *const c_char);
    fn LLVMSetDataLayout(m: LLVMModuleRef, dl: *const c_char);
    fn LLVMPrintModuleToString(m: LLVMModuleRef) -> *mut c_char;

    fn LLVMInitializeX86TargetInfo();
    fn LLVMInitializeX86Target();
    fn LLVMInitializeX86TargetMC();
    fn LLVMInitializeX86AsmPrinter();

    fn LLVMGetDefaultTargetTriple() -> *mut c_char;
    fn LLVMGetTargetFromTriple(triple: *const c_char, t: *mut LLVMTargetRef, err: *mut *mut c_char) -> LLVMBool;
    fn LLVMCreateTargetMachine(
        t: LLVMTargetRef,
        triple: *const c_char,
        cpu: *const c_char,
        features: *const c_char,
        level: i32,
        reloc: i32,
        model: i32,
    ) -> LLVMTargetMachineRef;
    fn LLVMDisposeTargetMachine(tm: LLVMTargetMachineRef);
    fn LLVMCreateTargetDataLayout(tm: LLVMTargetMachineRef) -> LLVMTargetDataRef;
    fn LLVMCopyStringRepOfTargetData(td: LLVMTargetDataRef) -> *mut c_char;
    fn LLVMDisposeTargetData(td: LLVMTargetDataRef);
    fn LLVMTargetMachineEmitToFile(tm: LLVMTargetMachineRef, m: LLVMModuleRef, file: *const c_char, kind: i32, err: *mut *mut c_char) -> LLVMBool;
    fn LLVMGetHostCPUName() -> *mut c_char;
    fn LLVMGetHostCPUFeatures() -> *mut c_char;

    fn LLVMCreatePassBuilderOptions() -> LLVMPassBuilderOptionsRef;
    fn LLVMDisposePassBuilderOptions(o: LLVMPassBuilderOptionsRef);
    fn LLVMPassBuilderOptionsSetLoopVectorization(o: LLVMPassBuilderOptionsRef, v: LLVMBool);
    fn LLVMPassBuilderOptionsSetSLPVectorization(o: LLVMPassBuilderOptionsRef, v: LLVMBool);
    fn LLVMPassBuilderOptionsSetLoopUnrolling(o: LLVMPassBuilderOptionsRef, v: LLVMBool);
    fn LLVMRunPasses(m: LLVMModuleRef, passes: *const c_char, tm: LLVMTargetMachineRef, o: LLVMPassBuilderOptionsRef) -> LLVMErrorRef;
    fn LLVMGetErrorMessage(e: LLVMErrorRef) -> *mut c_char;
    fn LLVMDisposeErrorMessage(m: *mut c_char);
}

/// Takes an LLVM-owned message.
unsafe fn take_message(m: *mut c_char) -> String {
    if m.is_null() {
        return String::new();
    }
    let s = CStr::from_ptr(m).to_string_lossy().into_owned();
    LLVMDisposeMessage(m);
    s
}

/// The LLVM version this build links.
pub fn version() -> &'static str {
    env!("GLASS_LLVM_VERSION")
}

/// What to optimize for.
#[derive(Clone, Copy, Debug)]
pub struct EmitOptions {
    /// 1 for dev builds, 3 for release.
    pub opt_level: u8,
    /// Tune for the host CPU instead of generic x86-64 (`GLASS_TARGET_CPU=native`).
    pub native_cpu: bool,
}

/// Parses `ir`, verifies it, optimizes it and writes an object file to `out`. With
/// `dump_optimized`, also returns the optimized IR.
pub fn emit_object(ir: &str, out: &Path, opts: EmitOptions, dump_optimized: bool) -> Result<Option<String>, String> {
    unsafe {
        LLVMInitializeX86TargetInfo();
        LLVMInitializeX86Target();
        LLVMInitializeX86TargetMC();
        LLVMInitializeX86AsmPrinter();

        let ctx = LLVMContextCreate();
        let name = CString::new("glass").expect("no NUL");
        let buf = LLVMCreateMemoryBufferWithMemoryRangeCopy(ir.as_ptr().cast(), ir.len(), name.as_ptr());
        let mut module: LLVMModuleRef = ptr::null_mut();
        let mut msg: *mut c_char = ptr::null_mut();
        let failed = LLVMParseIRInContext2(ctx, buf, &mut module, &mut msg);
        LLVMDisposeMemoryBuffer(buf);
        if failed != 0 {
            let m = take_message(msg);
            LLVMContextDispose(ctx);
            return Err(format!("generated LLVM IR doesn't parse: {m}"));
        }
        let result = emit_module(module, out, opts, dump_optimized);
        LLVMDisposeModule(module);
        LLVMContextDispose(ctx);
        result
    }
}

unsafe fn emit_module(module: LLVMModuleRef, out: &Path, opts: EmitOptions, dump: bool) -> Result<Option<String>, String> {
    let mut msg: *mut c_char = ptr::null_mut();
    if LLVMVerifyModule(module, LLVM_RETURN_STATUS_ACTION, &mut msg) != 0 {
        return Err(format!("generated LLVM IR doesn't verify: {}", take_message(msg)));
    }
    take_message(msg);
    let triple = LLVMGetDefaultTargetTriple();
    let mut target: LLVMTargetRef = ptr::null_mut();
    let mut err: *mut c_char = ptr::null_mut();
    if LLVMGetTargetFromTriple(triple, &mut target, &mut err) != 0 {
        let e = take_message(err);
        LLVMDisposeMessage(triple);
        return Err(format!("no LLVM target for this machine: {e}"));
    }
    let (cpu, features) = if opts.native_cpu {
        (LLVMGetHostCPUName(), LLVMGetHostCPUFeatures())
    } else {
        (ptr::null_mut(), ptr::null_mut())
    };
    let generic = CString::new("x86-64").expect("no NUL");
    let empty = CString::new("").expect("no NUL");
    let level = if opts.opt_level >= 2 { LLVM_CODEGEN_LEVEL_AGGRESSIVE } else { LLVM_CODEGEN_LEVEL_LESS };
    let tm = LLVMCreateTargetMachine(
        target,
        triple,
        if cpu.is_null() { generic.as_ptr() } else { cpu },
        if features.is_null() { empty.as_ptr() } else { features },
        level,
        LLVM_RELOC_PIC,
        LLVM_CODE_MODEL_DEFAULT,
    );
    if !cpu.is_null() {
        LLVMDisposeMessage(cpu);
        LLVMDisposeMessage(features);
    }
    LLVMSetTarget(module, triple);
    LLVMDisposeMessage(triple);
    let td = LLVMCreateTargetDataLayout(tm);
    let dl = LLVMCopyStringRepOfTargetData(td);
    LLVMSetDataLayout(module, dl);
    LLVMDisposeMessage(dl);
    LLVMDisposeTargetData(td);

    let pbo = LLVMCreatePassBuilderOptions();
    let vectorize = opts.opt_level >= 2;
    LLVMPassBuilderOptionsSetLoopVectorization(pbo, vectorize as i32);
    LLVMPassBuilderOptionsSetSLPVectorization(pbo, vectorize as i32);
    LLVMPassBuilderOptionsSetLoopUnrolling(pbo, vectorize as i32);
    let pipeline = CString::new(format!("default<O{}>", opts.opt_level.clamp(0, 3))).expect("no NUL");
    let e = LLVMRunPasses(module, pipeline.as_ptr(), tm, pbo);
    LLVMDisposePassBuilderOptions(pbo);
    if !e.is_null() {
        let m = LLVMGetErrorMessage(e);
        let s = CStr::from_ptr(m).to_string_lossy().into_owned();
        LLVMDisposeErrorMessage(m);
        LLVMDisposeTargetMachine(tm);
        return Err(format!("LLVM optimization failed: {s}"));
    }
    let dumped = if dump { Some(take_message(LLVMPrintModuleToString(module))) } else { None };
    let path = CString::new(out.to_string_lossy().as_bytes()).map_err(|_| "output path contains NUL".to_string())?;
    let mut err: *mut c_char = ptr::null_mut();
    let failed = LLVMTargetMachineEmitToFile(tm, module, path.as_ptr(), LLVM_OBJECT_FILE, &mut err);
    LLVMDisposeTargetMachine(tm);
    if failed != 0 {
        return Err(format!("LLVM couldn't write {}: {}", out.display(), take_message(err)));
    }
    take_message(err);
    Ok(dumped)
}
