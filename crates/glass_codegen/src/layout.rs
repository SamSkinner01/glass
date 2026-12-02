//! How each Glass type is laid out in native code (the table in `glass_rt_native`'s crate
//! docs), and which types need reference counting.
//!
//! * Scalars live in registers; structs and tuples are LLVM structs stored inline
//!   (§9.1 item 3), so `List[Point]` is one contiguous array of points.
//! * An enum is `{i32 tag, [n x iA] payload}`, sized for its largest variant. A variant
//!   whose fields contain the enum itself (directly or through inline structs, tuples and
//!   enums) is **boxed**: its payload is a pointer to a counted block `{i64 rc, fields}`
//!   (§4.2: "recursive fields are stored behind a reference-counted pointer"). One block per
//!   node, so a binary tree costs one allocation per node.
//! * A type is *managed* when it holds anything counted: strings, collections, function
//!   values, boxed variants, or aggregates of those. Unmanaged values need no dup or drop.

use glass_ir::{Type, TypeId, TypeTable};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct Layout {
    /// The LLVM type: `i64`, `{i64, i64}`, `ptr`, `%t12`.
    pub ty: String,
    pub size: u64,
    pub align: u64,
    pub managed: bool,
}

#[derive(Clone, Debug)]
pub struct VariantLayout {
    pub boxed: bool,
    pub fields: Vec<TypeId>,
    /// The payload struct `%tN.vK = type { fields }`.
    pub ty: String,
    /// The box `%tN.bK = type { i64, %tN.vK }` (boxed variants only).
    pub box_ty: String,
}

#[derive(Clone, Debug)]
pub struct EnumLayout {
    pub variants: Vec<VariantLayout>,
}

pub struct Layouts {
    pub types: TypeTable,
    memo: HashMap<TypeId, Layout>,
    enums: HashMap<TypeId, EnumLayout>,
    in_progress: Vec<TypeId>,
    /// Named type definitions to emit, in creation order.
    pub defs: Vec<String>,
    pub error: Option<String>,
}

fn round_up(x: u64, a: u64) -> u64 {
    x.div_ceil(a) * a
}

impl Layouts {
    pub fn new(types: TypeTable) -> Layouts {
        Layouts { types, memo: HashMap::new(), enums: HashMap::new(), in_progress: Vec::new(), defs: Vec::new(), error: None }
    }

    fn scalar(ty: &str, size: u64, managed: bool) -> Layout {
        Layout { ty: ty.into(), size, align: size.min(8), managed }
    }

    /// The layout of `t`. Unsupported types record an error and get a placeholder.
    pub fn get(&mut self, t: TypeId) -> Layout {
        if let Some(l) = self.memo.get(&t) {
            return l.clone();
        }
        if self.in_progress.contains(&t) {
            self.fail(format!("the recursive type `{}` has no enum to box", self.types.display(t)));
            return Layouts::scalar("i8", 1, false);
        }
        self.in_progress.push(t);
        let l = self.compute(t);
        self.in_progress.pop();
        self.memo.insert(t, l.clone());
        l
    }

    pub fn ty(&mut self, t: TypeId) -> String {
        self.get(t).ty
    }

    pub fn managed(&mut self, t: TypeId) -> bool {
        self.get(t).managed
    }

    fn fail(&mut self, msg: String) {
        if self.error.is_none() {
            self.error = Some(msg);
        }
    }

    fn compute(&mut self, t: TypeId) -> Layout {
        match self.types.get(t).clone() {
            Type::Unit => Layouts::scalar("i8", 1, false),
            Type::Bool => Layouts::scalar("i1", 1, false),
            Type::Int => Layouts::scalar("i64", 8, false),
            Type::Float => Layouts::scalar("double", 8, false),
            Type::Char => Layouts::scalar("i32", 4, false),
            Type::String => Layout { ty: "{i64, i64}".into(), size: 16, align: 8, managed: true },
            Type::List(_) | Type::Map(..) | Type::Set(_) => Layouts::scalar("ptr", 8, true),
            Type::Fn { .. } => Layout { ty: "{ptr, ptr}".into(), size: 16, align: 8, managed: true },
            Type::Tuple(fields) => self.aggregate(t, &fields),
            Type::Struct(_) => {
                let fields: Vec<TypeId> = self.types.struct_def(t).fields.iter().map(|f| f.ty).collect();
                self.aggregate(t, &fields)
            }
            Type::Enum(_) => self.enum_layout_of(t),
            // `Bytes` is a list of bytes; `Regex`, `Conn` and `Instant` handles and `Atom`
            // cells are counted runtime objects; a `Task` or a `scope` is owned by its scope.
            Type::Bytes | Type::Handle(_) | Type::Atom(_) => Layouts::scalar("ptr", 8, true),
            Type::Task(_) | Type::Scope => Layouts::scalar("ptr", 8, false),
        }
    }

