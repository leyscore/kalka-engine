//! Page ouverte : on la lit, on la dessine par morceaux, on la modifie.
//!
//! Un `Engine` vit sur un fil d'exécution avec ses pages. Les octets des polices sont
//! partagés entre tous les fils. Le fil doit avoir une grande pile (`STACK`).
use crate::photos::Data;
use crate::boxes::{B, Builder, Carry};
use crate::cascade::Cascade;
use crate::dom::{Dom, Kind as NK, Ns};
use crate::fonts::{Fonts, SFont, Store};
use crate::geom::*;
use crate::html::{parse_html, parse_xml};
use crate::layout::{Ax, Frag, FK, Kept, L};
use crate::svg::Laid;
use crate::read::{self, Forme, Ligne, Trait};
use crate::style::{Disp, FloatK, TAlign, WsCollapse};
use crate::paint::{Before, Kind, Look, Painter, Placed, Probe, Rec, Solo, Trou, Written};
use crate::raster::{Clip, Layer};
use crate::res::Res;
use crate::text::Glyphs;
use crate::hash::HashMap;
use std::cell::RefCell;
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
        Engine::with(move |u| load(u).map(Data::from))
    }
    /// Comme `new`, avec des contenus partagés ou laissés sur le disque (voir `Data`).
    pub fn with(load: impl Fn(&str) -> Option<Data> + 'static) -> Engine {
        Engine(Rc::new(Kit { store: Rc::default(), glyphs: Glyphs::default(), res: Res::new(Box::new(load)) }))
    }
    /// Contenu arrivé après coup. Les pages qui l'attendaient le prennent à leur prochain `update`.
    pub fn provide(&self, url: &str, data: impl Into<Data>) {
        self.0.res.give(url, data.into())
    }
    /// Oublie les images et les polices que plus aucune page n'utilise.
    pub fn sweep(&self) {
        // Les polices ouvertes tiennent leurs octets : elles partent avant eux
        self.0.store.sweep();
        self.0.res.sweep()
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
    carry: Option<Carry>,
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
/// Ce qu'une version de la page laisse à la suivante.
struct Past {
    c: Cascade<'static>,
    kept: Kept,
    boxes: Carry,
    dirty: Vec<bool>,
    fonts: Rc<Fonts>,
}
impl View {
    /// `keep` : garder de quoi refaire vite une petite partie.
    fn new(dom: &Rc<Dom>, kit: &Rc<Kit>, url: &str, w: f32, h: f32, keep: bool, past: Option<Past>) -> Option<View> {
        let k = unsafe { long(kit) };
        let (fonts, mut c, kept, boxes, dirty) = match past {
            Some(p) => (p.fonts, p.c, p.kept, p.boxes, p.dirty),
            None => {
                let fonts = Rc::new(Fonts::new(kit.store.clone()));
                // Sûreté : `View` garde chaque `Rc`, déclaré après ceux qui l'empruntent
                let mut c = Cascade::new(unsafe { long(dom) }, unsafe { long(&fonts) }, &k.res, url, w, h);
                crate::page::build(&mut c, &k.res, 0)?;
                (fonts, c, Kept::default(), Carry::default(), vec![true; dom.nodes.len()])
            }
        };
        if !keep {
            c.forget()
        }
        let c = Rc::new(c);
        let rc = unsafe { long(&c) };
        let mut l = L::new(rc, w, h);
        l.res = Some(&k.res);
        let l = Rc::new(l);
        let rl = unsafe { long(&l) };
        let mut b = Builder::new(rc, &k.res, 0);
        if keep {
            b.resume(boxes, dirty)
        }
        let root = b.build()?;
        let carry = keep.then(|| b.carry());
        if keep {
            l.resume(kept, &root)
        }
        let (_, _, frag) = crate::page::root_frag(rl, &root);
        if !keep {
            l.forget(&root)
        }
        let painter = Painter::new(rl, &k.res, &k.glyphs, &root, 0);
        Some(View { painter, frag, carry, _root: root, _l: l, _c: c, _fonts: fonts, _kit: kit.clone(), _dom: dom.clone() })
    }
    /// Défait la page en gardant ce qui sert à la suivante, et ses fragments : leurs adresses restent ainsi à elles seules.
    fn past(self) -> Option<(Past, Rc<Frag>)> {
        let View { painter, frag, carry, _root, _l, _c, _fonts, .. } = self;
        drop(painter);
        let kept = _l.kept();
        drop(_l);
        Some((Past { c: Rc::try_unwrap(_c).ok()?, kept, boxes: carry?, dirty: vec![], fonts: _fonts }, frag))
    }
    /// Place de la racine, quand le fond de la page a des images.
    fn sheet(&self) -> Option<[f32; 4]> {
        let k = self.frag.kids.first()?;
        self.painter.canvas_images().then_some([k.x, k.y, k.f.w, k.f.h])
    }
    /// Parcours à blanc : ordre de peinture, places et étendues.
    fn probe(&mut self, looks: bool, before: Option<Before>, spare: Option<Before>) -> Probe {
        let mut b = Probe::new(looks);
        if let Some(o) = spare {
            b.reuse(o)
        }
        if let Some(o) = &before {
            b.reserve(o)
        }
        b.before = before;
        self.painter.probe = Some(b);
        let all = 1 << 28;
        let clip = Clip { r: [-all, -all, all, all], m: None };
        let mut none = Layer::new([0; 4]);
        self.painter.reset();
        self.painter.page(&mut none, &self.frag, 0.0, 0.0, &H::ID, &clip);
        self.painter.probe.take().unwrap()
    }
}

/// Modifications faites depuis le dernier `update`.
#[derive(Default)]
struct Edits {
    any: bool,
    /// Tout refaire
    all: bool,
    /// Repeindre toute la page
    whole: bool,
    /// Éléments dont les règles sont à revoir, avec leurs descendants, puis sans eux
    deep: Vec<Node>,
    own: Vec<Node>,
    moved: Vec<Node>,
    /// Nœuds dont la boîte est à refaire
    boxes: Vec<Node>,
    /// Nœuds à repeindre en entier, là où ils étaient et là où ils sont
    seen: Vec<Node>,
}

pub struct Page {
    view: Option<View>,
    placed: Vec<Placed>,
    parts: RefCell<Option<Vec<Rc<Frag>>>>,
    texts: Vec<Written>,
    /// Polices données par `text_runs`
    given_fonts: RefCell<Vec<Rc<SFont>>>,
    holes: Vec<Trou>,
    ink: Option<Rect>,
    reach: (f32, f32),
    dom: Rc<Dom>,
    kit: Rc<Kit>,
    url: String,
    size: (f32, f32),
    missing: Vec<String>,
    ground: [u8; 4],
    edits: Edits,
    looks: Vec<Look>,
    looks_before: Vec<Look>,
    /// Listes d'avant, pour en reprendre la place à la prochaine modification
    spare: Option<Before>,
    /// Souvenirs du dernier parcours, et ce qui en a été repris. Le fond de la page n'y compte pas :
    /// `html` et `body` sont refaits à chaque modification.
    recs: Vec<Rec>,
    same: Vec<(u32, u32, u32)>,
    /// Un positionné se peint dans un contexte qui n'est pas son bloc conteneur, avant puis maintenant
    fled: (bool, bool),
    keep: bool,
    /// Toujours refaire la page entière
    tangled: bool,
    given: u64,
}
impl Page {
    /// Ouvre un document HTML (ou XML s'il commence par « <?xml » ou si l'adresse le dit).
    pub fn open(e: &Engine, html: &str, base: &str, w: f32, h: f32) -> Page {
        let p = base.split(['?', '#']).next().unwrap_or("");
        let xml = html.trim_start().starts_with("<?xml") || [".xhtml", ".xht", ".xml", ".svg"].iter().any(|x| p.ends_with(x));
        Page::of(e, if xml { parse_xml(html) } else { parse_html(html) }, base, w, h)
    }
    fn of(e: &Engine, dom: Dom, base: &str, w: f32, h: f32) -> Page {
        let mut p = Page { view: None, placed: vec![], parts: RefCell::default(), texts: vec![], given_fonts: RefCell::default(), holes: vec![], ink: None, reach: (0.0, 0.0), dom: Rc::new(dom), kit: e.0.clone(), url: base.into(), size: (w, h), missing: vec![], ground: [0; 4], edits: Edits::default(), looks: vec![], looks_before: vec![], spare: None, recs: vec![], same: vec![], fled: (false, false), keep: false, tangled: false, given: 0 };
        p.rebuild();
        p
    }
    /// La même page, relue de zéro.
    #[doc(hidden)]
    pub fn fresh(&self) -> Page {
        let mut p = Page::of(&Engine(self.kit.clone()), (*self.dom).clone(), &self.url, self.size.0, self.size.1);
        p.ground = self.ground;
        p
    }
    fn rebuild(&mut self) {
        self.parts.take();
        self.spare = None;
        self.view = None;
        self.kit.res.missing.borrow_mut().clear();
        self.view = View::new(&self.dom, &self.kit, &self.url, self.size.0, self.size.1, self.keep, None);
        // Un ancrage ou une taille de conteneur relie des éléments éloignés
        self.tangled = self.view.as_ref().is_some_and(|v| v._c.style_queries || v._c.styles.iter().flatten().any(|s| !s.anchor_name.is_empty()));
        self.measure(None);
        self.missing = std::mem::take(&mut *self.kit.res.missing.borrow_mut())
    }
    fn measure(&mut self, before: Option<Before>) {
        self.given = self.kit.res.version.get();
        self.edits = Edits::default();
        (self.placed, self.texts, self.ink, self.looks) = match &mut self.view {
            Some(v) => {
                let mut p = v.probe(self.keep, before, self.spare.take());
                let l = p.looks();
                self.reach = p.reach.get();
                self.fled = (self.fled.1, v.painter.fled.get());
                self.recs = if v.painter.fled.get() { vec![] } else { p.recs.take() };
                self.same = p.same.take();
                if let Some(mut b) = p.before.take() {
                    self.looks_before = std::mem::take(&mut b.looks);
                    b.texts.clear();
                    self.spare = Some(b)
                }
                (p.placed.into_inner(), p.texts.into_inner(), p.ink.get(), l)
            }
            None => {
                self.recs = vec![];
                self.reach = (0.0, 0.0);
                (vec![], vec![], None, vec![])
            }
        };
        if let Some(v) = &mut self.view {
            self.holes = v.painter.find_holes(&self.placed);
            v.painter.holes = self.holes.iter().map(|h| h.node).collect()
        }
    }
    /// Prépare la page à être modifiée souvent : la première modification va alors aussi vite que les suivantes.
    /// `false` rend la mémoire que cela occupe.
    pub fn keep(&mut self, on: bool) {
        if on != self.keep {
            self.keep = on;
            let e = std::mem::take(&mut self.edits);
            self.rebuild();
            self.edits = Edits { any: e.any, all: e.any, ..Edits::default() }
        }
    }
    /// Applique les modifications et les ressources arrivées. Rend les zones de la page à repeindre (x, y, largeur, hauteur).
    /// Jusque-là, `paint`, `boxes` et `hit` montrent la page d'avant.
    pub fn update(&mut self) -> Vec<[f32; 4]> {
        let late = self.given != self.kit.res.version.get() && self.missing.iter().any(|u| self.kit.res.has(u));
        if !self.edits.any && !late {
            return vec![];
        }
        let before = self.extent();
        let open: Vec<(Node, [f32; 4])> = self.holes.iter().map(|h| (h.node, h.seen())).collect();
        if late || self.edits.all || !self.keep || self.tangled || !self.partly() {
            self.keep = true;
            self.rebuild();
            return vec![before.union(&self.extent()).arr()];
        }
        let mut z = self.zones(before);
        // Un trou qui s'ouvre ou se ferme à cause d'un parent
        z.extend(open.iter().filter(|o| self.holes.iter().all(|h| h.node != o.0)).map(|o| o.1));
        z.extend(self.holes.iter().filter(|h| open.iter().all(|o| h.node != o.0)).map(|h| h.seen()));
        z
    }
    /// Tout ce que la page peut avoir peint, fenêtre comprise.
    fn extent(&self) -> Rect {
        let (w, h) = self.content_size();
        let r = Rect::new(0.0, 0.0, self.size.0.max(w), self.size.1.max(h));
        self.ink.map_or(r, |i| r.union(&i))
    }
    /// Refait seulement ce qui a changé. Faux si la page doit être refaite en entier.
    fn partly(&mut self) -> bool {
        self.parts.take();
        let Some(v) = self.view.take_if(|v| !v._c.marked) else { return false };
        let n = self.dom.nodes.len();
        let root = self.dom.root();
        let (masks, sheet) = (v.painter.masks.clone(), v.sheet());
        let Some((mut p, old)) = v.past() else { return false };
        // Beaucoup de versions plus tard, les numéros de boîtes se sont espacés : on repart à neuf
        if p.boxes.next > n * 8 + 4096 || self.edits.deep.iter().chain(&self.edits.own).any(|x| Some(*x) == root && self.edits.own.contains(x)) {
            return false;
        }
        let Some(mut changed) = p.c.revise(unsafe { long(&self.dom) }, &self.edits.deep, &self.edits.own, &self.edits.moved) else { return false };
        if p.c.marked {
            return false;
        }
        if changed.iter().any(|&n| p.c.styles[n].as_ref().is_some_and(|s| !s.anchor_name.is_empty())) {
            return false;
        }
        let dirty = |l: &[Node]| {
            let mut d = vec![false; n];
            for &x in l {
                for u in self.dom.ups(x) {
                    if std::mem::replace(&mut d[u], true) {
                        break;
                    }
                }
            }
            d
        };
        p.dirty = dirty(&[&changed[..], &self.edits.boxes].concat());
        self.kit.res.missing.borrow_mut().clear();
        let next = |p| View::new(&self.dom, &self.kit, &self.url, self.size.0, self.size.1, true, Some(p));
        self.view = next(p);
        // Un conteneur a changé de taille : ses règles et ses unités aussi
        let mut old = vec![old];
        for _ in 0..4 {
            let Some(v) = self.view.take_if(|v| v._c.has_container && crate::page::containers(&v.frag) != v._c.containers) else { break };
            let now = crate::page::containers(&v.frag);
            let Some((mut p, f)) = v.past() else { return false };
            old.push(f);
            let more = p.c.resized(now).unwrap_or_default();
            if more.iter().any(|x| Some(*x) == root) {
                return false;
            }
            p.dirty = dirty(&more);
            changed.extend(more);
            self.view = next(p)
        }
        let e = std::mem::take(&mut self.edits);
        let take = |r: &mut Vec<Rec>| std::mem::take(r);
        let (looks, mut recs) = (std::mem::take(&mut self.looks), take(&mut self.recs));
        if self.view.as_ref().is_none_or(|v| v.painter.masks != masks) {
            // Un masque de calques est apparu, parti ou en couvre d'autres : l'ordre de peinture n'est plus le même
            recs.clear()
        }
        self.looks_before = looks;
        if !recs.is_empty() {
            let b = Before { placed: std::mem::take(&mut self.placed), texts: std::mem::take(&mut self.texts), looks: std::mem::take(&mut self.looks_before), recs };
            self.measure(Some(b))
        } else {
            self.measure(None)
        }
        drop(old);
        for m in self.kit.res.missing.borrow_mut().drain(..) {
            if !self.missing.contains(&m) {
                self.missing.push(m)
            }
        }
        let body = root.and_then(|r| self.dom.nodes[r].children.iter().copied().find(|&c| self.dom.is_html(c, "body")));
        // Une image de fond de la page se cale sur la racine : si elle change de taille, tout bouge
        let whole = e.whole || self.view.as_ref().is_some_and(|v| v.sheet() != sheet);
        self.edits = Edits { whole: whole || changed.iter().any(|n| Some(*n) == body || Some(*n) == root), seen: e.seen, ..Edits::default() };
        true
    }
    /// Zones où l'aspect diffère entre deux versions.
    fn zones(&mut self, before: Rect) -> Vec<[f32; 4]> {
        let e = std::mem::take(&mut self.edits);
        let old = std::mem::take(&mut self.looks_before);
        let z = self.differences(e, before, &old);
        if let Some(s) = &mut self.spare {
            s.looks = old
        }
        z
    }
    fn differences(&mut self, e: Edits, before: Rect, old: &[Look]) -> Vec<[f32; 4]> {
        let all = before.union(&self.extent());
        if e.whole {
            return vec![all.arr()];
        }
        let mut z = Zones(vec![]);
        // Les tranches reprises telles quelles n'ont pas changé
        let rest = |n: usize, mut v: Vec<(u32, u32)>| {
            v.sort_unstable();
            let mut o = vec![];
            let mut a = 0;
            for (b, e) in v {
                if b as usize > a {
                    o.push(a..b as usize)
                }
                a = a.max(e as usize)
            }
            o.push(a.min(n)..n);
            o
        };
        let same = if e.seen.is_empty() { std::mem::take(&mut self.same) } else { vec![] };
        let was: Vec<&Look> = rest(old.len(), same.iter().map(|s| (s.0, s.1)).collect()).into_iter().flat_map(|r| &old[r]).collect();
        let now: Vec<&Look> = rest(self.looks.len(), same.iter().map(|s| (s.2, s.2 + s.1 - s.0)).collect()).into_iter().flat_map(|r| &self.looks[r]).collect();
        let mut count: HashMap<u64, i32> = HashMap::default();
        for l in &was {
            *count.entry(l.sig).or_default() += 1
        }
        for l in &now {
            *count.entry(l.sig).or_default() -= 1
        }
        let mut sizes: HashMap<(Node, u64), Rect> = HashMap::default();
        // Devenir positionné, ou cesser de l'être, change l'ordre de peinture de tout le contenu
        let mut placed: HashMap<Node, (bool, Rect)> = HashMap::default();
        for l in was.iter().filter(|l| count[&l.sig] != 0) {
            placed.insert(l.node, (l.placed, l.all));
        }
        for l in now.iter().filter(|l| count[&l.sig] != 0) {
            if let Some((_, r)) = placed.get(&l.node).filter(|o| o.0 != l.placed) {
                z.add(r.union(&l.all))
            }
        }
        let seen: std::collections::HashSet<Node> = e.seen.iter().copied().collect();
        for (new, l) in was.iter().map(|l| (false, *l)).chain(now.iter().map(|l| (true, *l))) {
            if seen.contains(&l.node) {
                z.add(l.all);
                continue;
            }
            if count[&l.sig] == 0 {
                continue;
            }
            // Un effet touche aussi le positionné peint avec lui, où qu'il soit
            if l.deep > 0 && (self.fled.0 || self.fled.1) {
                return vec![all.arr()];
            }
            // Ni fond, ni trait : rien ne se voit
            if l.deep == 0 && l.skin.is_some_and(|s| !s.1) {
                continue;
            }
            match l.skin {
                Some((s, _)) if l.deep == 0 => {
                    if !new {
                        sizes.insert((l.node, s), l.own);
                    } else if let Some(o) = sizes.remove(&(l.node, s)) {
                        // Un fond uni qui grandit : seule la différence se voit
                        for r in differ(&o, &l.own) {
                            z.add(r)
                        }
                    } else {
                        z.add(l.own)
                    }
                }
                _ => z.add(if l.deep > 0 { l.all } else { l.own }),
            }
        }
        for r in sizes.into_values() {
            z.add(r)
        }
        // Un flou ou un fond relu répand ce qui change sous lui
        for _ in 0..4 {
            let mut more = false;
            for l in old.iter().chain(&self.looks).filter(|l| l.deep & 2 != 0) {
                if z.0.iter().any(|r| r.meets(&l.all)) && !z.0.iter().any(|r| r.has(&l.all)) {
                    z.add(l.all);
                    more = true
                }
            }
            if !more {
                break;
            }
        }
        z.0.iter().map(|r| r.inter(&all).arr()).filter(|r| r[2] > 0.0 && r[3] > 0.0).collect()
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
    /// Le peintre d'un seul élément, avec ce qu'il contient.
    fn solo(&self, n: Node, clip: Clip) -> Option<(&View, Painter<'_>)> {
        let v = self.view.as_ref()?;
        let mut nodes = std::collections::HashSet::new();
        self.dom.walk_tree(n, &mut |x| {
            nodes.insert(x);
        });
        let mut p = Painter::new(&v._l, &v._kit.res, &v._kit.glyphs, &v._root, 0);
        p.solo = Some(Solo { top: n, nodes, clip });
        Some((v, p))
    }
    /// Étendue dessinée d'un seul élément avec ce qu'il contient, sans les découpes ni les effets de ses parents.
    /// Un élément qui ne dessine rien donne une largeur et une hauteur nulles.
    pub fn ink_of(&self, n: Node) -> [f32; 4] {
        let all = 1 << 28;
        let clip = Clip { r: [-all, -all, all, all], m: None };
        let Some((v, mut p)) = self.solo(n, clip.clone()) else { return [0.0; 4] };
        let mut b = Probe::new(false);
        b.still = true;
        p.probe = Some(b);
        p.page(&mut Layer::new([0; 4]), &v.frag, 0.0, 0.0, &H::ID, &clip);
        p.probe.take().and_then(|b| b.ink.get()).unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0)).arr()
    }
    /// Peint un seul élément avec ce qu'il contient, à sa place dans la page : ni le reste de la page, ni les découpes,
    /// l'opacité, les filtres et les masques de ses parents. Leurs transformations restent. Mêmes mesures que `paint`.
    #[allow(clippy::too_many_arguments)]
    pub fn paint_node(&self, n: Node, x: i32, y: i32, w: u32, h: u32, scale: f32, px: &mut [u8]) {
        let r = [x, y, x + w as i32, y + h as i32];
        let clip = Clip { r, m: None };
        let Some((v, p)) = self.solo(n, clip.clone()) else { return px.fill(0) };
        let mut l = Layer::new(r);
        p.page(&mut l, &v.frag, 0.0, 0.0, &H::sc(scale, scale), &clip);
        let k = l.px.len().min(px.len());
        px[..k].copy_from_slice(&l.px[..k])
    }
    /// Les fragments des morceaux de `boxes()`, cherchés à la première demande.
    fn part(&self, i: usize) -> Option<Rc<Frag>> {
        let mut parts = self.parts.borrow_mut();
        if parts.is_none() {
            let v = self.view.as_ref()?;
            let mut p = Painter::new(&v._l, &v._kit.res, &v._kit.glyphs, &v._root, 0);
            let mut b = Probe::new(false);
            b.still = true;
            b.parts = Some(RefCell::default());
            p.probe = Some(b);
            let all = 1 << 28;
            p.page(&mut Layer::new([0; 4]), &v.frag, 0.0, 0.0, &H::ID, &Clip { r: [-all, -all, all, all], m: None });
            *parts = p.probe.take()?.parts.map(|p| p.into_inner())
        }
        parts.as_ref()?.get(i).cloned()
    }
    /// Valeurs calculées du morceau `i` de `boxes()`, pseudo-éléments compris. Pour un texte : celles de sa ligne.
    pub fn box_styles(&self, i: usize, names: &[&str]) -> Vec<Option<String>> {
        let Some(f) = self.part(i) else { return vec![None; names.len()] };
        names.iter().map(|x| read::value(&f.st, Some(&f), x)).collect()
    }
    /// Peint le morceau `i` de `boxes()` seul : ombres, fond, bordure, contour, image ou SVG. Ni son texte, ni ses enfants,
    /// ni opacité, filtre, découpe ou masque. Mêmes mesures que `paint`, transformations comprises.
    #[allow(clippy::too_many_arguments)]
    pub fn paint_box(&self, i: usize, x: i32, y: i32, w: u32, h: u32, scale: f32, px: &mut [u8]) {
        px.fill(0);
        let (Some(v), Some(f), Some(p)) = (self.view.as_ref(), self.part(i), self.placed.get(i)) else { return };
        let r = [x, y, x + w as i32, y + h as i32];
        let mut l = Layer::new(r);
        let q = Painter::new(&v._l, &v._kit.res, &v._kit.glyphs, &v._root, 0);
        q.piece(&mut l, &f, p.rect.x, p.rect.y, &H::sc(scale, scale).mul(&p.m), &Clip { r, m: None });
        let k = l.px.len().min(px.len());
        px[..k].copy_from_slice(&l.px[..k])
    }
    /// Largeur et hauteur du contenu, débordement compris.
    pub fn content_size(&self) -> (f32, f32) {
        self.reach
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

    /// Morceaux d'un élément : x, y, largeur, hauteur dans la page, transformations comprises.
    pub fn rects(&self, n: Node) -> Vec<[f32; 4]> {
        self.placed.iter().filter(|p| p.node == n && p.kind == Kind::Element).map(|p| p.part.map(&p.m).arr()).collect()
    }
    /// Le rectangle qui entoure un élément, comme `getBoundingClientRect` : les morceaux vides ne comptent pas s'il y en a
    /// d'autres, un tableau compte sa légende, une boîte en ligne les blocs qu'elle contient.
    pub fn bounds(&self, n: Node) -> Option<[f32; 4]> {
        let v = self.rects(n);
        let mut o: Option<Rect> = None;
        let mut join = |r: &[f32; 4]| {
            if r[2] > 0.0 && r[3] > 0.0 {
                let r = Rect::new(r[0], r[1], r[2], r[3]);
                o = Some(o.map_or(r, |o| o.union(&r)))
            }
        };
        v.iter().for_each(&mut join);
        self.bounds_in(n, &mut join);
        o.map(|r| r.arr()).or(v.first().copied())
    }
    /// Blocs posés dans une boîte en ligne, à toute profondeur, et légendes d'un tableau.
    fn bounds_in(&self, n: Node, join: &mut impl FnMut(&[f32; 4])) {
        let Some(d) = self.styled(n).map(|s| s.display).filter(|d| matches!(d, Disp::Inline | Disp::Table | Disp::InlineTable)) else { return };
        for k in self.dom.nodes[n].children.iter().copied() {
            let Some(s) = self.styled(k).filter(|s| !s.is_abs() && s.float == FloatK::None) else { continue };
            if d != Disp::Inline && s.display == Disp::Caption || d == Disp::Inline && s.display.blockify() == s.display && s.display != Disp::None {
                let Some(mut r) = self.bounds(k) else { continue };
                // Un bloc dans une ligne prend toute la largeur de son conteneur
                if d == Disp::Inline && !s.wm.vertical() {
                    if let Some(c) = self.dom.ups(n).find(|u| self.styled(*u).is_some_and(|s| s.display != Disp::Inline && s.display != Disp::Contents)).and_then(|u| self.inner(u)) {
                        (r[0], r[2]) = (c.x, c.w)
                    }
                }
                join(&r)
            } else if d == Disp::Inline && s.display == Disp::Inline {
                self.bounds_in(k, join)
            }
        }
    }
    /// Les lignes de texte d'un élément (ou d'un nœud texte), dans l'ordre du document : un morceau par ligne,
    /// par nœud texte et par sens d'écriture. Une ligne vide donne un morceau sans caractère, à la place du curseur.
    pub fn lines(&self, n: Node) -> Vec<Trait> {
        let mut rank: HashMap<Node, usize> = HashMap::default();
        self.dom.walk_tree(n, &mut |x| {
            let k = rank.len();
            rank.insert(x, k);
        });
        let mut o: Vec<Trait> = vec![];
        for Written { f, x, y, m, .. } in &self.texts {
            let vertical = f.st.wm.vertical();
            if let Some(v) = &f.void {
                let src = v.bx.src.0;
                let (node, at) = if src != u32::MAX { (src as usize, v.text.from(v.at)) } else if let Some(b) = v.bx.node { (b, 0) } else { continue };
                if rank.contains_key(&node) {
                    o.push(Trait { node, from: at, to: at, rect: v.r.off(*x, *y).arr(), matrix: m.0, xs: vec![0.0], rtl: f.st.rtl(), vertical })
                }
                continue;
            }
            if f.bx.as_ref().is_none_or(|b| !rank.contains_key(&(b.src.0 as usize))) {
                continue;
            }
            let Some((node, from, to, xs, rtl)) = read::edges(f) else { continue };
            o.push(Trait { node: node as usize, from, to, rect: [*x, *y, f.w, f.h], matrix: m.0, xs, rtl, vertical })
        }
        o.sort_by_key(|t| (rank[&t.node], t.from, t.to));
        self.fill_gaps(&mut o);
        self.svg_lines(n, &rank, &mut o);
        if o.is_empty() {
            o.extend(self.caret(n))
        }
        o
    }
    fn fill_gaps(&self, o: &mut [Trait]) {
        // Les blancs effacés vont au morceau d'avant, ou au premier ; un saut de ligne n'est à personne
        let mut i = 0;
        while i < o.len() {
            let node = o[i].node;
            let e = i + o[i..].iter().take_while(|t| t.node == node).count();
            if let NK::Text(t) = &self.dom.nodes[node].kind {
                let c: Vec<char> = t.chars().collect();
                let keep = self.dom.parent(node).and_then(|p| self.styled(p)).is_some_and(|s| !matches!(s.ws, WsCollapse::Collapse | WsCollapse::PreserveSpaces));
                let nl = |k: u32| keep && c.get(k as usize) == Some(&'\n');
                let mut at = 0;
                for j in i..e {
                    let to = o[j].from;
                    if j > i {
                        let p = &mut o[j - 1];
                        while at < to && !nl(at) {
                            p.xs.push(*p.xs.last().unwrap());
                            at += 1;
                            p.to = at
                        }
                        if at < to && nl(at) {
                            at += 1
                        }
                    }
                    let t = &mut o[j];
                    if at < to {
                        let a = t.xs[0];
                        t.xs.splice(0..0, std::iter::repeat_n(a, (to - at) as usize));
                        t.from = at
                    }
                    at = t.to
                }
                let p = &mut o[e - 1];
                while (at as usize) < c.len() && !nl(at) {
                    p.xs.push(*p.xs.last().unwrap());
                    at += 1;
                    p.to = at
                }
            }
            i = e
        }
    }
    /// Les textes des svg du document, avec le numéro de boîte du svg et sa zone visible.
    fn svg_texts(&self, keep: impl Fn(Node) -> bool) -> Vec<(usize, Laid)> {
        let Some(v) = &self.view else { return vec![] };
        let mut o = vec![];
        for (i, p) in self.placed.iter().enumerate() {
            if p.kind != Kind::Element || self.dom.name(p.node) != "svg" || !keep(p.node) {
                continue;
            }
            let Some(f) = self.part(i).filter(|f| matches!(f.k, FK::Repl)) else { continue };
            let c = p.rect.inset(std::array::from_fn(|i| f.bor[i] + f.pad[i]));
            if !c.empty() {
                let q = Painter::new(&v._l, &v._kit.res, &v._kit.glyphs, &v._root, 0);
                o.extend(crate::svg::laid(&q, p.node, &f.st, &c, &p.m).into_iter().map(|t| (i, t)))
            }
        }
        o
    }
    /// Les lettres des textes SVG : un morceau par lettre, tourné comme elle le long d'un tracé.
    fn svg_lines(&self, n: Node, rank: &HashMap<Node, usize>, o: &mut Vec<Trait>) {
        let up: Vec<Node> = self.dom.ups(n).collect();
        let from = o.len();
        for (_, t) in self.svg_texts(|s| rank.contains_key(&s) || up.contains(&s)) {
            if let Some((k, m, a, d)) = t.void.filter(|v| rank.contains_key(&v.0) || self.dom.ups(v.0).any(|x| x == n)) {
                o.push(Trait { node: k, from: 0, to: 0, rect: [0.0, -a, 0.0, a + d], matrix: t.m.mul(&m).0, xs: vec![0.0], rtl: t.st.rtl(), vertical: false })
            }
            for (i, r) in t.runs.iter().enumerate() {
                if !rank.contains_key(&r.src.0) || i > 0 && t.runs[i - 1].src == r.src {
                    continue;
                }
                let m = t.m.mul(&r.m).mul(&H::tr(-r.g.xo, -r.g.yo));
                let w = r.g.adv;
                o.push(Trait { node: r.src.0, from: r.src.1, to: r.src.2, rect: [0.0, -r.asc, w, r.asc + r.desc], matrix: m.0, xs: read::spread(&r.text, w, (r.src.2 - r.src.1) as usize, r.rtl), rtl: r.rtl, vertical: false })
            }
        }
        o[from..].sort_by_key(|t| (rank.get(&t.node).copied().unwrap_or(0), t.from))
    }
    /// L'intérieur d'un élément : sans bordure ni marge intérieure, dans la page.
    fn inner(&self, n: Node) -> Option<Rect> {
        let p = self.placed.iter().find(|p| p.node == n && p.kind == Kind::Element && !p.part.empty())?;
        let f = read::find(&self.view.as_ref()?.frag, n)?;
        Some(p.part.inset(std::array::from_fn(|i| f.bor[i] + f.pad[i])).map(&p.m))
    }
    /// Place du curseur dans un élément sans texte.
    fn caret(&self, n: Node) -> Option<Trait> {
        let v = self.view.as_ref()?;
        let st = self.styled(n)?;
        let p = self.placed.iter().find(|p| p.node == n && p.kind == Kind::Element)?;
        let f = read::find(&v.frag, n)?;
        if matches!(f.k, FK::Repl) {
            return None;
        }
        let e: [f32; 4] = std::array::from_fn(|i| f.bor[i] + f.pad[i]);
        let r = Rect::new(p.rect.x + e[3], p.rect.y + e[0], (p.rect.w - e[1] - e[3]).max(0.0), (p.rect.h - e[0] - e[2]).max(0.0));
        let (wm, ax) = (st.wm, Ax::of(st));
        let vertical = wm.vertical();
        let (a, d) = v._l.fmet(st);
        let half = ((v._l.lh(st) - a - d) / 2.0).max(0.0);
        // Où commence la ligne : 0 à gauche (ou en haut), 1 au bout
        let end = matches!(ax.is, 1 | 2) as u8 as f32;
        let k = match st.talign {
            TAlign::Center | TAlign::WCenter | TAlign::ICenter => 0.5,
            TAlign::Left | TAlign::WLeft => 0.0,
            TAlign::Right | TAlign::WRight => 1.0,
            TAlign::End => 1.0 - end,
            _ => end,
        };
        let rect = if vertical {
            [if wm.flipped() { r.r() - half - a - d } else { r.x + half }, r.y + r.h * k, a + d, 0.0]
        } else {
            [r.x + r.w * k, r.y + half, 0.0, a + d]
        };
        Some(Trait { node: n, from: 0, to: 0, rect, matrix: p.m.0, xs: vec![0.0], rtl: st.rtl(), vertical })
    }
    fn styled(&self, n: Node) -> Option<&crate::style::Style> {
        self.view.as_ref()?._c.styles.get(n)?.as_deref()
    }
    /// Tous les textes affichés, dans l'ordre de peinture : un par ligne et par style, lettres placées.
    pub fn text_runs(&self) -> Vec<Ligne> {
        let Some(v) = &self.view else { return vec![] };
        let mut o = vec![];
        for t in &self.texts {
            o.extend(read::run(t, &v._l, &mut self.given_fonts.borrow_mut()))
        }
        o
    }
    /// Les textes des SVG du document : un par élément `<text>`, nœud texte et style. `text_runs` ne les donne pas,
    /// car le SVG se peint d'un bloc. `x`, `y` et `axes` de chaque lettre suivent le tracé.
    pub fn svg_text_runs(&self) -> Vec<Ligne> {
        let mut fonts = self.given_fonts.borrow_mut();
        self.svg_texts(|_| true).iter().flat_map(|(i, t)| read::svg_runs(t, i + 1, self.placed[*i].clip, &mut fonts)).collect()
    }
    /// Dessin d'un glyphe de `text_runs`, en millièmes de la taille du texte, y vers le bas, depuis la ligne de base.
    /// Les numéros de police valent pour cette page seulement.
    pub fn letter(&self, font: u32, glyph: u32) -> Option<Forme> {
        read::letter(self.given_fonts.borrow().get(font as usize)?, glyph, &self.kit.glyphs)
    }
    /// Famille d'une police de `text_runs`, telle que son fichier la nomme.
    pub fn font_family(&self, font: u32) -> Option<String> {
        self.given_fonts.borrow().get(font as usize).map(|f| read::family(f))
    }
    /// Valeur calculée d'une propriété, écrite comme `getComputedStyle` : longueurs en pixels, couleurs résolues.
    /// `width` et `height` donnent la taille réelle. Rien si le moteur ne connaît pas ce nom ou n'affiche pas l'élément.
    pub fn style(&self, n: Node, name: &str) -> Option<String> {
        self.styles(n, &[name]).pop()?
    }
    /// Plusieurs valeurs d'un coup, plus vite qu'une à une.
    pub fn styles(&self, n: Node, names: &[&str]) -> Vec<Option<String>> {
        let Some(st) = self.styled(n) else { return vec![None; names.len()] };
        let f = self.view.as_ref().and_then(|v| read::find(&v.frag, n));
        // La taille minimale automatique ne vaut que dans un flex ou une grille
        let item = self.dom.parent(n).and_then(|p| self.styled(p)).is_some_and(|p| p.display.is_flex() || p.display.is_grid());
        names.iter().map(|x| read::value(st, f.as_deref(), x).map(|v| if !item && v == "auto" && matches!(*x, "min-width" | "min-height") { "0px".into() } else { v })).collect()
    }
    /// HTML d'un nœud, balise comprise.
    pub fn html(&self, n: Node) -> String {
        let mut s = String::new();
        self.dom.html(n, &mut s);
        s
    }

    // ------------------------------------------------------------ modifications
    // Chacune change le document tout de suite ; `update` recalcule la page.
    fn tag(&self, n: Node) -> &str {
        self.dom.name(n)
    }
    /// Une feuille de style, une adresse de base : tout en dépend.
    fn global(&self, n: Node) -> bool {
        let mut g = false;
        self.dom.walk_tree(n, &mut |x| g |= matches!(self.tag(x), "style" | "link" | "base" | "meta" | "script"));
        g || matches!(self.dom.nodes[n].kind, NK::ProcessingInstruction(_)) || self.dom.ups(n).any(|x| matches!(self.tag(x), "style" | "head"))
    }
    /// Un champ de formulaire peut changer l'état des autres, du groupe et du formulaire.
    fn field(&self, n: Node) -> bool {
        let mut g = false;
        self.dom.walk_tree(n, &mut |x| g |= matches!(self.tag(x), "input" | "button" | "select" | "option" | "optgroup" | "textarea" | "fieldset" | "form" | "summary" | "legend"));
        g
    }
    /// Note ce qu'une modification de `n` peut changer. `kids` : sa place ou son contenu, `attr` : un attribut.
    fn touch(&mut self, n: Node, attr: Option<&str>) {
        self.edits.any = true;
        if self.edits.all {
            return;
        }
        let root = self.dom.root();
        let special = |d: &Dom, x: Node| d.attr(x, "dir").is_some_and(|v| v.eq_ignore_ascii_case("auto")) || d.name(x) == "bdi";
        let text = attr.is_none() && self.dom.elem(n).is_none();
        if Some(n) == root || self.global(n) || !self.dom.shadow.is_empty() || self.view.is_none() || (attr == Some("id") && self.url.contains('#')) {
            self.edits.all = true;
            return;
        }
        let Some(v) = self.view.as_ref().filter(|v| v.carry.is_some()) else { return self.edits.all = true };
        let r = v._c.reach();
        let (all, kin, named) = (r.all, r.kin, attr.is_some_and(|a| r.attrs.iter().any(|x| x.eq_ignore_ascii_case(a))));
        let parent = self.dom.parent(n).filter(|p| self.dom.elem(*p).is_some());
        if attr == Some("id") || self.dom.ups(n).any(|x| self.dom.elem(x).is_some_and(|e| e.ns == Ns::Svg)) {
            self.edits.whole = true
        }
        if let Some(b) = self.dom.ups(n).find(|&x| special(&self.dom, x)) {
            if Some(b) == root {
                self.edits.all = true
            }
            self.edits.deep.push(b)
        }
        if attr == Some("style") && !named {
            self.edits.own.push(n)
        } else if all || self.field(n) {
            self.edits.deep.extend(root)
        } else if kin {
            // Les frères, et ceux du parent s'il devient vide
            self.edits.deep.extend(parent.and_then(|p| self.dom.parent(p)).filter(|p| self.dom.elem(*p).is_some()).or(parent).or(root))
        } else if !text {
            self.edits.deep.push(n)
        }
        if let Some(d) = parent.filter(|p| self.tag(*p) == "details") {
            self.edits.deep.push(d)
        }
        self.edits.boxes.push(n);
        self.edits.boxes.extend(parent);
        // Dans une formule, un signe s'étire selon ses voisins, et leur rang fixe la taille du texte : elle se refait en entier
        if let Some(f) = self.dom.ups(n).filter(|&x| self.dom.elem(x).is_some_and(|e| e.ns == Ns::MathMl)).last() {
            self.dom.walk_tree(f, &mut |x| self.edits.boxes.push(x));
            self.edits.deep.push(f)
        }
        // Les graduations d'une réglette viennent d'une liste placée ailleurs
        if self.dom.ups(n).any(|x| self.tag(x) == "datalist") || attr.is_some_and(|a| a == "id" || a == "list") {
            let l: Vec<Node> = (0..self.dom.nodes.len()).filter(|&x| self.tag(x) == "input" && self.dom.attr(x, "list").is_some()).collect();
            self.edits.boxes.extend(&l);
            self.edits.seen.extend(l)
        }
        if text {
            // Un texte se reconnaît à ses lettres ; dans un champ, c'est le champ qui le dessine
            let f = self.dom.ups(n).skip(1).find(|&x| matches!(self.tag(x), "textarea" | "select" | "button" | "object" | "iframe" | "video"));
            self.edits.seen.extend(f)
        } else if attr != Some("style") {
            self.edits.seen.push(n)
        }
    }
    fn dom_mut(&mut self) -> &mut Dom {
        Rc::make_mut(&mut self.dom)
    }
    pub fn set_attr(&mut self, n: Node, name: &str, value: &str) {
        self.attribute(n, name, Some(value))
    }
    pub fn remove_attr(&mut self, n: Node, name: &str) {
        self.attribute(n, name, None)
    }
    fn attribute(&mut self, n: Node, name: &str, value: Option<&str>) {
        let Some(e) = self.dom.elem(n) else { return };
        if e.attr(name) == value {
            return;
        }
        // Première unité de conteneur de la page
        if name == "style" && value.is_some_and(crate::cascade::cq_units) && self.view.as_ref().is_some_and(|v| !v._c.has_container) {
            self.edits.all = true
        }
        // Avant et après : un sélecteur peut dépendre de l'ancienne valeur
        self.touch(n, Some(name));
        if let NK::Element(e) = &mut self.dom_mut().nodes[n].kind {
            match (e.attrs.iter().position(|a| a.0 == name), value) {
                (Some(i), Some(v)) => e.attrs[i].1 = v.into(),
                (Some(i), None) => {
                    e.attrs.remove(i);
                }
                (None, Some(v)) => e.attrs.push((name.into(), v.into())),
                _ => {}
            }
        }
        self.touch(n, Some(name))
    }
    /// Pose une propriété dans l'attribut `style` ; une valeur vide la retire.
    pub fn set_style(&mut self, n: Node, name: &str, value: &str) {
        let old = self.dom.attr(n, "style").unwrap_or("").to_string();
        let mut o = String::new();
        let mut done = value.trim().is_empty();
        for d in declarations(&old) {
            let same = d.split(':').next().is_some_and(|k| k.trim().eq_ignore_ascii_case(name));
            let d = if !same {
                d.trim().to_string()
            } else if done {
                continue;
            } else {
                done = true;
                format!("{name}: {}", value.trim())
            };
            if !d.is_empty() {
                if !o.is_empty() {
                    o.push_str("; ")
                }
                o.push_str(&d)
            }
        }
        if !done {
            if !o.is_empty() {
                o.push_str("; ")
            }
            o.push_str(&format!("{name}: {}", value.trim()))
        }
        self.attribute(n, "style", (!o.is_empty()).then_some(o.as_str()))
    }
    /// Change un texte ; sur un élément, remplace tout son contenu.
    pub fn set_text(&mut self, n: Node, text: &str) {
        if let NK::Text(t) = &self.dom.nodes[n].kind {
            if t == text {
                return;
            }
            if let NK::Text(t) = &mut self.dom_mut().nodes[n].kind {
                *t = text.into()
            }
            return self.touch(n, None);
        }
        if self.dom.elem(n).is_none() {
            return;
        }
        if let [c] = self.dom.nodes[n].children[..] {
            if matches!(self.dom.nodes[c].kind, NK::Text(_)) {
                return self.set_text(c, text);
            }
        }
        for c in self.dom.nodes[n].children.clone() {
            self.remove(c)
        }
        if !text.is_empty() {
            let d = self.dom_mut();
            let c = d.push(NK::Text(text.into()));
            d.append(n, c);
            self.touch(c, None)
        }
    }
    /// Ajoute du HTML dans `parent`, avant `before` ou à la fin. Rend les nœuds créés.
    pub fn insert_html(&mut self, parent: Node, before: Option<Node>, html: &str) -> Vec<Node> {
        let wrap = match (self.tag(parent), self.dom.elem(parent).map(|e| e.ns)) {
            (_, Some(Ns::Svg)) if self.tag(parent) != "foreignObject" => "<svg>",
            ("table", _) => "<table>",
            ("tbody" | "thead" | "tfoot", _) => "<table><tbody>",
            ("tr", _) => "<table><tbody><tr>",
            ("colgroup", _) => "<table><colgroup>",
            ("select", _) => "<select>",
            _ => "<body>",
        };
        let d = parse_html(&format!("<!DOCTYPE html>{wrap}{html}"));
        let last = wrap.rsplit('<').next().unwrap_or("").trim_end_matches('>');
        let mut at = None;
        d.walk_tree(0, &mut |x| {
            if at.is_none() && d.name(x) == last {
                at = Some(x)
            }
        });
        let Some(at) = at else { return vec![] };
        let mut o = vec![];
        for &c in &d.nodes[at].children {
            o.push(self.dom_mut().graft(&d, c, parent, before))
        }
        for &c in &o {
            self.touch(c, None)
        }
        o
    }
    /// Retire un nœud et son contenu.
    pub fn remove(&mut self, n: Node) {
        if self.dom.parent(n).is_none() {
            return;
        }
        self.touch(n, None);
        self.edits.deep.retain(|x| *x != n);
        self.edits.boxes.retain(|x| *x != n);
        self.dom_mut().detach(n)
    }
    /// Déplace un nœud dans `parent`, avant `before` ou à la fin.
    pub fn move_to(&mut self, n: Node, parent: Node, before: Option<Node>) {
        if before == Some(n) || self.dom.ups(parent).any(|x| x == n) {
            return;
        }
        self.touch(n, None);
        let d = self.dom_mut();
        match before {
            Some(b) => d.insert_before(parent, n, b),
            None => d.append(parent, n),
        }
        if self.dom.elem(n).is_some() {
            self.edits.deep.push(n);
            self.edits.moved.push(n)
        }
        self.touch(n, None)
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
        self.paint_to(None, x, y, w, h, scale, px)
    }
    /// Les trous réellement ouverts par `-kalka-hole`, dans l'ordre du document.
    pub fn holes(&self) -> &[Trou] {
        &self.holes
    }
    /// Comme `paint`, arrêté juste avant le fond de cet élément : ce qui se voit derrière lui.
    #[allow(clippy::too_many_arguments)]
    pub fn paint_under(&self, n: Node, x: i32, y: i32, w: u32, h: u32, scale: f32, px: &mut [u8]) {
        self.paint_to(Some(n), x, y, w, h, scale, px)
    }
    #[allow(clippy::too_many_arguments)]
    fn paint_to(&self, until: Option<Node>, x: i32, y: i32, w: u32, h: u32, scale: f32, px: &mut [u8]) {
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
        p.stop_at(until);
        let k = 1.0 / scale;
        p.zone.set(Some(Rect::new(r[0] as f32 * k, r[1] as f32 * k, (r[2] - r[0]) as f32 * k, (r[3] - r[1]) as f32 * k)));
        p.warm(&v.frag, scale);
        p.page(&mut l, &v.frag, 0.0, 0.0, &H::sc(scale, scale), &Clip { r, m: None });
        p.zone.set(None);
        p.stop_at(None);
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
/// Déclarations d'un attribut `style`, sans couper dans une chaîne ou des parenthèses.
fn declarations(s: &str) -> Vec<&str> {
    let (mut o, mut from, mut deep, mut quote) = (vec![], 0, 0, None);
    let mut it = s.char_indices();
    while let Some((i, c)) = it.next() {
        match (quote, c) {
            (_, '\\') => {
                it.next();
            }
            (Some(q), c) if q == c => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(' | '[' | '{') => deep += 1,
            (None, ')' | ']' | '}') => deep -= 1,
            (None, ';') if deep <= 0 => {
                o.push(&s[from..i]);
                from = i + 1
            }
            _ => {}
        }
    }
    o.push(&s[from..]);
    o
}
/// Bandes couvertes par un seul des deux rectangles.
fn differ(a: &Rect, b: &Rect) -> Vec<Rect> {
    if a.empty() || b.empty() || !a.meets(b) {
        return vec![*a, *b];
    }
    let (i, u) = (a.inter(b), a.union(b));
    [Rect::new(u.x, u.y, u.w, i.y - u.y), Rect::new(u.x, i.b(), u.w, u.b() - i.b()), Rect::new(u.x, u.y, i.x - u.x, u.h), Rect::new(i.r(), u.y, u.r() - i.r(), u.h)].into_iter().filter(|r| r.w > 0.0 && r.h > 0.0).map(|r| r.grow(5.0)).collect()
}
/// Zones à repeindre, réunies quand elles se touchent ou deviennent nombreuses.
struct Zones(Vec<Rect>);
impl Zones {
    fn add(&mut self, r: Rect) {
        if r.empty() || self.0.iter().any(|z| z.has(&r)) {
            return;
        }
        let mut r = r;
        while let Some(i) = self.0.iter().position(|z| z.meets(&r)) {
            r = r.union(&self.0.swap_remove(i))
        }
        self.0.push(r);
        if self.0.len() > 24 {
            // Réunit les deux dont l'union gaspille le moins
            let v = &self.0;
            let area = |r: &Rect| r.w * r.h;
            let mut best = (f32::MAX, 0, 1);
            for i in 0..v.len() {
                for j in i + 1..v.len() {
                    let w = area(&v[i].union(&v[j])) - area(&v[i]) - area(&v[j]);
                    if w < best.0 {
                        best = (w, i, j)
                    }
                }
            }
            let b = self.0.swap_remove(best.2);
            let a = self.0.swap_remove(best.1);
            self.add(a.union(&b))
        }
    }
}
