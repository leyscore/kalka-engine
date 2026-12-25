//! Place de chaque boîte dans l'arbre : son parent et son rang, tenus à jour sans tout reparcourir.
use crate::boxes::{B, K};
use crate::style::Style;
use std::rc::Rc;

#[derive(Default)]
struct Rank {
    /// Parent (numéro), son propre style, enfant de flex ou de grille
    up: Option<(usize, Rc<Style>, bool)>,
    /// Rang : depuis le parent si `Tree::near`, sinon depuis la racine
    at: u32,
    /// Nombre de rangs qu'il occupe, lui compris
    size: u32,
}
#[derive(Default)]
pub struct Tree {
    v: Vec<Rank>,
    near: bool,
}
fn at(t: &mut Vec<Rank>, id: usize) -> &mut Rank {
    if t.len() <= id {
        t.resize_with(id + 1, Rank::default)
    }
    &mut t[id]
}
/// Les enfants d'une boîte dans l'ordre où ils se peignent.
fn each(b: &B, mut f: impl FnMut(&B)) {
    if (b.st.display.is_flex() || b.st.display.is_grid()) && b.kids.iter().any(|k| k.st.order != 0) {
        let mut v: Vec<&B> = b.marker.iter().chain(b.kids.iter()).collect();
        v.sort_by_key(|k| if k.oof() { 0 } else { k.st.order });
        v.into_iter().for_each(f)
    } else {
        b.marker.iter().chain(b.kids.iter()).for_each(|k| f(k))
    }
}
impl Tree {
    /// `old` et `fresh` : l'arbre d'avant, et ses boîtes nouvelles, chacune après son parent.
    pub fn new(root: &B, old: Option<(Tree, &[B])>) -> Tree {
        if let Some((mut t, fresh)) = old {
            if t.near && fresh.iter().all(|b| b.wrap.is_empty()) {
                t.renew(root, fresh);
                return t;
            }
        }
        let mut t = Tree { v: vec![], near: true };
        let mut all = vec![];
        fn list(b: &B, v: &mut Vec<B>) -> bool {
            v.push(b.clone());
            b.wrap.is_empty() && b.kids.iter().chain(&b.marker).all(|k| list(k, v))
        }
        if list(root, &mut all) {
            t.renew(root, &all);
            return t;
        }
        t.near = false;
        fn go(b: &B, t: &mut Vec<Rank>) {
            let item = b.st.display.is_flex() || b.st.display.is_grid();
            for k in b.kids.iter().chain(b.marker.iter()) {
                at(t, k.id).up = Some((b.id, k.st.clone(), item && !matches!(k.k, K::Text(_))));
                for w in &k.wrap {
                    at(t, w.id).up.get_or_insert_with(|| (b.id, w.st.clone(), false));
                }
                if let Some(w) = k.wrap.last() {
                    at(t, k.id).up = Some((w.id, k.st.clone(), false))
                }
                go(k, t)
            }
        }
        fn rank(b: &B, t: &mut Vec<Rank>, n: &mut u32) {
            for id in b.wrap.iter().map(|w| w.id).chain([b.id]) {
                let r = at(t, id);
                if r.at == 0 {
                    *n += 1;
                    r.at = *n
                }
            }
            each(b, |k| rank(k, t, n));
            t[b.id].size = *n + 1 - t[b.id].at
        }
        go(root, &mut t.v);
        rank(root, &mut t.v, &mut 0);
        t.top(root);
        t
    }
    fn renew(&mut self, root: &B, fresh: &[B]) {
        // Les tailles d'abord, des feuilles vers la racine
        for b in fresh.iter().rev() {
            let item = b.st.display.is_flex() || b.st.display.is_grid();
            let mut n = 1;
            each(b, |k| {
                let r = at(&mut self.v, k.id);
                r.up = Some((b.id, k.st.clone(), item && !matches!(k.k, K::Text(_))));
                r.at = n;
                n += r.size
            });
            at(&mut self.v, b.id).size = n
        }
        self.v[root.id].at = 1;
        self.top(root)
    }
    /// La fenêtre est le parent de la racine.
    fn top(&mut self, root: &B) {
        self.v[root.id].up = Some((usize::MAX >> 1, root.st.clone(), false))
    }
    pub fn up(&self, id: usize) -> Option<&(usize, Rc<Style>, bool)> {
        self.v.get(id)?.up.as_ref()
    }
    /// Premier et dernier rangs d'une boîte et de ce qu'elle contient.
    pub fn rank(&self, id: usize) -> (u32, u32) {
        let Some(r) = self.v.get(id).filter(|r| r.size > 0) else { return (0, 0) };
        let mut n = r.at;
        let mut u = r;
        while let Some(p) = u.up.as_ref().filter(|_| self.near).and_then(|p| self.v.get(p.0)) {
            n += p.at;
            u = p
        }
        (n, n + r.size - 1)
    }
}
