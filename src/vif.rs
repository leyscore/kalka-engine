//! Page ouverte : on la lit, on la dessine par morceaux, on la modifie.
//!
//! Un `Engine` vit sur un fil d'exécution avec ses pages. Les octets des polices sont
//! partagés entre tous les fils. Le fil doit avoir une grande pile (`STACK`).
use crate::boxes::{B, Builder};
use crate::cascade::Cascade;
use crate::dom::{Dom, Kind as NK};
use crate::fonts::{Fonts, Store};
use crate::geom::*;
use crate::html::{parse_html, parse_xml};
use crate::layout::{Frag, L};
use crate::paint::{Kind, Painter, Placed, Probe};
use crate::raster::{Clip, Layer};
use crate::res::Res;
use crate::text::Glyphs;
use std::rc::Rc;

pub type Node = usize;
/// Pile conseillée pour le fil qui porte un `Engine` : les pages très imbriquées en demandent beaucoup.
pub const STACK: usize = 256 << 20;

struct Kit {
    store: Rc<Store>,
    glyphs: Glyphs,
    res: Res,
}
/// Ce que les pages d'un même fil partagent : polices ouvertes, images décodées, lettres dessinées.
#[derive(Clone)]
pub struct Engine(Rc<Kit>);
impl Engine {
    /// `load` donne le contenu d'une adresse, ou rien. Le moteur ne lit ni disque ni réseau
    /// pour une adresse écrite dans un document.
    pub fn new(load: impl Fn(&str) -> Option<Vec<u8>> + 'static) -> Engine {
        Engine(Rc::new(Kit { store: Rc::default(), glyphs: Glyphs::default(), res: Res::new(Box::new(load)) }))
    }
    /// Contenu arrivé après coup. Les pages qui l'attendaient le prennent à leur prochain `update`.
    pub fn provide(&self, url: &str, data: Vec<u8>) {
        self.0.res.give(url, data)
    }
    /// Oublie les images et les polices que plus aucune page n'utilise.
    pub fn sweep(&self) {
        self.0.res.sweep();
        self.0.store.sweep()
    }
}

/// Un morceau d'élément, dans l'ordre de peinture.
#[derive(Clone, Debug)]
pub struct Boite {
    pub node: Node,
    pub kind: Kind,
    /// x, y, largeur, hauteur avant transformation, en pixels CSS
    pub rect: [f32; 4],
    /// Matrice vers la page, par lignes
    pub matrix: [f32; 9],
    /// Zone de la page où il reste visible, découpes comprises
    pub clip: [f32; 4],
}

/// Tout ce qui se recalcule. Les champs tombent dans l'ordre : chacun emprunte aux suivants.
struct View {
    painter: Painter<'static>,
    frag: Rc<Frag>,
    _root: B,
    _l: Rc<L<'static>>,
    _c: Rc<Cascade<'static>>,
    _fonts: Rc<Fonts>,
    _kit: Rc<Kit>,
    _dom: Rc<Dom>,
}
/// Prolonge un emprunt sur le contenu d'un `Rc`.
///
/// # Sûreté
/// L'appelant garde le `Rc` au moins aussi longtemps que l'emprunt et ne le modifie pas entre-temps.
unsafe fn long<T>(r: &Rc<T>) -> &'static T {
    unsafe { &*Rc::as_ptr(r) }
}
impl View {
    fn new(dom: &Rc<Dom>, kit: &Rc<Kit>, url: &str, w: f32, h: f32) -> Option<View> {
        let fonts = Rc::new(Fonts::new(kit.store.clone()));
        // Sûreté : `View` garde chaque `Rc`, déclaré après ceux qui l'empruntent
        let (d, f, k) = unsafe { (long(dom), long(&fonts), long(kit)) };
        let mut c = Cascade::new(d, f, &k.res, url, w, h);
        crate::page::build(&mut c, &k.res, 0)?;
        c.run();
        c.forget();
        let c = Rc::new(c);
        let rc = unsafe { long(&c) };
        let mut l = L::new(rc, w, h);
        l.res = Some(&k.res);
        let l = Rc::new(l);
        let rl = unsafe { long(&l) };
        let root = Builder::new(rc, &k.res, 0).build()?;
        let (_, _, frag) = crate::page::root_frag(rl, &root);
        l.forget();
        let painter = Painter::new(rl, &k.res, &k.glyphs, &root, 0);
        Some(View { painter, frag, _root: root, _l: l, _c: c, _fonts: fonts, _kit: kit.clone(), _dom: dom.clone() })
    }
    /// Parcours à blanc : ordre de peinture, places et étendues.
    fn probe(&mut self) -> Probe {
        self.painter.probe = Some(Probe::default());
        let all = 1 << 28;
        let clip = Clip { r: [-all, -all, all, all], m: None };
        let mut none = Layer::new([0; 4]);
        self.painter.reset();
        self.painter.page(&mut none, &self.frag, 0.0, 0.0, &H::ID, &clip);
        self.painter.probe.take().unwrap()
    }
}

