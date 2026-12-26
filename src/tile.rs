//! Dégradés et images répétées des fonds.
use crate::color::{Color, Hue, Sp, mix};
use crate::geom::*;
use crate::raster::{Paint, Shader};
use crate::photos::Pixels;
use crate::res::Bitmap;
use std::sync::Arc;
use crate::style::*;

pub enum GK {
    /// t = (u·a + v·b + c)
    Lin(f32, f32, f32),
    /// centre et rayons
    Rad(f32, f32, f32, f32),
    /// centre, angle de départ (degrés)
    Con(f32, f32, f32),
}
pub struct GradF {
    pub k: GK,
    /// Positions et couleurs prémultipliées
    pub s: Vec<(f32, [f32; 4])>,
    pub rep: bool,
}
fn pmf(c: &Color) -> [f32; 4] {
    let v = c.srgb();
    [v[0] * v[3], v[1] * v[3], v[2] * v[3], v[3]]
}
fn extent(e: (&Extent, &Extent), circle: bool, cx: f32, cy: f32, w: f32, h: f32) -> (f32, f32) {
    let (l, r, t, b) = (cx.abs(), (w - cx).abs(), cy.abs(), (h - cy).abs());
    match e.0 {
        Extent::Len(x) => {
            let rx = x.get(w);
            if circle {
                return (rx, rx);
            }
            let ry = if let Extent::Len(y) = e.1 { y.get(h) } else { rx };
            (rx, ry)
        }
        Extent::ClosestSide | Extent::ClosestCorner | Extent::FarthestSide | Extent::FarthestCorner => {
            let close = matches!(e.0, Extent::ClosestSide | Extent::ClosestCorner);
            let (sx, sy) = if close { (l.min(r), t.min(b)) } else { (l.max(r), t.max(b)) };
            let corner = matches!(e.0, Extent::ClosestCorner | Extent::FarthestCorner);
            if circle {
                if corner {
                    let d = (sx * sx + sy * sy).sqrt();
                    return (d, d);
                }
                let d = if close { sx.min(sy) } else { sx.max(sy) };
                return (d, d);
            }
            if corner { (sx * std::f32::consts::SQRT_2, sy * std::f32::consts::SQRT_2) } else { (sx, sy) }
        }
    }
}
pub fn radius(e: (&Extent, &Extent), circle: bool, cx: f32, cy: f32, w: f32, h: f32) -> (f32, f32) {
    extent(e, circle, cx, cy, w, h)
}
/// Suite de couleurs prête à lire : interpolation dans l'espace demandé.
pub fn ramp(st: &[(f32, Color)], sp: Sp, hue: Hue) -> Vec<(f32, [f32; 4])> {
    let mut o: Vec<(f32, [f32; 4])> = vec![];
    for (i, s) in st.iter().enumerate() {
        if i > 0 && s.0 > st[i - 1].0 {
            let p = &st[i - 1];
            let direct = matches!(sp, Sp::Srgb | Sp::Legacy) && [p.1, s.1].iter().all(|c| c.is_legacy() || (c.s == Sp::Srgb && c.c.iter().all(|x| !x.is_nan()))) && !p.1.a.is_nan() && !s.1.a.is_nan();
            if !direct {
                let n = if matches!(sp, Sp::Hsl | Sp::Hwb | Sp::Lch | Sp::Oklch) { 240 } else { 48 };
                // Les couleurs aux bornes suivent aussi l'espace (composantes « none »)
                o.push((p.0, pmf(&mix(&p.1, &s.1, 0.0, sp, hue))));
                for k in 1..n {
                    let t = k as f32 / n as f32;
                    o.push((p.0 + (s.0 - p.0) * t, pmf(&mix(&p.1, &s.1, t, sp, hue))))
                }
                o.push((s.0, pmf(&mix(&p.1, &s.1, 1.0, sp, hue))));
                continue;
            }
        }
        o.push((s.0, pmf(&s.1)))
    }
    o
}
impl GradF {
    pub fn new(g: &Grad, w: f32, h: f32, cur: Color) -> GradF {
        let (k, len) = match &g.kind {
            GKind::Angle(a) => {
                let a = a.rem_euclid(360.0);
                let (s, c) = if a == 0.0 { (0.0, 1.0) } else if a == 90.0 { (1.0, 0.0) } else if a == 180.0 { (0.0, -1.0) } else if a == 270.0 { (-1.0, 0.0) } else { (a.to_radians().sin(), a.to_radians().cos()) };
                let l = (w * s).abs() + (h * c).abs();
                (lin(w, h, s, -c, l), l)
            }
            GKind::Corner(x, y) => {
                let (dx, dy) = if *x == 0.0 { (0.0, *y) } else if *y == 0.0 { (*x, 0.0) } else {
                    let (a, b) = (h * x, w * y);
                    let l = (a * a + b * b).sqrt().max(1e-9);
                    (a / l, b / l)
                };
                let l = (w * dx).abs() + (h * dy).abs();
                (lin(w, h, dx, dy, l), l)
            }
            GKind::Radial(c, ex, ey, at) => {
                let (cx, cy) = (at.0.raw(w), at.1.raw(h));
                let (rx, ry) = extent((ex, ey), *c, cx, cy, w, h);
                (GK::Rad(cx, cy, rx, ry), rx)
            }
            GKind::Conic(a, at) => (GK::Con(at.0.raw(w), at.1.raw(h), *a), 360.0),
        };
        // Positions
        let mut v: Vec<(Option<f32>, Option<Color>)> = g.stops.iter().map(|s| (s.pos.as_ref().map(|p| if len > 0.0 { p.raw(len) / len } else { let r = p.raw(0.0); if r > 0.0 { 1.0 } else { p.raw(1.0) } }), s.color.map(|c| if is_cur(&c) { cur } else { c }))).collect();
        let n = v.len();
        if n == 0 {
            return GradF { k, s: vec![], rep: false };
        }
        if v[0].0.is_none() {
            v[0].0 = Some(0.0)
        }
        if v[n - 1].0.is_none() {
            v[n - 1].0 = Some(1.0)
        }
        let mut m = f32::MIN;
        for s in v.iter_mut() {
            if let Some(p) = s.0.as_mut() {
                *p = p.max(m);
                m = *p
            }
        }
        let mut i = 0;
        while i < n {
            if v[i].0.is_none() {
                let j = (i..n).find(|j| v[*j].0.is_some()).unwrap();
                let (a, b) = (v[i - 1].0.unwrap(), v[j].0.unwrap());
                for q in i..j {
                    v[q].0 = Some(a + (b - a) * (q - i + 1) as f32 / (j - i + 1) as f32)
                }
                i = j
            }
            i += 1
        }
        let mut st: Vec<(f32, Color)> = vec![];
        for i in 0..n {
            let p = v[i].0.unwrap();
            match v[i].1 {
                Some(c) => st.push((p, c)),
                None => {
                    // Indication de milieu
                    let (Some(a), Some(b)) = (st.last().copied(), v.get(i + 1).and_then(|x| Some((x.0?, x.1?)))) else { continue };
                    let d = b.0 - a.0;
                    if d <= 0.0 {
                        continue;
                    }
                    let h = (p - a.0) / d;
                    if h <= 0.0 {
                        st.push((a.0, b.1))
                    } else if h >= 1.0 {
                        st.push((b.0, a.1))
                    } else if (h - 0.5).abs() > 1e-6 {
                        let e = 0.5f32.ln() / h.ln();
                        for k in 1..32 {
                            let t = k as f32 / 32.0;
                            st.push((a.0 + d * t, mix(&a.1, &b.1, t.powf(e), g.space, g.hue)))
                        }
                    }
                }
            }
        }
        GradF { k, s: ramp(&st, g.space, g.hue), rep: g.repeating }
    }
    pub fn color(&self, t: f32) -> [f32; 4] {
        self.color_near(t, &mut 0)
    }
    /// `at` : la tranche du dernier appel, où la suivante tombe presque toujours.
    fn color_near(&self, t: f32, at: &mut usize) -> [f32; 4] {
        let s = &self.s;
        let n = s.len();
        let mut t = t;
        if self.rep {
            let (a, b) = (s[0].0, s[n - 1].0);
            if b - a <= 1e-6 {
                return s[n - 1].1;
            }
            t = a + (t - a).rem_euclid(b - a)
        }
        if t.is_nan() {
            return s[n - 1].1;
        }
        if t < s[0].0 {
            return s[0].1;
        }
        if t >= s[n - 1].0 {
            return s[n - 1].1;
        }
        let i = match *at {
            i if i > 0 && i < n && s[i - 1].0 <= t && t < s[i].0 => i,
            _ => s.partition_point(|x| x.0 <= t),
        };
        *at = i;
        let (a, b) = (&s[i - 1], &s[i]);
        let k = (t - a.0) / (b.0 - a.0);
        std::array::from_fn(|j| a.1[j] + (b.1[j] - a.1[j]) * k)
    }
    pub fn at(&self, u: f32, v: f32) -> [f32; 4] {
        self.near(u, v, &mut 0)
    }
    fn near(&self, u: f32, v: f32, near: &mut usize) -> [f32; 4] {
        if self.s.is_empty() {
            return [0.0; 4];
        }
        let t = match self.k {
            GK::Lin(a, b, c) => u * a + v * b + c,
            GK::Rad(cx, cy, rx, ry) => {
                if rx <= 0.0 || ry <= 0.0 {
                    if rx <= 0.0 && ry <= 0.0 || self.rep { return self.s[self.s.len() - 1].1 }
                    if ry <= 0.0 { return self.s[self.s.len() - 1].1 }
                    ((v - cy) / ry).abs().max(1e9)
                } else {
                    let (x, y) = ((u - cx) / rx, (v - cy) / ry);
                    (x * x + y * y).sqrt()
                }
            }
            GK::Con(cx, cy, a) => ((u - cx).atan2(cy - v).to_degrees() - a).rem_euclid(360.0) / 360.0,
        };
        self.color_near(t, near)
    }
}
fn lin(w: f32, h: f32, dx: f32, dy: f32, l: f32) -> GK {
    if l <= 0.0 {
        return GK::Lin(0.0, 0.0, 1.0);
    }
    GK::Lin(dx / l, dy / l, 0.5 - (w / 2.0 * dx + h / 2.0 * dy) / l)
}
pub fn is_cur(c: &Color) -> bool {
    c.a.is_nan() && c.c.iter().all(|x| x.is_nan())
}
pub fn to8(c: [f32; 4]) -> [u8; 4] {
    // La conversion borne déjà entre 0 et 255
    c.map(|x| (x * 255.0 + 0.5) as u8)
}

