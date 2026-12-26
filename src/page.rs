//! Une page : lecture, styles, mise en page, dessin.
use crate::style::Wm;
use crate::boxes::{B, Builder};
use crate::cascade::{Cascade, css_text};
use crate::dom::Dom;
use crate::fonts::Fonts;
use crate::geom::*;
use crate::html::*;
use crate::layout::*;
use crate::paint::Painter;
use crate::raster::*;
use crate::photos::Data;
use crate::res::Res;
use crate::text::Glyphs;
use std::rc::Rc;

/// Outils partagés entre les pages : polices, images, lettres déjà dessinées.
pub struct Tools {
    pub fonts: Fonts,
    pub glyphs: Glyphs,
    pub res: Res,
}
impl Tools {
    pub fn new(load: impl Fn(&str) -> Option<Vec<u8>> + 'static) -> Tools {
        Tools { fonts: Fonts::new(Rc::default()), glyphs: Glyphs::default(), res: Res::new(Box::new(move |u| load(u).map(Data::from))) }
    }
}
/// Lecture directe du disque, pour la ligne de commande et les essais.
pub fn disk() -> Box<dyn Fn(&str) -> Option<Vec<u8>>> {
    Box::new(crate::res::read_file)
}

/// Cadre (iframe) : lu et dessiné au moment de la peinture.
pub struct Inner {
    src: String,
    url: String,
    xml: bool,
    depth: u32,
}
impl Inner {
    pub fn lazy(src: String, url: String, xml: bool, depth: u32) -> Inner {
        Inner { src, url, xml, depth }
    }
    pub fn draw(&self, p: &Painter, out: &mut Layer, m: &H, clip: &Clip, r: &Rect) {
        if r.empty() || self.depth > 4 {
            return;
        }
        let dom = if self.xml { parse_xml(&self.src) } else { parse_html(&self.src) };
        // Un cadre a ses propres polices déclarées
        let t = Fonts::new(p.l.f.store.clone());
        let c = clip.rect(m, r);
        paint((&t, p.res, p.g), &dom, &self.url, r.w, r.h, self.depth, out, &m.mul(&H::tr(r.x, r.y)), &c, true)
    }
}

/// Styles, boîtes puis fragments ; recommence tant que les conteneurs changent.
pub fn build<'a>(c: &mut Cascade<'a>, res: &Res, depth: u32) -> Option<()> {
    c.run();
    if !c.has_container && c.gauged.is_empty() {
        return Some(());
    }
    for _ in 0..4 {
        let (now, g) = {
            let mut l = L::new(c, c.vw, c.vh);
            l.res = Some(res);
            let root = Builder::new(c, res, depth).build()?;
            let f = root_frag(&l, &root).2;
            (containers(&f), gauges(&f, c))
        };
        let same = c.gauges == g;
        c.gauges = g;
        if (!c.has_container || c.resized(now).is_none()) && same {
            break;
        }
    }
    Some(())
}
/// Taille intérieure de chaque conteneur de la page.
pub fn containers(f: &Frag) -> crate::hash::HashMap<usize, (f32, f32)> {
    fn walk(f: &Frag, o: &mut crate::hash::HashMap<usize, (f32, f32)>) {
        if f.st.ctype > 0 && !matches!(f.k, FK::Inline(..)) {
            if let Some(n) = f.bx.as_ref().and_then(|b| b.node) {
                o.insert(n, (f.w - f.bor[1] - f.bor[3] - f.pad[1] - f.pad[3], f.h - f.bor[0] - f.bor[2] - f.pad[0] - f.pad[2]));
            }
        }
        f.kids.iter().for_each(|k| walk(&k.f, o))
    }
    let mut o = Default::default();
    walk(f, &mut o);
    o
}
/// Colonnes et défilement possible des éléments qui ont des repères ou des boutons.
fn gauges(f: &Frag, c: &Cascade) -> crate::hash::HashMap<usize, crate::cascade::Gauge> {
    fn cols(f: &Frag) -> usize {
        f.kids.iter().map(|k| if matches!(k.f.k, FK::Col(..)) { 1 } else if matches!(k.f.k, FK::Bare) || k.f.bx.as_ref().is_none_or(|b| b.node.is_none()) { cols(&k.f) } else { 0 }).sum()
    }
    fn reach(f: &Frag, x: f32, y: f32, r: &mut [f32; 4]) {
        for k in &f.kids {
            let (x, y) = (x + k.x, y + k.y);
            *r = [r[0].min(x), r[1].min(y), r[2].max(x + k.f.w), r[3].max(y + k.f.h)];
            if !k.f.st.clips() || !matches!(k.f.k, FK::Box) {
                reach(&k.f, x, y, r)
            }
        }
    }
    fn walk(f: &Frag, c: &Cascade, o: &mut crate::hash::HashMap<usize, crate::cascade::Gauge>) {
        if let Some(n) = f.bx.as_ref().and_then(|b| b.node).filter(|n| c.gauged.contains(n) && matches!(f.k, FK::Box)) {
            let mut r = [0.0; 4];
            reach(f, 0.0, 0.0, &mut r);
            let root = c.dom.root() == Some(n);
            let (w, h) = if root { (c.vw, c.vh) } else { (f.w - f.bor[1], f.h - f.bor[2]) };
            let (up, left, right, down) = (r[1] < f.bor[0] - 0.5, r[0] < f.bor[3] - 0.5, r[2] > w + 0.5, r[3] > h + 0.5);
            let st = &f.st;
            let (block, inline) = match st.wm {
                Wm::Htb => (down, if st.rtl() { left } else { right }),
                Wm::Vlr => (right, if st.rtl() { up } else { down }),
                _ => (left, if st.rtl() { up } else { down }),
            };
            let ok = st.scrolls() || root;
            o.insert(n, crate::cascade::Gauge { cols: cols(f), block: block && ok, inline: inline && ok });
        }
        f.kids.iter().for_each(|k| walk(&k.f, c, o))
    }
    let mut o = Default::default();
    walk(f, c, &mut o);
    o
}
/// Défilement qui amène l'élément `n` en haut d'un écran haut de `h`.
fn scroll_to(f: &Frag, n: usize, h: f32) -> Option<f32> {
    fn walk(f: &Frag, n: usize, y: f32, top: &mut Option<f32>, low: &mut f32) {
        for k in f.kids.iter().filter(|k| k.f.st.pos != crate::style::Pos::Fixed) {
            let y = y + k.y;
            *low = low.max(y + k.f.h);
            if top.is_none() && k.f.bx.as_ref().is_some_and(|b| b.node == Some(n)) {
                *top = Some(y)
            }
            let shut = k.f.st.clips() && matches!(k.f.k, FK::Box) && !k.f.bx.as_ref().is_some_and(|b| b.root);
            let old = *low;
            walk(&k.f, n, y, top, low);
            if shut {
                *low = old
            }
        }
    }
    let (mut top, mut low) = (None, 0.0);
    walk(f, n, 0.0, &mut top, &mut low);
    top.map(|t| t.min(low - h).max(0.0).round()).filter(|d| *d > 0.0)
}
pub fn root_frag(l: &L, root: &B) -> (f32, f32, Rc<Frag>) {
    let v = root.st.wm.vertical();
    let (aw, ah) = if v { (l.vh, l.vw) } else { (l.vw, l.vh) };
    l.root(root, aw, ah)
}

