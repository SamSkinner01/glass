//! Types, constants and function instances.

use crate::{Job, State};
use glass_check::{ConstValue, ItemId, ItemKind, Ty};
use glass_ir::{Const, FieldDef, FnSig, FuncId, FuncKind, HandleKind, Module, PropInput, PropRange, StdType, TypeId, VariantDef};

impl<'c> State<'c> {
    /// The IR type of a concrete checker type. `Never` and unresolved types become `()`.
    pub fn lower_ty(&mut self, m: &mut Module, ty: &Ty) -> TypeId {
        match ty {
            Ty::Unit | Ty::Never | Ty::Error | Ty::Var(_) | Ty::Param(..) => TypeId::UNIT,
            Ty::Bool => TypeId::BOOL,
            Ty::Int => TypeId::INT,
            Ty::Float => TypeId::FLOAT,
            Ty::Char => TypeId::CHAR,
            Ty::String => TypeId::STRING,
            Ty::Bytes => TypeId::BYTES,
            Ty::Range => self.range_ty(m),
            Ty::Tuple(ts) => {
                let ts: Vec<TypeId> = ts.iter().map(|t| self.lower_ty(m, t)).collect();
                m.types.tuple(ts)
            }
            Ty::List(t) => {
                let t = self.lower_ty(m, t);
                m.types.list(t)
            }
            Ty::Set(t) => {
                let t = self.lower_ty(m, t);
                m.types.set(t)
            }
            Ty::Map(k, v) => {
                let k = self.lower_ty(m, k);
                let v = self.lower_ty(m, v);
                m.types.map(k, v)
            }
            Ty::Option(t) => {
                let t = self.lower_ty(m, t);
                m.types.option(t)
            }
            Ty::Result(a, b) => {
                let a = self.lower_ty(m, a);
                let b = self.lower_ty(m, b);
                m.types.result(a, b)
            }
            Ty::Task(t) => {
                let t = self.lower_ty(m, t);
                m.types.task(t)
            }
            Ty::Fn(ft) => {
                let ps: Vec<TypeId> = ft.params.iter().map(|t| self.lower_ty(m, t)).collect();
                let r = self.lower_ty(m, &ft.ret);
                m.types.func(ps, r)
            }
            Ty::Adt(id, args) => self.adt(m, *id, args),
        }
    }

    /// `Range` values are `(start, end, inclusive)` tuples.
    pub fn range_ty(&mut self, m: &mut Module) -> TypeId {
        if let Some(t) = self.range_ty {
            return t;
        }
        let t = m.types.tuple(vec![TypeId::INT, TypeId::INT, TypeId::BOOL]);
        self.range_ty = Some(t);
        t
    }

