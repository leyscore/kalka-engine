//! Ce qu'une page ouverte dit d'elle-même : place de chaque lettre et valeurs calculées des styles.
use crate::color::{Color, Sp};
use crate::css::to_text;
use crate::layout::{Frag, FK};
use crate::style::*;
use std::rc::Rc;

/// Un morceau de texte sur une ligne.
#[derive(Clone, Debug, PartialEq)]
pub struct Trait {
    /// Nœud texte ; sur une ligne vide, le `<br>` ou l'élément sans texte
    pub node: usize,
    /// Caractères du nœud, comptés comme dans le document
    pub from: u32,
    pub to: u32,
    /// Place avant transformation : x, y, largeur, hauteur
    pub rect: [f32; 4],
    /// Du repère de `rect` vers la page
    pub matrix: [f32; 9],
    /// Bord avant chaque caractère, puis bord final, depuis le début de `rect`
    pub xs: Vec<f32>,
    /// De droite à gauche : `xs` décroît
    pub rtl: bool,
    /// Écriture verticale : `xs` se compte vers le bas
    pub vertical: bool,
}

/// Bords d'un morceau, avant chaque caractère du nœud de `from` à `to`.
pub(crate) fn edges(f: &Frag) -> Option<(u32, u32, u32, Vec<f32>, bool)> {
    let FK::Text(t) = &f.k else { return None };
    let bx = f.bx.as_ref().filter(|b| b.src.0 != u32::MAX)?;
    let (a, b) = t.at;
    if b <= a {
        return None;
    }
    let w = *t.pos.last()?;
    // Début de chaque groupe de caractères, dans l'ordre du texte
    let mut g: Vec<(u32, f32, f32)> = vec![];
    for (x, p) in t.gl.iter().zip(t.pos.iter()).filter(|(x, _)| (a..b).contains(&x.cl)) {
        match g.iter_mut().rev().take(4).find(|k| k.0 == x.cl) {
            Some(k) => (k.1, k.2) = (k.1.min(*p), k.2.max(p + x.adv)),
            None => g.push((x.cl, *p, p + x.adv)),
        }
    }
    g.sort_by_key(|k| k.0);
    // Bord avant chaque caractère de la ligne
    let start = if t.rtl { w } else { 0.0 };
    let mut e = vec![start; (b - a) as usize + 1];
    let mut last = start;
    for (i, k) in g.iter().enumerate() {
        let end = g.get(i + 1).map_or(b, |n| n.0);
        let steps = steps(&t.text[k.0 as usize..end as usize]);
        let n = *steps.last().unwrap() as f32;
        for (j, s) in steps.iter().enumerate() {
            let q = *s as f32 / n;
            last = if t.rtl { k.2 - (k.2 - k.1) * q } else { k.1 + (k.2 - k.1) * q };
            e[(k.0 - a) as usize + j] = last
        }
    }
    if g.is_empty() {
        last = start
    }
    e[(b - a) as usize] = last;
    // Vers les numéros du nœud : les blancs fondus gardent le bord précédent
    let (from, to) = (t.text.from(a), t.text.from(b - 1) + 1);
    let mut xs = Vec::with_capacity((to - from) as usize + 1);
    for i in a..b {
        let s = t.text.from(i).saturating_sub(from) as usize;
        let prev = e[(i - a) as usize];
        while xs.len() < s {
            xs.push(prev)
        }
        if xs.len() == s {
            xs.push(prev)
        }
    }
    xs.push(last);
    Some((bx.src.0, from, to, xs, t.rtl))
}
/// Nombre de caractères visibles avant chaque caractère d'un groupe, puis en tout (au moins un).
fn steps(t: &[char]) -> Vec<u32> {
    if t.len() < 2 {
        return vec![0, 1];
    }
    let s: String = t.iter().collect();
    let cut: Vec<usize> = icu_segmenter::GraphemeClusterSegmenter::new().segment_str(&s).collect();
    let mut o: Vec<u32> = s.char_indices().map(|(i, _)| cut.iter().filter(|c| **c > 0 && **c <= i).count() as u32).collect();
    // Au milieu d'une lettre composée : son bord de fin
    for (k, (i, _)) in s.char_indices().enumerate() {
        if !cut.contains(&i) {
            o[k] += 1
        }
    }
    o.push((cut.len() as u32 - 1).max(1));
    o
}
/// Le morceau du document que montre un élément.
pub(crate) fn find(f: &Rc<Frag>, n: usize) -> Option<Rc<Frag>> {
    if f.bx.as_ref().is_some_and(|b| b.node == Some(n)) && matches!(f.k, FK::Box | FK::Repl | FK::Inline(..) | FK::Bare) {
        return Some(f.clone());
    }
    f.kids.iter().find_map(|k| find(&k.f, n))
}

