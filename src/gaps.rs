//! Filets dessinés dans les espaces entre pistes, lignes et colonnes (css-gaps).
use crate::color::Color;
use crate::style::*;
use std::rc::Rc;

/// Liste de valeurs avec une partie répétée au milieu.
#[derive(Clone, Debug, PartialEq)]
pub struct Rep<T> {
    pub pre: Vec<T>,
    pub auto: Vec<T>,
    pub post: Vec<T>,
}
impl<T> Default for Rep<T> {
    fn default() -> Self {
        Rep { pre: vec![], auto: vec![], post: vec![] }
    }
}
impl<T: Clone> Rep<T> {
    pub fn get(&self, i: usize, n: usize, d: T) -> T {
        let (b, a) = (self.pre.len(), self.post.len());
        if self.auto.is_empty() {
            return if b == 0 { d } else { self.pre[i % b].clone() };
        }
        if i < b {
            self.pre[i].clone()
        } else if n - i <= a {
            self.post[(a - (n - i)).min(i - b)].clone()
        } else {
            self.auto[(i - b) % self.auto.len()].clone()
        }
    }
    pub fn map<U>(&self, f: impl Fn(&T) -> U) -> Rep<U> {
        Rep { pre: self.pre.iter().map(&f).collect(), auto: self.auto.iter().map(&f).collect(), post: self.post.iter().map(&f).collect() }
    }
}
/// Réglages d'un sens : 0 filets de colonnes, 1 filets de rangées.
#[derive(Clone, Debug, Default)]
pub struct Axis {
    pub w: Rep<f32>,
    pub s: Rep<BStyle>,
    pub c: Rep<Option<Color>>,
    /// 0 normal, 1 none, 2 intersection
    pub brk: u8,
    /// 0 normal, 1 all, 2 around, 3 between
    pub vis: u8,
    /// Retraits : bout début, bout fin, croisement début, croisement fin ; None = overlap-join
    pub inset: [Option<LP>; 4],
}
#[derive(Clone, Debug, Default)]
pub struct Deco {
    pub ax: [Axis; 2],
    pub over: bool,
}
impl Deco {
    pub fn new() -> Deco {
        let z = || Axis { inset: [Some(LP::ZERO), Some(LP::ZERO), Some(LP::ZERO), Some(LP::ZERO)], ..Default::default() };
        Deco { ax: [z(), z()], over: false }
    }
}
/// Morceau d'un espace, entre deux croisements.
#[derive(Clone, Copy, Debug, Default)]
pub struct Seg {
    pub a: f32,
    pub b: f32,
    pub show: bool,
    /// Couvert par un élément à cheval
    pub shut: bool,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Cross {
    /// Largeur de l'espace croisé et de son filet
    pub w: f32,
    pub rw: f32,
    /// Un espace part d'ici ; son filet se voit
    pub open: bool,
    pub deco: bool,
    /// Coupure de colonne qui tombe dedans
    pub at: Option<f32>,
}
#[derive(Clone, Debug, Default)]
pub struct Line {
    pub pos: f32,
    pub i: usize,
    pub n: usize,
    pub segs: Vec<Seg>,
    /// Une coupure de colonne tombe dans cet espace : pas de filet
    pub cut: bool,
    /// Croisements entre deux morceaux
    pub x: Vec<Cross>,
    /// Croisements aux deux bouts (boîte souple)
    pub ends: [Option<Cross>; 2],
}
/// Filet prêt à peindre, en coordonnées logiques : le long de l'axe, position, sens.
pub struct Bar {
    pub ax: usize,
    pub a: f32,
    pub b: f32,
    pub pos: f32,
    pub st: Border,
}
/// Limite de colonne qui tombe dans l'espace [a, b], s'il y en a une.
pub fn cut(fr: Option<(f32, f32)>) -> impl Fn(f32, f32) -> Option<f32> {
    move |a, b| {
        let f = fr?;
        let c = crate::brk::col_at(f, b + 0.02);
        let e = c.1 - f.1;
        (c.0 > 0 && e >= a - 0.02).then_some(e)
    }
}
pub fn any(st: &Style) -> bool {
    let on = |k: usize| {
        let x = &st.gaps.ax[k];
        let s = &x.s;
        let b = if k == 0 { &st.col_rule } else { &st.row_rule };
        b.width() > 0.0 || [&s.pre, &s.auto, &s.post].iter().any(|v| v.iter().any(|s| !matches!(s, BStyle::None | BStyle::Hidden)))
    };
    on(0) || on(1)
}
pub fn border(st: &Style, ax: usize, i: usize, n: usize) -> Border {
    let b = if ax == 0 { &st.col_rule } else { &st.row_rule };
    let x = &st.gaps.ax[ax];
    Border { w: x.w.get(i, n, b.w), s: x.s.get(i, n, b.s), c: x.c.get(i, n, b.c) }
}
pub fn bars(st: &Style, ax: usize, l: &[Line]) -> Vec<Bar> {
    let g = &st.gaps.ax[ax];
    let mut out = vec![];
    for l in l {
        let b = border(st, ax, l.i, l.n);
        if l.cut || b.width() <= 0.0 {
            continue;
        }
        let none = g.brk == 1;
        let on = |s: &Seg| s.show && !s.shut || none && s.shut;
        let n = l.segs.len();
        let mut i = 0;
        while i < n {
            if !on(&l.segs[i]) {
                i += 1;
                continue;
            }
            let mut j = i;
            while j + 1 < n && on(&l.segs[j + 1]) && !(g.brk == 2 && l.x[j].open) {
                j += 1
            }
            let off = |x: Option<Cross>, k: usize| {
                let c = x.filter(|x| x.deco);
                match (&g.inset[if c.is_some() { k + 2 } else { k }], c) {
                    (Some(v), c) => v.raw(c.map(|c| c.w).unwrap_or(0.0)),
                    (None, Some(c)) => -(c.w + c.rw) / 2.0,
                    _ => 0.0,
                }
            };
            // Bout qui donne sur une coupure de colonne : le filet va jusqu'à elle
            let end = if j + 1 < n { l.x[j].at } else { None };
            let a = l.segs[i].a + off(if i > 0 { Some(l.x[i - 1]) } else { l.ends[0] }, 0);
            let z = end.unwrap_or(l.segs[j].b) - off(if j + 1 < n { Some(l.x[j]) } else { l.ends[1] }, 1);
            if z > a {
                out.push(Bar { ax, a, b: z, pos: l.pos, st: b.clone() })
            }
            i = j + 1
        }
    }
    out
}
pub fn both(st: &Style, l: [Vec<Line>; 2]) -> Vec<Bar> {
    let (mut a, mut b) = (bars(st, 0, &l[0]), bars(st, 1, &l[1]));
    if st.gaps.over {
        b.append(&mut a);
        b
    } else {
        a.append(&mut b);
        a
    }
}
/// Grille : pistes (début, taille) par axe, éléments (début et nombre de pistes par axe).
/// `cols` et `rows` sont les pistes ; un élément est (colonne, nb, rangée, nb).
pub fn grid(st: &Style, cols: &[(f32, f32)], rows: &[(f32, f32)], gap: [f32; 2], items: &[(usize, usize, usize, usize)], cut: &dyn Fn(f32, f32) -> Option<f32>) -> Vec<Bar> {
    // Pistes repliées : leurs espaces n'en font qu'un
    let keep = |t: &[(f32, f32)], g: f32| -> Vec<usize> {
        let ok = |k: usize| t[k].1 > 0.0 || g <= 0.0 || !((k > 0 && (t[k].0 - t[k - 1].0 - t[k - 1].1).abs() < 0.01) || (k == 0 && t.len() > 1 && (t[1].0 - t[0].0 - t[0].1).abs() < 0.01) || (k + 1 < t.len() && (t[k + 1].0 - t[k].0).abs() < 0.01));
        (0..t.len()).filter(|k| ok(*k)).collect()
    };
    let (ck, rk) = (keep(cols, gap[0]), keep(rows, gap[1]));
    let (nc, nr) = (ck.len(), rk.len());
    if nc == 0 || nr == 0 {
        return vec![];
    }
    let mut occ = vec![vec![false; nc]; nr];
    let mut shut = [vec![vec![false; nr]; nc], vec![vec![false; nc]; nr]];
    for &(c, cn, r, rn) in items {
        let cs: Vec<usize> = (0..nc).filter(|k| ck[*k] >= c && ck[*k] < c + cn).collect();
        let rs: Vec<usize> = (0..nr).filter(|k| rk[*k] >= r && rk[*k] < r + rn).collect();
        for &r in &rs {
            for &c in &cs {
                occ[r][c] = true;
                if cs.contains(&(c + 1)) {
                    shut[0][c][r] = true
                }
                if rs.contains(&(r + 1)) {
                    shut[1][r][c] = true
                }
            }
        }
    }
    let mut l: [Vec<Line>; 2] = [vec![], vec![]];
    for ax in 0..2 {
        let (t, o, tk, ok) = if ax == 0 { (cols, rows, &ck, &rk) } else { (rows, cols, &rk, &ck) };
        for k in 0..tk.len().saturating_sub(1) {
            let (p, q) = (t[tk[k]], t[tk[k + 1]]);
            let segs = (0..ok.len())
                .map(|j| {
                    let cell = |k: usize| if ax == 0 { occ[j][k] } else { occ[k][j] };
                    let (a, b) = (cell(k), cell(k + 1));
                    let show = match st.gaps.ax[ax].vis {
                        2 => a || b,
                        3 => a && b,
                        _ => true,
                    };
                    Seg { a: o[ok[j]].0, b: o[ok[j]].0 + o[ok[j]].1, show, shut: shut[ax][k][j] }
                })
                .collect();
            l[ax].push(Line { pos: (p.0 + p.1 + q.0) / 2.0, i: k, n: tk.len() - 1, segs, cut: ax == 1 && cut(p.0 + p.1, q.0).is_some(), x: vec![], ends: [None, None] })
        }
    }
    // Croisements : ce que montre l'autre sens de part et d'autre
    for ax in 0..2 {
        let other = l[1 - ax].clone();
        let none = st.gaps.ax[1 - ax].brk == 1;
        for (k, li) in l[ax].iter_mut().enumerate() {
            li.x = other
                .iter()
                .enumerate()
                .map(|(j, o)| {
                    let s = [o.segs[k], o.segs[k + 1]];
                    let w = li.segs[j + 1].a - li.segs[j].b;
                    Cross { at: if ax == 0 { cut(li.segs[j].b, li.segs[j + 1].a) } else { None }, w, rw: border(st, 1 - ax, o.i, o.n).width(), open: s.iter().any(|s| !s.shut), deco: !o.cut && s.iter().any(|s| s.show && !s.shut || none && s.shut) }
                })
                .collect()
        }
    }
    both(st, l)
}
/// Boîte souple : une ligne = (début, fin sur l'axe transversal, éléments (début, fin) dans l'ordre de placement).
pub fn flex(st: &Style, row: bool, inner: f32, lines: &[(f32, f32, Vec<(f32, f32)>)], cut: &dyn Fn(f32, f32) -> Option<f32>) -> Vec<Bar> {
    let (ia, la) = if row { (0, 1) } else { (1, 0) };
    let nl = lines.len();
    let ng: usize = lines.iter().map(|l| l.2.len().saturating_sub(1)).sum();
    let mut out: [Vec<Line>; 2] = [vec![], vec![]];
    let mut g = 0;
    // Lignes dans l'ordre de l'écran
    let cross = |a: usize, b: usize| {
        let (p, q) = if lines[a].0 <= lines[b].0 { (a, b) } else { (b, a) };
        (lines[p].1, lines[q].0)
    };
    let gaps: Vec<Vec<(f32, f32)>> = lines.iter().map(|l| l.2.windows(2).map(|w| if w[0].1 <= w[1].0 + 0.01 { (w[0].1, w[1].0) } else { (w[1].1, w[0].0) }).collect()).collect();
    for (k, l) in lines.iter().enumerate() {
        let near = |o: Option<usize>| -> Option<Cross> {
            let o = o.filter(|o| *o < nl)?;
            let (a, b) = cross(k, o);
            Some(Cross { at: None, w: b - a, rw: border(st, la, k.min(o), nl - 1).width(), open: true, deco: !(row && cut(a, b).is_some()) })
        };
        let (mut p, mut n) = (near(k.checked_sub(1)), near(Some(k + 1)));
        let rev = nl > 1 && lines[0].0 > lines[nl - 1].0;
        if rev {
            std::mem::swap(&mut p, &mut n)
        }
        // Les filets d'une ligne vont jusqu'à la coupure qui la suit ou la précède
        let (mut l0, mut l1) = (l.0, l.1);
        if row {
            for o in [k.checked_sub(1), Some(k + 1)].into_iter().flatten().filter(|o| *o < nl) {
                let (a, b) = cross(k, o);
                if let Some(e) = cut(a, b) {
                    if lines[o].0 > l.0 { l1 = l1.max(e) } else { l0 = l0.min(e) }
                }
            }
        }
        for (a, b) in &gaps[k] {
            out[ia].push(Line { pos: (a + b) / 2.0, i: g, n: ng, segs: vec![Seg { a: l0, b: l1, show: true, shut: false }], cut: !row && cut(*a, *b).is_some(), x: vec![], ends: [p, n] });
            g += 1
        }
    }
    let brk = st.gaps.ax[la].brk == 2;
    for k in 0..nl.saturating_sub(1) {
        let (a, b) = cross(k, k + 1);
        let mut segs = vec![];
        let mut x = vec![];
        let mut at = 0.0;
        if brk {
            let base: Vec<usize> = (0..=k + 1).scan(0, |s, i| { let r = *s; *s += gaps[i].len(); Some(r) }).collect();
            let mut v: Vec<(f32, f32, usize)> = [k, k + 1].iter().flat_map(|i| { let b = base[*i]; gaps[*i].iter().enumerate().map(move |(j, g)| (g.0, g.1, b + j)) }).collect();
            v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            let mut m: Vec<(f32, f32, usize)> = vec![];
            for g in v {
                match m.last_mut() {
                    Some(l) if g.0 < l.1 => l.1 = l.1.max(g.1),
                    _ => m.push(g),
                }
            }
            for g in m {
                segs.push(Seg { a: at, b: g.0, show: true, shut: false });
                x.push(Cross { at: None, w: g.1 - g.0, rw: border(st, ia, g.2, ng).width(), open: true, deco: true });
                at = g.1
            }
        }
        segs.push(Seg { a: at, b: inner, show: true, shut: false });
        out[la].push(Line { pos: (a + b) / 2.0, i: k, n: nl - 1, segs, cut: row && cut(a, b).is_some(), x, ends: [None, None] })
    }
    both(st, out)
}
pub type G = Rc<Deco>;