/// Position entre deux texels : le premier, puis l'avance vers le second en seizièmes, comme les images de Chromium.
#[inline]
pub fn step(t: f32) -> (i64, u32) {
    let k = ((t + 1e-4) * 16.0).floor() as i64;
    (k >> 4, (k & 15) as u32)
}
/// Mélange de quatre texels voisins, `a` et `c` en seizièmes. Le résultat est arrondi en dessous.
#[inline]
pub fn blend(p: [u8; 4], q: [u8; 4], r: [u8; 4], z: [u8; 4], a: u32, c: u32) -> [u8; 4] {
    let (kp, kq, kr, kz) = ((16 - a) * (16 - c), a * (16 - c), (16 - a) * c, a * c);
    std::array::from_fn(|k| ((p[k] as u32 * kp + q[k] as u32 * kq + r[k] as u32 * kr + z[k] as u32 * kz) >> 8) as u8)
}
/// Le même mélange sans pas ni perte, pour une image tournée ou préparée à l'avance.
#[inline]
pub fn smooth(p: [u8; 4], q: [u8; 4], r: [u8; 4], z: [u8; 4], a: f32, c: f32) -> [u8; 4] {
    let (kp, kq, kr, kz) = ((1.0 - a) * (1.0 - c), a * (1.0 - c), (1.0 - a) * c, a * c);
    std::array::from_fn(|k| (p[k] as f32 * kp + q[k] as f32 * kq + r[k] as f32 * kr + z[k] as f32 * kz + 0.5) as u8)
}

