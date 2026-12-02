//! Glass `List[T]`: a reference-counted, copy-on-write vector (§4.3).
//!
//! The empty list is represented without an allocation (`None`), so `[]` and the `default: []`
//! argument of `Map.update` are free.
//!
//! MODEL GAP: `Rc<Vec<T>>` is two allocations (the RC box and the element buffer) and one
//! extra pointer hop on every access. Glass would store the count, length and capacity in
//! front of the elements: one allocation, one hop.

use std::rc::Rc;

pub struct GList<T>(Option<Rc<Vec<T>>>);

impl<T> Clone for GList<T> {
    #[inline]
    fn clone(&self) -> Self {
        GList(self.0.clone())
    }
}

impl<T> Default for GList<T> {
    fn default() -> Self {
        GList(None)
    }
}

impl<T: Clone> GList<T> {
    pub fn new() -> Self {
        GList(None)
    }

    pub fn from_vec(v: Vec<T>) -> Self {
        if v.is_empty() { GList(None) } else { GList(Some(Rc::new(v))) }
    }

    #[inline]
    pub fn len(&self) -> i64 {
        self.as_slice().len() as i64
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.as_slice().is_empty()
    }

    #[inline]
    pub fn as_slice(&self) -> &[T] {
        match &self.0 {
            None => &[],
            Some(rc) => rc.as_slice(),
        }
    }

    #[inline]
    pub fn iter(&self) -> std::slice::Iter<'_, T> {
        self.as_slice().iter()
    }

    /// `xs[i]`: bounds-checked, panics out of range.
    #[inline]
    pub fn get(&self, i: i64) -> &T {
        let s = self.as_slice();
        match usize::try_from(i).ok().and_then(|u| s.get(u)) {
            Some(x) => x,
            None => panic!("index {i} out of range for a List of length {}", s.len()),
        }
    }

    /// `xs.push(x)` (`var self`): uniqueness check, copy if shared, then append in place.
    #[inline]
    pub fn push(&mut self, x: T) {
        match &mut self.0 {
            Some(rc) => Rc::make_mut(rc).push(x),
            None => self.0 = Some(Rc::new(vec![x])),
        }
    }

    /// `xs = xs + ys` with §9.1 item 13 "unique append": reuse the left buffer if unique.
    pub fn append(mut self, other: GList<T>) -> GList<T> {
        if other.is_empty() {
            return self;
        }
        match &mut self.0 {
            None => other,
            Some(rc) => {
                let v = Rc::make_mut(rc);
                match other.0 {
                    Some(o) => match Rc::try_unwrap(o) {
                        Ok(owned) => v.extend(owned),
                        Err(shared) => v.extend(shared.iter().cloned()),
                    },
                    None => {}
                }
                self
            }
        }
    }

    /// Consume the list, taking its elements (moved if unique, copied if shared).
    pub fn into_vec(self) -> Vec<T> {
        match self.0 {
            None => Vec::new(),
            Some(rc) => Rc::try_unwrap(rc).unwrap_or_else(|shared| (*shared).clone()),
        }
    }

    pub fn is_unique(&self) -> bool {
        match &self.0 {
            None => true,
            Some(rc) => Rc::strong_count(rc) == 1,
        }
    }

    /// Hook for the Lean-style comparison: the address of the list object's strong count.
    pub fn strong_count_ptr(&self) -> Option<*mut usize> {
        self.0.as_ref().map(|rc| unsafe { (Rc::as_ptr(rc) as *const u8).sub(16) as *mut usize })
    }
}
