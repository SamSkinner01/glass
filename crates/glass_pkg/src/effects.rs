//! The closed v1 effect set (PROMPT.md §4.7) as a small value type.

use std::fmt;

/// One of the eight v1 effects.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Effect {
    Io,
    Fs,
    Net,
    Env,
    Clock,
    Random,
    Proc,
    State,
}

impl Effect {
    /// Every effect, in the order the docs list them.
    pub const ALL: [Effect; 8] =
        [Effect::Io, Effect::Fs, Effect::Net, Effect::Env, Effect::Clock, Effect::Random, Effect::Proc, Effect::State];

    /// The spelling used in `uses` clauses and in `glass.toml`.
    pub fn as_str(self) -> &'static str {
        match self {
            Effect::Io => "io",
            Effect::Fs => "fs",
            Effect::Net => "net",
            Effect::Env => "env",
            Effect::Clock => "clock",
            Effect::Random => "random",
            Effect::Proc => "proc",
            Effect::State => "state",
        }
    }

    /// Parses an effect name; `None` for anything outside the closed set.
    pub fn from_name(name: &str) -> Option<Effect> {
        Effect::ALL.into_iter().find(|e| e.as_str() == name)
    }

    fn bit(self) -> u8 {
        1 << (self as u8)
    }
}

impl fmt::Display for Effect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A set of effects. Iterates in [`Effect::ALL`] order.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct EffectSet(u8);

impl EffectSet {
    pub const EMPTY: EffectSet = EffectSet(0);
    pub const ALL: EffectSet = EffectSet(0xff);

    pub fn new() -> EffectSet {
        EffectSet(0)
    }
    pub fn insert(&mut self, e: Effect) {
        self.0 |= e.bit();
    }
    pub fn contains(self, e: Effect) -> bool {
        self.0 & e.bit() != 0
    }
    /// True when `name` is an effect in this set.
    pub fn contains_name(self, name: &str) -> bool {
        Effect::from_name(name).is_some_and(|e| self.contains(e))
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
    pub fn len(self) -> usize {
        self.0.count_ones() as usize
    }
    pub fn union(self, other: EffectSet) -> EffectSet {
        EffectSet(self.0 | other.0)
    }
    pub fn intersection(self, other: EffectSet) -> EffectSet {
        EffectSet(self.0 & other.0)
    }
    /// The effects in `self` that aren't in `other`.
    pub fn difference(self, other: EffectSet) -> EffectSet {
        EffectSet(self.0 & !other.0)
    }
    pub fn is_subset(self, other: EffectSet) -> bool {
        self.difference(other).is_empty()
    }
    pub fn iter(self) -> impl Iterator<Item = Effect> {
        Effect::ALL.into_iter().filter(move |e| self.contains(*e))
    }
    /// The names, in canonical order.
    pub fn names(self) -> Vec<&'static str> {
        self.iter().map(Effect::as_str).collect()
    }
    /// TOML array syntax: `[]`, `["io", "net"]`.
    pub fn to_toml_array(self) -> String {
        let parts: Vec<String> = self.iter().map(|e| format!("\"{e}\"")).collect();
        format!("[{}]", parts.join(", "))
    }
}

impl FromIterator<Effect> for EffectSet {
    fn from_iter<I: IntoIterator<Item = Effect>>(iter: I) -> EffectSet {
        let mut s = EffectSet::new();
        for e in iter {
            s.insert(e);
        }
        s
    }
}

impl fmt::Debug for EffectSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{{{}}}", self.names().join(", "))
    }
}

impl fmt::Display for EffectSet {
    /// `io, net`, or `no effects` for the empty set.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_empty() {
            f.write_str("no effects")
        } else {
            f.write_str(&self.names().join(", "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_operations() {
        let a: EffectSet = [Effect::Io, Effect::Net].into_iter().collect();
        let b: EffectSet = [Effect::Io].into_iter().collect();
        assert!(b.is_subset(a));
        assert!(!a.is_subset(b));
        assert_eq!(a.difference(b).names(), vec!["net"]);
        assert_eq!(a.to_toml_array(), r#"["io", "net"]"#);
        assert_eq!(EffectSet::EMPTY.to_toml_array(), "[]");
        assert_eq!(EffectSet::ALL.len(), 8);
        assert_eq!(Effect::from_name("clock"), Some(Effect::Clock));
        assert_eq!(Effect::from_name("time"), None);
    }
}
