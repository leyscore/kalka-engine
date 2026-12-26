//! Bordures, contours et filets.
use crate::color::Color;
use crate::fonts::Seg;
use crate::geom::*;
use crate::raster::*;
use crate::stroke::*;
use crate::style::*;

pub fn dark(c: &Color) -> Color {
    let s = c.srgb();
    if s[0] == 1.0 && s[1] == 1.0 && s[2] == 1.0 {
        return Color::rgb8(171, 171, 171).with_alpha(s[3]);
    }
    let v = s[0].max(s[1]).max(s[2]);
    let k = if v > 0.0 { ((v - 0.33) / v).max(0.0) } else { 0.0 };
    rgb(s[0] * k, s[1] * k, s[2] * k, s[3])
}
fn light(c: &Color) -> Color {
    let s = c.srgb();
    if s[0] == 0.0 && s[1] == 0.0 && s[2] == 0.0 {
        return Color::rgb8(84, 84, 84).with_alpha(s[3]);
    }
    // Une couleur déjà très claire reste telle quelle
    if lum(c) > 0.833 {
        return *c;
    }
    let v = s[0].max(s[1]).max(s[2]);
    let k = (v + 0.33).min(1.0) / v;
    rgb(s[0] * k, s[1] * k, s[2] * k, s[3])
}
fn rgb(r: f32, g: f32, b: f32, a: f32) -> Color {
    let f = |v: f32| (v.clamp(0.0, 1.0) * 256.0 + 0.001).min(255.0) as u8;
    Color::rgb8(f(r), f(g), f(b)).with_alpha(a)
}
fn lum(c: &Color) -> f32 {
    let s = c.srgb();
    let f = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * f(s[0]) + 0.7152 * f(s[1]) + 0.0722 * f(s[2])
}
fn contrast(a: &Color, b: &Color) -> f32 {
    let (x, y) = (lum(a) + 0.05, lum(b) + 0.05);
    if x > y { x / y } else { y / x }
}
/// Couleur d'un côté en relief.
pub fn relief(s: BStyle, side: usize, c: &Color) -> Color {
    let tl = side == 0 || side == 3;
    // Une couleur presque noire n'a pas d'ombre : ses deux tons sont éclaircis
    let deep = contrast(c, &Color::BLACK) < 1.3;
    match (tl == (s == BStyle::Inset), deep) {
        (true, false) => dark(c),
        (false, true) => light(&light(c)),
        _ => light(c),
    }
}

/// Écart entre tirets pour qu'ils tombent juste.
fn gap(len: f32, d: f32, g: f32, closed: bool) -> f32 {
    let av = if closed { len } else { len + g };
    let mn = (av / (d + g)).floor();
    let mx = mn + 1.0;
    let (ng, xg) = if closed { (mn, mx) } else { (mn - 1.0, mx - 1.0) };
    let a = (len - mn * d) / ng;
    let b = (len - mx * d) / xg;
    if b <= 0.0 || !(b.is_finite()) || (a - g).abs() < (b - g).abs() { a } else { b }
}
/// Réglage des tirets d'un trait de longueur donnée.
pub fn dashes(st: BStyle, w: f32, len: f32, closed: bool) -> Option<(Vec<f32>, u8)> {
    if st == BStyle::Dashed {
        let (d, g) = if w >= 3.0 { (w * 2.0, w) } else { (w * 3.0, w * 2.0) };
        if len <= d * 2.0 && !closed {
            return None;
        }
        let g = if len <= 2.0 * d + g && !closed { len - 2.0 * d } else { gap(len, d, g, closed) };
        return Some((vec![d, g.max(0.0)], 0));
    }
    if w < 3.0 {
        // Points carrés
        let g = gap(len, w, w, closed);
        return Some((vec![w, if g.is_finite() { g } else { w }], 0));
    }
    // Points ronds : tirets de longueur nulle à bouts ronds
    let g = gap(len, w, w, closed) + w - 0.01;
    Some((vec![0.0, if g.is_finite() { g } else { len + w }], 1))
}

