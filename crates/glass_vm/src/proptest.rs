//! The test runner: example tests and property tests (generation, edge cases, growing
//! sizes, `in a..b` ranges, `requires` filtering, invariant-respecting structs, shrinking).
//!
//! Everything is driven from Rust with sequential top-level [`Vm::call`]s, and every random
//! choice comes from one generator seeded with `seed ^ hash(test name)`, so a failing seed
//! reproduces the same cases, the same shrinking and the same report.

use crate::report::{Failure, PanicReport};
use crate::show::show_limited;
use crate::value::{MapObj, SetObj, Value};
use crate::vm::Vm;
use glass_diag::{Diagnostic, SourceFile};
use glass_ir::{FuncId, PropRange, TestDef, Type, TypeId, TypeTable};
use glass_runtime::random::Rng;
use std::sync::Arc;

/// Generated cases per property test.
pub const CASES: u32 = 100;
/// `requires` rejections that end a property test with T0003.
pub const MAX_REJECTED: u32 = 1000;
/// Shrinking attempts before reporting the smallest failure found so far.
pub const MAX_SHRINK_STEPS: u32 = 1000;

/// The result of one test.
#[derive(Clone, Debug)]
pub struct TestReport {
    pub name: String,
    pub passed: bool,
    /// Cases run (1 for an example test).
    pub cases: u32,
    /// The seed passed to [`Vm::run_test`] (`glass test --seed N`).
    pub seed: u64,
    /// T0001 (an example test failed), T0002 (a property failed, with the shrunk input) or
    /// T0003 (too many rejected inputs).
    pub failure: Option<Diagnostic>,
    /// The panic behind a T0001/T0002 failure.
    pub panic: Option<Box<PanicReport>>,
    /// For a failed property: the shrunk input, as `name = value` lines.
    pub counterexample: Option<Vec<String>>,
}

