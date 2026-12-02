//! The program's type table, the native layout of the types the runtime reflects on, and the
//! property tests, as bytes embedded in every executable (`@glass.reflect`).
//!
//! The native runtime needs them for the type-directed stdlib (`json`, `csv`, `cli`) and for
//! property tests: it rebuilds the [`TypeTable`] with the same ids and converts between
//! native values and `glass_vm` values with the layouts, so it can share the VM's codecs and
//! test runner (ADR-235). This file is compiled into both `glass_codegen` (which encodes)
//! and `glass_rt_native` (which decodes), so the format has one definition.

use glass_ir::{
    BuiltinEnum, BuiltinStruct, Const, EnumDef, EnumId, FieldDef, FileId, FuncId, HandleKind, Invariant, PropInput, PropRange,
    StructDef, StructId, TestDef, Type, TypeId, TypeTable, VariantDef,
};

/// Where a type's parts are in memory (bytes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TyLayout {
    pub size: u32,
    /// Struct and tuple fields.
    pub offsets: Vec<u32>,
    /// Enums: where the payload starts (the tag is an `i32` at offset 0).
    pub payload: u32,
    pub variants: Vec<VarLayout>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct VarLayout {
    /// The payload is a pointer to a counted box `{i64 rc, fields}`.
    pub boxed: bool,
    /// Field offsets from the payload start (inline) or from the box start (boxed).
    pub offsets: Vec<u32>,
    /// The box's size in bytes (boxed only).
    pub box_size: u32,
}

/// What [`decode`] returns.
pub struct Decoded {
    pub types: TypeTable,
    /// Indexed by type id; `None` for types the runtime never reflects on.
    pub layouts: Vec<Option<TyLayout>>,
    pub tests: Vec<TestDef>,
}

struct W(Vec<u8>);