#[allow(clippy::too_many_arguments)]
fn paint((fonts, res, glyphs): (&Fonts, &Res, &Glyphs), dom: &Dom, url: &str, w: f32, h: f32, depth: u32, out: &mut Layer, m: &H, clip: &Clip, frame: bool) {
    // MOTEUR_TEMPS=1 : durée de chaque étape
    let clock = (!frame && std::env::var("MOTEUR_TEMPS").is_ok()).then(|| std::cell::Cell::new(std::time::Instant::now()));
    let lap = |n: &str| {
        if let Some(c) = &clock {
            let rss = std::fs::read_to_string("/proc/self/statm").ok().and_then(|s| s.split(" ").nth(1).and_then(|v| v.parse::<usize>().ok())).unwrap_or(0) / 256;
            eprintln!("{n} : {rss} Mo {:.1} ms", c.replace(std::time::Instant::now()).elapsed().as_secs_f64() * 1e3)
        }
    };
    let mut c = Cascade::new(dom, fonts, res, url, w, h);
    if build(&mut c, res, depth).is_none() {
        return;
    }
    lap("styles");
    let _ = frame;
    let mut l = L::new(&c, w, h);
    l.res = Some(res);
    let Some(root) = Builder::new(&c, res, depth).build() else { return };
    lap("boîtes");
    let (x, y, mut f) = root_frag(&l, &root);
    if let Some(d) = url.split_once('#').and_then(|u| dom.by_id(u.1)).and_then(|n| scroll_to(&f, n, h)) {
        // Page ouverte sur une ancre : tout défile, sauf ce qui est fixé
        let mut g = Rc::try_unwrap(dup(&f)).ok().unwrap();
        g.kids.iter_mut().filter(|k| k.f.st.pos != crate::style::Pos::Fixed).for_each(|k| k.y -= d);
        f = Rc::new(g)
    }
    lap("mise en page");
    let p = Painter::new(&l, res, glyphs, &root, depth);
    if std::env::var("MOTEUR_ARBRE").is_ok() && !frame {
        dump(&f, x, y, 0)
    }
    p.page(out, &f, x, y, m, clip);
    lap("dessin")
}
fn dump(f: &Frag, x: f32, y: f32, d: usize) {
    let k = match &f.k {
        FK::Box => "boîte".to_string(),
        FK::Bare => "nue".into(),
        FK::Line => "ligne".into(),
        FK::Inline(..) => "en ligne".into(),
        FK::Text(t) => {
            let s: String = t.gl.iter().filter_map(|g| t.text.get(g.cl as usize)).collect();
            format!("texte « {s} »")
        }
        FK::Repl => "remplacée".into(),
        FK::Col(..) => "colonne".into(),
    };
    println!("{}{k} {:?} {x},{y} {}x{} n={:?} id={}", "  ".repeat(d), f.st.display, f.w, f.h, f.bx.as_ref().and_then(|b| b.node), f.bx.as_ref().map(|b| b.id).unwrap_or(0));
    for c in &f.kids {
        dump(&c.f, x + c.x, y + c.y, d + 1)
    }
}

pub fn shot(t: &Tools, url: &str, w: u32, h: u32) -> Option<Layer> {
    t.fonts.clear_web();
    let (d, mime) = t.res.fetch(url)?;
    let mut out = Layer::new([0, 0, w as i32, h as i32]);
    out.px.fill(255);
    let clip = Clip { r: out.bounds(), m: None };
    let xml = mime == "application/xhtml+xml" || mime == "image/svg+xml" || url.split(['?', '#']).next().unwrap().ends_with(".xml");
    let s = css_text(d);
    let dom = if xml { parse_xml(&s) } else { parse_html(&s) };
    paint((&t.fonts, &t.res, &t.glyphs), &dom, url, w as f32, h as f32, 0, &mut out, &H::ID, &clip, false);
    Some(out)
}