    fn adt(&mut self, m: &mut Module, id: ItemId, args: &[Ty]) -> TypeId {
        let targs: Vec<TypeId> = args.iter().map(|a| self.lower_ty(m, a)).collect();
        let key = (id, targs.clone());
        if let Some(t) = self.adts.get(&key) {
            return *t;
        }
        let prog = &self.c.program;
        let item = prog.item(id);
        if prog.is_std_item(id) {
            let t = match item.qualified.as_str() {
                "Entry" | "std.prelude.Entry" => m.types.entry(targs[0], targs[1]),
                "std.json.Value" => m.types.std(StdType::JsonValue),
                "std.json.JsonError" => m.types.std(StdType::JsonError),
                "std.fs.FsError" => m.types.std(StdType::FsError),
                "std.csv.CsvError" => m.types.std(StdType::CsvError),
                "std.cli.CliError" => m.types.std(StdType::CliError),
                "std.http.HttpError" => m.types.std(StdType::HttpError),
                "std.net.NetError" => m.types.std(StdType::NetError),
                "std.proc.ProcError" => m.types.std(StdType::ProcError),
                "std.regex.RegexError" => m.types.std(StdType::RegexError),
                "std.proc.Output" => m.types.std(StdType::ProcOutput),
                "std.http.Request" => m.types.std(StdType::HttpRequest),
                "std.http.Response" => m.types.std(StdType::HttpResponse),
                "std.regex.Match" => m.types.std(StdType::RegexMatch),
                "std.sync.Atom" => m.types.atom(targs[0]),
                "std.net.Conn" => m.types.handle(HandleKind::Conn),
                "std.net.Listener" => m.types.handle(HandleKind::Listener),
                "std.http.Server" => m.types.handle(HandleKind::Server),
                "std.time.Instant" => m.types.handle(HandleKind::Instant),
                "std.regex.Regex" => m.types.handle(HandleKind::Regex),
                other => {
                    self.fail(format!("internal error: no IR type for the std type `{other}`"), Some(item.module), item.name_span);
                    TypeId::UNIT
                }
            };
            self.adts.insert(key, t);
            return t;
        }
        // The `///` docs, from the AST (`--help` in `cli.parse` shows them).
        let node = prog.item_ast(id);
        let item_doc = node.and_then(|n| doc_text(&n.docs));
        match &item.kind {
            ItemKind::Struct(s) => {
                let ast_fields = match node.map(|n| &n.kind) {
                    Some(glass_syntax::ast::ItemKind::Struct(sd)) => &sd.fields[..],
                    _ => &[],
                };
                let t = m.types.declare_struct(item.name.clone());
                self.adts.insert(key, t);
                m.types.struct_def_mut(t).args = targs;
                m.types.struct_def_mut(t).doc = item_doc;
                let mut fields = Vec::new();
                for f in &s.fields {
                    let fty = f.ty.subst(args);
                    let ft = self.lower_ty(m, &fty);
                    let mut fd = FieldDef::new(f.name.clone(), ft);
                    if let Some(w) = &f.wire {
                        fd = fd.wire(w.clone());
                    }
                    if let Some(c) = f.default.as_ref().and_then(ir_const) {
                        fd = fd.default(c);
                    }
                    fd.doc = field_doc(ast_fields, &f.name);
                    fields.push(fd);
                }
                m.types.define_struct(t, fields);
                if s.has_invariants {
                    self.declare_invariants(m, id, args, t);
                }
                t
            }
            ItemKind::Enum(e) => {
                let ast_variants = match node.map(|n| &n.kind) {
                    Some(glass_syntax::ast::ItemKind::Enum(ed)) => &ed.variants[..],
                    _ => &[],
                };
                let t = m.types.declare_enum(item.name.clone());
                self.adts.insert(key, t);
                m.types.enum_def_mut(t).args = targs;
                m.types.enum_def_mut(t).doc = item_doc;
                let mut variants = Vec::new();
                for v in &e.variants {
                    let ast_v = ast_variants.iter().find(|a| a.name.name == v.name);
                    let ast_fields = ast_v.and_then(|a| a.fields.as_deref()).unwrap_or(&[]);
                    let mut fields = Vec::new();
                    for f in v.field_list() {
                        let ft = self.lower_ty(m, &f.ty.subst(args));
                        let mut fd = FieldDef::new(f.name.clone(), ft);
                        if let Some(w) = &f.wire {
                            fd = fd.wire(w.clone());
                        }
                        if let Some(c) = f.default.as_ref().and_then(ir_const) {
                            fd = fd.default(c);
                        }
                        fd.doc = field_doc(ast_fields, &f.name);
                        fields.push(fd);
                    }
                    let mut vd = VariantDef::new(v.name.clone(), fields);
                    if let Some(w) = &v.wire {
                        vd = vd.wire(w.clone());
                    }
                    vd.doc = ast_v.and_then(|a| doc_text(&a.docs));
                    variants.push(vd);
                }
                m.types.define_enum(t, variants);
                t
            }
            _ => {
                self.fail(format!("internal error: `{}` isn't a type with values", item.name), Some(item.module), item.name_span);
                TypeId::UNIT
            }
        }
    }

    /// One `fn(T) -> Bool` per invariant clause of a struct instance.
    fn declare_invariants(&mut self, m: &mut Module, id: ItemId, args: &[Ty], ty: TypeId) {
        let prog = &self.c.program;
        let item = prog.item(id);
        let Some(node) = prog.item_ast(id) else { return };
        let glass_syntax::ast::ItemKind::Struct(sd) = &node.kind else { return };
        let file = self.file_of(m, item.module);
        let src = prog.module(item.module).file.clone();
        for (i, clause) in sd.invariants.iter().enumerate() {
            let text = src.slice(clause.span).to_string();
            let name = format!("{}.invariant", self.item_name(id));
            let f = m.declare(FnSig::new(name, vec![("self".into(), ty)], TypeId::BOOL).kind(FuncKind::Contract).at(file, clause.span));
            m.types.add_invariant(ty, text, f);
            self.queue.push_back(Job::Invariant { item: id, subst: args.to_vec(), clause: i, func: f });
        }
    }