/// Trait droit d'une bordure ou d'un filet, dans le rectangle donné.
#[allow(clippy::too_many_arguments)]
pub fn bar(l: &mut Layer, m: &H, r: &Rect, st: BStyle, c: &Color, horiz: bool, side: usize, clip: &Clip, blend: Blend) {
    if r.empty() || c.is_clear() {
        return;
    }
    let p = solid(c);
    let t = if horiz { r.h } else { r.w };
    match st {
        BStyle::None | BStyle::Hidden => {}
        BStyle::Dotted | BStyle::Dashed => {
            let round = st == BStyle::Dotted && t >= 3.0;
            let len = if horiz { r.w } else { r.h };
            let d = dashes(st, t, len, false);
            let (a, b) = if horiz { ((r.x, r.y + t / 2.0), (r.r(), r.y + t / 2.0)) } else { ((r.x + t / 2.0, r.y), (r.x + t / 2.0, r.b())) };
            let (a, b) = if round { if horiz { ((a.0 + t / 2.0, a.1), (b.0 - t / 2.0, b.1)) } else { ((a.0, a.1 + t / 2.0), (b.0, b.1 - t / 2.0)) } } else { (a, b) };
            let mut s = Stroke::new(t);
            if let Some((v, cap)) = d {
                s.dash = v;
                s.cap = cap;
                if round && len < t * 2.0 {
                    s.dash = vec![0.0, 1e6]
                }
            }
            l.stroke(m, &vec![Seg::M(a.0, a.1), Seg::L(b.0, b.1)], &s, clip, &p, blend)
        }
        BStyle::Double if t >= 3.0 => {
            let k = (t / 3.0).ceil();
            let k = if t - 2.0 * k < 1.0 { (t / 3.0).floor() } else { k };
            for o in [0.0, t - k] {
                let q = if horiz { Rect::new(r.x, r.y + o, r.w, k) } else { Rect::new(r.x + o, r.y, k, r.h) };
                l.frect(m, &q, clip, &p, blend)
            }
        }
        BStyle::Groove | BStyle::Ridge => {
            let (a, b) = if st == BStyle::Groove { (BStyle::Inset, BStyle::Outset) } else { (BStyle::Outset, BStyle::Inset) };
            let h = (t / 2.0).ceil();
            let (o, i) = if horiz { (Rect::new(r.x, r.y, r.w, h), Rect::new(r.x, r.y + h, r.w, t - h)) } else { (Rect::new(r.x, r.y, h, r.h), Rect::new(r.x + h, r.y, t - h, r.h)) };
            let first = if side == 0 || side == 3 { (a, b) } else { (b, a) };
            bar(l, m, &o, first.0, c, horiz, side, clip, blend);
            bar(l, m, &i, first.1, c, horiz, side, clip, blend)
        }
        BStyle::Inset | BStyle::Outset => {
            let q = solid(&relief(st, side, c));
            l.frect(m, r, clip, &q, blend)
        }
        _ => l.frect(m, r, clip, &p, blend),
    }
}

