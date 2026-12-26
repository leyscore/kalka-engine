//! Remplissage des tracés avec un bord adouci, au même rendu que Chromium :
//! peu de morceaux par courbe, hauteurs calées au quart de pixel, couverture comptée en 256es.
use crate::geom::*;
use crate::fonts::Seg;
use crate::raster::{Mask, Path};

type P = (f32, f32);
/// Un côté du tracé, de haut en bas, avec ses morceaux.
struct Edge {
    /// 1 s'il descend dans le sens du tracé, -1 s'il monte
    dir: i32,
    v: Vec<Bit>,
}
#[derive(Clone, Copy)]
struct Bit {
    a: P,
    b: P,
    /// Pente : déplacement de côté pour un pixel de haut
    k: f32,
    /// La courbe continue après ce morceau : son virage est-il doux ?
    soft: Option<bool>,
}

fn quarter(y: f32) -> f32 {
    (y * 4.0 + 0.5).floor() * 0.25
}
/// Coordonnée coupée au 256e.
fn cut(v: f32) -> f32 {
    (v * 256.0).trunc() / 256.0
}
fn mix(a: P, b: P, t: f32) -> P {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}
/// Nombre de fois où une courbe est coupée en deux, selon son écart à la corde.
fn halvings(dx: f32, dy: f32) -> u32 {
    let (a, b) = (dx.abs().max(dy.abs()), dx.abs().min(dy.abs()));
    let d = (((a + b / 2.0) * 256.0) as u32).saturating_add(16) >> 5;
    (32 - d.leading_zeros()) >> 1
}