pub struct Page {
    view: Option<View>,
    placed: Vec<Placed>,
    ink: Option<Rect>,
    dom: Rc<Dom>,
    kit: Rc<Kit>,
    url: String,
    size: (f32, f32),
    missing: Vec<String>,
    ground: [u8; 4],
}
impl Page {
    /// Ouvre un document HTML (ou XML s'il commence par « <?xml » ou si l'adresse le dit).
    pub fn open(e: &Engine, html: &str, base: &str, w: f32, h: f32) -> Page {
        let p = base.split(['?', '#']).next().unwrap_or("");
        let xml = html.trim_start().starts_with("<?xml") || [".xhtml", ".xht", ".xml", ".svg"].iter().any(|x| p.ends_with(x));
        let dom = Rc::new(if xml { parse_xml(html) } else { parse_html(html) });
        let mut p = Page { view: None, placed: vec![], ink: None, dom, kit: e.0.clone(), url: base.into(), size: (w, h), missing: vec![], ground: [0; 4] };
        p.rebuild();
        p
    }
    fn rebuild(&mut self) {
        self.view = None;
        self.kit.res.missing.borrow_mut().clear();
        self.view = View::new(&self.dom, &self.kit, &self.url, self.size.0, self.size.1);
        (self.placed, self.ink) = match &mut self.view {
            Some(v) => {
                let p = v.probe();
                (p.placed.into_inner(), p.ink.get())
            }
            None => (vec![], None),
        };
        self.missing = std::mem::take(&mut *self.kit.res.missing.borrow_mut())
    }
    pub fn resize(&mut self, w: f32, h: f32) {
        if (w, h) != self.size {
            self.size = (w, h);
            self.rebuild()
        }
    }
    /// Adresses que le document demande et que l'appelant n'a pas données.
    pub fn missing(&self) -> &[String] {
        &self.missing
    }