    /// The instance of a user function or method for concrete type arguments (impl
    /// generics first), declared on first use.
    pub fn fn_instance(&mut self, m: &mut Module, item: ItemId, type_args: &[Ty]) -> FuncId {
        let targs: Vec<TypeId> = type_args.iter().map(|t| self.lower_ty(m, t)).collect();
        let key = (item, targs.clone());
        if let Some(f) = self.fns.get(&key) {
            return *f;
        }
        let prog = &self.c.program;
        let it = prog.item(item);
        let sig = it.as_fn().expect("a function item");
        let mut params = Vec::new();
        if sig.self_param.is_some() {
            let st = sig.self_ty(prog).map(|t| t.subst(type_args)).unwrap_or(Ty::Unit);
            let t = self.lower_ty(m, &st);
            params.push(("self".to_string(), t));
        }
        for p in &sig.params {
            let t = self.lower_ty(m, &p.ty.subst(type_args));
            params.push((p.name.clone(), t));
        }
        let ret = self.lower_ty(m, &sig.ret.subst(type_args));
        let mut name = self.item_name(item);
        if !targs.is_empty() {
            let shown: Vec<String> = targs.iter().map(|t| m.types.display(*t)).collect();
            name = format!("{name}[{}]", shown.join(", "));
        }
        let file = self.file_of(m, it.module);
        let mut fs = FnSig::new(name, params, ret).at(file, it.name_span);
        if sig.self_param == Some(true) {
            fs = fs.var_self();
        } else if sig.self_param.is_some() {
            fs = fs.kind(FuncKind::Method);
        }
        let f = m.declare(fs);
        self.fns.insert(key, f);
        self.queue.push_back(Job::Fn { item, subst: type_args.to_vec(), func: f });
        f
    }

    /// A std function used as a value (`xs.map(Char.from_code)`): a wrapper that calls the
    /// intrinsic.
    pub fn std_value(&mut self, m: &mut Module, item: ItemId, type_args: &[Ty]) -> FuncId {
        let targs: Vec<TypeId> = type_args.iter().map(|t| self.lower_ty(m, t)).collect();
        let key = (item, targs);
        if let Some(f) = self.std_values.get(&key) {
            return *f;
        }
        let prog = &self.c.program;
        let it = prog.item(item);
        let sig = it.as_fn().expect("a function item");
        let mut params = Vec::new();
        for p in &sig.params {
            let t = self.lower_ty(m, &p.ty.subst(type_args));
            params.push((p.name.clone(), t));
        }
        let ret = self.lower_ty(m, &sig.ret.subst(type_args));
        let f = m.declare(FnSig::new(it.intrinsic_name(), params, ret));
        self.std_values.insert(key, f);
        self.queue.push_back(Job::StdValue { item, func: f });
        f
    }

    /// Declares a test function (and its `requires` filter) and registers it.
    pub fn declare_test(&mut self, m: &mut Module, item: ItemId) {
        let prog = &self.c.program;
        let it = prog.item(item);
        let ItemKind::Test(td) = &it.kind else { return };
        let Some(node) = prog.item_ast(item) else { return };
        let glass_syntax::ast::ItemKind::Test(decl) = &node.kind else { return };
        let file = self.file_of(m, it.module);
        let mut params = Vec::new();
        for (name, ty) in &td.inputs {
            let t = self.lower_ty(m, ty);
            params.push((name.clone(), t));
        }
        let name = format!("test \"{}\"", decl.name);
        let f = m.declare(FnSig::new(name.clone(), params.clone(), TypeId::UNIT).kind(FuncKind::Test).at(file, decl.name_span));
        let requires = if decl.requires.is_empty() {
            None
        } else {
            let span = decl.requires[0].span;
            Some(m.declare(FnSig::new(format!("{name}.requires"), params.clone(), TypeId::BOOL).kind(FuncKind::Contract).at(file, span)))
        };
        if params.is_empty() {
            m.add_test(&decl.name, f);
        } else {
            let body = self.c.body(item);
            let mut inputs = Vec::new();
            for (i, input) in decl.inputs.iter().enumerate() {
                let ty = params[i].1;
                let range = match (&input.range, body) {
                    (Some(r), Some(body)) => {
                        let lo = const_num(self.c, body, &r.start);
                        let hi = const_num(self.c, body, &r.end);
                        match (lo, hi, ty) {
                            (Some(Num::Int(lo)), Some(Num::Int(hi)), TypeId::INT) => Some(PropRange::Int { lo, hi, inclusive: r.inclusive }),
                            (Some(lo), Some(hi), TypeId::FLOAT) => Some(PropRange::Float { lo: lo.as_f64(), hi: hi.as_f64(), inclusive: r.inclusive }),
                            _ => {
                                self.fail("`in a..b` bounds of a property input must be constants", Some(it.module), r.span);
                                None
                            }
                        }
                    }
                    _ => None,
                };
                inputs.push(PropInput { name: params[i].0.clone(), ty, range });
            }
            m.add_property_test(&decl.name, f, inputs, requires);
        }
        self.queue.push_back(Job::Test { item, func: f, requires });
    }
}