    /// The byte offset of each field of an inline struct of `fields`.
    pub fn field_offsets(&mut self, fields: &[TypeId]) -> Vec<u64> {
        self.struct_of(fields).4
    }

    fn struct_of(&mut self, fields: &[TypeId]) -> (String, u64, u64, bool, Vec<u64>) {
        let mut off = 0u64;
        let mut align = 1u64;
        let mut managed = false;
        let mut offsets = Vec::new();
        let mut tys = Vec::new();
        for f in fields {
            let l = self.get(*f);
            off = round_up(off, l.align);
            offsets.push(off);
            off += l.size;
            align = align.max(l.align);
            managed |= l.managed;
            tys.push(l.ty);
        }
        (format!("{{{}}}", tys.join(", ")), round_up(off, align), align, managed, offsets)
    }

    fn aggregate(&mut self, t: TypeId, fields: &[TypeId]) -> Layout {
        let (body, size, align, managed, _) = self.struct_of(fields);
        let name = format!("%t{}", t.0);
        self.defs.push(format!("{name} = type {body}"));
        Layout { ty: name, size, align, managed }
    }

    /// Whether `from` contains `target` inline (through structs, tuples and enum payloads).
    fn reaches_inline(&self, from: TypeId, target: TypeId, seen: &mut Vec<TypeId>) -> bool {
        if from == target {
            return true;
        }
        if seen.contains(&from) {
            return false;
        }
        seen.push(from);
        match self.types.get(from) {
            Type::Tuple(fs) => fs.iter().any(|f| self.reaches_inline(*f, target, seen)),
            Type::Struct(_) => {
                let fs: Vec<TypeId> = self.types.struct_def(from).fields.iter().map(|f| f.ty).collect();
                fs.iter().any(|f| self.reaches_inline(*f, target, seen))
            }
            Type::Enum(_) => {
                let d = self.types.enum_def(from);
                let fs: Vec<TypeId> = d.variants.iter().flat_map(|v| v.fields.iter().map(|f| f.ty)).collect();
                fs.iter().any(|f| self.reaches_inline(*f, target, seen))
            }
            _ => false,
        }
    }

    fn enum_layout_of(&mut self, t: TypeId) -> Layout {
        let d = self.types.enum_def(t).clone();
        let name = format!("%t{}", t.0);
        let mut variants = Vec::new();
        let mut psize = 0u64;
        let mut palign = 1u64;
        let mut managed = false;
        for (k, v) in d.variants.iter().enumerate() {
            let fields: Vec<TypeId> = v.fields.iter().map(|f| f.ty).collect();
            let boxed = fields.iter().any(|f| self.reaches_inline(*f, t, &mut Vec::new()));
            let vty = format!("%t{}.v{}", t.0, k);
            let bty = format!("%t{}.b{}", t.0, k);
            if boxed {
                psize = psize.max(8);
                palign = palign.max(8);
                managed = true;
                variants.push(VariantLayout { boxed, fields, ty: vty, box_ty: bty });
            } else {
                let (body, size, align, m, _) = self.struct_of(&fields);
                self.defs.push(format!("{vty} = type {body}"));
                psize = psize.max(size);
                palign = palign.max(align);
                managed |= m;
                variants.push(VariantLayout { boxed, fields, ty: vty, box_ty: bty });
            }
        }
        let elem = match palign {
            8 => "i64",
            4 => "i32",
            2 => "i16",
            _ => "i8",
        };
        let n = psize.div_ceil(palign);
        self.defs.push(format!("{name} = type {{i32, [{n} x {elem}]}}"));
        let off = round_up(4, palign);
        let align = palign.max(4);
        let size = round_up(off + n * palign, align);
        self.enums.insert(t, EnumLayout { variants });
        Layout { ty: name, size, align, managed }
    }

    /// The variant layouts of enum `t` (boxed payload types are defined on first use).
    pub fn enum_layout(&mut self, t: TypeId) -> EnumLayout {
        self.get(t);
        let el = self.enums.get(&t).cloned().expect("enum layout");
        for (k, v) in el.variants.iter().enumerate() {
            if v.boxed && !self.defs.iter().any(|d| d.starts_with(&format!("{} ", v.box_ty))) {
                let (body, ..) = self.struct_of(&v.fields.clone());
                self.defs.push(format!("{} = type {body}", v.ty));
                self.defs.push(format!("{} = type {{i64, {}}}", v.box_ty, v.ty));
                let _ = k;
            }
        }
        el
    }

    /// The size of a boxed variant's block `{i64 rc, fields}`.
    pub fn box_size(&mut self, t: TypeId, k: usize) -> u64 {
        let el = self.enum_layout(t);
        let (_, size, align, _, _) = self.struct_of(&el.variants[k].fields.clone());
        round_up(8 + round_up(size, align.max(1)), 8)
    }
}