    // ------------------------------------------------------------ lecture
    pub fn root(&self) -> Option<Node> {
        self.dom.root()
    }
    pub fn children(&self, n: Node) -> &[Node] {
        &self.dom.nodes[n].children
    }
    pub fn parent(&self, n: Node) -> Option<Node> {
        self.dom.parent(n)
    }
    /// Nom de l'élément, vide pour un texte.
    pub fn name(&self, n: Node) -> &str {
        self.dom.name(n)
    }
    pub fn attr(&self, n: Node, name: &str) -> Option<&str> {
        self.dom.attr(n, name)
    }
    pub fn text(&self, n: Node) -> String {
        self.dom.text_of(n)
    }
    /// Premier élément qui répond au sélecteur, puis tous.
    pub fn query(&self, css: &str) -> Option<Node> {
        self.query_all(css).into_iter().next()
    }
    pub fn query_all(&self, css: &str) -> Vec<Node> {
        self.view.as_ref().map(|v| v._c.query(css)).unwrap_or_default()
    }
    /// Tous les éléments et textes visibles, dans l'ordre de peinture.
    pub fn boxes(&self) -> impl ExactSizeIterator<Item = Boite> + '_ {
        self.placed.iter().map(|p| Boite { node: p.node, kind: p.kind, rect: p.rect.arr(), matrix: p.m.0, clip: p.clip.arr() })
    }
    /// Étendue de tout ce qui se dessine, ombres comprises : x, y, largeur, hauteur.
    /// Le fond de la page, qui couvre tout, n'y compte pas.
    pub fn ink(&self) -> [f32; 4] {
        self.ink.unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0)).arr()
    }
    /// Largeur et hauteur du contenu, débordement compris.
    pub fn content_size(&self) -> (f32, f32) {
        self.placed.iter().fold((0.0, 0.0), |a, p| {
            let r = p.rect.map(&p.m).inter(&p.clip);
            if r.empty() { a } else { (r.r().max(a.0), r.b().max(a.1)) }
        })
    }
    /// Élément le plus haut sous un point de la page.
    pub fn hit(&self, x: f32, y: f32) -> Option<Node> {
        self.hits(x, y).next()
    }
    /// Tous les éléments sous un point, du plus haut au plus bas.
    pub fn hit_all(&self, x: f32, y: f32) -> Vec<Node> {
        let mut v = vec![];
        for n in self.hits(x, y) {
            if !v.contains(&n) {
                v.push(n)
            }
        }
        v
    }
    fn hits(&self, x: f32, y: f32) -> impl Iterator<Item = Node> + '_ {
        self.placed.iter().rev().filter_map(move |p| {
            let r = Rect::new(x, y, 0.001, 0.001);
            if p.no_hit || !p.clip.meets(&r) {
                return None;
            }
            let (a, b) = p.m.inv()?.at(x, y);
            if !(a >= p.rect.x && a < p.rect.r() && b >= p.rect.y && b < p.rect.b()) {
                return None;
            }
            if p.kind == Kind::Text { self.dom.parent(p.node).filter(|n| matches!(self.dom.nodes[*n].kind, NK::Element(_))) } else { Some(p.node) }
        })
    }

    // ------------------------------------------------------------ dessin
    /// Couleur RGBA prémultipliée posée sous la page, transparente au départ. Les verres dépolis
    /// et les fusions qui touchent le fond en dépendent.
    pub fn set_ground(&mut self, c: [u8; 4]) {
        self.ground = c
    }
    /// Dessine une zone de la page agrandie `scale` fois. `x` et `y` sont en pixels de l'image agrandie ;
    /// `px` reçoit `w * h` pixels RGBA prémultipliés, transparents là où rien n'est peint.
    pub fn paint(&self, x: i32, y: i32, w: u32, h: u32, scale: f32, px: &mut [u8]) {
        let Some(v) = &self.view else { return px.fill(0) };
        let p = &v.painter;
        // Un fond relu et flouté dépend de ce qui entoure la tuile
        let e = (p.back_blur * scale).ceil().min(1500.0) as i32;
        let r = [x - e, y - e, x + w as i32 + e, y + h as i32 + e];
        let mut l = Layer::new(r);
        if self.ground[3] > 0 {
            l.px.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&self.ground))
        }
        p.reset();
        let k = 1.0 / scale;
        p.zone.set(Some(Rect::new(r[0] as f32 * k, r[1] as f32 * k, (r[2] - r[0]) as f32 * k, (r[3] - r[1]) as f32 * k)));
        p.page(&mut l, &v.frag, 0.0, 0.0, &H::sc(scale, scale), &Clip { r, m: None });
        p.zone.set(None);
        let n = w as usize * 4;
        for (j, d) in px.chunks_exact_mut(n).take(h as usize).enumerate() {
            let o = ((j as i32 + e) * l.w + e) as usize * 4;
            d.copy_from_slice(&l.px[o..o + n])
        }
    }
}
impl Drop for Page {
    fn drop(&mut self) {
        self.view = None
    }
}