#[derive(Default)]
struct Edges(Vec<Edge>);
impl Edges {
    fn push(&mut self, up: bool, v: Vec<Bit>) {
        if !v.is_empty() {
            self.0.push(Edge { dir: if up { -1 } else { 1 }, v })
        }
    }
    fn line(&mut self, a: P, b: P) {
        let (a, b) = ((cut(a.0), quarter(cut(a.1))), (cut(b.0), quarter(cut(b.1))));
        let up = a.1 > b.1;
        let (a, b) = if up { (b, a) } else { (a, b) };
        if a.1 != b.1 {
            self.push(up, vec![Bit { a, b, k: (b.0 - a.0) / (b.1 - a.1), soft: None }])
        }
    }
    /// Courbe qui ne change pas de sens en hauteur, coupée en `n` : `at` donne ses points.
    fn quad1(&mut self, a: P, q: P, e: P) {
        let up = a.1 > e.1;
        let (a, e) = if up { (e, a) } else { (a, e) };
        let [a, q, e] = [a, q, e].map(|p| (cut(p.0), cut(p.1)));
        let end = quarter(e.1);
        // La courbe entière suit le calage de son départ
        let lift = quarter(a.1) - a.1;
        let mut s = (a.0, quarter(a.1));
        if s.1 == end {
            return;
        }
        let n = 1u32 << halvings((2.0 * q.0 - a.0 - e.0) / 4.0, (2.0 * q.1 - a.1 - e.1) / 4.0).clamp(1, 6);
        let at = |i: u32| {
            let t = i as f32 / n as f32;
            let v = mix(mix(a, q, t), mix(q, e, t), t);
            (v.0, v.1 + lift)
        };
        // Écart entre deux pas successifs, constant sur une telle courbe
        let nn = (n * n) as f32;
        let dd = (2.0 * (a.0 - 2.0 * q.0 + e.0) / nn, 2.0 * (a.1 - 2.0 * q.1 + e.1) / nn);
        let mut o = s;
        let mut out = vec![];
        for i in 1..=n {
            let v = if i == n { e } else { at(i) };
            let d = (v.0 - o.0, v.1 - o.1);
            let z = if i == n {
                (v.0, end)
            } else if d.1 >= 2.0 && d.1 * 64.0 > d.0.abs() {
                // Raide : le morceau s'arrête sur une ligne de pixels
                let y = (v.1 + 0.5).floor().min(end);
                (v.0 - (v.0 - s.0) / (v.1 - s.1) * (v.1 - y), y)
            } else {
                (v.0, quarter(v.1).min(end))
            };
            o = v;
            if z.1 > s.1 {
                let w = (d.0 + dd.0, d.1 + dd.1);
                let soft = (i < n).then(|| w.0.abs() / 2.0 >= dd.0.abs() && w.1.abs() / 2.0 >= dd.1.abs() && w.1 - dd.1 >= 1.0);
                out.push(Bit { a: s, b: z, k: (z.0 - s.0) / (z.1 - s.1), soft });
                s = z
            }
        }
        self.push(up, out)
    }
    fn quad(&mut self, c: P, q: P, e: P) {
        if (q.1 - c.1) * (e.1 - q.1) < 0.0 {
            let t = (c.1 - q.1) / (c.1 - 2.0 * q.1 + e.1);
            let (u, v) = (mix(c, q, t), mix(q, e, t));
            let h = mix(u, v, t);
            self.quad1(c, (u.0, h.1), h);
            self.quad1(h, (v.0, h.1), e)
        } else {
            self.quad1(c, q, e)
        }
    }
    fn cubic1(&mut self, a: P, q: P, r: P, e: P) {
        let up = a.1 > e.1;
        let (a, q, r, e) = if up { (e, r, q, a) } else { (a, q, r, e) };
        let [a, q, r, e] = [a, q, r, e].map(|p| (cut(p.0), cut(p.1)));
        let end = quarter(e.1);
        let lift = quarter(a.1) - a.1;
        let mut s = (a.0, quarter(a.1));
        if s.1 == end {
            return;
        }
        let far = |a: f32, b: f32, c: f32, d: f32| ((8.0 * a - 15.0 * b + 6.0 * c + d).abs().max((a + 6.0 * b - 15.0 * c + 8.0 * d).abs())) * 19.0 / 512.0;
        let n = 1u32 << (halvings(far(a.0, q.0, r.0, e.0), far(a.1, q.1, r.1, e.1)) + 1).min(6);
        let at = |i: u32| {
            let t = i as f32 / n as f32;
            let (x, y, z) = (mix(a, q, t), mix(q, r, t), mix(r, e, t));
            let v = mix(mix(x, y, t), mix(y, z, t), t);
            (v.0, v.1 + lift)
        };
        let mut out = vec![];
        for i in 1..=n {
            let v = if i == n { e } else { at(i) };
            let z = (v.0, quarter(v.1).min(end).max(s.1));
            if z.1 > s.1 {
                let soft = (i < n).then(|| {
                    let (p, t, u) = (at(i), at(i + 1), at(i + 2));
                    let (d, f) = ((t.0 - p.0, t.1 - p.1), (u.0 - t.0, u.1 - t.1));
                    let g = (f.0 - d.0, f.1 - d.1);
                    d.0.abs() / 2.0 >= g.0.abs() && d.1.abs() / 2.0 >= g.1.abs() && d.1 - g.1 >= 1.0
                });
                out.push(Bit { a: s, b: z, k: (z.0 - s.0) / (z.1 - s.1), soft })
            }
            s = z
        }
        self.push(up, out)
    }
    fn cubic(&mut self, c: P, q: P, r: P, e: P) {
        // Coupe aux sommets et aux creux
        let (d0, d1, d2) = (q.1 - c.1, r.1 - q.1, e.1 - r.1);
        let (k2, k1, k0) = (d0 - 2.0 * d1 + d2, 2.0 * (d1 - d0), d0);
        let mut ts = [2.0f32; 2];
        if k2.abs() > 1e-6 {
            let d = k1 * k1 - 4.0 * k2 * k0;
            if d > 0.0 {
                let d = d.sqrt();
                ts = [(-k1 - d) / (2.0 * k2), (-k1 + d) / (2.0 * k2)]
            }
        } else if k1 != 0.0 {
            ts[0] = -k0 / k1
        }
        ts.sort_by(f32::total_cmp);
        let (mut a, mut q, mut r, mut from) = (c, q, r, 0.0);
        for t in ts {
            if !(t > 1e-5 && t < 1.0 - 1e-5 && t > from) {
                continue;
            }
            let u = (t - from) / (1.0 - from);
            let (x, y, z) = (mix(a, q, u), mix(q, r, u), mix(r, e, u));
            let (v, w) = (mix(x, y, u), mix(y, z, u));
            let h = mix(v, w, u);
            self.cubic1(a, x, (v.0, h.1), h);
            (a, q, r, from) = (h, (w.0, h.1), z, t)
        }
        self.cubic1(a, q, r, e)
    }
}

