//! Dessin des pixels : couverture exacte des tracés, découpes, calques, mélanges, flous.
use crate::color::Color;
use crate::fonts::Seg;
use crate::geom::*;
use crate::res::Bitmap;
use crate::style::Blend;
use std::rc::Rc;

pub type Path = Vec<Seg>;

pub fn rect_path(r: &Rect) -> Path {
    vec![Seg::M(r.x, r.y), Seg::L(r.r(), r.y), Seg::L(r.r(), r.b()), Seg::L(r.x, r.b()), Seg::Z]
}

/// Masque de couverture placé dans l'image.
#[derive(Clone, Default)]
pub struct Mask {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub a: Vec<u8>,
}
impl Mask {
    pub fn bounds(&self) -> [i32; 4] {
        [self.x, self.y, self.x + self.w, self.y + self.h]
    }
    #[inline]
    pub fn at(&self, x: i32, y: i32) -> u32 {
        let (x, y) = (x - self.x, y - self.y);
        if x < 0 || y < 0 || x >= self.w || y >= self.h { 0 } else { self.a[(y * self.w + x) as usize] as u32 }
    }
}
#[derive(Clone)]
pub struct Clip {
    /// x0, y0, x1, y1
    pub r: [i32; 4],
    pub m: Option<Rc<Chain>>,
}
pub struct Chain {
    pub mask: Rc<Mask>,
    pub next: Option<Rc<Chain>>,
}
impl Clip {
    pub fn empty(&self) -> bool {
        self.r[0] >= self.r[2] || self.r[1] >= self.r[3]
    }
    pub fn cut(&self, r: [i32; 4]) -> Clip {
        Clip { r: [self.r[0].max(r[0]), self.r[1].max(r[1]), self.r[2].min(r[2]), self.r[3].min(r[3])], m: self.m.clone() }
    }
    pub fn with(&self, m: Rc<Mask>) -> Clip {
        let mut c = self.cut([m.x, m.y, m.x + m.w, m.y + m.h]);
        c.m = Some(Rc::new(Chain { mask: m, next: self.m.clone() }));
        c
    }
    #[inline]
    fn cov(&self, x: i32, y: i32, mut c: u32) -> u32 {
        let mut n = self.m.as_ref();
        while let Some(k) = n {
            if c == 0 {
                return 0;
            }
            let v = k.mask.at(x, y);
            if v < 255 {
                c = (c * v + 127) / 255
            }
            n = k.next.as_ref()
        }
        c
    }
    /// Réduit une ligne de couverture qui commence au bord gauche de la découpe.
    fn thin(&self, y: i32, row: &mut [u8]) {
        let mut n = self.m.as_ref();
        while let Some(k) = n {
            let m = &k.mask;
            n = k.next.as_ref();
            let (x0, x1) = (self.r[0].max(m.x), self.r[2].min(m.x + m.w));
            if y < m.y || y >= m.y + m.h || x0 >= x1 {
                return row.fill(0);
            }
            let (a, b) = ((x0 - self.r[0]) as usize, (x1 - self.r[0]) as usize);
            row[..a].fill(0);
            row[b..].fill(0);
            let i = ((y - m.y) * m.w + x0 - m.x) as usize;
            for (c, v) in row[a..b].iter_mut().zip(&m.a[i..]) {
                *c = ((*c as u32 * *v as u32 + 127) / 255) as u8
            }
        }
    }
    /// Découpe par un tracé.
    pub fn path(&self, m: &H, p: &Path, eo: bool) -> Clip {
        if self.empty() {
            return self.clone();
        }
        self.with(Rc::new(cover(m, p, eo, self.r)))
    }
    pub fn rect(&self, m: &H, r: &Rect) -> Clip {
        if m.axis() {
            let (a, b) = (m.at(r.x, r.y), m.at(r.r(), r.b()));
            let v = [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)];
            if v.iter().all(|x| (x - x.round()).abs() < 0.004) {
                return self.cut(v.map(|x| x.round().clamp(-1e9, 1e9) as i32));
            }
        }
        self.path(m, &rect_path(r), false)
    }
}