// ---------------------------------------------------------------- styles
/// Six chiffres au plus, sans zéros inutiles.
fn num(v: f32) -> String {
    if v == 0.0 || !v.is_finite() {
        return if v.is_nan() { "none".into() } else if v == 0.0 { "0".into() } else if v > 0.0 { "infinity".into() } else { "-infinity".into() };
    }
    let d = (5 - v.abs().log10().floor() as i32).clamp(0, 10) as usize;
    let s = format!("{v:.d$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    if s == "-0" { "0".into() } else { s.into() }
}
fn px(v: f32) -> String {
    num(v) + "px"
}
fn lp(l: &LP) -> String {
    match l {
        LP::Px(v) => px(*v),
        LP::Pct(v) => num(*v) + "%",
        LP::Calc(c) => {
            // Une somme s'écrit en deux parties ; un min() ou un clamp() aussi, aux deux bouts
            let (a, b) = (c.eval(0.0), c.eval(100.0));
            let k = b - a;
            format!("calc({}% {} {})", num(k), if a < 0.0 { '-' } else { '+' }, px(a.abs()))
        }
    }
}
fn size(s: &Size, none: bool) -> String {
    match s {
        Size::Auto => "auto".into(),
        Size::None => if none { "none".into() } else { "auto".into() },
        Size::Min => "min-content".into(),
        Size::Max => "max-content".into(),
        Size::Fit => "fit-content".into(),
        Size::FitLen(l) => format!("fit-content({})", lp(l)),
        Size::Stretch => "stretch".into(),
        Size::Content => "content".into(),
        Size::Len(l) => lp(l),
        Size::CalcSize(b, t) => format!("calc-size({}, {})", size(b, none), to_text(t)),
    }
}
pub(crate) fn color(c: &Color) -> String {
    let n = |v: f32| if v.is_nan() { "none".into() } else { num((v * 1e5).round() / 1e5) };
    let tail = |a: f32| if a == 1.0 { String::new() } else { format!(" / {}", n(a)) };
    let [x, y, z] = c.c;
    let name = match c.s {
        Sp::Legacy | Sp::Hsl | Sp::Hwb => {
            let [r, g, b, _] = c.to(Sp::Srgb).c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8).into_iter().chain([0]).collect::<Vec<_>>()[..] else { return String::new() };
            // L'opacité s'écrit avec deux chiffres quand ils suffisent à retrouver l'octet
            let a = c.a.clamp(0.0, 1.0);
            let byte = (a * 255.0).round();
            let two = (byte / 255.0 * 100.0).round() / 100.0;
            let a = if (two * 255.0).round() == byte { two } else { (byte / 255.0 * 1000.0).round() / 1000.0 };
            return if byte == 255.0 { format!("rgb({r}, {g}, {b})") } else { format!("rgba({r}, {g}, {b}, {})", num(a)) };
        }
        Sp::Lab | Sp::Lch | Sp::Oklab | Sp::Oklch => {
            let f = match c.s {
                Sp::Lab => "lab",
                Sp::Lch => "lch",
                Sp::Oklab => "oklab",
                _ => "oklch",
            };
            return format!("{f}({} {} {}{})", n(x), n(y), n(z), tail(c.a));
        }
        Sp::Srgb => "srgb",
        Sp::SrgbLinear => "srgb-linear",
        Sp::P3 => "display-p3",
        Sp::P3Linear => "display-p3-linear",
        Sp::A98 => "a98-rgb",
        Sp::Prophoto => "prophoto-rgb",
        Sp::Rec2020 => "rec2020",
        Sp::XyzD50 => "xyz-d50",
        Sp::XyzD65 => "xyz-d65",
    };
    format!("color({name} {} {} {}{})", n(x), n(y), n(z), tail(c.a))
}
fn join<T>(v: &[T], sep: &str, f: impl Fn(&T) -> String) -> String {
    if v.is_empty() { "none".into() } else { v.iter().map(f).collect::<Vec<_>>().join(sep) }
}
/// Quatre côtés, écrits au plus court.
fn four(v: [String; 4]) -> String {
    let [t, r, b, l] = v;
    if r != l {
        format!("{t} {r} {b} {l}")
    } else if t != b {
        format!("{t} {r} {b}")
    } else if t != r {
        format!("{t} {r}")
    } else {
        t
    }
}
fn two(a: String, b: String) -> String {
    if a == b { a } else { format!("{a} {b}") }
}
fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}
fn align(a: &Align, normal: &str) -> String {
    let k = match a.k {
        Al::Normal => normal,
        Al::Auto => "auto",
        Al::Stretch => "stretch",
        Al::Start => "start",
        Al::End => "end",
        Al::FlexStart => "flex-start",
        Al::FlexEnd => "flex-end",
        Al::SelfStart => "self-start",
        Al::SelfEnd => "self-end",
        Al::Center => "center",
        Al::Left => "left",
        Al::Right => "right",
        Al::Baseline => "baseline",
        Al::LastBaseline => "last baseline",
        Al::Between => "space-between",
        Al::Around => "space-around",
        Al::Evenly => "space-evenly",
        Al::AnchorCenter => "anchor-center",
    };
    if a.safe { format!("safe {k}") } else { k.into() }
}
fn shadow(s: &Shadow, spread: bool) -> String {
    let mut o = format!("{} {} {} {}", color(&s.color), px(s.x), px(s.y), px(s.blur));
    if spread {
        o += &format!(" {}", px(s.spread))
    }
    if s.inset {
        o += " inset"
    }
    o
}
fn extent(e: &Extent) -> String {
    match e {
        Extent::ClosestSide => "closest-side".into(),
        Extent::FarthestSide => "farthest-side".into(),
        Extent::ClosestCorner => "closest-corner".into(),
        Extent::FarthestCorner => "farthest-corner".into(),
        Extent::Len(l) => lp(l),
    }
}
fn image(i: &Img) -> String {
    match i {
        Img::None => "none".into(),
        Img::Url(u) => format!("url({})", quote(u)),
        Img::Color(c) => format!("image({})", color(c)),
        Img::Dense(i, d) => format!("image-set({} {}dppx)", image(i), num(*d)),
        Img::CrossFade(v) => format!("cross-fade({})", v.iter().map(|x| format!("{} {}%", image(&x.0), num(x.1 * 100.0))).collect::<Vec<_>>().join(", ")),
        Img::Grad(g) => {
            let at = |p: &(LP, LP)| format!("at {} {}", lp(&p.0), lp(&p.1));
            let mut cone = false;
            let (n, head) = match &g.kind {
                GKind::Angle(a) if *a == 180.0 => ("linear", String::new()),
                GKind::Angle(a) => ("linear", num(*a) + "deg"),
                GKind::Corner(x, y) => ("linear", format!("to {}{}", if *y > 0.0 { "bottom" } else { "top" }, if *x > 0.0 { " right" } else { " left" })),
                GKind::Radial(circle, a, b, p) => {
                    let s = if *circle { if matches!(a, Extent::FarthestCorner) { "circle ".into() } else { format!("circle {} ", extent(a)) } } else if matches!(a, Extent::Len(_)) { format!("{} {} ", extent(a), extent(b)) } else if matches!(a, Extent::FarthestCorner) { String::new() } else { extent(a) + " " };
                    ("radial", s + &at(p))
                }
                GKind::Conic(a, p) => {
                    cone = true;
                    ("conic", if *a == 0.0 { at(p) } else { format!("from {}deg {}", num(*a), at(p)) })
                }
            };
            let stop = |s: &Stop| {
                let p = s.pos.as_ref().map(|p| match p {
                    LP::Pct(v) if cone => num(*v) + "%",
                    p => lp(p),
                });
                match (&s.color, p) {
                    (Some(c), Some(p)) => format!("{} {p}", color(c)),
                    (Some(c), None) => color(c),
                    (None, p) => p.unwrap_or_default(),
                }
            };
            let mut v = vec![];
            if !head.is_empty() {
                v.push(head)
            }
            v.extend(g.stops.iter().map(stop));
            format!("{}{n}-gradient({})", if g.repeating { "repeating-" } else { "" }, v.join(", "))
        }
    }
}
fn repeat(r: &(Rep, Rep)) -> String {
    let n = |r: Rep| match r {
        Rep::Repeat => "repeat",
        Rep::No => "no-repeat",
        Rep::Space => "space",
        Rep::Round => "round",
    };
    match r {
        (Rep::Repeat, Rep::No) => "repeat-x".into(),
        (Rep::No, Rep::Repeat) => "repeat-y".into(),
        (a, b) => two(n(*a).into(), n(*b).into()),
    }
}
fn bg_size(s: &BgSize) -> String {
    let l = |l: &Option<LP>| l.as_ref().map_or("auto".into(), lp);
    match s {
        BgSize::Cover => "cover".into(),
        BgSize::Contain => "contain".into(),
        BgSize::Len(a, None) => l(a),
        BgSize::Len(a, b) => format!("{} {}", l(a), l(b)),
    }
}
fn filters(v: &[Filter]) -> String {
    join(v, " ", |f| match f {
        Filter::Blur(v) => format!("blur({})", px(*v)),
        Filter::Brightness(v) => format!("brightness({})", num(*v)),
        Filter::Contrast(v) => format!("contrast({})", num(*v)),
        Filter::Grayscale(v) => format!("grayscale({})", num(*v)),
        Filter::Hue(v) => format!("hue-rotate({}deg)", num(*v)),
        Filter::Invert(v) => format!("invert({})", num(*v)),
        Filter::Opacity(v) => format!("opacity({})", num(*v)),
        Filter::Saturate(v) => format!("saturate({})", num(*v)),
        Filter::Sepia(v) => format!("sepia({})", num(*v)),
        Filter::Drop(s) => format!("drop-shadow({})", shadow(s, false)),
        Filter::Url(u) => format!("url({})", quote(u)),
    })
}
fn track(t: &Track) -> String {
    let one = |s: &Ts| match s {
        Ts::Auto => "auto".into(),
        Ts::Min => "min-content".into(),
        Ts::Max => "max-content".into(),
        Ts::Len(l) => lp(l),
        Ts::Fr(v) => num(*v) + "fr",
    };
    if let Some(l) = &t.fit {
        return format!("fit-content({})", lp(l));
    }
    if t.min == t.max || matches!((&t.min, &t.max), (Ts::Auto, Ts::Fr(_))) { one(&t.max) } else { format!("minmax({}, {})", one(&t.min), one(&t.max)) }
}
fn template(v: &[Tl]) -> String {
    join(v, " ", |t| match t {
        Tl::Names(n) => format!("[{}]", n.iter().map(|x| &**x).collect::<Vec<_>>().join(" ")),
        Tl::Track(t) => track(t),
        Tl::Repeat(n, v) => format!("repeat({}, {})", match n { 0 => "auto-fill".into(), -1 => "auto-fit".into(), n => n.to_string() }, template(v)),
    })
}
fn grid(t: &Template) -> String {
    if t.subgrid {
        return if t.list.is_empty() { "subgrid".into() } else { format!("subgrid {}", template(&t.list)) };
    }
    template(&t.list)
}
fn line(l: &GridLine) -> String {
    if l.is_auto() {
        return "auto".into();
    }
    let mut v = vec![];
    if l.span {
        v.push("span".to_string())
    }
    if l.n != 0 && !(l.span && l.n == 1 && l.name.is_some()) {
        v.push(l.n.to_string())
    }
    v.extend(l.name.iter().map(|n| n.to_string()));
    v.join(" ")
}
const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];