/// Le tracé tourne-t-il toujours du même côté, en un seul tour ?
fn convex(pts: &[P]) -> bool {
    let (mut turn, mut first, mut last) = (0.0f32, None, None::<P>);
    let (mut sx, mut sy, mut nx, mut ny) = (0.0f32, 0.0f32, 0, 0);
    let n = pts.len();
    let mut step = |d: P| {
        if let Some(l) = last {
            let c = l.0 * d.1 - l.1 * d.0;
            let small = 1e-5 * (l.0.abs() + l.1.abs()) * (d.0.abs() + d.1.abs());
            if c.abs() > small {
                if turn * c < 0.0 {
                    return false;
                }
                turn = c
            } else if l.0 * d.0 + l.1 * d.1 < 0.0 {
                return false;
            }
        }
        for (s, v, n) in [(&mut sx, d.0, &mut nx), (&mut sy, d.1, &mut ny)] {
            if v != 0.0 {
                if *s * v < 0.0 {
                    *n += 1
                }
                *s = v
            }
        }
        last = Some(d);
        true
    };
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let d = (b.0 - a.0, b.1 - a.1);
        if d.0 == 0.0 && d.1 == 0.0 {
            continue;
        }
        first.get_or_insert(d);
        if !step(d) {
            return false;
        }
    }
    first.is_some_and(&mut step) && nx <= 3 && ny <= 3
}

/// Compte des couvertures, en 256es, sur un rectangle de pixels.
struct Acc {
    x: i32,
    y: i32,
    w: usize,
    h: usize,
    st: usize,
    a: Vec<i32>,
}
impl Acc {
    fn row(&mut self, y: i32) -> &mut [i32] {
        let y = (y - self.y) as usize;
        &mut self.a[y * self.st..][..self.st]
    }
    /// Un bord traverse une bande de hauteur `full` : de `a` à `b`, avec `dy` = hauteur par pixel de côté.
    /// `enter` : on entre dans la forme, sinon on en sort.
    fn put(&mut self, y: i32, a: f32, b: f32, dy: f32, full: i32, enter: bool, dir: i32) {
        // Aire d'un triangle, avec ses côtés au trente-deuxième
        let tri = |a: f32, dy: f32| {
            let f = |v: f32| (v * 32.0) as i32;
            ((f(a) * f(a) * f(dy.min(1000.0))) >> 8).min(full)
        };
        let (a, b) = (a.min(b) - self.x as f32, a.max(b) - self.x as f32);
        let w = self.w as i32;
        let line = self.row(y);
        if b <= 0.0 {
            line[0] += dir * full;
            return;
        }
        if a >= w as f32 {
            return;
        }
        let i = a.floor();
        let n = (b.ceil() - i).max(1.0) as i32;
        let (u, v, i) = (a - i, b - i, i as i32);
        let mut last = 0;
        let mut put = |j: i32, c: i32| {
            let x = (i + j).max(0);
            if x < w {
                line[x as usize] += dir * (c - last)
            }
            last = c
        };
        if n == 1 {
            let part = |c: f32| {
                let c = (c * 128.0) as i32;
                if full == 255 { c.min(255) } else { (c * full) >> 8 }
            };
            put(0, if enter { part(2.0 - u - v) } else { full - part(u + v) })
        } else {
            let (first, end) = (1.0 - u, v - (n - 1) as f32);
            // Colonnes du milieu, sans parcourir celles qui sont hors de l'image
            let mid = (-i).clamp(1, n - 1)..(w - i).clamp(1, n - 1);
            if n == 2 {
                put(0, tri(first, dy));
                put(1, full - tri(end, dy))
            } else if enter {
                put(0, tri(first, dy));
                for j in mid {
                    put(j, full - ((end * dy + dy * ((n - 2 - j) as f32 + 0.5)) * 256.0) as i32)
                }
                put(n - 1, full - (end * end * dy * 128.0) as i32)
            } else {
                put(0, (first * first * dy * 128.0) as i32);
                for j in mid {
                    put(j, ((first * dy + dy * ((j - 1) as f32 + 0.5)) * 256.0) as i32)
                }
                put(n - 1, full - tri(end, dy))
            }
        }
        put(n, full)
    }
}
fn part(d: f32) -> i32 {
    (d * 255.0 + 0.5) as i32
}

