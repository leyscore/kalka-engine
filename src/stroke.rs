//! Contours : traits, raccords, bouts, tirets, rectangles arrondis.
use crate::fonts::Seg;
use crate::geom::Rect;
use crate::raster::{Path, polys};

type P = (f32, f32);
const K: f32 = 0.5522848;

/// Rayons [haut gauche, haut droite, bas droite, bas gauche] et forme des coins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RRect {
    pub r: Rect,
    pub rad: [(f32, f32); 4],
    pub shape: [f32; 4],
    /// Par coin, retrait des bords de départ et d'arrivée (sens horaire) depuis la boîte d'origine :
    /// un coin biseauté, creusé ou en encoche garde ses rayons et se décale le long de ses normales.
    pub cut: [(f32, f32); 4],
}
/// Le coin suit un décalage de sa courbe d'origine au lieu de changer de rayon.
fn moved(s: f32) -> bool {
    s != 2.0 && !s.is_infinite()
}
impl RRect {
    pub fn rect(r: Rect) -> RRect {
        RRect { r, rad: [(0.0, 0.0); 4], shape: [2.0; 4], cut: [(0.0, 0.0); 4] }
    }
    pub fn square(&self) -> bool {
        self.rad.iter().zip(&self.shape).all(|(r, s)| r.0 <= 0.0 || r.1 <= 0.0 || s.is_infinite())
    }
    /// Réduit les rayons qui se chevauchent.
    pub fn fit(mut self) -> RRect {
        let r = &self.rad;
        let mut f = 1f32;
        for (s, l) in [(r[0].0 + r[1].0, self.r.w), (r[3].0 + r[2].0, self.r.w), (r[0].1 + r[3].1, self.r.h), (r[1].1 + r[2].1, self.r.h)] {
            if s > l && s > 0.0 {
                f = f.min(l / s)
            }
        }
        if f < 1.0 {
            for x in self.rad.iter_mut() {
                *x = (x.0 * f, x.1 * f)
            }
        }
        self
    }
    /// Bord intérieur : haut, droite, bas, gauche.
    pub fn inset(&self, e: [f32; 4]) -> RRect {
        let s = |v: f32, d: f32| (v - d).max(0.0);
        let r = &self.rad;
        let rad = [(s(r[0].0, e[3]), s(r[0].1, e[0])), (s(r[1].0, e[1]), s(r[1].1, e[0])), (s(r[2].0, e[1]), s(r[2].1, e[2])), (s(r[3].0, e[3]), s(r[3].1, e[2]))];
        RRect {
            r: self.r.inset(e),
            rad: std::array::from_fn(|i| if moved(self.shape[i]) { r[i] } else { rad[i] }),
            shape: self.shape,
            cut: std::array::from_fn(|i| (self.cut[i].0 + e[(i + 3) % 4], self.cut[i].1 + e[i])),
        }
    }
    /// Agrandit, tout rayon grandit d'autant (contours extérieurs).
    pub fn widen(&self, v: f32) -> RRect {
        let mut q = self.outset(v);
        if v > 0.0 {
            for i in (0..4).filter(|i| self.shape[*i] == 2.0 && self.rad[*i].0 > 0.0 && self.rad[*i].1 > 0.0) {
                q.rad[i] = (self.rad[i].0 + v, self.rad[i].1 + v)
            }
        }
        q
    }
    /// Agrandit, les petits rayons grandissent moins (ombres, contours).
    pub fn outset(&self, v: f32) -> RRect {
        if v <= 0.0 {
            return self.inset([-v; 4]);
        }
        // Plus le coin couvre une grande part de la boîte, plus il grandit
        let part = |i: usize| 2.0 * (self.rad[i].0 / self.r.w.max(1e-3)).min(self.rad[i].1 / self.r.h.max(1e-3));
        let f = |x: f32, c: f32| if x <= 0.0 { 0.0 } else if x >= v || c >= 1.0 { x + v } else { x + v * (1.0 + (x / v - 1.0).powi(3) * (1.0 - c.powi(3))) };
        // Un coin bombé garde sa courbe, élargie ; les autres se décalent
        let grown = |i: usize| !moved(self.shape[i]) || self.shape[i] >= 2.0;
        RRect {
            r: self.r.grow(v),
            rad: std::array::from_fn(|i| if grown(i) { (f(self.rad[i].0, part(i)), f(self.rad[i].1, part(i))) } else { self.rad[i] }),
            shape: self.shape,
            cut: std::array::from_fn(|i| if grown(i) { self.cut[i] } else { (self.cut[i].0 - v, self.cut[i].1 - v) }),
        }
    }
    pub fn path(&self) -> Path {
        let mut p = vec![];
        self.add(&mut p);
        p
    }
    pub fn add(&self, p: &mut Path) {
        let r = &self.r;
        if self.square() {
            p.extend([Seg::M(r.x, r.y), Seg::L(r.r(), r.y), Seg::L(r.r(), r.b()), Seg::L(r.x, r.b()), Seg::Z]);
            return;
        }
        let d = &self.rad;
        // Départ en haut à gauche : les tirets d'une bordure en dépendent
        let any = self.shape.iter().any(|s| *s < 2.0);
        if !any {
            p.push(Seg::M(r.x + d[0].0, r.y))
        }
        let from = p.len();
        let corner = |p: &mut Path, i: usize, a: P, c: P, b: P| {
            // de a vers b autour du coin c
            if !moved(self.shape[i]) || d[i].0 <= 0.0 || d[i].1 <= 0.0 {
                p.push(Seg::L(a.0, a.1))
            }
            if (a.0 == b.0 && a.1 == b.1) || d[i].0 <= 0.0 || d[i].1 <= 0.0 {
                p.push(Seg::L(c.0, c.1));
                p.push(Seg::L(b.0, b.1));
                return;
            }
            let s = self.shape[i];
            if s == 2.0 {
                p.push(Seg::C(a.0 + (c.0 - a.0) * K, a.1 + (c.1 - a.1) * K, b.0 + (c.0 - b.0) * K, b.1 + (c.1 - b.1) * K, b.0, b.1))
            } else if s.is_infinite() {
                p.push(Seg::L(c.0, c.1));
                p.push(Seg::L(b.0, b.1))
            } else {
                shaped(p, a, c, b, s, self.cut[i].0, self.cut[i].1)
            }
        };
        let mut mark = [from; 5];
        corner(p, 1, (r.r() - d[1].0, r.y), (r.r(), r.y), (r.r(), r.y + d[1].1));
        mark[1] = p.len();
        corner(p, 2, (r.r(), r.b() - d[2].1), (r.r(), r.b()), (r.r() - d[2].0, r.b()));
        mark[2] = p.len();
        corner(p, 3, (r.x + d[3].0, r.b()), (r.x, r.b()), (r.x, r.b() - d[3].1));
        mark[3] = p.len();
        corner(p, 0, (r.x, r.y + d[0].1), (r.x, r.y), (r.x + d[0].0, r.y));
        mark[4] = p.len();
        if any {
            uncross(p, mark);
            if let Seg::L(x, y) = p[from] {
                p[from] = Seg::M(x, y)
            }
        }
        p.push(Seg::Z)
    }
}
/// Deux coins voisins qui se croisent s'arrêtent à leur rencontre.
fn uncross(p: &mut Path, mark: [usize; 5]) {
    let end = |s: &Seg| match *s {
        Seg::M(x, y) | Seg::L(x, y) | Seg::Q(_, _, x, y) | Seg::C(_, _, _, _, x, y) => (x, y),
        Seg::Z => (0.0, 0.0),
    };
    let edge = [(0.0, 1.0), (-1.0, 0.0), (0.0, -1.0), (1.0, 0.0)];
    let back = |i: usize| {
        let (a, b) = (end(&p[mark[i + 1] - 1]), end(&p[mark[(i + 1) % 4]]));
        (b.0 - a.0) * edge[i].0 + (b.1 - a.1) * edge[i].1 < -0.01
    };
    if !(0..4).any(back) {
        return;
    }
    let mut c: [Vec<P>; 4] = std::array::from_fn(|i| {
        let mut v: Vec<P> = vec![];
        for s in &p[mark[i]..mark[i + 1]] {
            if let (Seg::C(x1, y1, x2, y2, x, y), Some(&a)) = (*s, v.last()) {
                for k in 1..=24 {
                    let t = k as f32 / 24.0;
                    let u = 1.0 - t;
                    let f = |a: f32, b: f32, c: f32, d: f32| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d;
                    v.push((f(a.0, x1, x2, x), f(a.1, y1, y2, y)))
                }
            } else {
                v.push(end(s))
            }
        }
        v
    });
    for i in 0..4 {
        let j = (i + 1) % 4;
        // Première rencontre en suivant le premier coin
        let hit = (1..c[i].len()).find_map(|a| {
            let (p0, p1) = (c[i][a - 1], c[i][a]);
            (1..c[j].len()).rev().find_map(|b| {
                let (q0, q1) = (c[j][b - 1], c[j][b]);
                let (d, e) = ((p1.0 - p0.0, p1.1 - p0.1), (q1.0 - q0.0, q1.1 - q0.1));
                let z = d.0 * e.1 - d.1 * e.0;
                let g = (q0.0 - p0.0, q0.1 - p0.1);
                let (t, u) = ((g.0 * e.1 - g.1 * e.0) / z, (g.0 * d.1 - g.1 * d.0) / z);
                (z != 0.0 && (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then(|| (a, b, (p0.0 + d.0 * t, p0.1 + d.1 * t)))
            })
        });
        if let Some((a, b, x)) = hit {
            c[i].truncate(a);
            c[i].push(x);
            c[j].drain(..b);
            c[j].insert(0, x)
        }
    }
    p.truncate(mark[0]);
    p.extend(c.iter().flatten().map(|v| Seg::L(v.0, v.1)))
}
/// Coin en superellipse `s`, de `a` vers `b` autour du coin `c` de la boîte courante. `ta`, `tb` :
/// retrait des deux bords depuis la boîte d'origine, où la courbe a ses vrais rayons.
fn shaped(p: &mut Path, a: P, c: P, b: P, s: f32, ta: f32, tb: f32) {
    // Repère du coin : `u` le long du bord de départ, `v` vers l'intérieur, tous deux depuis le coin
    let (rx, ry) = (((a.0 - c.0).abs() + (a.1 - c.1).abs()), ((b.0 - c.0).abs() + (b.1 - c.1).abs()));
    let (du, dv) = (((a.0 - c.0) / rx, (a.1 - c.1) / rx), ((b.0 - c.0) / ry, (b.1 - c.1) / ry));
    let at = |u: f32, v: f32| Seg::L(c.0 + du.0 * u + dv.0 * v, c.1 + du.1 * u + dv.1 * v);
    // Tangente au départ : celle d'une courbe du second degré par le milieu du coin
    let q = 2.0 * 0.5f32.powf(1.0 / s.clamp(0.5, 2.0)) - 0.5;
    let unit = |x: f32, y: f32| {
        let l = x.hypot(y).max(1e-6);
        (x / l, y / l)
    };
    let (na, nb) = (unit((1.0 - q) * ry, q * rx), unit(q * ry, (1.0 - q) * rx));
    // Extrémités de la courbe décalée, mesurées depuis le coin de la boîte courante
    let (a1, b1) = ((rx + na.0 * ta - tb, na.1 * ta - ta), (nb.0 * tb - tb, ry + nb.1 * tb - ta));
    let mut v: Vec<P> = vec![a1];
    let (w, h) = (a1.0 - b1.0, b1.1 - a1.1);
    if w > 0.0 && h > 0.0 {
        if s <= 0.001 {
            v.push((a1.0, b1.1))
        } else if s != 1.0 {
            // Une courbe creuse est le miroir de la courbe bombée opposée
            let (e, hollow) = if s < 1.0 { (2.0 * s, true) } else { (2.0 / s, false) };
            let n = 48;
            for k in 1..n {
                let t = std::f32::consts::FRAC_PI_2 * k as f32 / n as f32;
                let (x, y) = (t.cos().powf(e), t.sin().powf(e));
                v.push(if hollow { (b1.0 + w * x, a1.1 + h * y) } else { (a1.0 - w * y, b1.1 - h * x) })
            }
        }
    }
    v.push(b1);
    // Bords agrandis : la courbe se prolonge tout droit jusqu'au bord
    if a1.1 > 0.0 {
        let k = a1.1 / na.0.max(1e-6);
        v.insert(0, (a1.0 + na.1 * k, 0.0))
    }
    if b1.0 > 0.0 {
        let k = b1.0 / nb.1.max(1e-6);
        v.push((0.0, b1.1 + nb.0 * k))
    }
    // Bords rétrécis : seule la partie dans la boîte reste
    for side in 0..2 {
        let d = |p: &P| if side == 0 { p.1 } else { p.0 };
        let mut o: Vec<P> = Vec::with_capacity(v.len());
        for (i, z) in v.iter().enumerate() {
            if i > 0 {
                let y = v[i - 1];
                if (d(&y) < 0.0) != (d(z) < 0.0) {
                    let t = d(&y) / (d(&y) - d(z));
                    o.push((y.0 + (z.0 - y.0) * t, y.1 + (z.1 - y.1) * t))
                }
            }
            if d(z) >= 0.0 {
                o.push(*z)
            }
        }
        v = o
    }
    if v.is_empty() {
        v.push((0.0, 0.0))
    }
    p.extend(v.into_iter().map(|z| at(z.0, z.1)))
}
pub fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> Path {
    let (a, b) = (rx * K, ry * K);
    vec![
        Seg::M(cx + rx, cy),
        Seg::C(cx + rx, cy + b, cx + a, cy + ry, cx, cy + ry),
        Seg::C(cx - a, cy + ry, cx - rx, cy + b, cx - rx, cy),
        Seg::C(cx - rx, cy - b, cx - a, cy - ry, cx, cy - ry),
        Seg::C(cx + a, cy - ry, cx + rx, cy - b, cx + rx, cy),
        Seg::Z,
    ]
}

#[derive(Clone, Debug)]
pub struct Stroke {
    pub w: f32,
    /// 0 droit, 1 rond, 2 carré
    pub cap: u8,
    /// 0 pointe, 1 rond, 2 biseau
    pub join: u8,
    pub miter: f32,
    pub dash: Vec<f32>,
    pub off: f32,
}
impl Stroke {
    pub fn new(w: f32) -> Stroke {
        Stroke { w, cap: 0, join: 0, miter: 4.0, dash: vec![], off: 0.0 }
    }
}

fn poly(o: &mut Path, v: &[P]) {
    // Toujours dans le même sens, pour que les morceaux s'ajoutent
    let mut a = 0.0;
    for i in 0..v.len() {
        let (p, q) = (v[i], v[(i + 1) % v.len()]);
        a += p.0 * q.1 - q.0 * p.1
    }
    if a == 0.0 {
        return;
    }
    let it: Vec<P> = if a > 0.0 { v.to_vec() } else { v.iter().rev().copied().collect() };
    o.push(Seg::M(it[0].0, it[0].1));
    for p in &it[1..] {
        o.push(Seg::L(p.0, p.1))
    }
    o.push(Seg::Z)
}
fn round(o: &mut Path, c: P, r: f32) {
    o.extend(ellipse(c.0, c.1, r, r))
}
fn norm(a: P, b: P) -> P {
    let (x, y) = (b.0 - a.0, b.1 - a.1);
    let l = (x * x + y * y).sqrt();
    if l < 1e-9 { (0.0, 0.0) } else { (x / l, y / l) }
}

/// Coupe un contour en tirets.
pub fn dash(v: &[P], closed: bool, d: &[f32], off: f32) -> Vec<Vec<P>> {
    let sum: f32 = d.iter().sum();
    if sum <= 0.0 || !sum.is_finite() {
        return vec![v.to_vec()];
    }
    let mut pts = v.to_vec();
    if closed {
        pts.push(v[0])
    }
    let n = d.len();
    let mut o = off.rem_euclid(sum * if n % 2 == 1 { 2.0 } else { 1.0 });
    let mut i = 0;
    while o > 0.0 && o >= d[i % n] {
        o -= d[i % n];
        i += 1;
        if i > 100000 {
            break;
        }
    }
    let mut left = d[i % n] - o;
    let mut out: Vec<Vec<P>> = vec![];
    let mut cur: Vec<P> = if i % 2 == 0 { vec![pts[0]] } else { vec![] };
    let first_on = i % 2 == 0;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let l = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        if l <= 0.0 {
            continue;
        }
        let mut p = 0f32;
        while l - p > left {
            p += left;
            let t = p / l;
            let q = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            if i % 2 == 0 {
                cur.push(q);
                if cur.len() == 2 && cur[0] == cur[1] {
                    // Point : garde la direction pour les bouts
                    let u = norm(a, b);
                    cur[1] = (q.0 + u.0 * 1e-3, q.1 + u.1 * 1e-3)
                }
                out.push(std::mem::take(&mut cur))
            } else {
                cur = vec![q]
            }
            i += 1;
            left = d[i % n];
            if out.len() > 200000 {
                return out;
            }
        }
        left -= l - p;
        if i % 2 == 0 {
            cur.push(b)
        }
    }
    if cur.len() > 1 {
        if closed && first_on && !out.is_empty() {
            // Le dernier tiret rejoint le premier
            let f = out.remove(0);
            cur.extend(f.into_iter().skip(1))
        }
        out.push(cur)
    }
    out
}

/// Tracé rempli qui couvre le trait (règle non nulle).
pub fn stroke(p: &Path, s: &Stroke, tol: f32) -> Path {
    let mut o = vec![];
    let h = s.w / 2.0;
    if h <= 0.0 {
        return o;
    }
    for (v, closed) in polys(p, tol) {
        let mut v = v;
        v.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5);
        if closed && v.len() > 1 {
            let (a, z) = (v[0], v[v.len() - 1]);
            if (a.0 - z.0).abs() < 1e-5 && (a.1 - z.1).abs() < 1e-5 {
                v.pop();
            }
        }
        if v.len() < 2 {
            if s.cap == 1 {
                round(&mut o, v[0], h)
            } else if s.cap == 2 {
                let (x, y) = v[0];
                poly(&mut o, &[(x - h, y - h), (x + h, y - h), (x + h, y + h), (x - h, y + h)])
            }
            continue;
        }
        if s.dash.is_empty() {
            line(&mut o, &v, closed, s, h, tol)
        } else {
            for d in dash(&v, closed, &s.dash, s.off) {
                line(&mut o, &d, false, s, h, tol)
            }
        }
    }
    o
}
fn line(o: &mut Path, v: &[P], closed: bool, s: &Stroke, h: f32, tol: f32) {
    let n = v.len();
    if n < 2 {
        return;
    }
    let m = if closed { n } else { n - 1 };
    for i in 0..m {
        let (a, b) = (v[i], v[(i + 1) % n]);
        let u = norm(a, b);
        if u == (0.0, 0.0) {
            continue;
        }
        let (mut a, mut b) = (a, b);
        if !closed && s.cap == 2 {
            if i == 0 {
                a = (a.0 - u.0 * h, a.1 - u.1 * h)
            }
            if i == m - 1 {
                b = (b.0 + u.0 * h, b.1 + u.1 * h)
            }
        }
        let d = (-u.1 * h, u.0 * h);
        poly(o, &[(a.0 + d.0, a.1 + d.1), (b.0 + d.0, b.1 + d.1), (b.0 - d.0, b.1 - d.1), (a.0 - d.0, a.1 - d.1)])
    }
    if !closed && s.cap == 1 {
        round(o, v[0], h);
        round(o, v[n - 1], h)
    }
    let js = if closed { 0..n } else { 1..n - 1 };
    for i in js {
        let (a, b, c) = (v[(i + n - 1) % n], v[i], v[(i + 1) % n]);
        let (u, w) = (norm(a, b), norm(b, c));
        let cr = u.0 * w.1 - u.1 * w.0;
        let dt = u.0 * w.0 + u.1 * w.1;
        if cr.abs() < 1e-6 && dt > 0.0 {
            continue;
        }
        // Un angle presque plat (courbe aplatie) : un simple biseau suffit
        let flat = dt > 0.0 && h * (1.0 - dt) < tol * 0.5;
        let g = if cr > 0.0 { -h } else { h };
        let (p, q) = ((b.0 - u.1 * g, b.1 + u.0 * g), (b.0 - w.1 * g, b.1 + w.0 * g));
        if s.join == 1 && !flat {
            round(o, b, h);
            continue;
        }
        if s.join == 0 || flat {
            // 1/sin(θ/2)
            let k = ((1.0 + dt) / 2.0).max(0.0).sqrt();
            if k > 1e-4 && (1.0 / k <= s.miter || flat) {
                let l = h / k;
                let bis = {
                    let (x, y) = (p.0 + q.0 - 2.0 * b.0, p.1 + q.1 - 2.0 * b.1);
                    let z = (x * x + y * y).sqrt().max(1e-9);
                    (x / z, y / z)
                };
                poly(o, &[b, p, (b.0 + bis.0 * l, b.1 + bis.1 * l), q]);
                continue;
            }
        }
        poly(o, &[b, p, q])
    }
}

/// Longueur d'un contour.
pub fn length(v: &[P], closed: bool) -> f32 {
    let mut l = 0.0;
    for i in 0..v.len() - if closed { 0 } else { 1 } {
        let (a, b) = (v[i], v[(i + 1) % v.len()]);
        l += ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
    }
    l
}
/// Point et angle (radians) à une distance donnée le long d'un tracé.
pub fn point_at(p: &Path, d: f32) -> Option<(f32, f32, f32)> {
    let mut d = d;
    let mut last = None;
    for (v, closed) in polys(p, 0.01) {
        let n = v.len();
        for i in 0..n - if closed { 0 } else { 1 } {
            let (a, b) = (v[i], v[(i + 1) % n]);
            let l = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
            if l <= 0.0 {
                continue;
            }
            let an = (b.1 - a.1).atan2(b.0 - a.0);
            if d <= l {
                let t = d / l;
                return Some((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, an));
            }
            d -= l;
            last = Some((b.0, b.1, an))
        }
    }
    last
}
pub fn path_len(p: &Path) -> f32 {
    polys(p, 0.01).iter().filter(|v| v.0.len() > 1).map(|v| length(&v.0, v.1)).sum()
}
