//! The package-level effect pass (§4.7): undeclared effects (E0601) with
//! `--fix` propagation through callers, bounds on function-typed
//! parameters stored in data (E0606), and dependency limits (E0604).
//!
//! Each body reports the effects it performs with the callees' *declared*
//! effects. A callee that lacks some of its effects gets an E0601 with a
//! certain fix, and so does every caller that would need them once that fix
//! is applied: the fixpoint below computes, for every function, the effects
//! it will have after all fixes. One `--fix` round therefore fixes the
//! whole chain. Tests end propagation (they may use any effect).

use crate::items::BodyResult;
use crate::program::*;
use crate::ty::*;
use glass_diag::{Diagnostic, Edit, Fix, Span};
use rustc_hash::FxHashMap;

pub struct EffectInput<'a> {
    pub prog: &'a Program,
    pub results: &'a FxHashMap<ItemId, BodyResult>,
    /// The `effects` limit of each package (`None`: unlimited, the root).
    pub limits: &'a [Option<EffectSet>],
    /// Which packages may be edited by fixes (the root package).
    pub editable: &'a [bool],
}

/// Runs the pass; returns its diagnostics and, for every function, the
/// effects it needs after fixes (declared plus missing).
pub fn run(inp: &EffectInput) -> (Vec<Diagnostic>, FxHashMap<ItemId, EffectSet>) {
    let prog = inp.prog;
    let mut diags = Vec::new();
    // Function items with bodies, in id order for determinism.
    let mut fns: Vec<ItemId> = inp
        .results
        .keys()
        .copied()
        .filter(|id| matches!(prog.item(*id).kind, ItemKind::Fn(_)) && !prog.fn_ast(*id).is_some_and(|f| f.synthetic))
        .collect();
    fns.sort();
    let mut need: FxHashMap<ItemId, EffectSet> = FxHashMap::default();
    for id in &fns {
        let sig = prog.fn_sig(*id).unwrap();
        need.insert(*id, sig.uses.union(inp.results[id].concrete));
    }
    // Fixpoint: a function needs what the functions it references need.
    loop {
        let mut changed = false;
        for id in &fns {
            let mut n = need[id];
            for (callee, _) in &inp.results[id].info.fn_refs {
                if let Some(c) = need.get(callee) {
                    n = n.union(*c);
                }
            }
            if n != need[id] {
                need.insert(*id, n);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    // E0601 / E0604.
    for id in &fns {
        let item = prog.item(*id);
        let sig = item.as_fn().unwrap();
        let missing = need[id].minus(sig.uses).user();
        if missing.is_empty() {
            continue;
        }
        let module = prog.module(item.module);
        let pkg = module.package.unwrap_or(0);
        let limit = inp.limits.get(pkg).copied().flatten();
        let editable = inp.editable.get(pkg).copied().unwrap_or(false);
        let file = module.file.clone();
        let what = display(prog, *id);
        if let Some(lim) = limit {
            let over = missing.minus(lim);
            if !over.is_empty() {
                let origins = origins(inp, &need, *id, over);
                let d = Diagnostic::new(
                    "E0604",
                    format!("`{what}` uses {}, which this dependency's `effects` limit doesn't allow", effect_list(&origins)),
                );
                let d = explain(prog, d.at(&file, origins[0].span), &origins)
                    .note(if lim.is_empty() {
                        "the root package's glass.toml gives this dependency `effects = []`: its own code must be pure".to_string()
                    } else {
                        format!("the root package's glass.toml allows this dependency only: {}", lim.to_list())
                    });
                diags.push(d);
                continue;
            }
        }
        let origins = origins(inp, &need, *id, missing);
        let list = effect_list(&origins);
        let message = if origins.len() == 1 {
            format!("`{what}` performs an effect it doesn't declare: {list}")
        } else {
            format!("`{what}` performs effects it doesn't declare: {list}")
        };
        let mut d = explain(prog, Diagnostic::new("E0601", message).at(&file, origins[0].span), &origins);
        if editable {
            let (edit, title) = match sig.uses_last {
                Some(last) => (Edit { span: Span::empty(last.end as usize), replacement: format!(", {list}") }, format!("add `{list}` to `uses`")),
                None => (Edit { span: sig.uses_insert_at, replacement: format!(" uses {list}") }, format!("add `uses {list}`")),
            };
            d = d.fix(Fix::certain(title, vec![edit]));
        } else {
            d = d.note("this function is in a dependency, which can't be changed from here");
        }
        diags.push(d);
    }
    // Bounds on function-typed parameters: declared (`f: fn() -> () uses io`)
    // or from storing the parameter in data.
    let mut bounds: FxHashMap<(ItemId, u32), (EffectSet, String)> = FxHashMap::default();
    for id in &fns {
        let sig = prog.fn_sig(*id).unwrap();
        for (i, b) in sig.param_bounds.iter().enumerate() {
            if let Some((set, why)) = b {
                bounds.insert((*id, i as u32), (*set, why.clone()));
            }
        }
        for (i, set, why) in &inp.results[id].info.param_bounds {
            let e = bounds.entry((*id, *i)).or_insert((EffectSet(u16::MAX).user(), String::new()));
            if set.user().is_subset(e.0) {
                *e = (set.user(), why.clone());
            }
        }
    }
    for (id, res) in inp.results.iter() {
        for (callee, pi, effs, span) in &res.info.poly_args {
            let Some((allowed, why)) = bounds.get(&(*callee, *pi)) else { continue };
            let extra = effs.minus(*allowed).user();
            if extra.is_empty() {
                continue;
            }
            let item = prog.item(*id);
            let file = prog.module(item.module).file.clone();
            let csig = prog.fn_sig(*callee).unwrap();
            let pname = csig.params.get(*pi as usize).map(|p| p.name.as_str()).unwrap_or("?");
            let cname = &prog.item(*callee).name;
            let allowed_s = if allowed.is_empty() { "no effects".to_string() } else { format!("only {}", allowed.to_list()) };
            let d = Diagnostic::new(
                "E0606",
                format!("this function uses {}, but `{cname}` stores parameter `{pname}` in {why}, which allows {allowed_s}", extra.to_list()),
            )
            .at(&file, *span)
            .note("a function stored in data keeps the effects its declared type names");
            diags.push(d);
        }
    }
    (diags, need)
}

/// Where an effect comes from in one function.
struct Origin {
    effect: Effect,
    /// The call in the function's body that introduces the effect.
    span: Span,
    /// What happens there: a call with declared effects (`` `print` uses io ``)
    /// or a call to a package function that needs the effect.
    how: Option<Step>,
    /// `call chain: main → count → words → `fs.read_text` uses fs`, when the
    /// effect comes through package functions.
    chain: Option<String>,
}

#[derive(Clone)]
enum Step {
    /// A call whose declared effects include it, with the site's description.
    Site(String),
    /// A call to a package function that needs it (declared or after its own fix).
    Via(ItemId),
}

/// `area`, or `Point.distance` for a method.
fn display(prog: &Program, id: ItemId) -> String {
    let item = prog.item(id);
    match item.as_fn().and_then(|f| f.owner) {
        Some(Owner::Adt(t)) => format!("{}.{}", prog.item(t).name, item.name),
        _ => item.name.clone(),
    }
}

/// The effects in the order they are first used: `fs, io`.
fn effect_list(origins: &[Origin]) -> String {
    origins.iter().map(|o| o.effect.as_str()).collect::<Vec<_>>().join(", ")
}

/// The origins of `effects` in `f`, ordered by where they first occur.
fn origins(inp: &EffectInput, need: &FxHashMap<ItemId, EffectSet>, f: ItemId, effects: EffectSet) -> Vec<Origin> {
    let mut out: Vec<Origin> = effects.iter().map(|e| origin(inp, need, f, e)).collect();
    out.sort_by_key(|o| o.span.start);
    out
}

/// Labels each call that introduces an effect (one label per call), and adds
/// a call-chain note for each effect that comes through package functions.
fn explain(prog: &Program, mut d: Diagnostic, origins: &[Origin]) -> Diagnostic {
    let labels: Vec<(Span, String)> = {
        // (span, label) in order, merging effects introduced by the same call.
        let mut groups: Vec<(Span, Vec<String>, Vec<(String, Vec<&str>)>)> = Vec::new();
        for o in origins {
            let Some(how) = &o.how else { continue };
            let gi = match groups.iter().position(|g| g.0 == o.span) {
                Some(i) => i,
                None => {
                    groups.push((o.span, Vec::new(), Vec::new()));
                    groups.len() - 1
                }
            };
            let g = &mut groups[gi];
            match how {
                Step::Site(desc) => {
                    if !g.1.contains(desc) {
                        g.1.push(desc.clone());
                    }
                }
                Step::Via(callee) => {
                    let name = display(prog, *callee);
                    match g.2.iter_mut().find(|(n, _)| *n == name) {
                        Some((_, effs)) => effs.push(o.effect.as_str()),
                        None => g.2.push((name, vec![o.effect.as_str()])),
                    }
                }
            }
        }
        groups
            .into_iter()
            .map(|(span, sites, vias)| {
                let mut parts = sites;
                parts.extend(vias.into_iter().map(|(n, effs)| format!("`{n}` uses {}", effs.join(", "))));
                (span, parts.join("; "))
            })
            .collect()
    };
    for (span, label) in labels {
        d = d.label(span, label);
    }
    let mut seen: Vec<&str> = Vec::new();
    for o in origins {
        if let Some(c) = &o.chain {
            if !seen.contains(&c.as_str()) {
                seen.push(c);
                d = d.note(c.clone());
            }
        }
    }
    d
}

/// The first place in `cur` where effect `e` comes from: a call whose declared
/// effects include it, or a call to a package function that needs it,
/// whichever comes first in the source.
fn step(inp: &EffectInput, need: &FxHashMap<ItemId, EffectSet>, cur: ItemId, e: Effect, visited: &[ItemId]) -> Option<(Span, Step)> {
    let res = &inp.results[&cur];
    let needs = |c: &ItemId| need.get(c).is_some_and(|n| n.contains(e)) && !visited.contains(c);
    let site = res.info.sites.iter().find(|(x, _, _)| *x == e).map(|(_, span, desc)| {
        match res.info.fn_refs.iter().find(|(c, s)| s == span && needs(c)) {
            Some((c, _)) => (*span, Step::Via(*c)),
            None => (*span, Step::Site(desc.clone())),
        }
    });
    let via = res.info.fn_refs.iter().filter(|(c, _)| needs(c)).min_by_key(|(_, s)| s.start).map(|(c, s)| (*s, Step::Via(*c)));
    match (site, via) {
        (Some(a), Some(b)) => Some(if b.0.start < a.0.start { b } else { a }),
        (a, b) => a.or(b),
    }
}

/// Where effect `e` comes from in `f`, and the call chain if it comes
/// through package functions.
fn origin(inp: &EffectInput, need: &FxHashMap<ItemId, EffectSet>, f: ItemId, e: Effect) -> Origin {
    let prog = inp.prog;
    let Some((span, first)) = step(inp, need, f, e, &[f]) else {
        return Origin { effect: e, span: prog.item(f).name_span, how: None, chain: None };
    };
    let mut chain = None;
    if let Step::Via(mut c) = first {
        let mut visited = vec![f];
        let mut names = vec![display(prog, f)];
        loop {
            visited.push(c);
            names.push(display(prog, c));
            match step(inp, need, c, e, &visited) {
                Some((_, Step::Via(next))) => c = next,
                Some((_, Step::Site(desc))) => {
                    chain = Some(format!("call chain: {} → {desc}", names.join(" → ")));
                    break;
                }
                None => {
                    chain = Some(format!("call chain: {}", names.join(" → ")));
                    break;
                }
            }
        }
    }
    Origin { effect: e, span, how: Some(first), chain }
}