/// Couverture d'un tracé dans un rectangle de l'image. Rien si le cas demande le calcul général.
pub fn cover(m: &H, p: &Path, eo: bool, r: [i32; 4]) -> Option<Mask> {
    if !m.affine() {
        return None;
    }
    let mut l = Edges::default();
    let (mut s, mut c, mut open, mut subs) = ((0f32, 0f32), (0f32, 0f32), false, 0);
    let mut pts: Vec<P> = vec![];
    let mut curved = false;
    for g in p {
        if !matches!(g, Seg::M(..) | Seg::Z) && !open {
            subs += 1;
            open = true;
            pts.push(c)
        }
        match *g {
            Seg::M(x, y) => {
                if open {
                    l.line(c, s);
                    open = false
                }
                s = m.at(x, y);
                c = s
            }
            Seg::L(x, y) => {
                let e = m.at(x, y);
                l.line(c, e);
                pts.push(e);
                c = e
            }
            Seg::Q(a, b, x, y) => {
                let (q, e) = (m.at(a, b), m.at(x, y));
                l.quad(c, q, e);
                curved = true;
                pts.extend([q, e]);
                c = e
            }
            Seg::C(a, b, a2, b2, x, y) => {
                let (q, r, e) = (m.at(a, b), m.at(a2, b2), m.at(x, y));
                if let Some(u) = crate::trace::corner(c, q, r, e) {
                    crate::trace::arc(c, u, e, |a, q, e| l.quad(a, q, e));
                    pts.extend([u, e])
                } else {
                    l.cubic(c, q, r, e);
                    pts.extend([q, r, e])
                }
                curved = true;
                c = e
            }
            Seg::Z => {
                if open {
                    l.line(c, s)
                }
                c = s;
                open = false
            }
        }
    }
    if open {
        l.line(c, s)
    }
    if pts.iter().any(|v| !(v.0.abs() < 1e6 && v.1.abs() < 1e6)) {
        return None;
    }
    // Un rectangle droit garde ses bords exacts
    let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
    if !curved && subs == 1 && pts.len() <= 5 && pts.windows(2).all(|w| near(w[0].0, w[1].0) || near(w[0].1, w[1].1)) {
        return None;
    }
    let mut l = l.0;
    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for e in l.iter().flat_map(|e| &e.v) {
        b = [b[0].min(e.a.0).min(e.b.0), b[1].min(e.a.1), b[2].max(e.a.0).max(e.b.0), b[3].max(e.b.1)]
    }
    let none = Mask { x: r[0], y: r[1], ..Mask::default() };
    if l.is_empty() {
        return Some(none);
    }
    let bx = [(b[0].floor() as i32).max(r[0]), (b[1].floor() as i32).max(r[1]), (b[2].ceil() as i32).min(r[2]), (b[3].ceil() as i32).min(r[3])];
    if bx[0] >= bx[2] || bx[1] >= bx[3] {
        return Some(none);
    }
    let (w, h) = ((bx[2] - bx[0]) as usize, (bx[3] - bx[1]) as usize);
    let mut acc = Acc { x: bx[0], y: bx[1], w, h, st: w + 2, a: vec![0; (w + 2) * h] };
    let mut cuts = vec![0u8; h];
    let (ww, hh) = ((b[2].ceil() - b[0].floor()) as i64, (b[3].ceil() - b[1].floor()) as i64);
    let small = ww <= 32 && (ww + 3) / 4 * 4 * hh <= 1024;
    if subs == 1 && l.len() >= 2 && convex(&pts) {
        walk(&mut l, &mut acc, &mut cuts, bx, b)
    } else {
        bands(&mut l, &mut acc, &mut cuts, eo, pts.len() as i64 > hh * 2)
    }
    let mut a = vec![0u8; w * h];
    for (y, (row, line)) in a.chunks_exact_mut(w).zip(acc.a.chunks_exact(acc.st)).enumerate() {
        let (mut s, mut x) = (0, 0);
        let mut last = 0u8;
        // Les grands tracés passent par des lignes compressées, où presque plein vaut plein
        let snap = !small && cuts[y] != 0;
        while x < w {
            if line[x] == 0 {
                let e = line[x..w].iter().position(|v| *v != 0).map_or(w, |n| x + n);
                if last != 0 {
                    row[x..e].fill(last)
                }
                x = e;
                continue;
            }
            s += line[x];
            let v = s.clamp(0, 255);
            last = if snap && v > 247 { 255 } else if snap && v < 8 { 0 } else { v as u8 };
            row[x] = last;
            x += 1
        }
    }
    Some(Mask { x: bx[0], y: bx[1], w: w as i32, h: h as i32, a })
}