/// Transforme et aplatit un tracé en lignes dans l'image.
fn flatten(m: &H, p: &Path, out: &mut Vec<[f32; 4]>) {
    if !m.affine() {
        return flatten_persp(m, p, out);
    }
    let (mut s, mut c) = ((0f32, 0f32), (0f32, 0f32));
    let mut open = false;
    let line = |a: (f32, f32), b: (f32, f32), out: &mut Vec<[f32; 4]>| {
        if a.1 != b.1 && a.0.is_finite() && b.0.is_finite() && a.1.is_finite() && b.1.is_finite() {
            out.push([a.0, a.1, b.0, b.1])
        }
    };
    for g in p {
        match *g {
            Seg::M(x, y) => {
                if open {
                    line(c, s, out)
                }
                s = m.at(x, y);
                c = s;
                open = true
            }
            Seg::L(x, y) => {
                let e = m.at(x, y);
                line(c, e, out);
                c = e
            }
            Seg::Q(a, b, x, y) => {
                let (q, e) = (m.at(a, b), m.at(x, y));
                let d = ((c.0 - 2.0 * q.0 + e.0).abs()).max((c.1 - 2.0 * q.1 + e.1).abs());
                let n = ((d * 2.5).sqrt().ceil() as i32).clamp(1, 200);
                let o = c;
                for i in 1..=n {
                    let t = i as f32 / n as f32;
                    let u = 1.0 - t;
                    let v = if i == n { e } else { (u * u * o.0 + 2.0 * u * t * q.0 + t * t * e.0, u * u * o.1 + 2.0 * u * t * q.1 + t * t * e.1) };
                    line(c, v, out);
                    c = v
                }
            }
            Seg::C(a, b, a2, b2, x, y) => {
                let (q, r, e) = (m.at(a, b), m.at(a2, b2), m.at(x, y));
                let d = [(c.0 - 2.0 * q.0 + r.0).abs(), (c.1 - 2.0 * q.1 + r.1).abs(), (q.0 - 2.0 * r.0 + e.0).abs(), (q.1 - 2.0 * r.1 + e.1).abs()].into_iter().fold(0f32, f32::max);
                let n = ((d * 7.5).sqrt().ceil() as i32).clamp(1, 300);
                let o = c;
                for i in 1..=n {
                    let t = i as f32 / n as f32;
                    let u = 1.0 - t;
                    let (w0, w1, w2, w3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                    let v = if i == n { e } else { (w0 * o.0 + w1 * q.0 + w2 * r.0 + w3 * e.0, w0 * o.1 + w1 * q.1 + w2 * r.1 + w3 * e.1) };
                    line(c, v, out);
                    c = v
                }
            }
            Seg::Z => {
                line(c, s, out);
                c = s;
                open = false
            }
        }
    }
    if open {
        line(c, s, out)
    }
}
/// Hauteur calée au quart de pixel, comme le fait le tracé de Chromium.
fn quarter(y: f32) -> f32 {
    (y * 4.0 + 0.5).floor() * 0.25
}
/// Nombre de morceaux d'une courbe selon son écart à la corde (en pixels).
fn halvings(dx: f32, dy: f32) -> u32 {
    let (a, b) = (dx.abs().max(dy.abs()), dx.abs().min(dy.abs()));
    let d = (((a + b / 2.0) * 256.0) as u32 + 16) >> 5;
    (32 - d.leading_zeros()) >> 1
}
/// Aplatit un tracé pour un petit dessin (un glyphe) : peu de morceaux par courbe, hauteurs au quart de pixel.
fn flatten_small(m: &H, p: &Path, out: &mut Vec<[f32; 4]>) {
    type P = (f32, f32);
    let mix = |a: P, b: P, t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    let mut line = |a: P, b: P, up: bool| {
        if a.1 != b.1 && [a.0, a.1, b.0, b.1].iter().all(|v| v.is_finite()) {
            out.push(if up { [b.0, b.1, a.0, a.1] } else { [a.0, a.1, b.0, b.1] })
        }
    };
    let straight = |a: P, b: P, line: &mut dyn FnMut(P, P, bool)| line((a.0, quarter(a.1)), (b.0, quarter(b.1)), false);
    // Courbe qui ne change pas de sens en hauteur
    let quad = |a: P, q: P, e: P, line: &mut dyn FnMut(P, P, bool)| {
        let up = a.1 > e.1;
        let (a, e) = if up { (e, a) } else { (a, e) };
        let end = quarter(e.1);
        let mut s = (a.0, quarter(a.1));
        if s.1 == end {
            return;
        }
        let n = 1u32 << halvings((2.0 * q.0 - a.0 - e.0) / 4.0, (2.0 * q.1 - a.1 - e.1) / 4.0).clamp(1, 6);
        // La courbe entière suit le calage de son départ
        let lift = |v: P| (v.0, v.1 + quarter(a.1) - a.1);
        let mut o = s;
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let v = if i == n { e } else { lift(mix(mix(a, q, t), mix(q, e, t), t)) };
            let z = if i == n {
                (v.0, end)
            } else if v.1 - o.1 >= 2.0 && (v.1 - o.1) * 64.0 > (v.0 - o.0).abs() {
                // Raide : le morceau s'arrête sur une ligne de pixels
                let y = (v.1 + 0.5).floor().min(end);
                (v.0 - (v.0 - s.0) / (v.1 - s.1) * (v.1 - y), y)
            } else {
                (v.0, quarter(v.1).min(end))
            };
            o = v;
            if z.1 != s.1 {
                line(s, z, up);
                s = z
            }
        }
    };
    let cubic = |a: P, q: P, r: P, e: P, line: &mut dyn FnMut(P, P, bool)| {
        let up = a.1 > e.1;
        let (a, q, r, e) = if up { (e, r, q, a) } else { (a, q, r, e) };
        let end = quarter(e.1);
        let mut s = (a.0, quarter(a.1));
        if s.1 == end {
            return;
        }
        let far = |a: f32, b: f32, c: f32, d: f32| ((8.0 * a - 15.0 * b + 6.0 * c + d).abs().max((a + 6.0 * b - 15.0 * c + 8.0 * d).abs())) * 19.0 / 512.0;
        let n = 1u32 << (halvings(far(a.0, q.0, r.0, e.0), far(a.1, q.1, r.1, e.1)) + 1).min(6);
        let lift = quarter(a.1) - a.1;
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let v = if i == n { e } else {
                let (x, y, z) = (mix(a, q, t), mix(q, r, t), mix(r, e, t));
                let v = mix(mix(x, y, t), mix(y, z, t), t);
                (v.0, v.1 + lift)
            };
            let z = (v.0, quarter(v.1).min(end).max(s.1));
            line(s, z, up);
            s = z
        }
    };
    let (mut s, mut c, mut open) = ((0f32, 0f32), (0f32, 0f32), false);
    for g in p {
        match *g {
            Seg::M(x, y) => {
                if open {
                    straight(c, s, &mut line)
                }
                s = m.at(x, y);
                c = s;
                open = true
            }
            Seg::L(x, y) => {
                let e = m.at(x, y);
                straight(c, e, &mut line);
                c = e
            }
            Seg::Q(a, b, x, y) => {
                let (q, e) = (m.at(a, b), m.at(x, y));
                if (q.1 - c.1) * (e.1 - q.1) < 0.0 {
                    let t = (c.1 - q.1) / (c.1 - 2.0 * q.1 + e.1);
                    let (u, v) = (mix(c, q, t), mix(q, e, t));
                    let h = mix(u, v, t);
                    quad(c, (u.0, h.1), h, &mut line);
                    quad(h, (v.0, h.1), e, &mut line)
                } else {
                    quad(c, q, e, &mut line)
                }
                c = e
            }
            Seg::C(a, b, a2, b2, x, y) => {
                let (q, r, e) = (m.at(a, b), m.at(a2, b2), m.at(x, y));
                // Coupe aux sommets et aux creux
                let (d0, d1, d2) = (q.1 - c.1, r.1 - q.1, e.1 - r.1);
                let (k2, k1, k0) = (d0 - 2.0 * d1 + d2, 2.0 * (d1 - d0), d0);
                let mut ts = vec![];
                if k2.abs() > 1e-6 {
                    let d = k1 * k1 - 4.0 * k2 * k0;
                    if d > 0.0 {
                        let d = d.sqrt();
                        ts.extend([(-k1 - d) / (2.0 * k2), (-k1 + d) / (2.0 * k2)])
                    }
                } else if k1 != 0.0 {
                    ts.push(-k0 / k1)
                }
                ts.retain(|t| *t > 1e-5 && *t < 1.0 - 1e-5);
                ts.sort_by(f32::total_cmp);
                let (mut a, mut q, mut r, mut from) = (c, q, r, 0.0);
                for t in ts {
                    let u = (t - from) / (1.0 - from);
                    let (x, y, z) = (mix(a, q, u), mix(q, r, u), mix(r, e, u));
                    let (v, w) = (mix(x, y, u), mix(y, z, u));
                    let h = mix(v, w, u);
                    cubic(a, x, (v.0, h.1), h, &mut line);
                    (a, q, r, from) = (h, (w.0, h.1), z, t)
                }
                cubic(a, q, r, e, &mut line);
                c = e
            }
            Seg::Z => {
                straight(c, s, &mut line);
                c = s;
                open = false
            }
        }
    }
    if open {
        straight(c, s, &mut line)
    }
}
/// Couverture d'un glyphe.
pub fn cover_small(m: &H, p: &Path, r: [i32; 4]) -> Mask {
    let mut l = vec![];
    flatten_small(m, p, &mut l);
    // Croisements ou contours qui se recouvrent : le calcul général
    let (mut b, mut area) = ([f32::MAX, f32::MAX, f32::MIN, f32::MIN], 0f64);
    for e in &l {
        b = [b[0].min(e[0]).min(e[2]), b[1].min(e[1]).min(e[3]), b[2].max(e[0]).max(e[2]), b[3].max(e[1]).max(e[3])];
        area += ((e[0] + e[2]) * (e[1] - e[3])) as f64
    }
    if l.is_empty() || b[2] - b[0] > 2000.0 || b[3] - b[1] > 2000.0 {
        return cover_lines(&l, false, r);
    }
    let (ox, oy) = (b[0].floor() as i32, b[1].floor() as i32);
    let (w, h) = (((b[2].ceil() as i32) - ox).max(1) as usize, (b[3].ceil() as i32 - oy) as usize);
    // Tout est compté en 256es de pixel, arrondis vers le bas comme le fait Chromium
    let st = w + 2;
    let mut acc = vec![0i32; st * h];
    // Aire d'un triangle, avec ses côtés au trente-deuxième
    let tri = |a: f32, dy: f32| {
        let f = |v: f32| (v * 32.0) as i32;
        (f(a) * f(a) * f(dy.min(1000.0))) >> 8
    };
    // Chaque ligne de pixels est coupée aux quarts où un trait commence ou finit
    let mut cuts = vec![0u8; h + 1];
    for y in l.iter().flat_map(|e| [e[1], e[3]]) {
        let q = ((y - oy as f32) * 4.0) as usize;
        cuts[q / 4] |= 1 << (q % 4)
    }
    // Trois quarts d'un coup se font en deux fois
    for c in &mut cuts {
        *c |= match *c & 14 {
            2 => 4,
            8 => 2,
            _ => 0,
        }
    }
    for e in &l {
        let down = e[1] < e[3];
        let (x0, y0, x1, y1) = if down { (e[0], e[1], e[2], e[3]) } else { (e[2], e[3], e[0], e[1]) };
        let dir = if down { 1 } else { -1 };
        // Bord où l'on entre dans le glyphe, ou bord d'où l'on sort
        let enter = down == (area > 0.0);
        let k = (x1 - x0) / (y1 - y0);
        let (mut y, mut x) = (y0, x0);
        while y < y1 {
            let q = ((y - oy as f32) * 4.0) as i32;
            let c = cuts[q as usize / 4] >> (q % 4 + 1);
            let ny = oy as f32 + if c == 0 || q % 4 == 3 { (q / 4 + 1) as f32 } else { (q + 1 + c.trailing_zeros() as i32) as f32 / 4.0 };
            let d = ny - y;
            let nx = if ny == y1 { x1 } else { x + k * d };
            let (a, b) = (x.min(nx) - ox as f32, x.max(nx) - ox as f32);
            let line = &mut acc[(y.floor() as i32 - oy) as usize * st..][..st];
            let full = ((d * 256.0) as i32).min(255);
            let i = a.floor() as usize;
            let n = (b.ceil() as usize).max(i + 1) - i;
            let (u, v) = (a - i as f32, b - i as f32);
            let mut last = 0;
            let mut put = |j: usize, c: i32| {
                line[(i + j).min(st - 1)] += dir * (c - last);
                last = c
            };
            if n == 1 {
                let part = |c: f32| {
                    let c = (c * 128.0) as i32;
                    if full == 255 { c.min(255) } else { (c * full) >> 8 }
                };
                let c = if enter { part(2.0 - u - v) } else { full - part(u + v) };
                put(0, c)
            } else {
                let dy = 1.0 / k.abs();
                let (first, end) = (1.0 - u, v - (n - 1) as f32);
                if n == 2 {
                    put(0, tri(first, dy).min(full));
                    put(1, full - tri(end, dy).min(full))
                } else if enter {
                    put(0, tri(first, dy).min(full));
                    for j in 1..n - 1 {
                        put(j, full - ((end * dy + dy * ((n - 2 - j) as f32 + 0.5)) * 256.0) as i32)
                    }
                    put(n - 1, full - (end * end * dy * 128.0) as i32)
                } else {
                    put(0, (first * first * dy * 128.0) as i32);
                    for j in 1..n - 1 {
                        put(j, ((first * dy + dy * ((j - 1) as f32 + 0.5)) * 256.0) as i32)
                    }
                    put(n - 1, full - tri(end, dy).min(full))
                }
            }
            put(n, full);
            x = nx;
            y = ny
        }
    }
    // Les grands glyphes passent par des lignes compressées, où presque plein vaut plein
    let snap = w > 32 || w.div_ceil(4) * 4 * h > 1024;
    let mut a = vec![0u8; w * h];
    for (row, line) in a.chunks_exact_mut(w).zip(acc.chunks_exact(st)) {
        let mut s = 0;
        for (o, d) in row.iter_mut().zip(line) {
            s += d;
            let v = s.abs().min(255);
            *o = if snap && v > 247 { 255 } else if snap && v < 8 { 0 } else { v as u8 }
        }
    }
    let k = Mask { x: ox, y: oy, w: w as i32, h: h as i32, a };
    let _ = r;
    k
}
/// Contours aplatis dans leur propre repère.
pub fn polys(p: &Path, tol: f32) -> Vec<(Vec<(f32, f32)>, bool)> {
    let mut out: Vec<(Vec<(f32, f32)>, bool)> = vec![];
    let mut cur: Vec<(f32, f32)> = vec![];
    let k = 1.0 / tol.max(1e-6);
    for g in p {
        let c = cur.last().copied().unwrap_or((0.0, 0.0));
        match *g {
            Seg::M(x, y) => {
                if !cur.is_empty() {
                    out.push((std::mem::take(&mut cur), false))
                }
                cur.push((x, y))
            }
            Seg::L(x, y) => cur.push((x, y)),
            Seg::Q(a, b, x, y) => {
                let d = ((c.0 - 2.0 * a + x).abs()).max((c.1 - 2.0 * b + y).abs());
                let n = ((d * k * 0.25).sqrt().ceil() as i32).clamp(1, 200);
                for i in 1..=n {
                    let t = i as f32 / n as f32;
                    let u = 1.0 - t;
                    cur.push((u * u * c.0 + 2.0 * u * t * a + t * t * x, u * u * c.1 + 2.0 * u * t * b + t * t * y))
                }
            }
            Seg::C(a, b, a2, b2, x, y) => {
                let d = [(c.0 - 2.0 * a + a2).abs(), (c.1 - 2.0 * b + b2).abs(), (a - 2.0 * a2 + x).abs(), (b - 2.0 * b2 + y).abs()].into_iter().fold(0f32, f32::max);
                let n = ((d * k * 0.75).sqrt().ceil() as i32).clamp(1, 300);
                for i in 1..=n {
                    let t = i as f32 / n as f32;
                    let u = 1.0 - t;
                    let (w0, w1, w2, w3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                    cur.push((w0 * c.0 + w1 * a + w2 * a2 + w3 * x, w0 * c.1 + w1 * b + w2 * b2 + w3 * y))
                }
            }
            Seg::Z => {
                if !cur.is_empty() {
                    let s = cur[0];
                    out.push((std::mem::take(&mut cur), true));
                    cur.push(s)
                }
            }
        }
    }
    if cur.len() > 1 || (cur.len() == 1 && !matches!(p.last(), Some(Seg::Z))) {
        out.push((cur, false))
    }
    out
}
fn flatten_persp(m: &H, p: &Path, out: &mut Vec<[f32; 4]>) {
    for (c, _) in polys(p, 0.05) {
        let v: Vec<(f32, f32, f32)> = c.iter().map(|q| m.at3(q.0, q.1)).collect();
        // Coupe ce qui passe derrière l'œil
        const E: f32 = 1e-3;
        let mut o: Vec<(f32, f32)> = vec![];
        for i in 0..v.len() {
            let (a, b) = (v[i], v[(i + 1) % v.len()]);
            if a.2 >= E {
                o.push((a.0 / a.2, a.1 / a.2))
            }
            if (a.2 >= E) != (b.2 >= E) {
                let t = (E - a.2) / (b.2 - a.2);
                o.push(((a.0 + (b.0 - a.0) * t) / E, (a.1 + (b.1 - a.1) * t) / E))
            }
        }
        for i in 0..o.len() {
            let (a, b) = (o[i], o[(i + 1) % o.len()]);
            if a.1 != b.1 {
                out.push([a.0, a.1, b.0, b.1])
            }
        }
    }
}

/// Couverture d'un tracé dans un rectangle de l'image.
pub fn cover(m: &H, p: &Path, eo: bool, r: [i32; 4]) -> Mask {
    let mut l = vec![];
    flatten(m, p, &mut l);
    cover_lines(&l, eo, r)
}
pub fn cover_lines(l: &[[f32; 4]], eo: bool, r: [i32; 4]) -> Mask {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for e in l {
        x0 = x0.min(e[0]).min(e[2]);
        x1 = x1.max(e[0]).max(e[2]);
        y0 = y0.min(e[1]).min(e[3]);
        y1 = y1.max(e[1]).max(e[3])
    }
    let c = |v: f32| v.clamp(-1e8, 1e8) as i32;
    let bx = [c(x0.floor()).max(r[0]), c(y0.floor()).max(r[1]), c(x1.ceil()).min(r[2]), c(y1.ceil()).min(r[3])];
    if l.is_empty() || bx[0] >= bx[2] || bx[1] >= bx[3] {
        return Mask { x: r[0], y: r[1], ..Mask::default() };
    }
    let (w, h) = ((bx[2] - bx[0]) as usize, (bx[3] - bx[1]) as usize);
    let st = w + 2;
    // Mémoire de travail gardée d'un tracé à l'autre, toujours rendue à zéro
    thread_local! {
        static ACC: std::cell::RefCell<Vec<f32>> = const { std::cell::RefCell::new(vec![]) };
    }
    let mut own = ACC.with(|a| std::mem::take(&mut *a.borrow_mut()));
    if own.len() < st * h {
        own.resize(st * h, 0.0)
    }
    let acc = &mut own[..st * h];
    let (ox, oy) = (bx[0] as f64, bx[1] as f64);
    let (fw, fh) = (w as f64, h as f64);
    for e in l {
        let (mut ax, mut ay, mut zx, mut zy) = (e[0] as f64 - ox, e[1] as f64 - oy, e[2] as f64 - ox, e[3] as f64 - oy);
        let dir = if ay < zy { 1.0 } else { -1.0 };
        if ay > zy {
            (ax, ay, zx, zy) = (zx, zy, ax, ay)
        }
        if zy <= 0.0 || ay >= fh {
            continue;
        }
        let dx = (zx - ax) / (zy - ay);
        if ay < 0.0 {
            ax -= dx * ay;
            ay = 0.0
        }
        if zy > fh {
            zx -= dx * (zy - fh);
            zy = fh
        }
        // Morceaux à gauche (bord 0), au milieu, à droite (rien)
        let mut cuts = [ay, zy, zy, zy];
        let mut n = 1;
        if dx != 0.0 {
            let mut t = [ay + (0.0 - ax) / dx, ay + (fw - ax) / dx];
            if t[0] > t[1] {
                t.swap(0, 1)
            }
            for v in t {
                if v > cuts[n - 1] && v < zy {
                    cuts[n] = v;
                    n += 1
                }
            }
        }
        cuts[n] = zy;
        for k in 0..n {
            let (sy, ey) = (cuts[k], cuts[k + 1]);
            if ey <= sy {
                continue;
            }
            let mid = ax + dx * ((sy + ey) / 2.0 - ay);
            if mid >= fw {
                continue;
            }
            let (sx, slope) = if mid <= 0.0 { (0.0, 0.0) } else { ((ax + dx * (sy - ay)).clamp(0.0, fw), dx) };
            let mut x = sx;
            let mut y = sy;
            let last = (ey.ceil() as usize).min(h);
            for row in (sy.floor() as usize)..last {
                let ye = ey.min(row as f64 + 1.0);
                let d = ye - y;
                if d <= 0.0 {
                    continue;
                }
                let xn = (x + slope * d).clamp(0.0, fw);
                let line = &mut acc[row * st..(row + 1) * st];
                let v = d * dir;
                let (a, b) = if x < xn { (x, xn) } else { (xn, x) };
                let a0 = a.floor();
                let i0 = a0 as usize;
                let b1 = b.ceil();
                if b1 <= a0 + 1.0 {
                    let xm = (a + b) / 2.0 - a0;
                    line[i0] += (v - v * xm) as f32;
                    line[i0 + 1] += (v * xm) as f32
                } else {
                    let s = 1.0 / (b - a);
                    let xf = a - a0;
                    let am = 0.5 * s * (1.0 - xf) * (1.0 - xf);
                    let xg = b - b1 + 1.0;
                    let az = 0.5 * s * xg * xg;
                    line[i0] += (v * am) as f32;
                    let i1 = b1 as usize;
                    if i1 == i0 + 2 {
                        line[i0 + 1] += (v * (1.0 - am - az)) as f32
                    } else {
                        let a1 = s * (1.5 - xf);
                        line[i0 + 1] += (v * (a1 - am)) as f32;
                        for z in &mut line[i0 + 2..i1 - 1] {
                            *z += (v * s) as f32
                        }
                        let a2 = a1 + (i1 - i0 - 3) as f64 * s;
                        line[i1 - 1] += (v * (1.0 - a2 - az)) as f32
                    }
                    line[i1] += (v * az) as f32
                }
                x = xn;
                y = ye
            }
        }
    }
    let mut a = vec![0u8; w * h];
    for y in 0..h {
        let mut s = 0f32;
        let mut last = 0u8;
        let line = &mut acc[y * st..(y + 1) * st];
        let row = &mut a[y * w..(y + 1) * w];
        let mut x = 0;
        while x < w {
            let d = line[x];
            if d == 0.0 {
                // Rien ne change jusqu'au prochain bord
                let e = line[x..w].iter().position(|v| *v != 0.0).map_or(w, |n| x + n);
                if last != 0 {
                    row[x..e].fill(last)
                }
                x = e;
                continue;
            }
            s += d;
            let v = s.abs();
            let v = if eo {
                let t = if v < 2.0 { v } else { v % 2.0 };
                if t > 1.0 { 2.0 - t } else { t }
            } else {
                v.min(1.0)
            };
            last = (v * 255.0 + 0.5) as u8;
            row[x] = last;
            x += 1
        }
        line.fill(0.0)
    }
    if own.len() <= 4 << 20 {
        ACC.with(|a| *a.borrow_mut() = own)
    }
    Mask { x: bx[0], y: bx[1], w: w as i32, h: h as i32, a }
}

pub trait Shader {
    /// Couleur prémultipliée au centre du pixel (x, y) de l'image.
    fn at(&self, x: f32, y: f32) -> [u8; 4];
}
pub enum Paint<'a> {
    Solid([u8; 4]),
    Sh(&'a dyn Shader),
}
pub fn solid(c: &Color) -> Paint<'static> {
    Paint::Solid(pm(c))
}
pub fn pm(c: &Color) -> [u8; 4] {
    let s = c.srgb();
    let f = |v: f32| (v.clamp(0.0, 1.0) * s[3] * 255.0 + 0.5) as u8;
    [f(s[0]), f(s[1]), f(s[2]), (s[3] * 255.0 + 0.5) as u8]
}

