//! Propriétés personnalisées (--x) d'un élément : presque toutes viennent du parent, seules les différences sont gardées.
use crate::css::T;
use crate::hash::HashMap;
use std::rc::Rc;

pub type Toks = Rc<Vec<T>>;
type Names<V> = Rc<HashMap<Rc<str>, V>>;

#[derive(Clone, Default, Debug)]
pub struct Vars {
    base: Names<Toks>,
    /// Ce qui change par rapport à `base` ; `None` : retirée
    over: Names<Option<Toks>>,
    /// Celles dont la valeur dépend de l'élément qui s'en sert (attr, sibling-index…)
    pub odd: Rc<Vec<Rc<str>>>,
}
impl Vars {
    pub fn get(&self, n: &str) -> Option<&Toks> {
        match self.over.get(n) {
            Some(v) => v.as_ref(),
            None => self.base.get(n),
        }
    }
    pub fn set(&mut self, n: &Rc<str>, v: Toks) {
        if !self.get(n).is_some_and(|o| Rc::ptr_eq(o, &v) || *o == v) {
            let had = self.odd.contains(n);
            if own(&v) {
                if !had {
                    Rc::make_mut(&mut self.odd).push(n.clone())
                }
            } else if had {
                Rc::make_mut(&mut self.odd).retain(|x| x != n)
            }
            self.put(n, Some(v))
        }
    }
    pub fn remove(&mut self, n: &Rc<str>) {
        if self.get(n).is_some() {
            self.put(n, None)
        }
    }
    /// Adresses des deux tables : égales, les valeurs sont les mêmes.
    pub fn place(&self) -> (usize, usize) {
        (Rc::as_ptr(&self.base) as usize, Rc::as_ptr(&self.over) as usize)
    }
    fn put(&mut self, n: &Rc<str>, v: Option<Toks>) {
        if self.over.len() > 24 + self.base.len() / 4 {
            let mut m = (*self.base).clone();
            for (n, v) in self.over.iter() {
                match v {
                    Some(v) => m.insert(n.clone(), v.clone()),
                    None => m.remove(n),
                };
            }
            self.base = Rc::new(m);
            self.over = Rc::default()
        }
        Rc::make_mut(&mut self.over).insert(n.clone(), v);
    }
    /// Mêmes valeurs, sans les comparer une à une quand elles viennent d'ailleurs.
    pub fn same(&self, o: &Vars) -> bool {
        let eq = |a: &Option<Toks>, b: &Option<Toks>| match (a, b) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b) || a == b,
            (a, b) => a.is_none() && b.is_none(),
        };
        Rc::ptr_eq(&self.base, &o.base) && (Rc::ptr_eq(&self.over, &o.over) || self.over.len() == o.over.len() && self.over.iter().all(|(n, v)| o.over.get(n).is_some_and(|w| eq(v, w))))
    }
}
/// Valeur qui dépend de l'élément lui-même.
pub fn own(t: &[T]) -> bool {
    t.iter().any(|t| match t {
        T::Func(n, a) => matches!(&**n, "attr" | "sibling-index" | "sibling-count" | "random" | "random-item") || own(a),
        T::Block(_, a) => own(a),
        // cqw, cqi… : la taille du conteneur
        T::Dim(_, u) => u.get(..2).is_some_and(|u| u.eq_ignore_ascii_case("cq")),
        _ => false,
    })
}