impl W {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn i64(&mut self, v: i64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn f64(&mut self, v: f64) {
        self.0.extend_from_slice(&v.to_bits().to_le_bytes());
    }
    fn bool(&mut self, v: bool) {
        self.u8(v as u8);
    }
    fn str(&mut self, s: &str) {
        self.u32(s.len() as u32);
        self.0.extend_from_slice(s.as_bytes());
    }
    fn opt_str(&mut self, s: &Option<String>) {
        match s {
            Some(s) => {
                self.u8(1);
                self.str(s);
            }
            None => self.u8(0),
        }
    }
    fn ids(&mut self, ids: &[TypeId]) {
        self.u32(ids.len() as u32);
        for t in ids {
            self.u32(t.0);
        }
    }
    fn konst(&mut self, c: &Const) {
        match c {
            Const::Unit => self.u8(0),
            Const::Bool(b) => {
                self.u8(1);
                self.bool(*b);
            }
            Const::Int(i) => {
                self.u8(2);
                self.i64(*i);
            }
            Const::Float(f) => {
                self.u8(3);
                self.f64(*f);
            }
            Const::Char(c) => {
                self.u8(4);
                self.u32(*c as u32);
            }
            Const::Str(s) => {
                self.u8(5);
                self.str(s);
            }
            Const::EmptyList => self.u8(6),
            Const::EmptyMap => self.u8(7),
            Const::EmptySet => self.u8(8),
            Const::None => self.u8(9),
        }
    }
    fn fields(&mut self, fs: &[FieldDef]) {
        self.u32(fs.len() as u32);
        for f in fs {
            self.str(&f.name);
            self.u32(f.ty.0);
            self.opt_str(&f.wire);
            match &f.default {
                Some(c) => {
                    self.u8(1);
                    self.konst(c);
                }
                None => self.u8(0),
            }
            self.opt_str(&f.doc);
        }
    }
    fn u32s(&mut self, v: &[u32]) {
        self.u32(v.len() as u32);
        for x in v {
            self.u32(*x);
        }
    }
}

const BUILTIN_STRUCTS: [BuiltinStruct; 5] =
    [BuiltinStruct::Entry, BuiltinStruct::ProcOutput, BuiltinStruct::HttpRequest, BuiltinStruct::HttpResponse, BuiltinStruct::RegexMatch];
const BUILTIN_ENUMS: [BuiltinEnum; 11] = [
    BuiltinEnum::Option,
    BuiltinEnum::Result,
    BuiltinEnum::JsonValue,
    BuiltinEnum::JsonError,
    BuiltinEnum::FsError,
    BuiltinEnum::CsvError,
    BuiltinEnum::CliError,
    BuiltinEnum::HttpError,
    BuiltinEnum::NetError,
    BuiltinEnum::ProcError,
    BuiltinEnum::RegexError,
];
const HANDLES: [HandleKind; 5] = [HandleKind::Regex, HandleKind::Conn, HandleKind::Instant, HandleKind::Server, HandleKind::Listener];

/// Encodes the whole type table, the layouts of `layouts`' types, and `tests`.
pub fn encode(types: &TypeTable, layouts: &[(TypeId, TyLayout)], tests: &[TestDef]) -> Vec<u8> {
    let mut w = W(Vec::new());
    w.u32(types.len() as u32);
    for i in 0..types.len() {
        match types.get(TypeId(i as u32)) {
            Type::Unit => w.u8(0),
            Type::Bool => w.u8(1),
            Type::Int => w.u8(2),
            Type::Float => w.u8(3),
            Type::Char => w.u8(4),
            Type::String => w.u8(5),
            Type::Bytes => w.u8(6),
            Type::Scope => w.u8(7),
            Type::List(t) => {
                w.u8(8);
                w.u32(t.0);
            }
            Type::Map(k, v) => {
                w.u8(9);
                w.u32(k.0);
                w.u32(v.0);
            }
            Type::Set(t) => {
                w.u8(10);
                w.u32(t.0);
            }
            Type::Tuple(ts) => {
                w.u8(11);
                w.ids(ts);
            }
            Type::Struct(s) => {
                w.u8(12);
                w.u32(s.0);
            }
            Type::Enum(e) => {
                w.u8(13);
                w.u32(e.0);
            }
            Type::Fn { params, ret } => {
                w.u8(14);
                w.ids(params);
                w.u32(ret.0);
            }
            Type::Task(t) => {
                w.u8(15);
                w.u32(t.0);
            }
            Type::Atom(t) => {
                w.u8(16);
                w.u32(t.0);
            }
            Type::Handle(h) => {
                w.u8(17);
                w.u8(HANDLES.iter().position(|x| x == h).unwrap_or(0) as u8);
            }
        }
    }
    w.u32(types.structs.len() as u32);
    for s in &types.structs {
        w.str(&s.name);
        w.ids(&s.args);
        w.fields(&s.fields);
        w.u32(s.invariants.len() as u32);
        for inv in &s.invariants {
            w.str(&inv.clause);
            w.u32(inv.func.0);
        }
        w.opt_str(&s.doc);
        w.u8(s.builtin.and_then(|b| BUILTIN_STRUCTS.iter().position(|x| *x == b)).map_or(255, |p| p as u8));
        w.bool(s.defined);
    }
    w.u32(types.enums.len() as u32);
    for e in &types.enums {
        w.str(&e.name);
        w.ids(&e.args);
        w.u32(e.variants.len() as u32);
        for v in &e.variants {
            w.str(&v.name);
            w.fields(&v.fields);
            w.opt_str(&v.wire);
            w.opt_str(&v.doc);
        }
        w.opt_str(&e.doc);
        w.u8(e.builtin.and_then(|b| BUILTIN_ENUMS.iter().position(|x| *x == b)).map_or(255, |p| p as u8));
        w.bool(e.defined);
    }
    w.u32(layouts.len() as u32);
    for (t, l) in layouts {
        w.u32(t.0);
        w.u32(l.size);
        w.u32s(&l.offsets);
        w.u32(l.payload);
        w.u32(l.variants.len() as u32);
        for v in &l.variants {
            w.bool(v.boxed);
            w.u32s(&v.offsets);
            w.u32(v.box_size);
        }
    }
    w.u32(tests.len() as u32);
    for t in tests {
        w.str(&t.name);
        w.u32(t.func.0);
        w.u32(t.inputs.len() as u32);
        for i in &t.inputs {
            w.str(&i.name);
            w.u32(i.ty.0);
            match &i.range {
                None => w.u8(0),
                Some(PropRange::Int { lo, hi, inclusive }) => {
                    w.u8(1);
                    w.i64(*lo);
                    w.i64(*hi);
                    w.bool(*inclusive);
                }
                Some(PropRange::Float { lo, hi, inclusive }) => {
                    w.u8(2);
                    w.f64(*lo);
                    w.f64(*hi);
                    w.bool(*inclusive);
                }
            }
        }
        w.u32(t.requires.map_or(u32::MAX, |f| f.0));
        w.u32(t.file.map_or(u32::MAX, |f| f.0));
        w.u32(t.span.start);
        w.u32(t.span.end);
    }
    w.0
}

struct R<'a>(&'a [u8], usize);

