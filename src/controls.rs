//! Champs de formulaire dessinés par le navigateur.
use crate::boxes::Ctl;
use crate::color::Color;
use crate::fonts::Seg;
use crate::geom::*;
use crate::layout::*;
use crate::paint::{Painter, snap};
use crate::raster::*;
use crate::stroke::*;
use crate::style::*;
use std::rc::Rc;

pub fn draw(p: &Painter, out: &mut Layer, f: &Rc<Frag>, x: f32, y: f32, m: &H, clip: &Clip) {
    let st = &f.st;
    let b = f.bx.as_ref().unwrap();
    let Some((k, ..)) = b.ctl else { return };
    let r = snap(&Rect::new(x, y, f.w, f.h));
    let dom = p.l.c.dom;
    let at = |n: &str| b.node.and_then(|e| dom.attr(e, n));
    let off = b.node.is_some_and(|n| p.l.c.disabled(n));
    let rgb = Color::rgb8;
    let accent = if off { rgb(203, 203, 203) } else { st.accent.unwrap_or(rgb(0, 117, 255)) };
    let line = if off { rgb(118, 118, 118).with_alpha(0.3) } else { rgb(118, 118, 118) };
    let n = Blend::Normal;
    let z = st.zoom;
    let mut rr = |q: &Rect, rad: f32, c: &Color| {
        let v = RRect { r: *q, rad: [(rad, rad); 4], shape: [2.0; 4] }.fit();
        out.fill(m, &v.path(), false, clip, &solid(c), n)
    };
    let num = |s: Option<&str>| s.and_then(|v| v.trim().parse::<f32>().ok());
    if !st.appearance {
        return;
    }
    match k {
        Ctl::Check => {
            let s = r.w.min(r.h);
            let q = Rect::new(r.x + (r.w - s) / 2.0, r.y + (r.h - s) / 2.0, s, s);
            if at("checked").is_some() {
                rr(&q, 2.0 * z, &accent);
                let u = s / 13.0;
                let v = vec![Seg::M(q.x + 2.6 * u, q.y + 6.6 * u), Seg::L(q.x + 5.3 * u, q.y + 9.2 * u), Seg::L(q.x + 10.5 * u, q.y + 3.8 * u)];
                out.fill(m, &stroke(&v, &Stroke::new(1.9 * u), 0.02), false, clip, &solid(&rgb(255, 255, 255)), n)
            } else {
                rr(&q, 2.0 * z, &line);
                rr(&q.inset([1.0; 4]), 1.0 * z, &rgb(255, 255, 255))
            }
        }
        Ctl::Radio => {
            let s = r.w.min(r.h);
            let q = Rect::new(r.x + (r.w - s) / 2.0, r.y + (r.h - s) / 2.0, s, s);
            let on = at("checked").is_some();
            rr(&q, s, if on { &accent } else { &line });
            rr(&q.inset([1.0; 4]), s, &rgb(255, 255, 255));
            if on {
                rr(&q.inset([s * 0.2; 4]), s, &accent)
            }
        }
        Ctl::Range => {
            let (lo, hi) = (num(at("min")).unwrap_or(0.0), num(at("max")).unwrap_or(100.0));
            let hi = hi.max(lo);
            let v = num(at("value")).unwrap_or((lo + hi) / 2.0).clamp(lo, hi);
            let t = if hi > lo { (v - lo) / (hi - lo) } else { 0.0 };
            let v = st.wm.vertical();
            let d = 16.0 * z;
            if v {
                let c = r.x + r.w / 2.0;
                let y = r.y + (r.h - d) * t;
                let q = Rect::new(c - 4.0 * z, r.y, 8.0 * z, r.h);
                rr(&q, 4.0 * z, &rgb(178, 178, 178));
                rr(&q.inset([1.0; 4]), 4.0 * z, &rgb(239, 239, 239));
                rr(&Rect { h: y + d / 2.0 - r.y, ..q }, 4.0 * z, &accent);
                rr(&Rect::new(c - d / 2.0, y, d, d), d, &accent);
                return;
            }
            let c = r.y + r.h / 2.0;
            let t = if st.rtl() { 1.0 - t } else { t };
            let x = r.x + (r.w - d) * t;
            let q = Rect::new(r.x, (c - 4.0 * z).round(), r.w, 8.0 * z);
            rr(&q, 4.0 * z, &rgb(178, 178, 178));
            rr(&q.inset([1.0; 4]), 4.0 * z, &rgb(239, 239, 239));
            let e = if st.rtl() { Rect { x: x + d / 2.0, w: r.r() - x - d / 2.0, ..q } } else { Rect { w: x + d / 2.0 - r.x, ..q } };
            rr(&e, 4.0 * z, &accent);
            rr(&Rect::new(x, (c - d / 2.0).round(), d, d), d, &accent)
        }
        Ctl::Progress | Ctl::Meter => {
            let h = if k == Ctl::Progress { (r.h * 0.5).round().max(1.0) } else { (r.h * 0.5).round().max(1.0) };
            let q = Rect::new(r.x, r.y + ((r.h - h) / 2.0).round(), r.w, h);
            let (lo, hi) = (num(at("min")).unwrap_or(0.0), num(at("max")).unwrap_or(1.0));
            let v = num(at("value"));
            rr(&q, 40.0, &rgb(178, 178, 178));
            rr(&q.inset([1.0; 4]), 40.0, &rgb(239, 239, 239));
            if let Some(v) = v.or((k == Ctl::Meter).then_some(0.0)) {
                let t = if hi > lo { ((v.clamp(lo, hi)) - lo) / (hi - lo) } else { 0.0 };
                let c = if k == Ctl::Meter {
                    let (l, g) = (num(at("low")).unwrap_or(lo), num(at("high")).unwrap_or(hi));
                    let o = num(at("optimum")).unwrap_or((lo + hi) / 2.0);
                    let zone = |x: f32| if x < l { 0 } else if x > g { 2 } else { 1 };
                    let (a, b): (i32, i32) = (zone(v), zone(o));
                    match (a - b).abs() {
                        0 => rgb(16, 124, 16),
                        1 => rgb(255, 185, 0),
                        _ => rgb(216, 59, 1),
                    }
                } else {
                    accent
                };
                let w = r.w * t;
                let e = if st.rtl() { Rect { x: r.r() - w, w, ..q } } else { Rect { w, ..q } };
                let cl = clip.path(m, &RRect { r: q, rad: [(h / 2.0, h / 2.0); 4], shape: [2.0; 4] }.fit().path(), false);
                out.frect(m, &e, &cl, &solid(&c), n)
            }
        }
        Ctl::Select => {
            // Flèche
            let c = st.color;
            let cx = if st.rtl() { r.x + 10.5 * z } else { r.r() - 10.5 * z };
            let cy = r.y + r.h / 2.0;
            let v = vec![Seg::M(cx - 4.0 * z, cy - 2.0 * z), Seg::L(cx, cy + 2.0 * z), Seg::L(cx + 4.0 * z, cy - 2.0 * z)];
            out.fill(m, &stroke(&v, &Stroke::new(1.5 * z), 0.02), false, clip, &solid(&c), n)
        }
        Ctl::Color => {
            let q = r.inset(f.bor).inset(f.pad);
            let c = at("value").and_then(|v| u32::from_str_radix(v.trim_start_matches('#'), 16).ok()).unwrap_or(0);
            out.frect(m, &q, clip, &solid(&line), n);
            out.frect(m, &q.inset([1.0; 4]), clip, &solid(&rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)), n)
        }
        _ => {}
    }
}