/// A field default the IR can record (for decoding), if it is one of the simple constants.
fn ir_const(v: &ConstValue) -> Option<Const> {
    Some(match v {
        ConstValue::Unit => Const::Unit,
        ConstValue::Int(i) => Const::Int(*i),
        ConstValue::Float(f) => Const::Float(*f),
        ConstValue::Bool(b) => Const::Bool(*b),
        ConstValue::Char(c) => Const::Char(*c),
        ConstValue::Str(s) => Const::Str(s.clone()),
        ConstValue::List(xs) if xs.is_empty() => Const::EmptyList,
        ConstValue::Map(xs) if xs.is_empty() => Const::EmptyMap,
        ConstValue::None => Const::None,
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Num {
    Int(i64),
    Float(f64),
}

impl Num {
    fn as_f64(self) -> f64 {
        match self {
            Num::Int(i) => i as f64,
            Num::Float(f) => f,
        }
    }
}

/// The value of a constant numeric expression (property-test range bounds).
pub(crate) fn const_num(c: &glass_check::Checked, body: &glass_check::Body, e: &glass_syntax::ast::Expr) -> Option<Num> {
    use glass_syntax::ast::{BinaryOp, ExprKind, UnaryOp};
    match &e.kind {
        ExprKind::Int { value: Some(v) } => Some(Num::Int(*v as i64)),
        ExprKind::Float { value } => Some(Num::Float(*value)),
        ExprKind::Paren(x) => const_num(c, body, x),
        ExprKind::Unary { op: UnaryOp::Neg, operand } => match &operand.kind {
            ExprKind::Int { value: Some(v) } if *v == 1u64 << 63 => Some(Num::Int(i64::MIN)),
            _ => match const_num(c, body, operand)? {
                Num::Int(i) => i.checked_neg().map(Num::Int),
                Num::Float(f) => Some(Num::Float(-f)),
            },
        },
        ExprKind::Binary { op, lhs, rhs } => {
            let (a, b) = (const_num(c, body, lhs)?, const_num(c, body, rhs)?);
            match (a, b) {
                (Num::Int(a), Num::Int(b)) => match op {
                    BinaryOp::Add => a.checked_add(b).map(Num::Int),
                    BinaryOp::Sub => a.checked_sub(b).map(Num::Int),
                    BinaryOp::Mul => a.checked_mul(b).map(Num::Int),
                    BinaryOp::Div => a.checked_div(b).map(Num::Int),
                    _ => None,
                },
                (Num::Float(a), Num::Float(b)) => match op {
                    BinaryOp::Add => Some(Num::Float(a + b)),
                    BinaryOp::Sub => Some(Num::Float(a - b)),
                    BinaryOp::Mul => Some(Num::Float(a * b)),
                    BinaryOp::Div => Some(Num::Float(a / b)),
                    _ => None,
                },
                _ => None,
            }
        }
        ExprKind::Name(_) | ExprKind::Field { .. } => match body.res.get(&e.id)? {
            glass_check::Res::Const(item) => {
                let it = c.program.item(*item);
                match std_const(&it.qualified) {
                    Some(Const::Int(i)) => Some(Num::Int(i)),
                    Some(Const::Float(f)) => Some(Num::Float(f)),
                    _ => match &it.kind {
                        ItemKind::Const(cd) => match cd.value.as_ref()? {
                            ConstValue::Int(i) => Some(Num::Int(*i)),
                            ConstValue::Float(f) => Some(Num::Float(*f)),
                            _ => None,
                        },
                        _ => None,
                    },
                }
            }
            _ => None,
        },
        _ => None,
    }
}

/// The value of a std constant (they have no value in the listing).
pub(crate) fn std_const(qualified: &str) -> Option<Const> {
    Some(match qualified {
        "Int.MIN" => Const::Int(i64::MIN),
        "Int.MAX" => Const::Int(i64::MAX),
        "Float.INFINITY" => Const::Float(f64::INFINITY),
        "Float.NAN" => Const::Float(f64::NAN),
        "std.math.PI" => Const::Float(std::f64::consts::PI),
        "std.math.E" => Const::Float(std::f64::consts::E),
        _ => return None,
    })
}

/// The text of a `///` doc comment, if it has any.
fn doc_text(d: &Option<glass_syntax::ast::Doc>) -> Option<String> {
    d.as_ref().map(|d| d.text.trim().to_string()).filter(|t| !t.is_empty())
}

/// The doc comment of the field called `name` among a struct's or variant's AST fields.
fn field_doc(fields: &[glass_syntax::ast::FieldDecl], name: &str) -> Option<String> {
    fields.iter().find(|f| f.name.name == name).and_then(|f| doc_text(&f.docs))
}