impl R<'_> {
    fn u8(&mut self) -> u8 {
        let v = self.0[self.1];
        self.1 += 1;
        v
    }
    fn u32(&mut self) -> u32 {
        let v = u32::from_le_bytes(self.0[self.1..self.1 + 4].try_into().expect("4 bytes"));
        self.1 += 4;
        v
    }
    fn i64(&mut self) -> i64 {
        let v = i64::from_le_bytes(self.0[self.1..self.1 + 8].try_into().expect("8 bytes"));
        self.1 += 8;
        v
    }
    fn f64(&mut self) -> f64 {
        f64::from_bits(self.i64() as u64)
    }
    fn bool(&mut self) -> bool {
        self.u8() != 0
    }
    fn str(&mut self) -> String {
        let n = self.u32() as usize;
        let s = String::from_utf8_lossy(&self.0[self.1..self.1 + n]).into_owned();
        self.1 += n;
        s
    }
    fn opt_str(&mut self) -> Option<String> {
        if self.u8() == 1 {
            Some(self.str())
        } else {
            None
        }
    }
    fn ids(&mut self) -> Vec<TypeId> {
        let n = self.u32();
        (0..n).map(|_| TypeId(self.u32())).collect()
    }
    fn konst(&mut self) -> Const {
        match self.u8() {
            0 => Const::Unit,
            1 => Const::Bool(self.bool()),
            2 => Const::Int(self.i64()),
            3 => Const::Float(self.f64()),
            4 => Const::Char(char::from_u32(self.u32()).unwrap_or('\u{fffd}')),
            5 => Const::Str(self.str()),
            6 => Const::EmptyList,
            7 => Const::EmptyMap,
            8 => Const::EmptySet,
            _ => Const::None,
        }
    }
    fn fields(&mut self) -> Vec<FieldDef> {
        let n = self.u32();
        (0..n)
            .map(|_| {
                let name = self.str();
                let ty = TypeId(self.u32());
                let wire = self.opt_str();
                let default = if self.u8() == 1 { Some(self.konst()) } else { None };
                let doc = self.opt_str();
                FieldDef { name, ty, wire, default, doc }
            })
            .collect()
    }
    fn u32s(&mut self) -> Vec<u32> {
        let n = self.u32();
        (0..n).map(|_| self.u32()).collect()
    }
}