pub struct Layer {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub px: Vec<u8>,
}
#[inline]
fn d255(v: u32) -> u32 {
    (v + 255) >> 8
}
#[inline]
fn over(d: &mut [u8], s: [u8; 4], c: u32) {
    if c == 0 {
        return;
    }
    if c == 255 {
        if s[3] == 255 {
            d.copy_from_slice(&s);
            return;
        }
        let k = 255 - s[3] as u32;
        for i in 0..4 {
            d[i] = (s[i] as u32 + d255(d[i] as u32 * k)).min(255) as u8
        }
    } else {
        let a = (s[3] as u32 * c + 127) / 255;
        let k = 255 - a;
        for i in 0..4 {
            d[i] = ((s[i] as u32 * c + d[i] as u32 * k + 127) / 255).min(255) as u8
        }
    }
}
impl Layer {
    pub fn new(r: [i32; 4]) -> Layer {
        let (w, h) = ((r[2] - r[0]).max(0), (r[3] - r[1]).max(0));
        Layer { x: r[0], y: r[1], w, h, px: vec![0; (w * h * 4) as usize] }
    }
    pub fn bounds(&self) -> [i32; 4] {
        [self.x, self.y, self.x + self.w, self.y + self.h]
    }
    /// Peint à travers un masque.
    pub fn mask(&mut self, m: &Mask, clip: &Clip, p: &Paint, blend: Blend) {
        let c = clip.cut(self.bounds()).cut([m.x, m.y, m.x + m.w, m.y + m.h]);
        self.spans(&c, p, blend, |y, row| {
            let i = ((y - m.y) * m.w + c.r[0] - m.x) as usize;
            row.copy_from_slice(&m.a[i..i + row.len()])
        })
    }
    /// Même chose pour un masque décalé dont chaque valeur passe par une table.
    #[allow(clippy::too_many_arguments)]
    pub fn mask_lut(&mut self, m: &Mask, at: (i32, i32), t: &[u8; 256], clip: &Clip, p: &Paint, blend: Blend) {
        let (mx, my) = (m.x + at.0, m.y + at.1);
        let c = clip.cut(self.bounds()).cut([mx, my, mx + m.w, my + m.h]);
        self.spans(&c, p, blend, |y, row| {
            let i = ((y - my) * m.w + c.r[0] - mx) as usize;
            for (d, s) in row.iter_mut().zip(&m.a[i..]) {
                *d = t[*s as usize]
            }
        })
    }
    /// Peint ligne par ligne ; `cov` remplit la couverture d'une ligne de la découpe.
    #[inline]
    fn spans(&mut self, c: &Clip, p: &Paint, blend: Blend, cov: impl Fn(i32, &mut [u8])) {
        if c.empty() {
            return;
        }
        let n = (c.r[2] - c.r[0]) as usize;
        let mut row = vec![0u8; n];
        for y in c.r[1]..c.r[3] {
            cov(y, &mut row);
            c.thin(y, &mut row);
            let o = (((y - self.y) * self.w + c.r[0] - self.x) * 4) as usize;
            let line = &mut self.px[o..o + n * 4];
            let mut i = 0;
            while i < n {
                // Saute vite ce qui est vide
                if row[i] == 0 {
                    i += 1;
                    while i + 16 <= n && row[i..i + 16] == [0; 16] {
                        i += 16
                    }
                    continue;
                }
                let v = row[i];
                let j = i + row[i..].iter().position(|x| *x != v).unwrap_or(n - i);
                let d = &mut line[i * 4..j * 4];
                match p {
                    Paint::Solid(s) if blend == Blend::Normal => {
                        if v == 255 && s[3] == 255 {
                            d.chunks_exact_mut(4).for_each(|d| d.copy_from_slice(s))
                        } else if s[3] > 0 {
                            d.chunks_exact_mut(4).for_each(|d| over(d, *s, v as u32))
                        }
                    }
                    _ => {
                        for (k, d) in d.chunks_exact_mut(4).enumerate() {
                            let s = match p {
                                Paint::Solid(s) => *s,
                                Paint::Sh(f) => f.at(c.r[0] as f32 + (i + k) as f32 + 0.5, y as f32 + 0.5),
                            };
                            if blend != Blend::Normal {
                                mixpx(d, s, v as u32, blend)
                            } else if s[3] > 0 {
                                over(d, s, v as u32)
                            }
                        }
                    }
                }
                i = j
            }
        }
    }
    pub fn rect(&mut self, r: [i32; 4], clip: &Clip, p: &Paint, blend: Blend) {
        let c = clip.cut(self.bounds()).cut(r);
        if let (Paint::Solid(s), true, Blend::Normal) = (p, c.m.is_none(), blend) {
            if s[3] == 255 && !c.empty() {
                for y in c.r[1]..c.r[3] {
                    let a = (((y - self.y) * self.w + c.r[0] - self.x) * 4) as usize;
                    let e = a + ((c.r[2] - c.r[0]) * 4) as usize;
                    for d in self.px[a..e].chunks_exact_mut(4) {
                        d.copy_from_slice(s)
                    }
                }
                return;
            }
        }
        self.spans(&c, p, blend, |_, row| row.fill(255))
    }
    pub fn fill(&mut self, m: &H, path: &Path, eo: bool, clip: &Clip, p: &Paint, blend: Blend) {
        let c = clip.cut(self.bounds());
        if c.empty() {
            return;
        }
        let k = cover(m, path, eo, c.r);
        self.mask(&k, &c, p, blend)
    }
    /// Rectangle droit, bords partiels compris.
    pub fn frect(&mut self, m: &H, r: &Rect, clip: &Clip, p: &Paint, blend: Blend) {
        if m.axis() {
            let (a, b) = (m.at(r.x, r.y), m.at(r.r(), r.b()));
            let v = [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)];
            if v.iter().all(|x| (x - x.round()).abs() < 0.004) {
                return self.rect(v.map(|x| x.round().clamp(-1e9, 1e9) as i32), clip, p, blend);
            }
        }
        self.fill(m, &rect_path(r), false, clip, p, blend)
    }
    /// Pose un calque sur celui-ci.
    pub fn compose(&mut self, l: &Layer, clip: &Clip, alpha: f32, blend: Blend) {
        let c = clip.cut(self.bounds()).cut(l.bounds());
        if c.empty() {
            return;
        }
        let al = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
        for y in c.r[1]..c.r[3] {
            for x in c.r[0]..c.r[2] {
                let i = (((y - l.y) * l.w + x - l.x) * 4) as usize;
                let s = [l.px[i], l.px[i + 1], l.px[i + 2], l.px[i + 3]];
                if s[3] == 0 {
                    continue;
                }
                let v = c.cov(x, y, al);
                let j = (((y - self.y) * self.w + x - self.x) * 4) as usize;
                let d = &mut self.px[j..j + 4];
                if blend == Blend::Normal { over(d, s, v) } else { mixpx(d, s, v, blend) }
            }
        }
    }
    /// Efface ce qui est peint sous une découpe.
    pub fn erase(&mut self, clip: &Clip) {
        let c = clip.cut(self.bounds());
        for y in c.r[1]..c.r[3] {
            for x in c.r[0]..c.r[2] {
                let k = 255 - c.cov(x, y, 255);
                let j = (((y - self.y) * self.w + x - self.x) * 4) as usize;
                for v in &mut self.px[j..j + 4] {
                    *v = ((*v as u32 * k + 127) / 255) as u8
                }
            }
        }
    }
    pub fn bitmap(self) -> Bitmap {
        Bitmap::new(self.w as u32, self.h as u32, self.px)
    }
}

fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}
fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    let c = c.map(|x| x + d);
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    let mut c = c;
    if n < 0.0 {
        c = c.map(|v| l + (v - l) * l / (l - n))
    }
    if x > 1.0 {
        c = c.map(|v| l + (v - l) * (1.0 - l) / (x - l))
    }
    c
}
fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}
fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    if x > n { c.map(|v| (v - n) * s / (x - n)) } else { [0.0; 3] }
}
pub fn mixpx(d: &mut [u8], s: [u8; 4], cov: u32, b: Blend) {
    let k = cov as f32 / 255.0;
    let (sa, da) = (s[3] as f32 / 255.0 * k, d[3] as f32 / 255.0);
    let sp = [0, 1, 2].map(|i| s[i] as f32 / 255.0 * k);
    let dp = [0, 1, 2].map(|i| d[i] as f32 / 255.0);
    let out = |d: &mut [u8], c: [f32; 3], a: f32| {
        for i in 0..3 {
            d[i] = (c[i].clamp(0.0, 1.0) * 255.0 + 0.5) as u8
        }
        d[3] = (a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
    };
    match b {
        Blend::PlusLighter => return out(d, [0, 1, 2].map(|i| (sp[i] + dp[i]).min(1.0)), (sa + da).min(1.0)),
        Blend::PlusDarker => {
            let a = (sa + da).min(1.0);
            return out(d, [0, 1, 2].map(|i| (a - (sa - sp[i]) - (da - dp[i])).max(0.0)), a);
        }
        _ => {}
    }
    if sa == 0.0 {
        return;
    }
    let cs = sp.map(|x| x / sa);
    let cb = if da > 0.0 { dp.map(|x| x / da) } else { [0.0; 3] };
    let hard = |b: f32, s: f32| if s <= 0.5 { 2.0 * b * s } else { 1.0 - 2.0 * (1.0 - b) * (1.0 - s) };
    let f = |b_: f32, s: f32| -> f32 {
        match b {
            Blend::Multiply => b_ * s,
            Blend::Screen => b_ + s - b_ * s,
            Blend::Overlay => hard(s, b_),
            Blend::Darken => b_.min(s),
            Blend::Lighten => b_.max(s),
            Blend::ColorDodge => if b_ == 0.0 { 0.0 } else if s >= 1.0 { 1.0 } else { (b_ / (1.0 - s)).min(1.0) },
            Blend::ColorBurn => if b_ >= 1.0 { 1.0 } else if s <= 0.0 { 0.0 } else { 1.0 - ((1.0 - b_) / s).min(1.0) },
            Blend::HardLight => hard(b_, s),
            Blend::SoftLight => {
                if s <= 0.5 {
                    b_ - (1.0 - 2.0 * s) * b_ * (1.0 - b_)
                } else {
                    let g = if b_ <= 0.25 { ((16.0 * b_ - 12.0) * b_ + 4.0) * b_ } else { b_.sqrt() };
                    b_ + (2.0 * s - 1.0) * (g - b_)
                }
            }
            Blend::Difference => (b_ - s).abs(),
            Blend::Exclusion => b_ + s - 2.0 * b_ * s,
            _ => s,
        }
    };
    let r = match b {
        Blend::Hue => set_lum(set_sat(cs, sat(cb)), lum(cb)),
        Blend::Saturation => set_lum(set_sat(cb, sat(cs)), lum(cb)),
        Blend::Color => set_lum(cs, lum(cb)),
        Blend::Luminosity => set_lum(cb, lum(cs)),
        _ => [f(cb[0], cs[0]), f(cb[1], cs[1]), f(cb[2], cs[2])],
    };
    out(d, [0, 1, 2].map(|i| sp[i] * (1.0 - da) + dp[i] * (1.0 - sa) + sa * da * r[i]), sa + da - sa * da)
}

/// Noyau d'un flou gaussien.
fn kernel(s: f32) -> Vec<f32> {
    let r = (s * 3.0).ceil() as i32;
    let mut k: Vec<f32> = (-r..=r).map(|i| (-(i * i) as f32 / (2.0 * s * s)).exp()).collect();
    let t: f32 = k.iter().sum();
    k.iter_mut().for_each(|x| *x /= t);
    k
}
/// Flou d'un tableau de N composantes, lignes puis colonnes.
pub fn blur_f<const N: usize>(px: &mut Vec<[f32; N]>, w: usize, h: usize, sx: f32, sy: f32) {
    let run = |src: &[[f32; N]], dst: &mut [[f32; N]], n: usize, m: usize, step: usize, across: usize, s: f32| {
        if s < 12.0 {
            // Une ligne entière à la fois : le processeur calcule plusieurs pixels d'un coup
            let k = kernel(s);
            let r = k.len() / 2;
            let add = |d: &mut [[f32; N]], s: &[[f32; N]], c: f32| {
                for (d, s) in d.as_flattened_mut().iter_mut().zip(s.as_flattened()) {
                    *d += s * c
                }
            };
            dst.as_flattened_mut().fill(0.0);
            if step == 1 {
                for j in 0..m {
                    let (d, s) = (&mut dst[j * across..j * across + n], &src[j * across..j * across + n]);
                    for (t, c) in k.iter().enumerate() {
                        // d[i] += s[i + t - r] * c
                        if t < r {
                            let o = r - t;
                            if o < n {
                                add(&mut d[o..], &s[..n - o], *c)
                            }
                        } else if t - r < n {
                            add(&mut d[..n - (t - r)], &s[t - r..], *c)
                        }
                    }
                }
            } else {
                for i in 0..n {
                    let d = &mut dst[i * step..i * step + m];
                    for t in i.saturating_sub(r)..=(i + r).min(n - 1) {
                        add(d, &src[t * step..t * step + m], k[t + r - i])
                    }
                }
            }
        } else {
            // Trois moyennes glissantes
            let d = (s * 3.0 * (2.0 * std::f32::consts::PI).sqrt() / 4.0 + 0.5).floor() as i64;
            let mut line = vec![[0f32; N]; n];
            let mut tmp = vec![[0f32; N]; n];
            for j in 0..m {
                for i in 0..n {
                    line[i] = src[j * across + i * step]
                }
                let passes: [(i64, i64); 3] = if d % 2 == 1 { [(d / 2, d / 2); 3] } else { [(d / 2, d / 2 - 1), (d / 2 - 1, d / 2), (d / 2, d / 2)] };
                for (l, r) in passes {
                    let mut a = [0f64; N];
                    let c = 1.0 / (l + r + 1) as f64;
                    for t in 0..r.min(n as i64) {
                        for z in 0..N {
                            a[z] += line[t as usize][z] as f64
                        }
                    }
                    for i in 0..n as i64 {
                        if i + r < n as i64 {
                            for z in 0..N {
                                a[z] += line[(i + r) as usize][z] as f64
                            }
                        }
                        if i - l - 1 >= 0 {
                            for z in 0..N {
                                a[z] -= line[(i - l - 1) as usize][z] as f64
                            }
                        }
                        for z in 0..N {
                            tmp[i as usize][z] = (a[z] * c) as f32
                        }
                    }
                    std::mem::swap(&mut line, &mut tmp)
                }
                for i in 0..n {
                    dst[j * across + i * step] = line[i]
                }
            }
        }
    };
    if w == 0 || h == 0 {
        return;
    }
    let (sx, sy) = (sx.min(BLUR_MAX), sy.min(BLUR_MAX));
    if sx > 0.01 {
        let s = px.clone();
        run(&s, px, w, h, 1, w, sx)
    }
    if sy > 0.01 {
        let s = px.clone();
        run(&s, px, h, w, w, 1, sy)
    }
}
/// Au-delà, un flou ne change plus rien de visible.
pub const BLUR_MAX: f32 = 500.0;
pub fn blur_mask(m: &Mask, sx: f32, sy: f32) -> Mask {
    let (sx, sy) = (sx.min(BLUR_MAX), sy.min(BLUR_MAX));
    let (rx, ry) = ((sx * 3.0).ceil() as i32 + 1, (sy * 3.0).ceil() as i32 + 1);
    let (w, h) = ((m.w + 2 * rx) as usize, (m.h + 2 * ry) as usize);
    let mut p = vec![[0f32; 1]; w * h];
    for y in 0..m.h {
        for x in 0..m.w {
            p[(y + ry) as usize * w + (x + rx) as usize][0] = m.a[(y * m.w + x) as usize] as f32
        }
    }
    blur_f(&mut p, w, h, sx, sy);
    Mask { x: m.x - rx, y: m.y - ry, w: w as i32, h: h as i32, a: p.iter().map(|v| (v[0] + 0.5) as u8).collect() }
}
pub fn blur_layer(l: &Layer, sx: f32, sy: f32) -> Layer {
    let (sx, sy) = (sx.min(BLUR_MAX), sy.min(BLUR_MAX));
    let (rx, ry) = ((sx * 3.0).ceil() as i32, (sy * 3.0).ceil() as i32);
    let mut o = Layer::new([l.x - rx, l.y - ry, l.x + l.w + rx, l.y + l.h + ry]);
    let (w, h) = (o.w as usize, o.h as usize);
    let mut p = vec![[0f32; 4]; w * h];
    for y in 0..l.h {
        for x in 0..l.w {
            let i = ((y * l.w + x) * 4) as usize;
            p[(y + ry) as usize * w + (x + rx) as usize] = [l.px[i] as f32, l.px[i + 1] as f32, l.px[i + 2] as f32, l.px[i + 3] as f32]
        }
    }
    blur_f(&mut p, w, h, sx, sy);
    for (d, s) in o.px.chunks_exact_mut(4).zip(&p) {
        for z in 0..4 {
            d[z] = (s[z] + 0.5) as u8
        }
    }
    o
}
fn erf(x: f32) -> f32 {
    let t = 1.0 / (1.0 + 0.3275911 * x.abs());
    let y = 1.0 - (((((1.061405427 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * (-x * x).exp();
    if x < 0.0 { -y } else { y }
}
/// Masque dont le milieu ne change pas : on le garde réduit, puis on l'étire à la taille voulue.
/// `cut` : colonne et ligne répétées ; `more` : combien de fois en plus.
pub fn stretch(m: &Mask, cut: (i32, i32), more: (i32, i32), at: (i32, i32), b: [i32; 4]) -> Mask {
    let (x, y) = (m.x + at.0, m.y + at.1);
    let c = [x.max(b[0]), y.max(b[1]), (x + m.w + more.0).min(b[2]), (y + m.h + more.1).min(b[3])];
    if m.a.is_empty() || c[0] >= c[2] || c[1] >= c[3] {
        return Mask { x: b[0], y: b[1], ..Mask::default() };
    }
    let (w, h) = ((c[2] - c[0]) as usize, (c[3] - c[1]) as usize);
    let mut a = vec![0u8; w * h];
    let small = |v: i32, cut: i32, more: i32| if v <= cut { v } else { (v - more).max(cut) };
    for (j, d) in a.chunks_exact_mut(w).enumerate() {
        let sy = small(c[1] + j as i32 - y, cut.1, more.1);
        let s = &m.a[(sy * m.w) as usize..((sy + 1) * m.w) as usize];
        // Début, milieu répété, fin
        let (x0, x1) = (c[0] - x, c[2] - x);
        let p = (cut.0 - x0).clamp(0, x1 - x0) as usize;
        let q = (cut.0 + more.0 - x0).clamp(p as i32, x1 - x0) as usize;
        if p > 0 {
            d[..p].copy_from_slice(&s[x0 as usize..x0 as usize + p])
        }
        if q > p {
            d[p..q].fill(s[cut.0 as usize])
        }
        if q < w {
            let o = (x0 + q as i32 - more.0) as usize;
            d[q..].copy_from_slice(&s[o..o + w - q])
        }
    }
    Mask { x: c[0], y: c[1], w: w as i32, h: h as i32, a }
}
/// Ombre floue d'un rectangle droit.
pub fn rect_shadow(r: &Rect, sg: f32, b: [i32; 4]) -> Mask {
    let e = (sg * 3.0).ceil() + 1.0;
    let g = r.grow(e);
    let c = [(g.x.floor() as i32).max(b[0]), (g.y.floor() as i32).max(b[1]), (g.r().ceil() as i32).min(b[2]), (g.b().ceil() as i32).min(b[3])];
    if c[0] >= c[2] || c[1] >= c[3] {
        return Mask { x: b[0], y: b[1], ..Mask::default() };
    }
    let k = 1.0 / (sg * std::f32::consts::SQRT_2);
    let one = |lo: i32, hi: i32, a: f32, z: f32| -> Vec<f32> { (lo..hi).map(|i| (erf((i as f32 + 0.5 - a) * k) - erf((i as f32 + 0.5 - z) * k)) / 2.0).collect() };
    let (xs, ys) = (one(c[0], c[2], r.x, r.r()), one(c[1], c[3], r.y, r.b()));
    let mut a = Vec::with_capacity(xs.len() * ys.len());
    for y in &ys {
        for x in &xs {
            a.push((x * y * 255.0 + 0.5) as u8)
        }
    }
    Mask { x: c[0], y: c[1], w: c[2] - c[0], h: c[3] - c[1], a }
}

/// Image posée dans un repère : de l'écran vers les pixels de l'image.
pub struct ImgSh {
    pub b: Rc<Bitmap>,
    /// Écran → texels du niveau choisi
    pub inv: H,
    pub near: bool,
    /// Répétition (période en texels), sinon les bords sont prolongés
    pub tile: (bool, bool),
}
impl ImgSh {
    /// `m` : repère de l'image (1 unité = 1 pixel de l'image) vers l'écran.
    pub fn new(b: &Rc<Bitmap>, m: &H, near: bool, tile: (bool, bool)) -> Option<ImgSh> {
        let mut m = *m;
        let mut b = b.clone();
        if !near {
            let v = &m.0;
            let (sx, sy) = ((v[0] * v[0] + v[3] * v[3]).sqrt(), (v[1] * v[1] + v[4] * v[4]).sqrt());
            let s = (sx * sy).sqrt();
            if s < 0.71 && s > 0.0 && m.affine() {
                let l = (-s.log2()).round().max(0.0) as usize;
                let n = b.mip(l);
                m = m.mul(&H::sc(b.w as f32 / n.w as f32, b.h as f32 / n.h as f32));
                b = n
            }
        }
        let whole = m.is_tr() && m.0[2].fract() == 0.0 && m.0[5].fract() == 0.0;
        Some(ImgSh { inv: m.inv()?, b, near: near || whole, tile })
    }
    #[inline]
    fn px(&self, x: i64, y: i64) -> [u8; 4] {
        let (w, h) = (self.b.w as i64, self.b.h as i64);
        let x = if self.tile.0 { x.rem_euclid(w) } else { x.clamp(0, w - 1) };
        let y = if self.tile.1 { y.rem_euclid(h) } else { y.clamp(0, h - 1) };
        let i = ((y * w + x) * 4) as usize;
        let p = self.b.px();
        [p[i], p[i + 1], p[i + 2], p[i + 3]]
    }
}
impl Shader for ImgSh {
    fn at(&self, x: f32, y: f32) -> [u8; 4] {
        let (u, v) = self.inv.at(x, y);
        if self.near {
            return self.px((u + 1e-4).floor() as i64, (v + 1e-4).floor() as i64);
        }
        let (u, v) = (u - 0.5, v - 0.5);
        let (fu, fv) = (u.floor(), v.floor());
        let (a, b) = ((u - fu), (v - fv));
        let (i, j) = (fu as i64, fv as i64);
        let (p, q, r, s) = (self.px(i, j), self.px(i + 1, j), self.px(i, j + 1), self.px(i + 1, j + 1));
        std::array::from_fn(|k| {
            let t = p[k] as f32 * (1.0 - a) + q[k] as f32 * a;
            let z = r[k] as f32 * (1.0 - a) + s[k] as f32 * a;
            (t * (1.0 - b) + z * b + 0.5) as u8
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Une bande étirée puis coupée n'importe où donne les mêmes pixels que la bande entière étirée.
    #[test]
    fn stretched_mask_matches_the_whole_one() {
        let (w, h) = (9, 7);
        let m = Mask { x: -3, y: 2, w, h, a: (0..w * h).map(|i| (i * 37 % 251) as u8).collect() };
        for more in [(0, 0), (1, 5), (20, 0), (13, 30)] {
            let cut = (4, 3);
            let big = |x: i32, y: i32| {
                let f = |v: i32, c: i32, e: i32| if v <= c { v } else if v <= c + e { c } else { v - e };
                m.a[(f(y, cut.1, more.1) * w + f(x, cut.0, more.0)) as usize]
            };
            for x0 in -12..45 {
                for (x1, y0, y1) in [(x0 + 1, -5, 50), (x0 + 6, 4, 9), (x0 + 40, 20, 30), (x0, 0, 9)] {
                    let o = stretch(&m, cut, more, (5, 1), [x0, y0, x1, y1]);
                    for y in o.y..o.y + o.h {
                        for x in o.x..o.x + o.w {
                            assert_eq!(o.a[((y - o.y) * o.w + x - o.x) as usize], big(x - 2, y - 3), "{more:?} {x} {y}")
                        }
                    }
                }
            }
        }
    }
}