/// Valeur calculée d'une propriété, écrite comme le fait `getComputedStyle`. `f` : la boîte, pour les tailles réelles.
pub(crate) fn value(st: &Style, f: Option<&Frag>, name: &str) -> Option<String> {
    if name.starts_with("--") {
        return st.vars.get(name).map(|t| to_text(t).trim().into());
    }
    let cur = |c: &Option<Color>| color(c.as_ref().unwrap_or(&st.color));
    let sides = |g: &dyn Fn(usize) -> String| four([0, 1, 2, 3].map(g));
    let inline = f.is_some_and(|f| matches!(f.k, FK::Inline(..)));
    // Une taille réelle, bords ôtés si la boîte se mesure à son contenu
    let used = |s: &Size, wide: bool| match f.filter(|_| !inline) {
        Some(f) => {
            let i = if wide { [1, 3] } else { [0, 2] };
            let e: f32 = if st.border_box { 0.0 } else { i.iter().map(|k| f.bor[*k] + f.pad[*k]).sum() };
            px((if wide { f.w } else { f.h } - e).max(0.0))
        }
        None => size(s, false),
    };
    let pad = |i: usize| match f {
        Some(f) if matches!(f.k, FK::Box | FK::Repl) || st.padding[i].has_pct() => px(f.pad[i]),
        _ => lp(&st.padding[i]),
    };
    let gap = |g: &Option<LP>| g.as_ref().map_or("normal".into(), lp);
    let bor = |b: &Border| px(b.width());
    // border-top-width, margin-left, ...
    if let Some((k, i)) = SIDES.iter().enumerate().find_map(|(i, s)| {
        let r = name.strip_prefix("margin-").filter(|x| x == s).map(|_| "margin");
        let r = r.or(name.strip_prefix("padding-").filter(|x| x == s).map(|_| "padding"));
        let r = r.or(name.strip_prefix("border-").and_then(|x| x.strip_prefix(s)).filter(|x| matches!(*x, "" | "-width" | "-style" | "-color")));
        r.or((name == *s).then_some("inset")).map(|r| (r, i))
    }) {
        let b = &st.border[i];
        return Some(match k {
            "margin" => size(&st.margin[i], false),
            "padding" => pad(i),
            "inset" => size(&st.inset[i], false),
            "-width" => bor(b),
            "-style" => b.s.name().into(),
            "-color" => cur(&b.c),
            _ => format!("{} {} {}", bor(b), b.s.name(), cur(&b.c)),
        });
    }
    let radius = |i: usize| two(lp(&st.radius[i].0), lp(&st.radius[i].1));
    let bg = |f: &dyn Fn(&BgLayer) -> String| if st.bg.is_empty() { f(&BgLayer::default()) } else { st.bg.iter().map(f).collect::<Vec<_>>().join(", ") };
    let deco = || {
        let v: Vec<&str> = [(st.deco.under, "underline"), (st.deco.over, "overline"), (st.deco.through, "line-through")].iter().filter(|x| x.0).map(|x| x.1).collect();
        if v.is_empty() { "none".into() } else { v.join(" ") }
    };
    Some(match name {
        "display" => st.display.name().split('|').next().unwrap().into(),
        "position" => st.pos.name().into(),
        "float" => st.float.name().into(),
        "clear" => st.clear.name().into(),
        "visibility" => st.vis.name().into(),
        "box-sizing" => if st.border_box { "border-box" } else { "content-box" }.into(),
        "width" => used(&st.width, true),
        "height" => used(&st.height, false),
        "min-width" => size(&st.min_w, false),
        "min-height" => size(&st.min_h, false),
        "max-width" => size(&st.max_w, true),
        "max-height" => size(&st.max_h, true),
        "aspect-ratio" => match &st.aspect {
            None => "auto".into(),
            Some((a, r)) => {
                let r = r.map(|r| format!("{} / 1", num(r)));
                match (a, r) {
                    (true, Some(r)) => format!("auto {r}"),
                    (_, Some(r)) => r,
                    _ => "auto".into(),
                }
            }
        },
        "inset" => sides(&|i| size(&st.inset[i], false)),
        "margin" => sides(&|i| size(&st.margin[i], false)),
        "padding" => sides(&pad),
        "border-width" => sides(&|i| bor(&st.border[i])),
        "border-style" => sides(&|i| st.border[i].s.name().into()),
        "border-color" => sides(&|i| cur(&st.border[i].c)),
        "border" => {
            let v = [0, 1, 2, 3].map(|i| format!("{} {} {}", bor(&st.border[i]), st.border[i].s.name(), cur(&st.border[i].c)));
            if v.iter().all(|x| *x == v[0]) { v[0].clone() } else { String::new() }
        }
        "border-radius" => {
            let (a, b) = (sides(&|i| lp(&st.radius[i].0)), sides(&|i| lp(&st.radius[i].1)));
            if a == b { a } else { format!("{a} / {b}") }
        }
        "border-top-left-radius" => radius(0),
        "border-top-right-radius" => radius(1),
        "border-bottom-right-radius" => radius(2),
        "border-bottom-left-radius" => radius(3),
        "border-collapse" => st.bcollapse.name().into(),
        "border-spacing" => two(px(st.bspacing.0), px(st.bspacing.1)),
        "outline-width" => px(st.outline.w),
        "outline-style" => if st.outline_auto { "auto".into() } else { st.outline.s.name().into() },
        "outline-color" => cur(&st.outline.c),
        "outline-offset" => px(st.outline_off),
        "overflow-x" => st.ovx.name().into(),
        "overflow-y" => st.ovy.name().into(),
        "overflow" => two(st.ovx.name().into(), st.ovy.name().into()),
        "z-index" => match st.z {
            ZIndex::Auto => "auto".into(),
            ZIndex::N(n) => n.to_string(),
        },
        "opacity" => num(st.opacity),
        "mix-blend-mode" => st.blend.name().into(),
        "isolation" => st.isolate.name().into(),
        "pointer-events" => if st.pointer_none { "none" } else { "auto" }.into(),
        // Enfants alignés
        "flex-direction" => st.fdir.name().into(),
        "flex-wrap" => st.fwrap.name().into(),
        "flex-grow" => num(st.grow),
        "flex-shrink" => num(st.shrink),
        "flex-basis" => size(&st.basis, false),
        "flex" => format!("{} {} {}", num(st.grow), num(st.shrink), size(&st.basis, false)),
        "order" => st.order.to_string(),
        "justify-content" => align(&st.jc, "normal"),
        "align-content" => align(&st.ac, "normal"),
        "justify-items" => align(&st.ji, "normal"),
        "align-items" => align(&st.ai, "normal"),
        "justify-self" => align(&st.js, "normal"),
        "align-self" => align(&st.as_, "normal"),
        "row-gap" => gap(&st.gap.0),
        "column-gap" => gap(&st.gap.1),
        "gap" => two(gap(&st.gap.0), gap(&st.gap.1)),
        "grid-template-columns" => grid(&st.tcols),
        "grid-template-rows" => grid(&st.trows),
        "grid-auto-columns" => if st.acols.is_empty() { "auto".into() } else { join(&st.acols, " ", track) },
        "grid-auto-rows" => if st.arows.is_empty() { "auto".into() } else { join(&st.arows, " ", track) },
        "grid-auto-flow" => match (st.gflow_col, st.gdense) {
            (false, false) => "row",
            (false, true) => "row dense",
            (true, false) => "column",
            (true, true) => "column dense",
        }
        .into(),
        "grid-template-areas" => join(&st.areas, " ", |r| quote(&r.join(" "))),
        "grid-row-start" => line(&st.gline[0]),
        "grid-column-start" => line(&st.gline[1]),
        "grid-row-end" => line(&st.gline[2]),
        "grid-column-end" => line(&st.gline[3]),
        // Texte
        "color" => color(&st.color),
        "font-family" => join(&st.family, ", ", |f| match f {
            Family::Name(n) if n.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') && !n.starts_with(|c: char| c.is_ascii_digit()) => n.to_string(),
            Family::Name(n) => quote(n),
            Family::Generic(g) => g.to_string(),
        }),
        "font-size" => px(st.font_size),
        "font-weight" => num(st.weight),
        "font-style" => match st.fstyle {
            FontStyle::Normal => "normal".into(),
            FontStyle::Italic => "italic".into(),
            FontStyle::Oblique(a) => if a == 14.0 { "oblique".into() } else { format!("oblique {}deg", num(a)) },
        },
        "font-stretch" => num(st.stretch) + "%",
        "line-height" => match st.line_height {
            Lh::Normal => "normal".into(),
            Lh::Num(n) => px(n * st.font_size),
            Lh::Px(v) => px(v),
        },
        "letter-spacing" => if st.letter.is_zero() { "normal".into() } else { lp(&st.letter) },
        "word-spacing" => lp(&st.word),
        "text-align" => st.talign.name().into(),
        "text-indent" => lp(&st.indent.0),
        "text-transform" => ["none", "capitalize", "uppercase", "lowercase", "math-auto"].get(st.ttransform.0 as usize).copied().unwrap_or("none").into(),
        "text-decoration-line" => deco(),
        "text-decoration-style" => st.deco.style.name().into(),
        "text-decoration-color" => cur(&st.deco.color),
        "text-decoration-thickness" => match &st.deco.thick {
            None => "auto".into(),
            Some(None) => "from-font".into(),
            Some(Some(l)) => lp(l),
        },
        "text-decoration" => {
            let mut v = vec![deco()];
            if st.deco.style != DecoStyle::Solid {
                v.push(st.deco.style.name().into())
            }
            if let Some(c) = &st.deco.color {
                v.push(color(c))
            }
            v.join(" ")
        }
        "text-overflow" => match &st.text_overflow {
            None => "clip".into(),
            Some(s) if &**s == "\u{2026}" => "ellipsis".into(),
            Some(s) => quote(s),
        },
        "text-shadow" => join(&st.tshadow, ", ", |s| shadow(s, false)),
        "white-space" => match (st.ws, st.nowrap) {
            (WsCollapse::Collapse, false) => "normal",
            (WsCollapse::Collapse, true) => "nowrap",
            (WsCollapse::Preserve, true) => "pre",
            (WsCollapse::Preserve, false) => "pre-wrap",
            (WsCollapse::PreserveBreaks, false) => "pre-line",
            (w, false) => w.name(),
            (w, true) => return Some(format!("{} nowrap", w.name())),
        }
        .into(),
        "word-break" => st.word_break.name().into(),
        "overflow-wrap" | "word-wrap" => st.ov_wrap.name().into(),
        "vertical-align" => match &st.valign {
            VAlign::Baseline => "baseline".into(),
            VAlign::Sub => "sub".into(),
            VAlign::Super => "super".into(),
            VAlign::TextTop => "text-top".into(),
            VAlign::TextBottom => "text-bottom".into(),
            VAlign::Middle => "middle".into(),
            VAlign::Top => "top".into(),
            VAlign::Bottom => "bottom".into(),
            VAlign::Center => "center".into(),
            VAlign::Len(l) => lp(l),
        },
        "direction" => st.dir.name().into(),
        "writing-mode" => st.wm.name().into(),
        "list-style-type" => match &st.lst {
            ListStyle::None => "none".into(),
            ListStyle::Name(n) => n.to_string(),
            ListStyle::Str(s) => quote(s),
            ListStyle::Symbols(k, v) => format!("symbols({k} {})", v.iter().map(|s| quote(s)).collect::<Vec<_>>().join(" ")),
        },
        "list-style-position" => if st.lst_in { "inside" } else { "outside" }.into(),
        "-webkit-line-clamp" => st.line_clamp.map_or("none".into(), |n| n.to_string()),
        // Fonds et effets
        "background-color" => color(&st.bgc),
        "background-image" => bg(&|l| image(&l.image)),
        "background-position" => bg(&|l| format!("{} {}", lp(&l.pos.0), lp(&l.pos.1))),
        "background-size" => bg(&|l| bg_size(&l.size)),
        "background-repeat" => bg(&|l| repeat(&l.repeat)),
        "background-attachment" => bg(&|l| if l.fixed { "fixed" } else { "scroll" }.into()),
        "background-origin" => bg(&|l| l.origin.name().into()),
        "background-clip" => bg(&|l| l.clip.name().into()),
        "background-blend-mode" => bg(&|l| l.blend.name().into()),
        "box-shadow" => join(&st.bshadow, ", ", |s| shadow(s, true)),
        "filter" => filters(&st.filter),
        "backdrop-filter" => filters(&st.backdrop),
        "transform" => {
            if st.transform.is_empty() {
                return Some("none".into());
            }
            let (w, h) = f.map_or((0.0, 0.0), |f| (f.w, f.h));
            let m = crate::geom::list_matrix(&st.transform, w, h).0;
            // Une valeur infime n'est qu'un reste d'arrondi
            let n = |i: &usize| num(if m[*i].abs() < 1e-6 { 0.0 } else { m[*i] });
            if [2, 3, 6, 7, 8, 9, 11, 14].iter().all(|i| m[*i] == 0.0) && m[10] == 1.0 && m[15] == 1.0 {
                format!("matrix({})", [0, 1, 4, 5, 12, 13].iter().map(n).collect::<Vec<_>>().join(", "))
            } else {
                format!("matrix3d({})", (0..16).map(|i| n(&i)).collect::<Vec<_>>().join(", "))
            }
        }
        "translate" => match &st.translate {
            None => "none".into(),
            Some((x, y, z)) if *z == 0.0 => if y.is_zero() { lp(x) } else { format!("{} {}", lp(x), lp(y)) },
            Some((x, y, z)) => format!("{} {} {}", lp(x), lp(y), px(*z)),
        },
        "rotate" => match st.rotate {
            None => "none".into(),
            Some((x, y, z, a)) if x == 0.0 && y == 0.0 && z > 0.0 => num(a) + "deg",
            Some((x, y, z, a)) => format!("{} {} {} {}deg", num(x), num(y), num(z), num(a)),
        },
        "scale" => match st.scale {
            None => "none".into(),
            Some((x, y, z)) if z == 1.0 => two(num(x), num(y)),
            Some((x, y, z)) => format!("{} {} {}", num(x), num(y), num(z)),
        },
        "transform-origin" => {
            let (w, h) = f.map_or((0.0, 0.0), |f| (f.w, f.h));
            if f.is_none() {
                return Some(format!("{} {}", lp(&st.torigin.0), lp(&st.torigin.1)));
            }
            let o = format!("{} {}", px(st.torigin.0.raw(w)), px(st.torigin.1.raw(h)));
            if st.torigin.2 == 0.0 { o } else { format!("{o} {}", px(st.torigin.2)) }
        }
        "object-fit" => st.fit.name().into(),
        "object-position" => format!("{} {}", lp(&st.opos.0), lp(&st.opos.1)),
        "column-count" => st.col_count.map_or("auto".into(), |n| n.to_string()),
        "column-width" => st.col_width.map_or("auto".into(), px),
        "fill" | "stroke" => match if name == "fill" { &st.fill } else { &st.stroke } {
            SvgPaint::None => "none".into(),
            SvgPaint::Color(c) => color(c),
            SvgPaint::Current => color(&st.color),
            SvgPaint::Url(u, _) => format!("url({})", quote(u)),
            SvgPaint::Context(f) => if *f { "context-fill" } else { "context-stroke" }.into(),
        },
        "fill-opacity" => num(st.fill_op),
        "stroke-opacity" => num(st.stroke_op),
        "stroke-width" => lp(&st.stroke_w),
        _ => return None,
    })
}