/// FNV-1a, to mix a test's name into the seed.
pub fn name_hash(name: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in name.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

enum Gen {
    Ok(Value),
    /// No valid value (an invariant kept failing).
    Reject,
    /// A Glass panic while checking invariants.
    Fail(Failure),
}

/// Whoever runs the code a test calls: the VM, or a native test executable
/// (`glass_rt_native`), which shares this runner so both generate, shrink and report the
/// same cases.
pub trait TestHost {
    /// Calls `f` with `args`: its result, or the failure (a panic or an exit).
    fn call(&mut self, f: FuncId, args: Vec<Value>) -> Result<Value, Failure>;
}

impl TestHost for Vm {
    fn call(&mut self, f: FuncId, args: Vec<Value>) -> Result<Value, Failure> {
        Vm::call(self, f, args)
    }
}

struct Runner<'h, 't, H: TestHost> {
    host: &'h mut H,
    types: &'t TypeTable,
    rng: Rng,
}

impl<H: TestHost> Runner<'_, '_, H> {
    /// Whether every struct inside `v` satisfies its invariants.
    fn valid(&mut self, v: &Value, ty: TypeId) -> Result<bool, Failure> {
        let types = self.types;
        let mut work = vec![(v.clone(), ty)];
        while let Some((v, ty)) = work.pop() {
            match (types.get(ty), &v) {
                (Type::Struct(_), Value::Record(o)) => {
                    let d = types.struct_def(ty);
                    for (x, f) in o.0.iter().zip(d.fields.iter()) {
                        work.push((x.clone(), f.ty));
                    }
                    for inv in &d.invariants {
                        if !self.host.call(inv.func, vec![v.clone()])?.as_bool() {
                            return Ok(false);
                        }
                    }
                }
                (Type::Tuple(es), Value::Record(o)) => {
                    for (x, t) in o.0.iter().zip(es.iter()) {
                        work.push((x.clone(), *t));
                    }
                }
                (Type::List(e), Value::List(o)) => work.extend(o.0.iter().map(|x| (x.clone(), *e))),
                (Type::Set(e), Value::Set(s)) => work.extend(s.iter().map(|x| (x.clone(), *e))),
                (Type::Map(kt, vt), Value::Map(m)) => {
                    for (k, x) in m.iter() {
                        work.push((k.clone(), *kt));
                        work.push((x.clone(), *vt));
                    }
                }
                (Type::Enum(_), Value::Enum(t, Some(p))) => {
                    let d = types.enum_def(ty);
                    for (x, f) in p.0.iter().zip(d.variants[*t as usize].fields.iter()) {
                        work.push((x.clone(), f.ty));
                    }
                }
                _ => {}
            }
        }
        Ok(true)
    }

    fn gen_int(&mut self, size: u32, range: Option<&PropRange>) -> i64 {
        if let Some(PropRange::Int { lo, hi, inclusive }) = range {
            let hi = if *inclusive {
                *hi
            } else {
                hi.saturating_sub(1)
            };
            return self.rng.int(*lo, hi.max(*lo)).unwrap_or(*lo);
        }
        if self.rng.below(20) == 0 {
            return [0, 1, -1, i64::MIN, i64::MAX][self.rng.below(5) as usize];
        }
        let bits = (2 + size * 2).min(62);
        let m = 1i64 << bits;
        self.rng.int(-m, m).unwrap_or(0)
    }

    fn gen_float(&mut self, size: u32, range: Option<&PropRange>) -> f64 {
        if let Some(PropRange::Float { lo, hi, .. }) = range {
            return lo + (hi - lo) * self.rng.float();
        }
        let scale = 10f64.powi((size / 4) as i32);
        (self.rng.float() * 2.0 - 1.0) * scale
    }

    fn gen_char(&mut self) -> char {
        const ODD: [char; 8] = ['é', 'ß', '中', '😀', '\u{0}', '\n', '"', '\u{301}'];
        if self.rng.below(10) == 0 {
            ODD[self.rng.below(ODD.len() as u64) as usize]
        } else {
            (0x20 + self.rng.below(0x5f) as u8) as char
        }
    }

    fn gen(&mut self, ty: TypeId, size: u32, depth: u32, range: Option<&PropRange>) -> Gen {
        let types = self.types;
        let v = match types.get(ty) {
            Type::Unit => Value::Unit,
            Type::Bool => Value::Bool(self.rng.below(2) == 1),
            Type::Int => Value::Int(self.gen_int(size, range)),
            Type::Float => Value::Float(self.gen_float(size, range)),
            Type::Char => Value::Char(self.gen_char()),
            Type::String => {
                let n = self.rng.below(size as u64 + 1) as usize;
                Value::str((0..n).map(|_| self.gen_char()).collect::<String>())
            }
            Type::Bytes => {
                let n = self.rng.below(size as u64 + 1) as usize;
                Value::Bytes(glass_runtime::GlassBytes::from_vec(
                    (0..n).map(|_| self.rng.below(256) as u8).collect(),
                ))
            }
            Type::List(e) => {
                let e = *e;
                let n = self.rng.below(size as u64 + 1) as usize;
                let mut items = Vec::with_capacity(n);
                for _ in 0..n {
                    match self.gen(e, size / 2, depth + 1, None) {
                        Gen::Ok(v) => items.push(v),
                        other => return other,
                    }
                }
                Value::list(items)
            }
            Type::Set(e) => {
                let e = *e;
                let n = self.rng.below(size as u64 + 1) as usize;
                let mut s = SetObj::default();
                for _ in 0..n {
                    match self.gen(e, size / 2, depth + 1, None) {
                        Gen::Ok(v) => {
                            s.insert(v);
                        }
                        other => return other,
                    }
                }
                Value::set(s)
            }
            Type::Map(k, x) => {
                let (k, x) = (*k, *x);
                let n = self.rng.below(size as u64 + 1) as usize;
                let mut m = MapObj::default();
                for _ in 0..n {
                    let key = match self.gen(k, size / 2, depth + 1, None) {
                        Gen::Ok(v) => v,
                        other => return other,
                    };
                    let val = match self.gen(x, size / 2, depth + 1, None) {
                        Gen::Ok(v) => v,
                        other => return other,
                    };
                    m.insert(key, val);
                }
                Value::map(m)
            }
            Type::Tuple(es) => {
                let es = es.clone();
                let mut out = Vec::with_capacity(es.len());
                for t in es {
                    match self.gen(t, size, depth + 1, None) {
                        Gen::Ok(v) => out.push(v),
                        other => return other,
                    }
                }
                Value::record(out)
            }
            Type::Struct(_) => {
                let d = types.struct_def(ty);
                for _attempt in 0..50 {
                    let mut out = Vec::with_capacity(d.fields.len());
                    for f in &d.fields {
                        match self.gen(f.ty, size, depth + 1, None) {
                            Gen::Ok(v) => out.push(v),
                            other => return other,
                        }
                    }
                    let v = Value::record(out);
                    let mut ok = true;
                    for inv in &d.invariants {
                        match self.host.call(inv.func, vec![v.clone()]) {
                            Ok(b) if b.as_bool() => {}
                            Ok(_) => {
                                ok = false;
                                break;
                            }
                            Err(f) => return Gen::Fail(f),
                        }
                    }
                    if ok {
                        return Gen::Ok(v);
                    }
                }
                return Gen::Reject;
            }
            Type::Enum(_) => {
                let d = types.enum_def(ty);
                let n = d.variants.len();
                if n == 0 {
                    return Gen::Reject;
                }
                // Deep or small: prefer variants that don't contain the enum itself.
                let flat: Vec<usize> = (0..n)
                    .filter(|&i| {
                        d.variants[i]
                            .fields
                            .iter()
                            .all(|f| !types.mentions(f.ty, ty))
                    })
                    .collect();
                let vi = if (depth > 3 || size == 0) && !flat.is_empty() {
                    flat[self.rng.below(flat.len() as u64) as usize]
                } else {
                    self.rng.below(n as u64) as usize
                };
                let mut out = Vec::new();
                for f in &d.variants[vi].fields {
                    match self.gen(f.ty, size / 2, depth + 1, None) {
                        Gen::Ok(v) => out.push(v),
                        other => return other,
                    }
                }
                Value::variant(vi as u32, out)
            }
            _ => return Gen::Reject,
        };
        Gen::Ok(v)
    }

    /// Edge cases for one input, tried before random ones.
    fn edges(&mut self, ty: TypeId, range: Option<&PropRange>) -> Vec<Value> {
        let types = self.types;
        match (types.get(ty), range) {
            (Type::Int, Some(PropRange::Int { lo, hi, inclusive })) => {
                let hi = if *inclusive {
                    *hi
                } else {
                    hi.saturating_sub(1)
                };
                let mut v = vec![*lo, hi];
                if *lo < 0 && 0 < hi {
                    v.push(0);
                }
                v.dedup();
                v.into_iter().map(Value::Int).collect()
            }
            (Type::Int, _) => [0, 1, -1, i64::MIN, i64::MAX]
                .into_iter()
                .map(Value::Int)
                .collect(),
            (Type::Float, Some(PropRange::Float { lo, hi, inclusive })) => {
                let mut v = vec![*lo];
                if *inclusive {
                    v.push(*hi);
                }
                if *lo < 0.0 && 0.0 < *hi {
                    v.push(0.0);
                }
                v.into_iter().map(Value::Float).collect()
            }
            (Type::Float, _) => [0.0, 1.0, -1.0, 0.1, 1.0e300]
                .into_iter()
                .map(Value::Float)
                .collect(),
            (Type::Bool, _) => vec![Value::Bool(false), Value::Bool(true)],
            (Type::Char, _) => ['a', ' ', 'é', '😀'].into_iter().map(Value::Char).collect(),
            (Type::String, _) => ["", "a", " ", "é😀\u{0}\n"]
                .into_iter()
                .map(Value::str)
                .collect(),
            (Type::List(_), _) => vec![Value::list(Vec::new())],
            (Type::Set(_), _) => vec![Value::set(SetObj::default())],
            (Type::Map(..), _) => vec![Value::map(MapObj::default())],
            _ => match self.gen(ty, 0, 0, range) {
                Gen::Ok(v) => vec![v],
                _ => Vec::new(),
            },
        }
    }

    /// Smaller candidates for a failing input, simplest first.
    fn shrink(&mut self, v: &Value, ty: TypeId, range: Option<&PropRange>) -> Vec<Value> {
        let types = self.types;
        let mut out = Vec::new();
        match (v, types.get(ty)) {
            (Value::Int(x), _) => {
                let (lo, hi) = match range {
                    Some(PropRange::Int { lo, hi, inclusive }) => (
                        *lo,
                        if *inclusive {
                            *hi
                        } else {
                            hi.saturating_sub(1)
                        },
                    ),
                    _ => (i64::MIN, i64::MAX),
                };
                let target = 0i64.clamp(lo, hi.max(lo));
                if *x != target {
                    out.push(Value::Int(target));
                    let mut d = (*x as i128 - target as i128) / 2;
                    while d != 0 {
                        out.push(Value::Int((*x as i128 - d) as i64));
                        d /= 2;
                    }
                    let step = if *x > target { x - 1 } else { x + 1 };
                    if step != target {
                        out.push(Value::Int(step));
                    }
                }
            }
            (Value::Float(x), _) => {
                let target = match range {
                    Some(PropRange::Float { lo, hi, .. }) => 0f64.clamp(*lo, hi.max(*lo)),
                    _ => 0.0,
                };
                for c in [target, x.trunc(), target + (x - target) / 2.0] {
                    if c != *x && !out.iter().any(|o: &Value| o.as_float() == c) {
                        out.push(Value::Float(c));
                    }
                }
            }
            (Value::Bool(true), _) => out.push(Value::Bool(false)),
            (Value::Char(c), _) if *c != 'a' => out.push(Value::Char('a')),
            (Value::Str(s), _) => {
                let chars: Vec<char> = s.as_str().chars().collect();
                if !chars.is_empty() {
                    out.push(Value::str(""));
                    let half = chars.len() / 2;
                    if half > 0 {
                        out.push(Value::str(chars[..half].iter().collect::<String>()));
                        out.push(Value::str(chars[half..].iter().collect::<String>()));
                    }
                    for i in 0..chars.len().min(16) {
                        let mut c = chars.clone();
                        c.remove(i);
                        out.push(Value::str(c.into_iter().collect::<String>()));
                    }
                    if let Some(i) = chars.iter().position(|&c| c != 'a') {
                        let mut c = chars.clone();
                        c[i] = 'a';
                        out.push(Value::str(c.into_iter().collect::<String>()));
                    }
                }
            }
            (Value::List(o), Type::List(e)) => {
                let e = *e;
                let items = &o.0;
                if !items.is_empty() {
                    out.push(Value::list(Vec::new()));
                    let half = items.len() / 2;
                    if half > 0 {
                        out.push(Value::list(items[..half].to_vec()));
                        out.push(Value::list(items[half..].to_vec()));
                    }
                    for i in 0..items.len().min(16) {
                        let mut c = items.clone();
                        c.remove(i);
                        out.push(Value::list(c));
                    }
                    for i in 0..items.len().min(16) {
                        for s in self.shrink(&items[i], e, None).into_iter().take(3) {
                            let mut c = items.clone();
                            c[i] = s;
                            out.push(Value::list(c));
                        }
                    }
                }
            }
            (Value::Set(s), _) => {
                if !s.is_empty() {
                    out.push(Value::set(SetObj::default()));
                    for i in 0..s.len().min(16) {
                        let mut c = (**s).clone();
                        c.shift_remove_index(i);
                        out.push(Value::set(c));
                    }
                }
            }
            (Value::Map(m), _) => {
                if !m.is_empty() {
                    out.push(Value::map(MapObj::default()));
                    for i in 0..m.len().min(16) {
                        let mut c = (**m).clone();
                        c.shift_remove_index(i);
                        out.push(Value::map(c));
                    }
                }
            }
            (Value::Record(o), Type::Tuple(es)) => {
                let es = es.clone();
                for (i, t) in es.iter().enumerate() {
                    for s in self.shrink(&o.0[i], *t, None).into_iter().take(8) {
                        let mut c = o.0.clone();
                        c[i] = s;
                        out.push(Value::record(c));
                    }
                }
            }
            (Value::Record(o), Type::Struct(_)) => {
                let tys: Vec<TypeId> = types.struct_def(ty).fields.iter().map(|f| f.ty).collect();
                for (i, t) in tys.iter().enumerate() {
                    for s in self.shrink(&o.0[i], *t, None).into_iter().take(8) {
                        let mut c = o.0.clone();
                        c[i] = s;
                        out.push(Value::record(c));
                    }
                }
            }
            (Value::Enum(tag, p), Type::Enum(_)) => {
                let d = types.enum_def(ty);
                // Earlier variants without fields are simpler.
                for (vi, var) in d.variants.iter().enumerate().take(*tag as usize) {
                    if var.fields.is_empty() {
                        out.push(Value::variant(vi as u32, vec![]));
                    }
                }
                // A recursive payload can shrink to one of its own same-typed fields.
                if let Some(p) = p {
                    let ftys: Vec<TypeId> = d.variants[*tag as usize]
                        .fields
                        .iter()
                        .map(|f| f.ty)
                        .collect();
                    for (x, t) in p.0.iter().zip(ftys.iter()) {
                        if *t == ty {
                            out.push(x.clone());
                        }
                    }
                    for (i, t) in ftys.iter().enumerate() {
                        for s in self.shrink(&p.0[i], *t, None).into_iter().take(8) {
                            let mut c = p.0.clone();
                            c[i] = s;
                            out.push(Value::variant(*tag, c));
                        }
                    }
                }
            }
            _ => {}
        }
        out
    }

    /// Runs the property body: `Ok(())` if it passed, `Err` with the failure.
    fn run_case(&mut self, func: FuncId, inputs: &[Value]) -> Result<(), Failure> {
        self.host.call(func, inputs.to_vec()).map(|_| ())
    }

    /// Whether `requires` accepts the inputs.
    fn accepts(&mut self, requires: Option<FuncId>, inputs: &[Value]) -> Result<bool, Failure> {
        match requires {
            None => Ok(true),
            Some(r) => Ok(self.host.call(r, inputs.to_vec())?.as_bool()),
        }
    }
}

impl Vm {
    /// Runs every test (those whose name contains `filter`, if given) with `seed`.
    pub fn run_tests(&mut self, seed: u64, filter: Option<&str>) -> Vec<TestReport> {
        let prog = self.prog.clone();
        let selected: Vec<usize> = (0..prog.module.tests.len())
            .filter(|&i| filter.is_none_or(|f| prog.module.tests[i].name.contains(f)))
            .collect();
        selected
            .into_iter()
            .map(|i| self.run_test(i, seed))
            .collect()
    }

    /// Runs test `index` of the module. The runtime's random generator and the task
    /// scheduler are re-seeded with `seed ^ hash(name)` first, so a seed reproduces exactly.
    pub fn run_test(&mut self, index: usize, seed: u64) -> TestReport {
        let prog = self.prog.clone();
        let test = &prog.module.tests[index];
        let mixed = seed ^ name_hash(&test.name);
        *self.rt.rng() = Rng::from_seed(mixed);
        self.sched.set_seed(Some(mixed));
        self.deadline = self
            .opts
            .test_timeout
            .map(|d| std::time::Instant::now() + d);
        let mut report = TestReport {
            name: test.name.clone(),
            passed: true,
            cases: 0,
            seed,
            failure: None,
            panic: None,
            counterexample: None,
        };
        if test.inputs.is_empty() {
            report.cases = 1;
            if let Err(f) = self.call(test.func, Vec::new()) {
                fail_example(&prog.module.files, &mut report, test, f);
            }
        } else {
            run_property(
                self,
                &prog.module.types,
                &prog.module.files,
                &mut report,
                test,
                mixed,
            );
        }
        self.sched.set_seed(self.opts.sched_seed);
        self.deadline = None;
        report
    }
}

/// Runs test `test` (an example or a property) with `seed` through `host`, exactly as
/// [`Vm::run_test`] does: the same cases, shrinking and report. A host other than the VM
/// (a native test executable) reseeds its own `random` generator with
/// `seed ^ name_hash(&test.name)` first, as the VM does.
pub fn run_test_with<H: TestHost>(
    host: &mut H,
    types: &TypeTable,
    files: &[Arc<SourceFile>],
    test: &TestDef,
    seed: u64,
) -> TestReport {
    let mut report = TestReport {
        name: test.name.clone(),
        passed: true,
        cases: 0,
        seed,
        failure: None,
        panic: None,
        counterexample: None,
    };
    if test.inputs.is_empty() {
        report.cases = 1;
        if let Err(f) = host.call(test.func, Vec::new()) {
            fail_example(files, &mut report, test, f);
        }
    } else {
        run_property(
            host,
            types,
            files,
            &mut report,
            test,
            seed ^ name_hash(&test.name),
        );
    }
    report
}

fn test_location(files: &[Arc<SourceFile>], test: &TestDef, d: Diagnostic) -> Diagnostic {
    match test.file {
        Some(f) => d.at(&files[f.0 as usize], test.span),
        None => d,
    }
}

/// Fills in `report` for an example test that failed with `f`.
pub fn fail_example(
    files: &[Arc<SourceFile>],
    report: &mut TestReport,
    test: &TestDef,
    f: Failure,
) {
    report.passed = false;
    match f {
        Failure::Panic(p) => {
            let code = if p.code == "T0004" { "T0004" } else { "T0001" };
            let mut d = Diagnostic::new(
                code,
                format!("test \"{}\" failed: {}", test.name, p.message),
            );
            d = match &p.file {
                Some(file) => d.at(file, p.span),
                None => test_location(files, test, d),
            };
            if code != "T0004" {
                d = d.note(format!("{}: {}", p.code, p.message));
            }
            for n in &p.notes {
                d = d.note(n.clone());
            }
            if !p.trace.is_empty() {
                d = d.note(format!(
                    "stack trace (innermost first):\n{}",
                    p.trace_text().trim_end()
                ));
            }
            report.failure = Some(d);
            report.panic = Some(p);
        }
        Failure::Exit(c) => {
            let d = Diagnostic::new(
                "T0001",
                format!(
                    "test \"{}\" failed: the program exited with status {c}",
                    test.name
                ),
            );
            report.failure = Some(test_location(files, test, d));
        }
    }
}

/// Runs property test `test` with `seed` (already mixed with the test's name) through `host`.
fn run_property<H: TestHost>(
    host: &mut H,
    types: &TypeTable,
    files: &[Arc<SourceFile>],
    report: &mut TestReport,
    test: &TestDef,
    seed: u64,
) {
    let mut r = Runner {
        host,
        types,
        rng: Rng::from_seed(seed),
    };
    let ninputs = test.inputs.len();
    let edges: Vec<Vec<Value>> = test
        .inputs
        .iter()
        .map(|inp| r.edges(inp.ty, inp.range.as_ref()))
        .collect();
    let nedge = edges.iter().map(Vec::len).max().unwrap_or(0).min(10);
    let mut rejected = 0u32;
    let mut case = 0u32;
    let mut attempt = 0u32;
    while case < CASES {
        attempt += 1;
        // 1. Inputs: edge cases first, then random ones of growing size.
        let mut inputs = Vec::with_capacity(ninputs);
        let mut reject = false;
        if (attempt as usize) <= nedge {
            let k = attempt as usize - 1;
            for e in &edges {
                match e.get(k.min(e.len().saturating_sub(1))) {
                    Some(v) => inputs.push(v.clone()),
                    None => reject = true,
                }
            }
            if !reject {
                for (inp, v) in test.inputs.iter().zip(inputs.iter()) {
                    match r.valid(v, inp.ty) {
                        Ok(true) => {}
                        Ok(false) => reject = true,
                        Err(f) => {
                            return fail_property(
                                types,
                                files,
                                report,
                                test,
                                f,
                                &inputs,
                                &inputs,
                                case + 1,
                            )
                        }
                    }
                }
            }
        } else {
            let size = 1 + (case * 30) / CASES;
            for inp in &test.inputs {
                match r.gen(inp.ty, size, 0, inp.range.as_ref()) {
                    Gen::Ok(v) => inputs.push(v),
                    Gen::Reject => {
                        reject = true;
                        break;
                    }
                    Gen::Fail(f) => {
                        return fail_property(
                            types,
                            files,
                            report,
                            test,
                            f,
                            &inputs,
                            &inputs,
                            case + 1,
                        )
                    }
                }
            }
        }
        // 2. The `requires` filter.
        if !reject {
            match r.accepts(test.requires, &inputs) {
                Ok(ok) => reject = !ok,
                Err(f) => {
                    return fail_property(types, files, report, test, f, &inputs, &inputs, case + 1)
                }
            }
        }
        if reject {
            rejected += 1;
            if rejected >= MAX_REJECTED {
                report.passed = false;
                report.cases = case;
                let d = Diagnostic::new(
                    "T0003",
                    format!(
                        "property \"{}\" rejected {} generated inputs after {case} passing cases",
                        test.name, rejected
                    ),
                )
                .note("bound the inputs with `in a..b` instead of filtering them with `requires`")
                .note(format!("seed: {}", report.seed));
                report.failure = Some(test_location(files, test, d));
                return;
            }
            continue;
        }
        // 3. Run it.
        case += 1;
        if let Err(f) = r.run_case(test.func, &inputs) {
            let original = inputs.clone();
            let (shrunk, f) = r.shrink_failure(test, inputs, f);
            return fail_property(types, files, report, test, f, &original, &shrunk, case);
        }
    }
    report.cases = case;
}

#[allow(clippy::too_many_arguments)]
fn fail_property(
    types: &TypeTable,
    files: &[Arc<SourceFile>],
    report: &mut TestReport,
    test: &TestDef,
    f: Failure,
    original: &[Value],
    shrunk: &[Value],
    cases: u32,
) {
    report.passed = false;
    report.cases = cases;
    let show_inputs = |vals: &[Value]| -> Vec<String> {
        test.inputs
            .iter()
            .zip(vals.iter())
            .map(|(i, v)| format!("{} = {}", i.name, show_limited(types, v, i.ty, 500)))
            .collect()
    };
    let shrunk_lines = show_inputs(shrunk);
    let (msg, panic) = match f {
        Failure::Panic(p) => (p.message.clone(), Some(p)),
        Failure::Exit(c) => (format!("the program exited with status {c}"), None),
    };
    let mut d = Diagnostic::new("T0002", format!("property \"{}\" failed: {msg}", test.name));
    d = match panic
        .as_ref()
        .and_then(|p| p.file.as_ref().map(|f| (f, p.span)))
    {
        Some((file, span)) => d.at(file, span),
        None => test_location(files, test, d),
    };
    d = d.note(format!(
        "counterexample (shrunk): {}",
        shrunk_lines.join(", ")
    ));
    if original != shrunk {
        d = d.note(format!(
            "original input: {}",
            show_inputs(original).join(", ")
        ));
    }
    d = d.note(format!(
        "failed after {cases} cases; rerun with --seed {}",
        report.seed
    ));
    if let Some(p) = &panic {
        d = d.note(format!("{}: {}", p.code, p.message));
        for n in &p.notes {
            d = d.note(n.clone());
        }
    }
    report.failure = Some(d);
    report.panic = panic;
    report.counterexample = Some(shrunk_lines);
}

impl<H: TestHost> Runner<'_, '_, H> {
    /// Greedy shrinking: take the first simpler candidate that still fails, repeat.
    fn shrink_failure(
        &mut self,
        test: &TestDef,
        mut inputs: Vec<Value>,
        mut failure: Failure,
    ) -> (Vec<Value>, Failure) {
        let mut steps = 0u32;
        'outer: loop {
            for j in 0..inputs.len() {
                let (ty, range) = (test.inputs[j].ty, test.inputs[j].range.clone());
                let cands = self.shrink(&inputs[j], ty, range.as_ref());
                for c in cands {
                    steps += 1;
                    if steps > MAX_SHRINK_STEPS {
                        break 'outer;
                    }
                    if !matches!(self.valid(&c, ty), Ok(true)) {
                        continue;
                    }
                    let mut trial = inputs.clone();
                    trial[j] = c;
                    if !matches!(self.accepts(test.requires, &trial), Ok(true)) {
                        continue;
                    }
                    if let Err(f) = self.run_case(test.func, &trial) {
                        inputs = trial;
                        failure = f;
                        continue 'outer;
                    }
                }
            }
            break;
        }
        (inputs, failure)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn name_hash_is_stable() {
        assert_eq!(super::name_hash(""), 0xcbf2_9ce4_8422_2325);
        assert_ne!(super::name_hash("a"), super::name_hash("b"));
    }
}