pub enum Src {
    Grad(GradF),
    Color([u8; 4]),
    /// image, texels par unité
    Bmp(Arc<Pixels>, f32, f32, bool),
}
/// Carreau répété.
pub struct Tile {
    pub src: Src,
    pub inv: H,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Pas de répétition ; None = une seule fois
    pub sx: Option<f32>,
    pub sy: Option<f32>,
}
impl Tile {
    /// Image étirée sur un rectangle : choisit le niveau réduit qui convient.
    pub fn bmp(b: &Bitmap, w: f32, h: f32, m: &H, near: bool) -> Src {
        let n = if near {
            b.full()
        } else {
            let v = &m.0;
            let (sx, sy) = ((v[0] * v[0] + v[3] * v[3]).sqrt() * w / b.w as f32, (v[1] * v[1] + v[4] * v[4]).sqrt() * h / b.h as f32);
            b.fit(sx, sy)
        };
        let (kx, ky) = (n.w as f32 / w, n.h as f32 / h);
        Src::Bmp(n, kx, ky, near)
    }
}
impl Shader for Tile {
    fn row(&self, x: f32, y: f32, o: &mut [[u8; 4]]) {
        let m = &self.inv.0;
        if self.inv.affine() && m[3] == 0.0 {
            // Droit : toute la ligne lit la même hauteur
            let mut v = m[4] * y + m[5] - self.y;
            if let Some(s) = self.sy {
                v = v.rem_euclid(s);
                if v >= self.h {
                    return o.fill([0; 4]);
                }
            }
            let u = |k: usize| m[0] * (x + k as f32) + m[1] * y + m[2] - self.x;
            match &self.src {
                Src::Color(c) if self.sx.is_none() => return o.fill(*c),
                Src::Grad(g) if self.sx.is_none() => {
                    if matches!(g.k, GK::Lin(a, ..) if a == 0.0) {
                        return o.fill(to8(g.at(0.0, v)));
                    }
                    let mut near = 0;
                    for (k, o) in o.iter_mut().enumerate() {
                        *o = to8(g.near(u(k), v, &mut near))
                    }
                    return;
                }
                Src::Bmp(b, kx, ky, false) if self.sx.is_none() && self.sy.is_none() => {
                    let (w, h, d) = (b.w as usize, b.h as usize, b.px());
                    let (j, c) = step(v * ky - 0.5);
                    let line = |j: i64| &d[j.clamp(0, h as i64 - 1) as usize * w * 4..][..w * 4];
                    let (up, low) = (line(j).as_chunks::<4>().0, line(j + 1).as_chunks::<4>().0);
                    for (k, o) in o.iter_mut().enumerate() {
                        let (i, a) = step(u(k) * kx - 0.5);
                        let at = |i: i64| i.clamp(0, w as i64 - 1) as usize;
                        let (p, q) = (at(i), at(i + 1));
                        *o = if a | c == 0 { up[p] } else { blend(up[p], up[q], low[p], low[q], a, c) }
                    }
                    return;
                }
                _ => {}
            }
        }
        for (k, o) in o.iter_mut().enumerate() {
            *o = self.at(x + k as f32, y)
        }
    }
    fn at(&self, x: f32, y: f32) -> [u8; 4] {
        let (u, v) = self.inv.at(x, y);
        let (mut u, mut v) = (u - self.x, v - self.y);
        if let Some(s) = self.sx {
            u = u.rem_euclid(s);
            if u >= self.w {
                return [0; 4];
            }
        }
        if let Some(s) = self.sy {
            v = v.rem_euclid(s);
            if v >= self.h {
                return [0; 4];
            }
        }
        match &self.src {
            Src::Color(c) => *c,
            Src::Grad(g) => {
                let k = &self.inv.0;
                let turned = k[1].abs() > 1e-4 && k[0].abs() > 1e-4;
                if !turned || self.sx.is_none() && self.sy.is_none() {
                    return to8(g.at(u, v));
                }
                // Tourné : deux carreaux voisins se mélangent sur la largeur d'un pixel
                let d = (k[0] * k[0] + k[3] * k[3]).sqrt() * 0.5;
                let near = |u: f32, w: f32, on: bool| -> [(f32, f32); 2] {
                    if !on || w <= d * 2.0 || (u >= d && u <= w - d) {
                        return [(u, 1.0), (u, 0.0)];
                    }
                    let a = if u < d { 0.5 + u / d * 0.5 } else { 0.5 - (w - u) / d * 0.5 };
                    [(d, a), (w - d, 1.0 - a)]
                };
                let mut o = [0f32; 4];
                for (u, a) in near(u, self.w, self.sx == Some(self.w)) {
                    for (v, b) in near(v, self.h, self.sy == Some(self.h)) {
                        if a * b > 0.0 {
                            let c = to8(g.at(u, v));
                            (0..4).for_each(|i| o[i] += c[i] as f32 * a * b)
                        }
                    }
                }
                o.map(|v| (v + 0.5) as u8)
            }
            Src::Bmp(b, kx, ky, near) => {
                let (w, h, d) = (b.w as i64, b.h as i64, b.px());
                // Dès qu'un espace sépare les carreaux, aucun bord ne se mélange à celui d'en face
                let gap = self.sx.is_some_and(|s| s != self.w) || self.sy.is_some_and(|s| s != self.h);
                let (wx, wy) = (!gap && self.sx == Some(self.w), !gap && self.sy == Some(self.h));
                let px = |i: i64, j: i64| -> [u8; 4] {
                    let i = if wx { i.rem_euclid(w) } else { i.clamp(0, w - 1) };
                    let j = if wy { j.rem_euclid(h) } else { j.clamp(0, h - 1) };
                    let k = ((j * w + i) * 4) as usize;
                    [d[k], d[k + 1], d[k + 2], d[k + 3]]
                };
                let (s, t) = (u * kx, v * ky);
                if *near {
                    return px((s + 1e-3).floor() as i64, (t + 1e-3).floor() as i64);
                }
                let k = &self.inv.0;
                if k[1] != 0.0 || k[3] != 0.0 {
                    let (s, t) = (s - 0.5, t - 0.5);
                    let (i, j) = (s.floor() as i64, t.floor() as i64);
                    return smooth(px(i, j), px(i + 1, j), px(i, j + 1), px(i + 1, j + 1), s - s.floor(), t - t.floor());
                }
                let ((i, a), (j, c)) = (step(s - 0.5), step(t - 0.5));
                if a | c == 0 {
                    return px(i, j);
                }
                blend(px(i, j), px(i + 1, j), px(i, j + 1), px(i + 1, j + 1), a, c)
            }
        }
    }
}
pub fn paint(t: &Tile) -> Paint<'_> {
    Paint::Sh(t)
}