/// Tracé quelconque : les traits descendent ensemble, gardés de gauche à droite. Chaque ligne de pixels est
/// coupée aux quarts où un trait commence, finit ou en croise un autre.
fn bands(l: &mut [Edge], acc: &mut Acc, cuts: &mut [u8], eo: bool, many: bool) {
    let key = |e: &Edge| (e.v[0].a.1, e.v[0].a.0, e.v[0].k);
    l.sort_by(|a, b| {
        let (a, b) = (key(a), key(b));
        a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.total_cmp(&b.2))
    });
    let l = &*l;
    #[derive(Clone, Copy)]
    struct On {
        e: u32,
        b: u32,
        x: f32,
        k: f32,
    }
    let bit = |o: &On| &l[o.e as usize].v[o.b as usize];
    // Passe au morceau qui contient la hauteur `y`
    let seat = |o: &mut On, y: f32| {
        let v = &l[o.e as usize].v;
        while v[o.b as usize].b.1 <= y {
            o.b += 1;
            if o.b as usize == v.len() {
                return false;
            }
        }
        let g = &v[o.b as usize];
        o.x = if g.a.1 == y { g.a.0 } else { g.a.0 + g.k * (y - g.a.1) };
        o.k = g.k;
        true
    };
    let cross = |a: &On, b: &On| a.x + a.k > b.x + b.k;
    let top = l[0].v[0].a.1;
    let mut y = top.max(acc.y as f32);
    let stop = (acc.y + acc.h as i32) as f32;
    let mut on: Vec<On> = vec![];
    let mut new = 0;
    let mut next = f32::MAX;
    while new < l.len() && l[new].v[0].a.1 <= y {
        let mut o = On { e: new as u32, b: 0, x: 0.0, k: 0.0 };
        new += 1;
        if seat(&mut o, y) {
            next = next.min(bit(&o).b.1);
            on.push(o)
        }
    }
    if y > top {
        on.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.k.total_cmp(&b.k)));
        if !many && on.windows(2).any(|w| cross(&w[0], &w[1])) {
            next = next.min(y + 0.25)
        }
    }
    if let Some(e) = l.get(new) {
        next = next.min(e.v[0].a.1)
    }
    let inside = |w: i32| if eo { w & 1 != 0 } else { w != 0 };
    while y < stop {
        if on.is_empty() {
            let Some(e) = l.get(new) else { return };
            y = e.v[0].a.1;
            if y >= stop {
                return;
            }
        } else {
            let mut ny = next.min(y.floor() + 1.0);
            // Trois quarts d'un coup se font en deux fois
            if ((ny - y) * 4.0) as i32 & 1 != 0 {
                ny = y + 0.25
            }
            let row = y.floor() as i32;
            let full = part(ny - y);
            if full < 255 {
                cuts[(row - acc.y) as usize] = 1
            }
            next = f32::MAX;
            let (mut w, mut left, mut far, mut kept) = (0, (0f32, 0f32, 0f32), f32::MIN, 0);
            for i in 0..on.len() {
                let mut o = on[i];
                let was = inside(w);
                w += l[o.e as usize].dir;
                let g = bit(&o);
                let nx = if g.b.1 == ny { g.b.0 } else { o.x + g.k * (ny - y) };
                if was != inside(w) {
                    if !was {
                        left = (o.x, nx, g.k)
                    } else if left.0 <= o.x {
                        let (mut a, mut b) = (left.1, nx);
                        if a > b {
                            a = (left.0.min(a).max(o.x.min(b)) + left.0.max(a).min(o.x.max(b))) / 2.0;
                            b = a
                        }
                        if left.0 != o.x || a != b {
                            acc.put(row, left.0, a, 1.0 / left.2.abs(), full, true, 1);
                            acc.put(row, o.x, b, 1.0 / g.k.abs(), full, false, -1)
                        }
                    }
                }
                if !seat(&mut o, ny) {
                    continue;
                }
                next = next.min(bit(&o).b.1);
                let mut at = kept;
                on[kept] = o;
                kept += 1;
                if o.x < far {
                    while at > 0 && on[at - 1].x > o.x {
                        on.swap(at - 1, at);
                        at -= 1
                    }
                } else {
                    far = o.x
                }
                if !many && at > 0 && cross(&on[at - 1], &on[at]) {
                    next = next.min(ny + 0.25)
                }
            }
            on.truncate(kept);
            y = ny
        }
        let mut was = None;
        while new < l.len() && l[new].v[0].a.1 <= y {
            let mut o = On { e: new as u32, b: 0, x: 0.0, k: 0.0 };
            new += 1;
            if !seat(&mut o, y) {
                continue;
            }
            next = next.min(bit(&o).b.1);
            let mut at = match was {
                None => on.iter().rposition(|v| v.x <= o.x).map_or(0, |i| i + 1),
                Some(i) => i + 1,
            };
            while at < on.len() && on[at].x < o.x {
                at += 1
            }
            was = Some(at);
            on.insert(at, o);
            if at > 0 && cross(&on[at - 1], &on[at]) || at + 1 < on.len() && cross(&on[at], &on[at + 1]) {
                next = next.min(y + 0.25)
            }
        }
        if let Some(e) = l.get(new) {
            next = next.min(e.v[0].a.1)
        }
    }
}

