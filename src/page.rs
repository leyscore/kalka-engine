//! Une page : lecture, styles, mise en page, dessin.
use crate::boxes::{B, Builder};
use crate::cascade::{Cascade, css_text};
use crate::dom::Dom;
use crate::fonts::Fonts;
use crate::geom::*;
use crate::html::*;
use crate::layout::*;
use crate::paint::Painter;
use crate::raster::*;
use crate::res::{Loader, Res};
use crate::text::Glyphs;
use std::rc::Rc;

/// Outils partagés entre les pages : polices, images, lettres déjà dessinées.
pub struct Tools {
    pub fonts: Fonts,
    pub glyphs: Glyphs,
    pub res: Res,
}
impl Tools {
    pub fn new(load: Loader) -> Tools {
        Tools { fonts: Fonts::new(Rc::default()), glyphs: Glyphs::default(), res: Res::new(load) }
    }
}
/// Lecture directe du disque, pour la ligne de commande et les essais.
pub fn disk() -> Loader {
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
    if !c.has_container {
        return Some(());
    }
    for _ in 0..4 {
        let now = {
            let mut l = L::new(c, c.vw, c.vh);
            l.res = Some(res);
            let root = Builder::new(c, res, depth).build()?;
            containers(&root_frag(&l, &root).2)
        };
        if c.resized(now).is_none() {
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
            eprintln!("{n} : {:.1} ms", c.replace(std::time::Instant::now()).elapsed().as_secs_f64() * 1e3)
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
    let (x, y, f) = root_frag(&l, &root);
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