fn ring(o: &RRect, i: &RRect) -> Path {
    let mut p = o.path();
    if !i.r.empty() {
        i.add(&mut p)
    }
    p
}
/// Remplit l'anneau entre deux boîtes arrondies. D'épaisseur égale et aux coins ronds, c'est un trait.
fn band(l: &mut Layer, m: &H, o: &RRect, i: &RRect, clip: &Clip, p: &Paint, blend: Blend) {
    let w = i.r.x - o.r.x;
    let eq = |a: f32, b: f32| (a - b).abs() < 1e-3;
    let even = eq(i.r.y - o.r.y, w) && eq(o.r.r() - i.r.r(), w) && eq(o.r.b() - i.r.b(), w);
    let simple = |k: usize| {
        let (a, b) = (o.rad[k], i.rad[k]);
        o.shape[k] == 2.0 && (a == (0.0, 0.0) && b == (0.0, 0.0) || eq(a.0, a.1) && eq(b.0, b.1) && eq(a.0, b.0 + w))
    };
    if w > 0.0 && even && !i.r.empty() && (0..4).all(simple) {
        let mut q = o.clone();
        q.r = o.r.grow(-w / 2.0);
        q.rad = o.rad.map(|r| ((r.0 - w / 2.0).max(0.0), (r.1 - w / 2.0).max(0.0)));
        let v = q.rad;
        // Des rayons trop grands pour le milieu du trait : l'anneau se remplit
        if v[0].0 + v[1].0 <= q.r.w && v[2].0 + v[3].0 <= q.r.w && v[1].0 + v[2].0 <= q.r.h && v[3].0 + v[0].0 <= q.r.h {
            return l.stroke(m, &q.path(), &Stroke::new(w), clip, p, blend);
        }
    }
    l.fill(m, &ring(o, i), true, clip, p, blend)
}
/// Bordure complète autour d'une boîte.
#[allow(clippy::too_many_arguments)]
pub fn border(l: &mut Layer, m: &H, o: &RRect, w: [f32; 4], st: [BStyle; 4], c: [Color; 4], clip: &Clip, blend: Blend) {
    let vis: Vec<usize> = (0..4).filter(|i| w[*i] > 0.0 && !matches!(st[*i], BStyle::None | BStyle::Hidden) && !c[*i].is_clear()).collect();
    if vis.is_empty() {
        return;
    }
    let w: [f32; 4] = std::array::from_fn(|i| if matches!(st[i], BStyle::None | BStyle::Hidden) { 0.0 } else { w[i] });
    let i = o.inset(w);
    let same = vis.len() == 4 && st.iter().all(|s| *s == st[0]) && c.iter().all(|x| x.srgb() == c[0].srgb());
    let sq = o.square();
    if same && (st[0] == BStyle::Solid || (st[0] == BStyle::Double)) {
        let p = solid(&c[0]);
        if st[0] == BStyle::Solid || w.iter().any(|x| *x < 3.0) {
            if sq && st[0] == BStyle::Solid || sq {
                let (a, b) = (&o.r, &i.r);
                if i.r.empty() {
                    l.frect(m, a, clip, &p, blend);
                    return;
                }
                if p_opaque(&c[0]) || m.axis() {
                    l.frect(m, &Rect::new(a.x, a.y, a.w, b.y - a.y), clip, &p, blend);
                    l.frect(m, &Rect::new(a.x, b.b(), a.w, a.b() - b.b()), clip, &p, blend);
                    l.frect(m, &Rect::new(a.x, b.y, b.x - a.x, b.h), clip, &p, blend);
                    l.frect(m, &Rect::new(b.r(), b.y, a.r() - b.r(), b.h), clip, &p, blend);
                    return;
                }
            }
            band(l, m, o, &i, clip, &p, blend);
            return;
        }
        let t = w.map(|x| third(x));
        let a = o.inset(t);
        let b = o.inset(std::array::from_fn(|k| w[k] - t[k]));
        band(l, m, o, &a, clip, &p, blend);
        band(l, m, &b, &i, clip, &p, blend);
        return;
    }
    // Les côtés absents n'ont pas de largeur : les autres, tous pareils, forment un seul contour
    let k = vis[0];
    if !sq && (0..4).all(|j| if vis.contains(&j) { st[j] == BStyle::Solid && c[j].srgb() == c[k].srgb() } else { w[j] <= 0.0 }) {
        return band(l, m, o, &i, clip, &solid(&c[k]), blend);
    }
    // Côté par côté
    let mut order = vis.clone();
    let pri = |k: usize| [0, 2, 1, 3][k];
    let stp = |s: BStyle| match s {
        BStyle::Dotted | BStyle::Dashed => 0,
        BStyle::Double => 1,
        _ => 2,
    };
    let al = |k: usize| (c[k].srgb()[3] * 255.0) as i32;
    order.sort_by_key(|k| (al(*k), stp(st[*k]), pri(*k)));
    // Des côtés translucides de même couleur se dessinent en un seul groupe
    let (oa, ia) = (&o.r, &i.r);
    let rect = |k: usize| match k {
        0 => Rect::new(oa.x, oa.y, oa.w, w[0]),
        1 => Rect::new(oa.r() - w[1], oa.y, w[1], oa.h),
        2 => Rect::new(oa.x, oa.b() - w[2], oa.w, w[2]),
        _ => Rect::new(oa.x, oa.y, w[3], oa.h),
    };
    // Un côté dont les coins intérieurs sont droits se peint comme un rectangle, coupé par le contour extérieur
    let flat = |k: usize| sq || !matches!(st[k], BStyle::Double | BStyle::Groove | BStyle::Ridge) && [k, (k + 1) % 4].iter().all(|j| i.rad[*j].0 <= 0.0 && i.rad[*j].1 <= 0.0);
    let round = (!sq && (0..4).any(flat)).then(|| clip.path(m, &o.path(), false));
    let mut done = [false; 4];
    for k in order {
        done[k] = true;
        let (p, n) = ((k + 3) % 4, (k + 1) % 4);
        // Biseau utile seulement si le voisin diffère
        let differs = |j: usize| w[j] > 0.0 && (c[j].srgb() != c[k].srgb() || st[j] != st[k] || c[k].srgb()[3] < 1.0 || matches!(st[k], BStyle::Inset | BStyle::Outset | BStyle::Groove | BStyle::Ridge | BStyle::Double));
        let mitre = differs(p) || differs(n);
        let sq = flat(k);
        let mut cl = if let (Some(c), true) = (&round, sq) { c.clone() } else { clip.clone() };
        let quad = |k: usize| -> [(f32, f32); 4] {
            // Trapèze : coin extérieur a, coin extérieur b, coin intérieur b, coin intérieur a
            let (a, b, bi, ai) = match k {
                0 => ((oa.x, oa.y), (oa.r(), oa.y), (ia.r(), ia.y), (ia.x, ia.y)),
                1 => ((oa.r(), oa.y), (oa.r(), oa.b()), (ia.r(), ia.b()), (ia.r(), ia.y)),
                2 => ((oa.r(), oa.b()), (oa.x, oa.b()), (ia.x, ia.b()), (ia.r(), ia.b())),
                _ => ((oa.x, oa.b()), (oa.x, oa.y), (ia.x, ia.y), (ia.x, ia.b())),
            };
            [a, b, bi, ai]
        };
        if mitre || !sq {
            let mut v = quad(k);
            // Prolonge les biseaux jusqu'au milieu pour couvrir les arrondis intérieurs
            if !sq {
                let ext = |a: (f32, f32), b: (f32, f32)| -> (f32, f32) {
                    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                    if dx == 0.0 && dy == 0.0 {
                        return b;
                    }
                    let (hx, hy) = (oa.w / 2.0, oa.h / 2.0);
                    let t = (if dx != 0.0 { hx / dx.abs() } else { f32::MAX }).min(if dy != 0.0 { hy / dy.abs() } else { f32::MAX }).max(1.0);
                    (a.0 + dx * t, a.1 + dy * t)
                };
                let (a, b) = (ext(v[0], v[3]), ext(v[1], v[2]));
                v[3] = a;
                v[2] = b
            }
            // Un côté opaque couvre tout le coin quand son voisin, opaque, se peint après lui : le biseau du second suffit
            let plain = |j: usize| w[j] > 0.0 && c[j].srgb()[3] == 1.0 && matches!(st[j], BStyle::Solid | BStyle::Inset | BStyle::Outset | BStyle::Groove | BStyle::Ridge);
            let over = |j: usize| sq && plain(k) && plain(j) && !done[j];
            if over(p) {
                match k {
                    0 => v[3].0 = oa.x,
                    1 => v[3].1 = oa.y,
                    2 => v[3].0 = oa.r(),
                    _ => v[3].1 = oa.b(),
                }
            }
            if over(n) {
                match k {
                    0 => v[2].0 = oa.r(),
                    1 => v[2].1 = oa.b(),
                    2 => v[2].0 = oa.x,
                    _ => v[2].1 = oa.y,
                }
            }
            let same_c = |j: usize| w[j] > 0.0 && c[j].srgb() == c[k].srgb() && c[k].srgb()[3] == 1.0 && st[j] == st[k];
            // Pas de couture entre deux côtés identiques et opaques
            if same_c(p) || w[p] == 0.0 && !sq {
                let e = 1.0f32;
                for i in [0, 3] {
                    match k {
                        0 => v[i].0 -= e, 1 => v[i].1 -= e, 2 => v[i].0 += e, _ => v[i].1 += e,
                    }
                }
            }
            let path = vec![Seg::M(v[0].0, v[0].1), Seg::L(v[1].0, v[1].1), Seg::L(v[2].0, v[2].1), Seg::L(v[3].0, v[3].1), Seg::Z];
            cl = cl.path(m, &path, false)
        }
        if sq {
            bar(l, m, &rect(k), st[k], &c[k], k % 2 == 0, k, &cl, blend);
            continue;
        }
        // Coins arrondis
        match st[k] {
            BStyle::Dotted | BStyle::Dashed => {
                let cl = cl.path(m, &ring(o, &i), true);
                let mid = o.inset(w.map(|x| x / 2.0));
                let pth = mid.path();
                let len = path_len(&pth);
                let mut s = Stroke::new(w[k]);
                if let Some((d, cap)) = dashes(st[k], w[k], len, true) {
                    s.dash = d;
                    s.cap = cap
                }
                l.stroke(m, &pth, &s, &cl, &solid(&c[k]), blend)
            }
            BStyle::Double if w[k] >= 3.0 => {
                let t = w.map(third);
                let a = o.inset(t);
                let b = o.inset(std::array::from_fn(|k| w[k] - t[k]));
                l.fill(m, &ring(o, &a), true, &cl, &solid(&c[k]), blend);
                l.fill(m, &ring(&b, &i), true, &cl, &solid(&c[k]), blend)
            }
            BStyle::Groove | BStyle::Ridge => {
                let (x, y) = if st[k] == BStyle::Groove { (BStyle::Inset, BStyle::Outset) } else { (BStyle::Outset, BStyle::Inset) };
                let h = o.inset(w.map(|x| x / 2.0));
                l.fill(m, &ring(o, &h), true, &cl, &solid(&relief(x, k, &c[k])), blend);
                l.fill(m, &ring(&h, &i), true, &cl, &solid(&relief(y, k, &c[k])), blend)
            }
            s => {
                let q = if matches!(s, BStyle::Inset | BStyle::Outset) { relief(s, k, &c[k]) } else { c[k] };
                l.fill(m, &ring(o, &i), true, &cl, &solid(&q), blend)
            }
        }
    }
}
fn third(x: f32) -> f32 {
    let k = (x / 3.0).ceil();
    if x - 2.0 * k < 1.0 { (x / 3.0).floor().max(1.0) } else { k }
}
fn p_opaque(c: &Color) -> bool {
    c.srgb()[3] == 1.0
}