/// Tracé convexe : un bord gauche et un bord droit descendent ensemble, d'une ligne de pixels à l'autre.
fn walk(l: &mut [Edge], acc: &mut Acc, cuts: &mut [u8], r: [i32; 4], b: [f32; 4]) {
    let key = |e: &Edge| (e.v[0].a.1, e.v[0].a.0, e.v[0].k);
    l.sort_by(|a, b| {
        let (a, b) = (key(a), key(b));
        a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.total_cmp(&b.2))
    });
    let stop = b[3].ceil();
    let l = &*l;
    // Bord en cours : son numéro, son morceau
    let (mut a, mut z, mut next) = ((0usize, 0usize), (1usize, 0usize), 2usize);
    let bit = |e: (usize, usize)| l[e.0].v[e.1];
    let at = |g: &Bit, y: f32| g.a.0 + g.k * (y - g.a.1);
    let mut y = bit(a).a.1.max(bit(z).a.1);
    let (lo, hi) = (b[0].floor(), b[2].ceil());
    let snap = |x: f32| ((x + 1.0 / 32.0) * 16.0).floor() / 16.0;
    // Un virage est doux si la pente change peu et que la suite est assez haute
    let soft = |e: (usize, usize), n: usize| match bit(e).soft {
        Some(s) => s,
        None => {
            let n = l[n].v[0];
            (n.k - bit(e).k).abs() <= 1.0 && n.b.1 - n.a.1 >= 1.0
        }
    };
    loop {
        while bit(a).b.1 <= y || bit(z).b.1 <= y {
            for e in [&mut a, &mut z] {
                while bit(*e).b.1 <= y {
                    if e.1 + 1 < l[e.0].v.len() {
                        e.1 += 1
                    } else {
                        if next >= l.len() {
                            return;
                        }
                        *e = (next, 0);
                        next += 1
                    }
                }
            }
            y = y.max(bit(a).a.1).max(bit(z).a.1)
        }
        if y >= stop.min(r[3] as f32) {
            return;
        }
        let (mut p, mut q) = (bit(a), bit(z));
        if (at(&p, y), p.k) > (at(&q, y), q.k) {
            std::mem::swap(&mut a, &mut z);
            std::mem::swap(&mut p, &mut q)
        }
        let mut bot = p.b.1.min(q.b.1);
        let calm = next < l.len() && if p.b.1 + 1.0 < q.b.1 {
            soft(a, next)
        } else if p.b.1 > q.b.1 + 1.0 {
            soft(z, next)
        } else {
            next + 1 < l.len() && {
                let (mut i, mut j) = (next, next + 1);
                if l[j].v[0].a.0 < l[i].v[0].a.0 {
                    std::mem::swap(&mut i, &mut j)
                }
                soft(a, i) && soft(z, j)
            }
        };
        if calm {
            bot = bot.ceil()
        }
        let bot = bot.min(stop);
        let (mut x0, mut x1) = (at(&p, y).clamp(lo, hi), at(&q, y).clamp(lo, hi));
        let flat = p.k == 0.0 && q.k == 0.0;
        while y < bot {
            let ny = (y.floor() + 1.0).min(bot);
            let d = ny - y;
            let (n0, n1) = ((x0 + p.k * d).clamp(lo, hi), (x1 + q.k * d).clamp(lo, hi));
            let row = y.floor() as i32;
            if row >= r[1] && row < r[3] {
                let full = part(d);
                if full < 255 {
                    cuts[(row - r[1]) as usize] = 1
                }
                if flat {
                    // Bords droits : chaque part est arrondie
                    let (u, v) = (x0.ceil(), x1.floor());
                    if u <= v {
                        let e = acc.x as f32;
                        let w = acc.w as i32;
                        let line = acc.row(row);
                        let mut add = |x: f32, c: i32| {
                            let x = ((x - e).max(0.0)) as i32;
                            if x <= w {
                                line[x as usize] += c
                            }
                        };
                        let (pl, pr) = (part(d * (u - x0)), part(d * (x1 - v)));
                        if u > e {
                            add(u - 1.0, pl);
                            add(u, -pl)
                        }
                        add(u, full);
                        add(v, -full);
                        if v >= e {
                            add(v, pr);
                            add(v + 1.0, -pr)
                        }
                    } else {
                        acc.put(row, x0, x0, f32::INFINITY, full, true, 1);
                        acc.put(row, x1, x1, f32::INFINITY, full, false, -1)
                    }
                } else {
                    let (u0, u1, mut v0, mut v1) = (snap(x0), snap(x1), snap(n0), snap(n1));
                    if u0 <= u1 {
                        if v0 > v1 {
                            v0 = (u0.min(v0).max(u1.min(v1)) + u0.max(v0).min(u1.max(v1))) / 2.0;
                            v1 = v0
                        }
                        if u0 != u1 || v0 != v1 {
                            acc.put(row, u0, v0, 1.0 / p.k.abs(), full, true, 1);
                            acc.put(row, u1, v1, 1.0 / q.k.abs(), full, false, -1)
                        }
                    }
                }
            }
            (x0, x1, y) = (n0, n1, ny)
        }
    }
}
