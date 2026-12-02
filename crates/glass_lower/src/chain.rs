//! Fusion of collection chains (PROMPT.md §6): `xs.map(f).filter(g).take(n).sum()` becomes
//! one [`glass_ir::Chain`] that runs element by element, so `[1, 0].map(fn(x) => 100 / x)
//! .take(1)` is `[100]`. A run is fused only when every function in it is pure; otherwise
//! each call runs eagerly, in order.

use crate::expr::strip;
use crate::func::FnCx;
use glass_check::{Callee, Ty};
use glass_ir::{Chain, ChainSink, ChainSource, ChainStage, Operand};
use glass_syntax::ast::{Expr, ExprKind};

const STAGES: &[&str] = &["map", "filter", "flat_map", "enumerate", "zip", "take", "skip"];
const SINKS: &[&str] = &["any", "all", "find", "first", "fold", "sum", "len"];

impl<'a, 'c, 'm> FnCx<'a, 'c, 'm> {
    /// `e`'s intrinsic name when it is a call of a std method (`List.map`), and its receiver.
    fn std_method(&self, e: &'c Expr) -> Option<(String, &'c Expr)> {
        let ExprKind::MethodCall { receiver, .. } = &e.kind else { return None };
        let info = self.body.calls.get(&e.id)?;
        let Callee::Fn(item) = info.callee else { return None };
        info.receiver.as_ref()?;
        let prog = &self.st.c.program;
        if !prog.is_std_item(item) {
            return None;
        }
        Some((prog.item(item).intrinsic_name(), receiver))
    }

    /// Whether every function-typed argument of the call is pure.
    fn pure_args(&self, e: &'c Expr) -> bool {
        Self::ast_args(e).iter().all(|a| match self.body.expr_ty(a.value.id) {
            Ty::Fn(ft) => ft.effects.set.user().is_empty() && ft.effects.vars.is_empty(),
            _ => true,
        })
    }

    /// `s.split(sep).len()` counts the parts without building them
    /// ([`glass_ir::Intrinsic::StrSplitCount`]). The list is a temporary nothing else can
    /// see, and `s` and `sep` are evaluated in the same order, so only the allocation goes.
    /// Not inside `assert`, which shows each subexpression's value when it fails.
    pub fn try_split_count(&mut self, e: &'c Expr) -> Option<Operand> {
        if !self.parts.is_empty() {
            return None;
        }
        let (name, recv) = self.std_method(e)?;
        if name != "List.len" {
            return None;
        }
        let (inner, s) = self.std_method(recv)?;
        if inner != "String.split" {
            return None;
        }
        let [sep] = &Self::ast_args(strip(recv))[..] else { return None };
        let s = self.expr(s);
        let sep = self.expr(&sep.value);
        self.b.at(e.span);
        Some(Operand::Move(self.b.intrinsic_typed(glass_ir::Intrinsic::StrSplitCount, vec![s, sep], glass_ir::TypeId::INT)))
    }

    /// Lowers `e` as a fused chain, if it ends one worth fusing.
    pub fn try_chain(&mut self, e: &'c Expr) -> Option<Operand> {
        if !self.parts.is_empty() {
            return None;
        }
        let (name, recv) = self.std_method(e)?;
        let method = name.strip_prefix("List.")?;
        let sink = SINKS.contains(&method);
        if !sink && !STAGES.contains(&method) {
            return None;
        }
        // Outermost call first.
        let mut calls: Vec<(&'c Expr, String)> = vec![(e, method.to_string())];
        let mut cur = recv;
        while let Some((n, r)) = self.std_method(cur) {
            match n.strip_prefix("List.") {
                Some(m) if STAGES.contains(&m) => {
                    calls.push((cur, m.to_string()));
                    cur = r;
                }
                _ => break,
            }
        }
        // `(a..b).to_list()` as the source.
        let range_src = match self.std_method(cur) {
            Some((n, r)) if n == "Range.to_list" && matches!(strip(r).kind, ExprKind::Range { .. }) => Some(strip(r)),
            _ => None,
        };
        if calls.len() < 2 && range_src.is_none() {
            return None;
        }
        if !calls.iter().all(|(c, _)| self.pure_args(c)) {
            return None;
        }
        calls.reverse();
        let source = match range_src {
            Some(r) => {
                let ExprKind::Range { start, end, inclusive } = &r.kind else { unreachable!() };
                let s = self.expr(start);
                let en = self.expr(end);
                ChainSource::Range { start: s, end: en, inclusive: *inclusive }
            }
            None => ChainSource::List(self.expr(cur)),
        };
        let mut stages = Vec::new();
        let mut sink_kind = ChainSink::ToList;
        for (i, (c, m)) in calls.iter().enumerate() {
            let info = &self.body.calls[&c.id];
            let mut args = self.eval_args(c, info, Vec::new()).into_iter();
            let mut next = || args.next().unwrap_or_else(Operand::unit);
            if sink && i + 1 == calls.len() {
                sink_kind = match m.as_str() {
                    "any" => ChainSink::Any(next()),
                    "all" => ChainSink::All(next()),
                    "find" => ChainSink::Find(next()),
                    "first" => ChainSink::First,
                    "fold" => {
                        let init = next();
                        let f = next();
                        ChainSink::Fold { init, f }
                    }
                    "sum" => ChainSink::Sum,
                    _ => ChainSink::Len,
                };
            } else {
                stages.push(match m.as_str() {
                    "map" => ChainStage::Map(next()),
                    "filter" => ChainStage::Filter(next()),
                    "flat_map" => ChainStage::FlatMap(next()),
                    "enumerate" => ChainStage::Enumerate,
                    "zip" => ChainStage::Zip(next()),
                    "take" => ChainStage::Take(next()),
                    _ => ChainStage::Skip(next()),
                });
            }
        }
        self.b.at(e.span);
        let ty = self.ty_of(e);
        Some(Operand::Move(self.b.chain(Chain { source, stages, sink: sink_kind }, ty)))
    }
}