/// Rebuilds what [`encode`] wrote. Type ids are the same as in the compiler.
pub fn decode(bytes: &[u8]) -> Decoded {
    let mut r = R(bytes, 0);
    let mut types = TypeTable::new();
    let n = r.u32() as usize;
    for i in 0..n {
        let ty = match r.u8() {
            0 => Type::Unit,
            1 => Type::Bool,
            2 => Type::Int,
            3 => Type::Float,
            4 => Type::Char,
            5 => Type::String,
            6 => Type::Bytes,
            7 => Type::Scope,
            8 => Type::List(TypeId(r.u32())),
            9 => {
                let k = TypeId(r.u32());
                Type::Map(k, TypeId(r.u32()))
            }
            10 => Type::Set(TypeId(r.u32())),
            11 => Type::Tuple(r.ids()),
            12 => Type::Struct(StructId(r.u32())),
            13 => Type::Enum(EnumId(r.u32())),
            14 => {
                let params = r.ids();
                Type::Fn { params, ret: TypeId(r.u32()) }
            }
            15 => Type::Task(TypeId(r.u32())),
            16 => Type::Atom(TypeId(r.u32())),
            _ => Type::Handle(HANDLES[(r.u8() as usize).min(HANDLES.len() - 1)]),
        };
        if i >= types.len() {
            let got = types.intern(ty);
            debug_assert_eq!(got.0 as usize, i);
        }
    }
    let ns = r.u32();
    for _ in 0..ns {
        let name = r.str();
        let args = r.ids();
        let fields = r.fields();
        let ni = r.u32();
        let invariants = (0..ni)
            .map(|_| {
                let clause = r.str();
                Invariant { clause, func: FuncId(r.u32()) }
            })
            .collect();
        let doc = r.opt_str();
        let b = r.u8();
        let builtin = BUILTIN_STRUCTS.get(b as usize).copied();
        let defined = r.bool();
        types.structs.push(StructDef { name, args, fields, invariants, doc, builtin, defined });
    }
    let ne = r.u32();
    for _ in 0..ne {
        let name = r.str();
        let args = r.ids();
        let nv = r.u32();
        let variants = (0..nv)
            .map(|_| {
                let name = r.str();
                let fields = r.fields();
                let wire = r.opt_str();
                let doc = r.opt_str();
                VariantDef { name, fields, wire, doc }
            })
            .collect();
        let doc = r.opt_str();
        let b = r.u8();
        let builtin = BUILTIN_ENUMS.get(b as usize).copied();
        let defined = r.bool();
        types.enums.push(EnumDef { name, args, variants, doc, builtin, defined });
    }
    let mut layouts = vec![None; types.len()];
    let nl = r.u32();
    for _ in 0..nl {
        let t = r.u32() as usize;
        let size = r.u32();
        let offsets = r.u32s();
        let payload = r.u32();
        let nv = r.u32();
        let variants = (0..nv)
            .map(|_| {
                let boxed = r.bool();
                let offsets = r.u32s();
                VarLayout { boxed, offsets, box_size: r.u32() }
            })
            .collect();
        if t < layouts.len() {
            layouts[t] = Some(TyLayout { size, offsets, payload, variants });
        }
    }
    let nt = r.u32();
    let tests = (0..nt)
        .map(|_| {
            let name = r.str();
            let func = FuncId(r.u32());
            let ni = r.u32();
            let inputs = (0..ni)
                .map(|_| {
                    let name = r.str();
                    let ty = TypeId(r.u32());
                    let range = match r.u8() {
                        1 => {
                            let lo = r.i64();
                            let hi = r.i64();
                            Some(PropRange::Int { lo, hi, inclusive: r.bool() })
                        }
                        2 => {
                            let lo = r.f64();
                            let hi = r.f64();
                            Some(PropRange::Float { lo, hi, inclusive: r.bool() })
                        }
                        _ => None,
                    };
                    PropInput { name, ty, range }
                })
                .collect();
            let req = r.u32();
            let file = r.u32();
            let start = r.u32() as usize;
            let end = r.u32() as usize;
            TestDef {
                name,
                func,
                inputs,
                requires: (req != u32::MAX).then_some(FuncId(req)),
                file: (file != u32::MAX).then_some(FileId(file)),
                span: glass_diag::Span::new(start, end),
            }
        })
        .collect();
    Decoded { types, layouts, tests }
}
