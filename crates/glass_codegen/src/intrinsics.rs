//! Stdlib intrinsics in native code: scalar methods inline, collection and string work in
//! the runtime, and higher-order list methods as one-stage chains.

use crate::emit::{tbaa_val, Cg, TBAA_HDR};
use crate::ownership::{FnPlan, Mode};
use glass_ir::*;

impl Cg<'_> {
    fn arg_ty(&mut self, a: &Operand, fallback: TypeId) -> TypeId {
        self.op_ty(a).unwrap_or(fallback)
    }

    /// Borrowed value of argument `a`.
    fn barg(&mut self, plan: &FnPlan, a: &Operand, t: TypeId) -> String {
        self.operand(plan, a, t, Mode::Borrow)
    }

    /// `if cond { Some(then()) } else { None }` of option type `ot`; `then` returns an owned
    /// inner value.
    pub fn opt_if(&mut self, ot: TypeId, cond: &str, then: impl FnOnce(&mut Self) -> String) -> String {
        let inner = self.lay.types.option_inner(ot).unwrap_or(TypeId::UNIT);
        let ty = self.ty(ot);
        let res = self.alloca(&ty);
        self.emit(format!("store {ty} zeroinitializer, ptr {res}"));
        let (lt, le) = (self.label(), self.label());
        self.emit(format!("br i1 {cond}, label %{lt}, label %{le}"));
        self.start(&lt);
        let v = then(self);
        let s = self.some(ot, inner, &v);
        self.emit(format!("store {ty} {s}, ptr {res}"));
        self.emit(format!("br label %{le}"));
        self.start(&le);
        self.val(format!("load {ty}, ptr {res}"))
    }

    /// The tag of the enum value `v`.
    fn tag_of(&mut self, et: TypeId, v: &str) -> String {
        let ty = self.ty(et);
        self.val(format!("extractvalue {ty} {v}, 0"))
    }

    /// Owned copy of field `fi` of variant `k` of the enum value `v`.
    fn payload(&mut self, et: TypeId, v: &str, k: u32, fi: u32) -> String {
        let ty = self.ty(et);
        let p = self.spill(&ty, v);
        let fp = self.variant_field_ptr(et, &p, k, fi, false);
        let ft = self.lay.types.enum_def(et).variants[k as usize].fields[fi as usize].ty;
        let fty = self.ty(ft);
        let x = self.val(format!("load {fty}, ptr {fp}"));
        self.dup_val(ft, &x);
        x
    }

    /// Two-way branch producing a value of type `t` in a stack slot.
    fn branch2(
        &mut self,
        t: TypeId,
        cond: &str,
        yes: impl FnOnce(&mut Self) -> String,
        no: impl FnOnce(&mut Self) -> String,
    ) -> String {
        let ty = self.ty(t);
        let res = self.alloca(&ty);
        let (ly, ln, le) = (self.label(), self.label(), self.label());
        self.emit(format!("br i1 {cond}, label %{ly}, label %{ln}"));
        self.start(&ly);
        let a = yes(self);
        self.emit(format!("store {ty} {a}, ptr {res}"));
        self.emit(format!("br label %{le}"));
        self.start(&ln);
        let b = no(self);
        self.emit(format!("store {ty} {b}, ptr {res}"));
        self.emit(format!("br label %{le}"));
        self.start(&le);
        self.val(format!("load {ty}, ptr {res}"))
    }

    /// The key function of `sorted_by(key)`, when `key` is a literal function with no captures
    /// whose body only reads fields of its parameter and builds tuples of them, as in
    /// `fn(r) => (r.score, r.id)`. Such a key can't panic and has no effects, so computing it
    /// at every comparison, instead of once per element, can't be observed.
    pub(crate) fn projection_key(&self, key: &Operand) -> Option<FuncId> {
        let l = key.local()?;
        let f = self.m.func(self.cur?);
        let mut defs = f.blocks.iter().flat_map(|b| &b.insts).filter(|i| match &i.kind {
            InstKind::Assign(d, _) => *d == l,
            InstKind::CallMut { dst, .. } => *dst == Some(l),
            _ => false,
        });
        let (Some(def), None) = (defs.next(), defs.next()) else { return None };
        let InstKind::Assign(_, Rvalue::Closure(g, caps)) = &def.kind else { return None };
        let gf = self.m.func(*g);
        if !caps.is_empty() || gf.ncaptures != 0 || gf.nparams != 1 || gf.var_self || gf.blocks.len() != 1 {
            return None;
        }
        let b = &gf.blocks[0];
        let plain = b.insts.iter().all(|i| match &i.kind {
            InstKind::Assign(_, Rvalue::Use(_) | Rvalue::Tuple(_)) => true,
            InstKind::Assign(_, Rvalue::Read(p)) => p.proj.iter().all(|s| matches!(s, Proj::Field(_))),
            _ => false,
        });
        (plain && matches!(b.term, Terminator::Return(_))).then_some(*g)
    }

    fn one_stage(&mut self, plan: &FnPlan, src: &Operand, stages: Vec<ChainStage>, sink: ChainSink, t: TypeId) -> String {
        let c = Chain { source: ChainSource::List(src.clone()), stages, sink };
        crate::chain::emit_chain(self, plan, &c, t)
    }

    pub fn intrinsic(&mut self, plan: &FnPlan, i: Intrinsic, a: &[Operand], t: TypeId) -> String {
        use Intrinsic::*;
        let site = self.site();
        match i {
            Print | Eprint => {
                let xt = self.arg_ty(&a[0], TypeId::STRING);
                let v = self.barg(plan, &a[0], xt);
                match (i, self.lay.types.get(xt)) {
                    (Print, Type::String) => self.emit(format!("call void @glass_rt_print_str({{i64, i64}} {v})")),
                    (Print, Type::Int) => self.emit(format!("call void @glass_rt_print_int(i64 {v})")),
                    (Eprint, Type::String) => self.emit(format!("call void @glass_rt_eprint_str({{i64, i64}} {v})")),
                    _ => {
                        let sb = self.new_sb();
                        self.show_val(xt, &sb, &v, true);
                        let f = if i == Print { "glass_rt_sb_print" } else { "glass_rt_sb_eprint" };
                        self.emit(format!("call void @{f}(ptr {sb})"));
                    }
                }
                "0".into()
            }
            Show => {
                let xt = self.arg_ty(&a[0], TypeId::STRING);
                let v = self.barg(plan, &a[0], xt);
                if matches!(self.lay.types.get(xt), Type::String) {
                    self.dup_val(xt, &v);
                    return v;
                }
                let sb = self.new_sb();
                self.show_val(xt, &sb, &v, true);
                self.val(format!("call {{i64, i64}} @glass_rt_sb_finish(ptr {sb})"))
            }
            // ---- String ----
            StrLen => {
                let s = self.barg(plan, &a[0], TypeId::STRING);
                self.val(format!("call i64 @glass_rt_str_len({{i64, i64}} {s})"))
            }
            StrIsEmpty => {
                let s = self.barg(plan, &a[0], TypeId::STRING);
                let w1 = self.val(format!("extractvalue {{i64, i64}} {s}, 1"));
                self.val(format!("icmp eq i64 {w1}, 0"))
            }
            StrChars => {
                let s = self.barg(plan, &a[0], TypeId::STRING);
                self.val(format!("call ptr @glass_rt_str_chars({{i64, i64}} {s})"))
            }
            StrSlice => {
                let s = self.barg(plan, &a[0], TypeId::STRING);
                let x = self.barg(plan, &a[1], TypeId::INT);
                let y = self.barg(plan, &a[2], TypeId::INT);
                self.str_slice(&s, &x, &y, &site)
            }
            StrContains | StrStartsWith | StrEndsWith => {
                let s = self.barg(plan, &a[0], TypeId::STRING);
                let p = self.barg(plan, &a[1], TypeId::STRING);
                let f = match i {
                    StrContains => "glass_rt_str_contains",
                    StrStartsWith => "glass_rt_str_starts_with",
                    _ => "glass_rt_str_ends_with",
                };
                if i == StrContains {
                    return self.str_contains(&s, &p);
                }
                self.val(format!("call zeroext i1 @{f}({{i64, i64}} {s}, {{i64, i64}} {p})"))
            }
            StrIndexOf => {
                let s = self.barg(plan, &a[0], TypeId::STRING);
                let p = self.barg(plan, &a[1], TypeId::STRING);
                let r = self.val(format!("call i64 @glass_rt_str_index_of({{i64, i64}} {s}, {{i64, i64}} {p})"));
                let ok = self.val(format!("icmp sge i64 {r}, 0"));
                self.opt_if(t, &ok, |_| r.clone())
            }
            StrSplit => {
                let s = self.barg(plan, &a[0], TypeId::STRING);
                let p = self.barg(plan, &a[1], TypeId::STRING);
                self.val(format!("call ptr @glass_rt_str_split({{i64, i64}} {s}, {{i64, i64}} {p})"))
            }
            StrSplitCount => {
                let s = self.barg(plan, &a[0], TypeId::STRING);
                let p = self.barg(plan, &a[1], TypeId::STRING);
                self.val(format!("call i64 @glass_rt_str_split_count({{i64, i64}} {s}, {{i64, i64}} {p})"))
            }
            StrSplitWhitespace | StrLines => {
                let s = self.barg(plan, &a[0], TypeId::STRING);
                let f = if i == StrLines { "glass_rt_str_lines" } else { "glass_rt_str_split_whitespace" };
                self.val(format!("call ptr @{f}({{i64, i64}} {s})"))
            }
            StrTrim | StrTrimStart | StrTrimEnd => {
                let s = self.barg(plan, &a[0], TypeId::STRING);
                let w = match i {
                    StrTrim => 0,
                    StrTrimStart => 1,
                    _ => 2,
                };
                self.val(format!("call {{i64, i64}} @glass_rt_str_trim({{i64, i64}} {s}, i32 {w})"))
            }
            StrToUpper | StrToLower => {
                let s = self.barg(plan, &a[0], TypeId::STRING);
                let f = if i == StrToUpper { "glass_rt_str_to_upper" } else { "glass_rt_str_to_lower" };
                self.val(format!("call {{i64, i64}} @{f}({{i64, i64}} {s})"))
            }
            StrReplace => {
                let s = self.barg(plan, &a[0], TypeId::STRING);
                let x = self.barg(plan, &a[1], TypeId::STRING);
                let y = self.barg(plan, &a[2], TypeId::STRING);
                self.val(format!("call {{i64, i64}} @glass_rt_str_replace({{i64, i64}} {s}, {{i64, i64}} {x}, {{i64, i64}} {y})"))
            }
            StrRepeat => {
                let s = self.barg(plan, &a[0], TypeId::STRING);
                let n = self.barg(plan, &a[1], TypeId::INT);
                self.val(format!("call {{i64, i64}} @glass_rt_str_repeat({{i64, i64}} {s}, i64 {n}, ptr {site})"))
            }
            StrPadLeft | StrPadRight => {
                let s = self.barg(plan, &a[0], TypeId::STRING);
                let w = self.barg(plan, &a[1], TypeId::INT);
                let c = self.barg(plan, &a[2], TypeId::CHAR);
                let left = i == StrPadLeft;
                self.val(format!("call {{i64, i64}} @glass_rt_str_pad({{i64, i64}} {s}, i64 {w}, i32 {c}, i1 zeroext {left})"))
            }
            // ---- stdin ----
            IoReadLine => {
                let out = self.alloca("{i64, i64}");
                let ok = self.val(format!("call zeroext i1 @glass_rt_read_line(ptr {out})"));
                self.opt_if(t, &ok, |cg| cg.val(format!("load {{i64, i64}}, ptr {out}")))
            }
            IoReadAll => self.val("call {i64, i64} @glass_rt_read_all()"),
            StrParseInt | StrParseFloat => {
                let s = self.barg(plan, &a[0], TypeId::STRING);
                let (vty, f) = if i == StrParseInt { ("i64", "glass_rt_str_parse_int") } else { ("double", "glass_rt_str_parse_float") };
                let out = self.alloca(vty);
                let ok = self.val(format!("call zeroext i1 @{f}({{i64, i64}} {s}, ptr {out})"));
                self.opt_if(t, &ok, |cg| cg.val(format!("load {vty}, ptr {out}")))
            }
            // ---- Char ----
            CharIsDigit | CharIsAlpha | CharIsAlphanumeric | CharIsWhitespace | CharIsUpper | CharIsLower => {
                let c = self.barg(plan, &a[0], TypeId::CHAR);
                let w = match i {
                    CharIsDigit => 0,
                    CharIsAlpha => 1,
                    CharIsAlphanumeric => 2,
                    CharIsWhitespace => 3,
                    CharIsUpper => 4,
                    _ => 5,
                };
                self.val(format!("call zeroext i1 @glass_rt_char_is(i32 {c}, i32 {w})"))
            }
            CharToUpper | CharToLower => {
                let c = self.barg(plan, &a[0], TypeId::CHAR);
                let f = if i == CharToUpper { "glass_rt_char_to_upper" } else { "glass_rt_char_to_lower" };
                self.val(format!("call i32 @{f}(i32 {c})"))
            }
            CharToDigit => {
                let c = self.barg(plan, &a[0], TypeId::CHAR);
                let r = self.val(format!("call i64 @glass_rt_char_to_digit(i32 {c})"));
                let ok = self.val(format!("icmp sge i64 {r}, 0"));
                self.opt_if(t, &ok, |_| r.clone())
            }
            CharCode => {
                let c = self.barg(plan, &a[0], TypeId::CHAR);
                self.val(format!("zext i32 {c} to i64"))
            }
            CharFromCode => {
                let n = self.barg(plan, &a[0], TypeId::INT);
                let r = self.val(format!("call i64 @glass_rt_char_from_code(i64 {n})"));
                let ok = self.val(format!("icmp sge i64 {r}, 0"));
                self.opt_if(t, &ok, |cg| cg.val(format!("trunc i64 {r} to i32")))
            }
            // ---- Int ----
            IntAbs => {
                let x = self.barg(plan, &a[0], TypeId::INT);
                let bad = self.val(format!("icmp eq i64 {x}, -9223372036854775808"));
                self.int_guard(&bad, 8, &x, "0");
                let n = self.val(format!("sub i64 0, {x}"));
                let neg = self.val(format!("icmp slt i64 {x}, 0"));
                self.val(format!("select i1 {neg}, i64 {n}, i64 {x}"))
            }
            IntMin | IntMax => {
                let x = self.barg(plan, &a[0], TypeId::INT);
                let y = self.barg(plan, &a[1], TypeId::INT);
                let f = if i == IntMin { "llvm.smin.i64" } else { "llvm.smax.i64" };
                self.val(format!("call i64 @{f}(i64 {x}, i64 {y})"))
            }
            IntClamp => {
                let x = self.barg(plan, &a[0], TypeId::INT);
                let lo = self.barg(plan, &a[1], TypeId::INT);
                let hi = self.barg(plan, &a[2], TypeId::INT);
                let bad = self.val(format!("icmp sgt i64 {lo}, {hi}"));
                self.int_guard(&bad, 10, &lo, &hi);
                let m = self.val(format!("call i64 @llvm.smax.i64(i64 {x}, i64 {lo})"));
                self.val(format!("call i64 @llvm.smin.i64(i64 {m}, i64 {hi})"))
            }
            IntPow => {
                let x = self.barg(plan, &a[0], TypeId::INT);
                let y = self.barg(plan, &a[1], TypeId::INT);
                self.val(format!("call i64 @glass_rt_int_pow(i64 {x}, i64 {y}, ptr {site})"))
            }
            IntToFloat => {
                let x = self.barg(plan, &a[0], TypeId::INT);
                self.val(format!("sitofp i64 {x} to double"))
            }
            IntWrappingAdd | IntWrappingSub | IntWrappingMul => {
                let x = self.barg(plan, &a[0], TypeId::INT);
                let y = self.barg(plan, &a[1], TypeId::INT);
                let op = match i {
                    IntWrappingAdd => "add",
                    IntWrappingSub => "sub",
                    _ => "mul",
                };
                self.val(format!("{op} i64 {x}, {y}"))
            }
            // ---- Float ----
            FloatAbs | FloatSqrt | FloatFloor | FloatCeil | FloatRound => {
                let x = self.barg(plan, &a[0], TypeId::FLOAT);
                let f = match i {
                    FloatAbs => "fabs",
                    FloatSqrt => "sqrt",
                    FloatFloor => "floor",
                    FloatCeil => "ceil",
                    _ => "round",
                };
                self.val(format!("call double @llvm.{f}.f64(double {x})"))
            }
            FloatPow | FloatMin | FloatMax | FloatAtan2 => {
                let x = self.barg(plan, &a[0], TypeId::FLOAT);
                let y = self.barg(plan, &a[1], TypeId::FLOAT);
                let f = match i {
                    FloatPow => "glass_rt_float_pow",
                    FloatMin => "glass_rt_float_min",
                    FloatMax => "glass_rt_float_max",
                    _ => "glass_rt_float_atan2",
                };
                self.val(format!("call double @{f}(double {x}, double {y})"))
            }
            FloatClamp => {
                let x = self.barg(plan, &a[0], TypeId::FLOAT);
                let lo = self.barg(plan, &a[1], TypeId::FLOAT);
                let hi = self.barg(plan, &a[2], TypeId::FLOAT);
                self.val(format!("call double @glass_rt_float_clamp(double {x}, double {lo}, double {hi}, ptr {site})"))
            }
            FloatSin | FloatCos | FloatTan | FloatExp | FloatLn | FloatLog10 => {
                let x = self.barg(plan, &a[0], TypeId::FLOAT);
                let w = match i {
                    FloatSin => 0,
                    FloatCos => 1,
                    FloatTan => 2,
                    FloatExp => 3,
                    FloatLn => 4,
                    _ => 5,
                };
                self.val(format!("call double @glass_rt_float_fn(i32 {w}, double {x})"))
            }
            FloatToInt => {
                let x = self.barg(plan, &a[0], TypeId::FLOAT);
                self.val(format!("call i64 @glass_rt_float_to_int(double {x}, ptr {site})"))
            }
            FloatToFixed => {
                let x = self.barg(plan, &a[0], TypeId::FLOAT);
                let d = self.barg(plan, &a[1], TypeId::INT);
                self.val(format!("call {{i64, i64}} @glass_rt_float_to_fixed(double {x}, i64 {d}, ptr {site})"))
            }
            FloatIsNan => {
                let x = self.barg(plan, &a[0], TypeId::FLOAT);
                self.val(format!("fcmp uno double {x}, {x}"))
            }
            FloatIsFinite => {
                let x = self.barg(plan, &a[0], TypeId::FLOAT);
                let ab = self.val(format!("call double @llvm.fabs.f64(double {x})"));
                self.val(format!("fcmp one double {ab}, 0x7FF0000000000000"))
            }
            // ---- List ----
            ListLen | ListIsEmpty => {
                let lt = self.arg_ty(&a[0], t);
                let l = self.barg(plan, &a[0], lt);
                let n = self.list_len(&l);
                if i == ListLen {
                    n
                } else {
                    self.val(format!("icmp eq i64 {n}, 0"))
                }
            }
            ListGet | ListFirst | ListLast => {
                let lt = self.arg_ty(&a[0], t);
                let et = self.lay.types.list_elem(lt).unwrap_or(TypeId::UNIT);
                let l = self.barg(plan, &a[0], lt);
                let n = self.list_len(&l);
                let idx = match i {
                    ListGet => self.barg(plan, &a[1], TypeId::INT),
                    ListFirst => "0".to_string(),
                    _ => self.val(format!("sub i64 {n}, 1")),
                };
                let ok = self.val(format!("icmp ult i64 {idx}, {n}"));
                self.opt_if(t, &ok, |cg| {
                    let p = cg.item_ptr(et, &l, &idx);
                    let ety = cg.ty(et);
                    let x = cg.val(format!("load {ety}, ptr {p}"));
                    cg.dup_val(et, &x);
                    x
                })
            }
            ListSlice => {
                let lt = self.arg_ty(&a[0], t);
                let et = self.lay.types.list_elem(lt).unwrap_or(TypeId::UNIT);
                let l = self.barg(plan, &a[0], lt);
                let x = self.barg(plan, &a[1], TypeId::INT);
                let y = self.barg(plan, &a[2], TypeId::INT);
                let ti = self.ti(et);
                self.val(format!("call ptr @glass_rt_list_slice(ptr {l}, i64 {x}, i64 {y}, ptr {ti}, ptr {site})"))
            }
            ListContains | ListIndexOf => {
                let lt = self.arg_ty(&a[0], t);
                let et = self.lay.types.list_elem(lt).unwrap_or(TypeId::UNIT);
                let l = self.barg(plan, &a[0], lt);
                let x = self.barg(plan, &a[1], et);
                let ety = self.ty(et);
                let xp = self.spill(&ety, &x);
                let ti = self.ti(et);
                let r = self.val(format!("call i64 @glass_rt_list_index_of(ptr {l}, ptr {xp}, ptr {ti})"));
                let ok = self.val(format!("icmp sge i64 {r}, 0"));
                if i == ListContains {
                    ok
                } else {
                    self.opt_if(t, &ok, |_| r.clone())
                }
            }
            ListMap => self.one_stage(plan, &a[0], vec![ChainStage::Map(a[1].clone())], ChainSink::ToList, t),
            ListFilter => self.one_stage(plan, &a[0], vec![ChainStage::Filter(a[1].clone())], ChainSink::ToList, t),
            ListFlatMap => self.one_stage(plan, &a[0], vec![ChainStage::FlatMap(a[1].clone())], ChainSink::ToList, t),
            ListFold => self.one_stage(plan, &a[0], vec![], ChainSink::Fold { init: a[1].clone(), f: a[2].clone() }, t),
            ListAny => self.one_stage(plan, &a[0], vec![], ChainSink::Any(a[1].clone()), t),
            ListAll => self.one_stage(plan, &a[0], vec![], ChainSink::All(a[1].clone()), t),
            ListFind => self.one_stage(plan, &a[0], vec![], ChainSink::Find(a[1].clone()), t),
            ListEnumerate => self.one_stage(plan, &a[0], vec![ChainStage::Enumerate], ChainSink::ToList, t),
            ListZip => self.one_stage(plan, &a[0], vec![ChainStage::Zip(a[1].clone())], ChainSink::ToList, t),
            ListSum => self.one_stage(plan, &a[0], vec![], ChainSink::Sum, t),
            ListSorted | ListReversed | ListUnique | ListTake | ListSkip => {
                let lt = self.arg_ty(&a[0], t);
                let et = self.lay.types.list_elem(lt).unwrap_or(TypeId::UNIT);
                let ti = self.ti(et);
                if i == ListSorted {
                    // Owned: moved if it dies here, so a unique list sorts in place.
                    let l = self.operand(plan, &a[0], lt, Mode::Consume);
                    let slot = self.spill("ptr", &l);
                    let cmp = self.helper(crate::emit::Helper::PCmpTotal, et);
                    self.emit(format!("call void @glass_rt_list_sort(ptr {slot}, ptr {ti}, ptr {cmp})"));
                    return self.val(format!("load ptr, ptr {slot}"));
                }
                let l = self.barg(plan, &a[0], lt);
                match i {
                    ListReversed => self.val(format!("call ptr @glass_rt_list_reversed(ptr {l}, ptr {ti})")),
                    ListUnique => self.val(format!("call ptr @glass_rt_list_unique_items(ptr {l}, ptr {ti})")),
                    _ => {
                        let n = self.barg(plan, &a[1], TypeId::INT);
                        let f = if i == ListTake { "glass_rt_list_take" } else { "glass_rt_list_skip" };
                        self.val(format!("call ptr @{f}(ptr {l}, i64 {n}, ptr {ti})"))
                    }
                }
            }
            ListIsSorted => {
                let lt = self.arg_ty(&a[0], t);
                let et = self.lay.types.list_elem(lt).unwrap_or(TypeId::UNIT);
                let l = self.barg(plan, &a[0], lt);
                let size = self.lay.get(et).size;
                let cmp = self.helper(crate::emit::Helper::PCmpTotal, et);
                self.val(format!("call zeroext i1 @glass_rt_list_is_sorted(ptr {l}, i64 {size}, ptr {cmp})"))
            }
            ListSortedBy if self.projection_key(&a[1]).is_some() => {
                // The key is a projection of the element: compare elements through it, with no
                // array of keys (ADR-256).
                let g = self.projection_key(&a[1]).expect("checked");
                let lt = self.arg_ty(&a[0], t);
                let et = self.lay.types.list_elem(lt).unwrap_or(TypeId::UNIT);
                let l = self.operand(plan, &a[0], lt, Mode::Consume);
                let slot = self.spill("ptr", &l);
                let ti = self.ti(et);
                let site = self.site();
                self.sort_sites.entry(g.0).or_insert(site);
                let cmp = self.helper(crate::emit::Helper::SortBy(g.0), et);
                self.emit(format!("call void @glass_rt_list_sort_by_cmp(ptr {slot}, ptr {ti}, ptr {cmp})"));
                self.val(format!("load ptr, ptr {slot}"))
            }
            ListSortedBy => {
                let lt = self.arg_ty(&a[0], t);
                let et = self.lay.types.list_elem(lt).unwrap_or(TypeId::UNIT);
                let ft = self.arg_ty(&a[1], t);
                let kt = match self.lay.types.get(ft) {
                    Type::Fn { ret, .. } => *ret,
                    _ => TypeId::UNIT,
                };
                let klt = self.lay.types.list(kt);
                let keys = self.one_stage(plan, &a[0], vec![ChainStage::Map(a[1].clone())], ChainSink::ToList, klt);
                // Owned: moved if it dies here, so a unique list sorts in place.
                let l = self.operand(plan, &a[0], lt, Mode::Consume);
                let slot = self.spill("ptr", &l);
                let ti = self.ti(et);
                let kdata = self.item_ptr(kt, &keys, "0");
                let ksize = self.lay.get(kt).size;
                let cmp = self.helper(crate::emit::Helper::PCmpTotal, kt);
                self.emit(format!("call void @glass_rt_list_sort_by_keys(ptr {slot}, ptr {ti}, ptr {kdata}, i64 {ksize}, ptr {cmp})"));
                self.drop_val(klt, &keys);
                self.val(format!("load ptr, ptr {slot}"))
            }
            ListMin | ListMax | ListMinBy | ListMaxBy => self.min_max(plan, i, a, t),
            ListGroupBy => self.group_by(plan, a, t),
            ListJoin => {
                let lt = self.arg_ty(&a[0], t);
                let l = self.barg(plan, &a[0], lt);
                let s = self.barg(plan, &a[1], TypeId::STRING);
                self.val(format!("call {{i64, i64}} @glass_rt_str_join(ptr {l}, {{i64, i64}} {s})"))
            }
            RangeToList => {
                let x = self.barg(plan, &a[0], TypeId::INT);
                let y = self.barg(plan, &a[1], TypeId::INT);
                let inc = self.barg(plan, &a[2], TypeId::BOOL);
                self.val(format!("call ptr @glass_rt_range_to_list(i64 {x}, i64 {y}, i1 zeroext {inc})"))
            }
            // ---- Map ----
            MapFrom => {
                let lt = self.arg_ty(&a[0], t);
                let pt = self.lay.types.list_elem(lt).unwrap_or(TypeId::UNIT);
                let (kt, vt) = self.lay.types.map_parts(t).unwrap_or((TypeId::UNIT, TypeId::UNIT));
                let l = self.barg(plan, &a[0], lt);
                let (tti, kti, vti) = (self.ti(pt), self.ti(kt), self.ti(vt));
                self.val(format!("call ptr @glass_rt_map_from_pairs(ptr {l}, ptr {tti}, ptr {kti}, ptr {vti})"))
            }
            MapLen | MapIsEmpty | SetLen | SetIsEmpty => {
                let mt = self.arg_ty(&a[0], t);
                let m = self.barg(plan, &a[0], mt);
                let n = self.val(format!("call i64 @glass_rt_map_len(ptr {m})"));
                if matches!(i, MapLen | SetLen) {
                    n
                } else {
                    self.val(format!("icmp eq i64 {n}, 0"))
                }
            }
            MapGet if self.fuse_get.is_some() => {
                // `m[k] = m.get(k).unwrap_or(d) ...`: find or insert the slot once.
                let (place, d, bi, j) = self.fuse_get.take().expect("fused get");
                let mt = self.arg_ty(&a[0], t);
                let vt = self.lay.types.map_parts(mt).map_or(TypeId::UNIT, |p| p.1);
                let vty = self.ty(vt);
                let flag = self.alloca("i8");
                self.emit(format!("store i8 0, ptr {flag}"));
                let ptr = self.place_ptr(plan, &place, true, Some(&flag));
                let ins = self.val(format!("load i8, ptr {flag}"));
                let ins1 = self.val(format!("icmp ne i8 {ins}, 0"));
                let (lnew, ldone) = (self.label(), self.label());
                self.emit(format!("br i1 {ins1}, label %{lnew}, label %{ldone}"));
                self.start(&lnew);
                let dv = self.operand(plan, &d, vt, Mode::Borrow);
                self.emit(format!("store {vty} {dv}, ptr {ptr}"));
                self.emit(format!("br label %{ldone}"));
                self.start(&ldone);
                self.fused_store = Some((bi, j, ptr.clone()));
                self.opt_if(t, "true", |cg| cg.val(format!("load {vty}, ptr {ptr}")))
            }
            MapGet | MapContainsKey | SetContains => {
                let mt = self.arg_ty(&a[0], t);
                let (kt, vt) = match self.lay.types.get(mt).clone() {
                    Type::Map(k, v) => (k, v),
                    Type::Set(k) => (k, TypeId::UNIT),
                    _ => (TypeId::UNIT, TypeId::UNIT),
                };
                let m = self.barg(plan, &a[0], mt);
                let k = self.barg(plan, &a[1], kt);
                let kty = self.ty(kt);
                let kp = self.spill(&kty, &k);
                let p = self.val(format!("call ptr @glass_rt_map_find(ptr {m}, ptr {kp})"));
                let found = self.val(format!("icmp ne ptr {p}, null"));
                if i != MapGet {
                    return found;
                }
                self.opt_if(t, &found, |cg| {
                    let vty = cg.ty(vt);
                    let v = cg.val(format!("load {vty}, ptr {p}"));
                    cg.dup_val(vt, &v);
                    v
                })
            }
            MapKeys | MapValues | SetToList => {
                let mt = self.arg_ty(&a[0], t);
                let (kt, vt) = match self.lay.types.get(mt).clone() {
                    Type::Map(k, v) => (k, v),
                    Type::Set(k) => (k, TypeId::UNIT),
                    _ => (TypeId::UNIT, TypeId::UNIT),
                };
                let m = self.barg(plan, &a[0], mt);
                if i == MapValues {
                    let vti = self.ti(vt);
                    self.val(format!("call ptr @glass_rt_map_values(ptr {m}, ptr {vti})"))
                } else {
                    let kti = self.ti(kt);
                    self.val(format!("call ptr @glass_rt_map_keys(ptr {m}, ptr {kti})"))
                }
            }
            MapEntries => {
                let mt = self.arg_ty(&a[0], t);
                let (kt, vt) = self.lay.types.map_parts(mt).unwrap_or((TypeId::UNIT, TypeId::UNIT));
                let et = self.lay.types.list_elem(t).unwrap_or(TypeId::UNIT);
                let m = self.barg(plan, &a[0], mt);
                let (eti, kti, vti) = (self.ti(et), self.ti(kt), self.ti(vt));
                self.val(format!("call ptr @glass_rt_map_entries(ptr {m}, ptr {eti}, ptr {kti}, ptr {vti})"))
            }
            // ---- Set ----
            SetNew => "null".into(),
            SetFrom => {
                let lt = self.arg_ty(&a[0], t);
                let et = self.lay.types.list_elem(lt).unwrap_or(TypeId::UNIT);
                let l = self.barg(plan, &a[0], lt);
                let kti = self.ti(et);
                self.val(format!("call ptr @glass_rt_set_from_list(ptr {l}, ptr {kti})"))
            }
            SetUnion | SetIntersection | SetDifference => {
                let st = self.arg_ty(&a[0], t);
                let et = self.lay.types.set_elem(st).unwrap_or(TypeId::UNIT);
                let x = self.barg(plan, &a[0], st);
                let y = self.barg(plan, &a[1], st);
                let kti = self.ti(et);
                let op = match i {
                    SetUnion => 0,
                    SetIntersection => 1,
                    _ => 2,
                };
                self.val(format!("call ptr @glass_rt_set_op(ptr {x}, ptr {y}, i32 {op}, ptr {kti})"))
            }
            // ---- Option / Result ----
            OptionIsSome | OptionIsNone | ResultIsOk | ResultIsErr => {
                let ot = self.arg_ty(&a[0], t);
                let v = self.barg(plan, &a[0], ot);
                let tag = self.tag_of(ot, &v);
                let want = if matches!(i, OptionIsSome | ResultIsErr) { 1 } else { 0 };
                self.val(format!("icmp eq i32 {tag}, {want}"))
            }
            OptionUnwrapOr | ResultUnwrapOr => {
                let ot = self.arg_ty(&a[0], t);
                let v = self.barg(plan, &a[0], ot);
                let d = self.barg(plan, &a[1], t);
                let tag = self.tag_of(ot, &v);
                let good = if i == OptionUnwrapOr { 1 } else { 0 };
                let ok = self.val(format!("icmp eq i32 {tag}, {good}"));
                self.branch2(t, &ok, |cg| cg.payload(ot, &v, good, 0), |cg| {
                    cg.dup_val(t, &d);
                    d.clone()
                })
            }
            OptionExpect | ResultExpect => {
                let ot = self.arg_ty(&a[0], t);
                let v = self.barg(plan, &a[0], ot);
                let msg = self.barg(plan, &a[1], TypeId::STRING);
                let tag = self.tag_of(ot, &v);
                let good = if i == OptionExpect { 1 } else { 0 };
                let ok = self.val(format!("icmp eq i32 {tag}, {good}"));
                let (lbad, lok) = (self.label(), self.label());
                self.emit(format!("br i1 {ok}, label %{lok}, label %{lbad}, !prof !1"));
                self.start(&lbad);
                if i == OptionExpect {
                    self.emit(format!("call void @glass_rt_panic_expect({{i64, i64}} {msg}, ptr null, ptr {site}, ptr null) noreturn cold"));
                } else {
                    let et = self.lay.types.result_parts(ot).map(|p| p.1).unwrap_or(TypeId::UNIT);
                    let ty = self.ty(ot);
                    let p = self.spill(&ty, &v);
                    let fp = self.variant_field_ptr(ot, &p, 1, 0, false);
                    let sb = self.new_sb();
                    self.show_at(et, &sb, &fp, false);
                    self.emit(format!("call void @glass_rt_panic_expect({{i64, i64}} {msg}, ptr {sb}, ptr {site}, ptr null) noreturn cold"));
                }
                self.emit("unreachable");
                self.start(&lok);
                self.payload(ot, &v, good, 0)
            }
            OptionMap | OptionAndThen => {
                let ot = self.arg_ty(&a[0], t);
                let inner = self.lay.types.option_inner(ot).unwrap_or(TypeId::UNIT);
                let v = self.barg(plan, &a[0], ot);
                let ft = self.arg_ty(&a[1], t);
                let f = self.barg(plan, &a[1], ft);
                let tag = self.tag_of(ot, &v);
                let some = self.val(format!("icmp eq i32 {tag}, 1"));
                if i == OptionMap {
                    self.opt_if(t, &some, |cg| {
                        let x = cg.payload(ot, &v, 1, 0);
                        let ity = cg.ty(inner);
                        let r = cg.call_fn_value(ft, &f, &[(ity, x.clone())]);
                        cg.drop_val(inner, &x);
                        r
                    })
                } else {
                    let rty = self.ty(t);
                    self.branch2(
                        t,
                        &some,
                        |cg| {
                            let x = cg.payload(ot, &v, 1, 0);
                            let ity = cg.ty(inner);
                            let r = cg.call_fn_value(ft, &f, &[(ity, x.clone())]);
                            cg.drop_val(inner, &x);
                            r
                        },
                        |_| {
                            let _ = rty;
                            "zeroinitializer".to_string()
                        },
                    )
                }
            }
            OptionOkOr => {
                let ot = self.arg_ty(&a[0], t);
                let inner = self.lay.types.option_inner(ot).unwrap_or(TypeId::UNIT);
                let et = self.lay.types.result_parts(t).map(|p| p.1).unwrap_or(TypeId::UNIT);
                let v = self.barg(plan, &a[0], ot);
                let e = self.barg(plan, &a[1], et);
                let tag = self.tag_of(ot, &v);
                let some = self.val(format!("icmp eq i32 {tag}, 1"));
                self.branch2(
                    t,
                    &some,
                    |cg| {
                        let x = cg.payload(ot, &v, 1, 0);
                        cg.build_variant(t, 0, &[(inner, x)])
                    },
                    |cg| {
                        cg.dup_val(et, &e);
                        cg.build_variant(t, 1, &[(et, e.clone())])
                    },
                )
            }
            ResultMap | ResultMapErr | ResultAndThen => {
                let rt = self.arg_ty(&a[0], t);
                let (okt, errt) = self.lay.types.result_parts(rt).unwrap_or((TypeId::UNIT, TypeId::UNIT));
                let v = self.barg(plan, &a[0], rt);
                let ft = self.arg_ty(&a[1], t);
                let f = self.barg(plan, &a[1], ft);
                let tag = self.tag_of(rt, &v);
                // The variant the function applies to.
                let (hit, hit_t) = if i == ResultMapErr { (1u32, errt) } else { (0u32, okt) };
                let is_hit = self.val(format!("icmp eq i32 {tag}, {hit}"));
                let (rok, rerr) = self.lay.types.result_parts(t).unwrap_or((TypeId::UNIT, TypeId::UNIT));
                self.branch2(
                    t,
                    &is_hit,
                    |cg| {
                        let x = cg.payload(rt, &v, hit, 0);
                        let xty = cg.ty(hit_t);
                        let r = cg.call_fn_value(ft, &f, &[(xty, x.clone())]);
                        cg.drop_val(hit_t, &x);
                        match i {
                            ResultMap => cg.build_variant(t, 0, &[(rok, r)]),
                            ResultMapErr => cg.build_variant(t, 1, &[(rerr, r)]),
                            _ => r,
                        }
                    },
                    |cg| {
                        let other = 1 - hit;
                        let x = cg.payload(rt, &v, other, 0);
                        let xt = if other == 0 { okt } else { errt };
                        cg.build_variant(t, other, &[(xt, x)])
                    },
                )
            }
            ResultOk => {
                let rt = self.arg_ty(&a[0], t);
                let v = self.barg(plan, &a[0], rt);
                let tag = self.tag_of(rt, &v);
                let ok = self.val(format!("icmp eq i32 {tag}, 0"));
                self.opt_if(t, &ok, |cg| cg.payload(rt, &v, 0, 0))
            }
            other => {
                if let Some(v) = self.stdlib_intrinsic(plan, other, a, t) {
                    return v;
                }
                self.unsupported(format!("`{}`", other.name()));
                "poison".into()
            }
        }
    }

    fn min_max(&mut self, plan: &FnPlan, i: Intrinsic, a: &[Operand], t: TypeId) -> String {
        use Intrinsic::*;
        let lt = self.arg_ty(&a[0], t);
        let et = self.lay.types.list_elem(lt).unwrap_or(TypeId::UNIT);
        let l = self.barg(plan, &a[0], lt);
        let by = matches!(i, ListMinBy | ListMaxBy);
        // Keys: the items themselves, or the key function's results.
        let (keys, kt, klt) = if by {
            let ft = self.arg_ty(&a[1], t);
            let kt = match self.lay.types.get(ft) {
                Type::Fn { ret, .. } => *ret,
                _ => TypeId::UNIT,
            };
            let klt = self.lay.types.list(kt);
            let keys = self.one_stage(plan, &a[0], vec![ChainStage::Map(a[1].clone())], ChainSink::ToList, klt);
            (keys, kt, Some(klt))
        } else {
            (l.clone(), et, None)
        };
        let want = if matches!(i, ListMin | ListMinBy) { "-1" } else { "1" };
        let n = self.list_len(&l);
        let best = self.alloca("i64");
        self.emit(format!("store i64 0, ptr {best}"));
        let idx = self.alloca("i64");
        self.emit(format!("store i64 1, ptr {idx}"));
        let (lh, lb, le) = (self.label(), self.label(), self.label());
        self.emit(format!("br label %{lh}"));
        self.start(&lh);
        let iv = self.val(format!("load i64, ptr {idx}"));
        let more = self.val(format!("icmp slt i64 {iv}, {n}"));
        self.emit(format!("br i1 {more}, label %{lb}, label %{le}"));
        self.start(&lb);
        let bv = self.val(format!("load i64, ptr {best}"));
        let pa = self.item_ptr(kt, &keys, &iv);
        let pb = self.item_ptr(kt, &keys, &bv);
        let c = self.cmp_at(kt, &pa, &pb, true);
        let better = self.val(format!("icmp eq i32 {c}, {want}"));
        let nb = self.val(format!("select i1 {better}, i64 {iv}, i64 {bv}"));
        self.emit(format!("store i64 {nb}, ptr {best}"));
        let i2 = self.val(format!("add i64 {iv}, 1"));
        self.emit(format!("store i64 {i2}, ptr {idx}"));
        self.emit(format!("br label %{lh}"));
        self.start(&le);
        let nonempty = self.val(format!("icmp ne i64 {n}, 0"));
        let r = self.opt_if(t, &nonempty, |cg| {
            let b = cg.val(format!("load i64, ptr {best}"));
            let p = cg.item_ptr(et, &l, &b);
            let ety = cg.ty(et);
            let x = cg.val(format!("load {ety}, ptr {p}"));
            cg.dup_val(et, &x);
            x
        });
        if let Some(klt) = klt {
            self.drop_val(klt, &keys);
        }
        r
    }

    fn group_by(&mut self, plan: &FnPlan, a: &[Operand], t: TypeId) -> String {
        let lt = self.arg_ty(&a[0], t);
        let et = self.lay.types.list_elem(lt).unwrap_or(TypeId::UNIT);
        let ft = self.arg_ty(&a[1], t);
        let kt = match self.lay.types.get(ft) {
            Type::Fn { ret, .. } => *ret,
            _ => TypeId::UNIT,
        };
        let klt = self.lay.types.list(kt);
        let keys = self.one_stage(plan, &a[0], vec![ChainStage::Map(a[1].clone())], ChainSink::ToList, klt);
        let l = self.barg(plan, &a[0], lt);
        let (kti, vti) = (self.ti(kt), self.ti(lt));
        let eti = self.ti(et);
        let ety = self.ty(et);
        let slot = self.alloca("ptr");
        self.emit(format!("store ptr null, ptr {slot}"));
        let flag = self.alloca("i8");
        let n = self.list_len(&l);
        let idx = self.alloca("i64");
        self.emit(format!("store i64 0, ptr {idx}"));
        let (lh, lb, le) = (self.label(), self.label(), self.label());
        self.emit(format!("br label %{lh}"));
        self.start(&lh);
        let iv = self.val(format!("load i64, ptr {idx}"));
        let more = self.val(format!("icmp slt i64 {iv}, {n}"));
        self.emit(format!("br i1 {more}, label %{lb}, label %{le}"));
        self.start(&lb);
        let kp = self.item_ptr(kt, &keys, &iv);
        let vp = self.val(format!(
            "call ptr @glass_rt_map_slot(ptr {slot}, ptr {kp}, i1 zeroext true, ptr {flag}, ptr {kti}, ptr {vti}, ptr null)"
        ));
        let ins = self.val(format!("load i8, ptr {flag}"));
        let ins1 = self.val(format!("icmp ne i8 {ins}, 0"));
        let (lnew, lpush) = (self.label(), self.label());
        self.emit(format!("br i1 {ins1}, label %{lnew}, label %{lpush}"));
        self.start(&lnew);
        self.emit(format!("store ptr @glass_rt_empty_list, ptr {vp}"));
        self.emit(format!("br label %{lpush}"));
        self.start(&lpush);
        let xp = self.item_ptr(et, &l, &iv);
        let x = self.val(format!("load {ety}, ptr {xp}"));
        self.dup_val(et, &x);
        self.emit(format!("call void @glass_rt_list_reserve(ptr {vp}, i64 1, ptr {eti})"));
        self.push_unchecked(et, &vp, &x);
        let i2 = self.val(format!("add i64 {iv}, 1"));
        self.emit(format!("store i64 {i2}, ptr {idx}"));
        self.emit(format!("br label %{lh}"));
        self.start(&le);
        self.drop_val(klt, &keys);
        self.val(format!("load ptr, ptr {slot}"))
    }

    /// Appends `x` to the unique list in `slot` that has room.
    pub fn push_unchecked(&mut self, et: TypeId, slot: &str, x: &str) {
        let l = self.val(format!("load ptr, ptr {slot}{}", tbaa_val("ptr")));
        let n = self.list_len(&l);
        let p = self.item_ptr(et, &l, &n);
        let ety = self.ty(et);
        self.emit(format!("store {ety} {x}, ptr {p}{}", tbaa_val(&ety)));
        let n2 = self.val(format!("add i64 {n}, 1"));
        let lp = self.val(format!("getelementptr inbounds i64, ptr {l}, i64 1"));
        self.emit(format!("store i64 {n2}, ptr {lp}{TBAA_HDR}"));
    }

    /// Appends the owned `x` to the list in `slot` (copy-on-write, growth).
    pub fn push(&mut self, et: TypeId, slot: &str, x: &str) {
        let l = self.val(format!("load ptr, ptr {slot}{}", tbaa_val("ptr")));
        let rc = self.val(format!("load i64, ptr {l}{TBAA_HDR}"));
        let n = self.list_len(&l);
        let cp = self.val(format!("getelementptr inbounds i64, ptr {l}, i64 2"));
        let cap = self.val(format!("load i64, ptr {cp}{TBAA_HDR}"));
        let shared = self.val(format!("icmp ne i64 {rc}, 1"));
        let full = self.val(format!("icmp eq i64 {n}, {cap}"));
        let slow = self.val(format!("or i1 {shared}, {full}"));
        let (ls, lf) = (self.label(), self.label());
        self.emit(format!("br i1 {slow}, label %{ls}, label %{lf}, !prof !0"));
        self.start(&ls);
        let ti = self.ti(et);
        let tmp = self.tmp_slot(slot);
        self.emit(format!("call void @glass_rt_list_reserve(ptr {tmp}, i64 1, ptr {ti})"));
        self.slot_back(&tmp, slot);
        // As in `list_make_unique`: the list is now unique with the same length.
        let nl = self.val(format!("load ptr, ptr {tmp}"));
        self.emit(format!("store i64 1, ptr {nl}{TBAA_HDR}"));
        let lp = self.val(format!("getelementptr inbounds i64, ptr {nl}, i64 1"));
        self.emit(format!("store i64 {n}, ptr {lp}{TBAA_HDR}"));
        self.emit(format!("br label %{lf}"));
        self.start(&lf);
        self.push_unchecked(et, slot, x);
    }

    /// A mutating intrinsic on a place.
    pub fn call_mut_intrinsic(&mut self, plan: &FnPlan, i: Intrinsic, place: &Place, a: &[Operand], rt: TypeId) -> String {
        use Intrinsic::*;
        let f = self.m.func(self.cur.expect("fn"));
        let pt = crate::emit::place_type(&self.lay.types, f, place);
        let site = self.site();
        match i {
            ListPush => {
                let et = self.lay.types.list_elem(pt).unwrap_or(TypeId::UNIT);
                let x = self.operand(plan, &a[0], et, Mode::Consume);
                let slot = self.place_ptr(plan, place, true, None);
                self.push(et, &slot, &x);
                "0".into()
            }
            ListPop => {
                let et = self.lay.types.list_elem(pt).unwrap_or(TypeId::UNIT);
                let slot = self.place_ptr(plan, place, true, None);
                let ety = self.ty(et);
                let out = self.alloca(&ety);
                let ti = self.ti(et);
                let tmp = self.tmp_slot(&slot);
                let ok = self.val(format!("call zeroext i1 @glass_rt_list_pop(ptr {tmp}, ptr {out}, ptr {ti})"));
                self.slot_back(&tmp, &slot);
                let ot = if rt == TypeId::UNIT { self.lay.types.option(et) } else { rt };
                self.opt_if(ot, &ok, |cg| cg.val(format!("load {ety}, ptr {out}")))
            }
            ListInsert => {
                let et = self.lay.types.list_elem(pt).unwrap_or(TypeId::UNIT);
                let at = self.operand(plan, &a[0], TypeId::INT, Mode::Borrow);
                let x = self.operand(plan, &a[1], et, Mode::Consume);
                let slot = self.place_ptr(plan, place, true, None);
                let ety = self.ty(et);
                let xp = self.spill(&ety, &x);
                let ti = self.ti(et);
                let tmp = self.tmp_slot(&slot);
                self.emit(format!("call void @glass_rt_list_insert(ptr {tmp}, i64 {at}, ptr {xp}, ptr {ti}, ptr {site})"));
                self.slot_back(&tmp, &slot);
                "0".into()
            }
            ListRemoveAt => {
                let et = self.lay.types.list_elem(pt).unwrap_or(TypeId::UNIT);
                let at = self.operand(plan, &a[0], TypeId::INT, Mode::Borrow);
                let slot = self.place_ptr(plan, place, true, None);
                let ti = self.ti(et);
                let tmp = self.tmp_slot(&slot);
                self.emit(format!("call void @glass_rt_list_remove_at(ptr {tmp}, i64 {at}, ptr {ti}, ptr {site})"));
                self.slot_back(&tmp, &slot);
                "0".into()
            }
            ListClear => {
                let et = self.lay.types.list_elem(pt).unwrap_or(TypeId::UNIT);
                let slot = self.place_ptr(plan, place, true, None);
                let ti = self.ti(et);
                let tmp = self.tmp_slot(&slot);
                self.emit(format!("call void @glass_rt_list_clear(ptr {tmp}, ptr {ti})"));
                self.slot_back(&tmp, &slot);
                "0".into()
            }
            MapUpdate => {
                let (kt, vt) = self.lay.types.map_parts(pt).unwrap_or((TypeId::UNIT, TypeId::UNIT));
                let k = self.operand(plan, &a[0], kt, Mode::Borrow);
                let d = self.operand(plan, &a[1], vt, Mode::Consume);
                let ft = self.arg_ty(&a[2], TypeId::UNIT);
                let fv = self.operand(plan, &a[2], ft, Mode::Borrow);
                let slot = self.place_ptr(plan, place, true, None);
                let kty = self.ty(kt);
                let kp = self.spill(&kty, &k);
                let (kti, vti) = (self.ti(kt), self.ti(vt));
                let flag = self.alloca("i8");
                let tmp = self.tmp_slot(&slot);
                let vp = self.val(format!(
                    "call ptr @glass_rt_map_slot(ptr {tmp}, ptr {kp}, i1 zeroext true, ptr {flag}, ptr {kti}, ptr {vti}, ptr {site})"
                ));
                self.slot_back(&tmp, &slot);
                let vty = self.ty(vt);
                let ins = self.val(format!("load i8, ptr {flag}"));
                let ins1 = self.val(format!("icmp ne i8 {ins}, 0"));
                let (lnew, lold, lgo) = (self.label(), self.label(), self.label());
                self.emit(format!("br i1 {ins1}, label %{lnew}, label %{lold}"));
                self.start(&lnew);
                self.emit(format!("store {vty} {d}, ptr {vp}"));
                self.emit(format!("br label %{lgo}"));
                self.start(&lold);
                self.drop_val(vt, &d);
                self.emit(format!("br label %{lgo}"));
                self.start(&lgo);
                let old = self.val(format!("load {vty}, ptr {vp}"));
                let new = self.call_fn_value(ft, &fv, &[(vty.clone(), old.clone())]);
                self.drop_val(vt, &old);
                // The call may not have touched the map (closures can't), so `vp` is valid.
                self.emit(format!("store {vty} {new}, ptr {vp}"));
                "0".into()
            }
            MapRemove | SetRemove | SetInsert => {
                let (kt, vt) = match self.lay.types.get(pt).clone() {
                    Type::Map(k, v) => (k, v),
                    Type::Set(k) => (k, TypeId::UNIT),
                    _ => (TypeId::UNIT, TypeId::UNIT),
                };
                let k = self.operand(plan, &a[0], kt, Mode::Borrow);
                let slot = self.place_ptr(plan, place, true, None);
                let kty = self.ty(kt);
                let kp = self.spill(&kty, &k);
                let kti = self.ti(kt);
                let tmp = self.tmp_slot(&slot);
                match i {
                    MapRemove => {
                        let vti = self.ti(vt);
                        self.emit(format!("call void @glass_rt_map_remove(ptr {tmp}, ptr {kp}, ptr {kti}, ptr {vti})"));
                    }
                    SetRemove => self.emit(format!("call void @glass_rt_set_remove(ptr {tmp}, ptr {kp}, ptr {kti})")),
                    _ => self.emit(format!("call void @glass_rt_set_insert(ptr {tmp}, ptr {kp}, ptr {kti})")),
                }
                self.slot_back(&tmp, &slot);
                "0".into()
            }
            MapClear | SetClear => {
                let slot = self.place_ptr(plan, place, true, None);
                let tmp = self.tmp_slot(&slot);
                self.emit(format!("call void @glass_rt_map_clear(ptr {tmp})"));
                self.slot_back(&tmp, &slot);
                "0".into()
            }
            other => {
                if let Some(v) = self.bytes_call_mut(plan, other, place, a) {
                    return v;
                }
                self.unsupported(format!("`{}`", other.name()));
                "poison".into()
            }
        }
    }
}
