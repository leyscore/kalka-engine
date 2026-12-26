//! Ressources : adresses, lecture de fichiers, images décodées.
use image::{ImageDecoder, ImageFormat};
use std::cell::{OnceCell, RefCell};
use crate::hash::HashMap;
use std::rc::Rc;

/// Rend une adresse absolue à partir d'une base.
pub fn join(base: &str, u: &str) -> String {
    let u = u.trim();
    if u.is_empty() {
        return base.split('#').next().unwrap_or("").to_string();
    }
    let sch = u.find(':').filter(|&i| i > 1 && u[..i].chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)));
    if sch.is_some() || base.is_empty() {
        return u.to_string();
    }
    let b = base.split(['?', '#']).next().unwrap_or("");
    if u.starts_with('#') {
        return format!("{}{u}", base.split('#').next().unwrap_or(""));
    }
    let after = b.find("://").map(|i| i + 3).unwrap_or(0);
    let root = b[after..].find('/').map(|i| i + after).unwrap_or(b.len());
    if let Some(r) = u.strip_prefix("//") {
        return format!("{}{r}", &b[..after]);
    }
    if u.starts_with('?') {
        return format!("{b}{u}");
    }
    let (p, tail) = match u.find(['?', '#']) {
        Some(i) => (&u[..i], &u[i..]),
        None => (u, ""),
    };
    let full = if p.starts_with('/') { p.to_string() } else { format!("{}{p}", &b[root..b.rfind('/').map(|i| i + 1).unwrap_or(b.len()).max(root)]) };
    let mut out: Vec<&str> = vec![];
    let segs: Vec<&str> = full.split('/').collect();
    let n = segs.len();
    for (i, s) in segs.iter().enumerate() {
        match *s {
            "." => {
                if i == n - 1 {
                    out.push("")
                }
            }
            ".." => {
                if out.len() > 1 {
                    out.pop();
                }
                if i == n - 1 {
                    out.push("")
                }
            }
            s => out.push(s),
        }
    }
    let mut s = out.join("/");
    if !s.starts_with('/') {
        s.insert(0, '/')
    }
    format!("{}{s}{tail}", &b[..root])
}

pub fn pct_decode(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut o = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() + 0 {
            if let Some(v) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                o.push(v);
                i += 3;
                continue;
            }
        }
        o.push(b[i]);
        i += 1
    }
    o
}

/// Contenu et type d'une adresse « data: ».
fn inline(r: &str) -> Option<(Vec<u8>, String)> {
    {
        let (h, d) = r.split_once(',')?;
        let mime = h.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
        let raw = pct_decode(d);
        let data = if h.to_ascii_lowercase().trim_end().ends_with(";base64") {
            use base64::Engine;
            let c: Vec<u8> = raw.into_iter().filter(|c| !c.is_ascii_whitespace() && *c != b'=').collect();
            base64::engine::general_purpose::GeneralPurpose::new(
                &base64::alphabet::STANDARD,
                base64::engine::GeneralPurposeConfig::new().with_decode_padding_mode(base64::engine::DecodePaddingMode::Indifferent).with_decode_allow_trailing_bits(true),
            )
            .decode(c)
            .ok()?
        } else {
            raw
        };
        Some((data, mime))
    }
}
/// Lit un fichier du disque : pour la ligne de commande seulement.
pub fn read_file(url: &str) -> Option<Vec<u8>> {
    let p = url.split(['?', '#']).next()?.strip_prefix("file://")?;
    let p = String::from_utf8(pct_decode(p)).ok()?;
    #[cfg(windows)]
    let p = p.trim_start_matches('/').to_string();
    std::fs::read(&p).ok()
}
/// Type annoncé par l'extension d'une adresse.
fn mime_of(url: &str) -> &'static str {
    let p = url.split(['?', '#']).next().unwrap_or("");
    match p.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "svg" => "image/svg+xml",
        "xht" | "xhtml" => "application/xhtml+xml",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "txt" => "text/plain",
        _ => "",
    }
}

pub struct Bitmap {
    pub w: u32,
    pub h: u32,
    /// RGBA prémultiplié, et si tout est opaque
    raw: OnceCell<(Vec<u8>, bool)>,
    /// Fichier à décoder au premier dessin
    file: Option<Vec<u8>>,
    /// Niveaux réduits de moitié en moitié, puis images ramenées à la taille d'un niveau (voir `fit`)
    mips: RefCell<(Vec<Rc<Bitmap>>, Vec<(usize, Rc<Bitmap>)>)>,
}
impl Bitmap {
    pub fn new(w: u32, h: u32, px: Vec<u8>) -> Bitmap {
        let opaque = px.chunks_exact(4).all(|p| p[3] == 255);
        Bitmap { w, h, raw: OnceCell::from((px, opaque)), file: None, mips: RefCell::default() }
    }
    fn all(&self) -> &(Vec<u8>, bool) {
        self.raw.get_or_init(|| {
            let b = self.file.as_ref().and_then(|d| decode(d)).filter(|b| b.w == self.w && b.h == self.h);
            b.and_then(|b| b.raw.into_inner()).unwrap_or_else(|| (vec![0; self.w as usize * self.h as usize * 4], false))
        })
    }
    /// Le fichier qui attend encore d'être décodé.
    fn waiting(&self) -> Option<&[u8]> {
        self.file.as_deref().filter(|_| self.raw.get().is_none())
    }
    /// Décode plusieurs images à la fois, une par cœur.
    pub fn warm(v: &[Rc<Bitmap>]) {
        let files: Vec<&[u8]> = v.iter().filter_map(|b| b.waiting()).collect();
        let n = std::thread::available_parallelism().map_or(1, |n| n.get()).min(files.len()).min(8);
        if n < 2 {
            return;
        }
        let next = std::sync::atomic::AtomicUsize::new(0);
        let done = std::sync::Mutex::new(vec![]);
        std::thread::scope(|s| {
            for _ in 0..n {
                s.spawn(|| loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(f) = files.get(i) else { break };
                    let r = decode(f).and_then(|b| Some((b.w, b.h, b.raw.into_inner()?)));
                    done.lock().unwrap().push((f.as_ptr() as usize, r))
                });
            }
        });
        for (at, r) in done.into_inner().unwrap() {
            let Some((w, h, raw)) = r else { continue };
            if let Some(b) = v.iter().find(|b| b.waiting().is_some_and(|f| f.as_ptr() as usize == at) && b.w == w && b.h == h) {
                let _ = b.raw.set(raw);
            }
        }
    }
    pub fn px(&self) -> &[u8] {
        &self.all().0
    }
    pub fn opaque(&self) -> bool {
        self.all().1
    }
    /// Image à lire pour un dessin de `sx` × `sy` pixels par texel : la plus petite moitié de moitié qui reste au moins
    /// aussi grande que le dessin dans les deux sens. Une taille impaire est arrondie au-dessus, comme dans Chromium.
    pub fn fit(self: &Rc<Self>, sx: f32, sy: f32) -> Rc<Bitmap> {
        let want = |n: u32, s: f32| (n as f32 * s).round().max(1.0);
        let (tw, th) = (want(self.w, sx), want(self.h, sy));
        if !(tw * 2.0 <= self.w as f32 + 1.0 && th * 2.0 <= self.h as f32 + 1.0) {
            return self.clone();
        }
        let at = |n: u32, l: usize| n.div_ceil(1 << l);
        let l = (1..16).take_while(|&l| (at(self.w, l) as f32) >= tw && (at(self.h, l) as f32) >= th).last().unwrap_or(0);
        let l = l.min(32 - self.w.max(self.h).leading_zeros() as usize);
        let (w, h) = (at(self.w, l), at(self.h, l));
        if l == 0 || (w, h) == (self.w, self.h) {
            return self.clone();
        }
        if let Some(b) = self.mips.borrow().1.iter().find(|x| x.0 == l) {
            return b.1.clone();
        }
        // Le niveau de départ garde plus de détails que l'arrivée quand la division ne tombe pas juste
        let s = (w as f32 / self.w as f32 * (h as f32 / self.h as f32)).sqrt();
        let from = self.mip((-s.log2()).floor().max(0.0) as usize);
        let b = if (from.w, from.h) == (w, h) { from } else { Rc::new(from.stretched(w, h)) };
        self.mips.borrow_mut().1.push((l, b.clone()));
        b
    }
    /// L'image à une autre taille, chaque pixel lissé entre ses quatre voisins.
    fn stretched(&self, w: u32, h: u32) -> Bitmap {
        let axis = |n: u32, of: u32| -> Vec<(usize, usize, f32)> {
            (0..n)
                .map(|i| {
                    let u = (i as f32 + 0.5) * of as f32 / n as f32 - 0.5;
                    let c = |v: f32| v.clamp(0.0, (of - 1) as f32) as usize;
                    (c(u.floor()), c(u.floor() + 1.0), u - u.floor())
                })
                .collect()
        };
        let (xs, ys) = (axis(w, self.w), axis(h, self.h));
        let from = self.px().as_chunks::<4>().0;
        let mut px = Vec::with_capacity((w * h * 4) as usize);
        for &(y0, y1, ty) in &ys {
            let row = |y: usize| &from[y * self.w as usize..][..self.w as usize];
            let (a, b) = (row(y0), row(y1));
            for &(x0, x1, tx) in &xs {
                px.extend(crate::tile::smooth(a[x0], a[x1], b[x0], b[x1], tx, ty))
            }
        }
        Bitmap { w, h, raw: OnceCell::from((px, self.opaque())), file: None, mips: RefCell::default() }
    }
    /// Niveau réduit n (moitié à chaque fois).
    pub fn mip(self: &Rc<Self>, n: usize) -> Rc<Bitmap> {
        if n == 0 {
            return self.clone();
        }
        let m = &mut self.mips.borrow_mut().0;
        while m.len() < n {
            let src = m.last().unwrap_or(self).clone();
            if src.w == 1 && src.h == 1 {
                m.push(src);
                continue;
            }
            let (w, h) = ((src.w / 2).max(1), (src.h / 2).max(1));
            let mut px = vec![0u8; (w * h * 4) as usize];
            let from = src.px();
            if src.w % 2 == 0 && src.h % 2 == 0 {
                // Le cas courant : la moyenne de quatre pixels
                let row = src.w as usize * 4;
                for (o, s) in px.chunks_exact_mut(w as usize * 4).zip(from.chunks_exact(row * 2)) {
                    let (a, b) = s.split_at(row);
                    for ((o, a), b) in o.as_chunks_mut::<4>().0.iter_mut().zip(a.as_chunks::<8>().0).zip(b.as_chunks::<8>().0) {
                        *o = std::array::from_fn(|c| ((a[c] as u32 + a[c + 4] as u32 + b[c] as u32 + b[c + 4] as u32) / 4) as u8)
                    }
                }
                m.push(Rc::new(Bitmap { w, h, raw: OnceCell::from((px, src.opaque())), file: None, mips: RefCell::default() }));
                continue;
            }
            for y in 0..h {
                for x in 0..w {
                    // Un filtre boîte ; les tailles impaires pèsent trois pixels
                    let (xs, ys) = (span(x, src.w, w), span(y, src.h, h));
                    let mut s = [0u32; 4];
                    let mut tw = 0;
                    for &(yy, wy) in &ys {
                        for &(xx, wx) in &xs {
                            let k = wy * wx;
                            if k == 0 {
                                continue;
                            }
                            tw += k;
                            let i = ((yy * src.w + xx) * 4) as usize;
                            for c in 0..4 {
                                s[c] += from[i + c] as u32 * k
                            }
                        }
                    }
                    let i = ((y * w + x) * 4) as usize;
                    for c in 0..4 {
                        px[i + c] = (s[c] / tw) as u8
                    }
                }
            }
            m.push(Rc::new(Bitmap { w, h, raw: OnceCell::from((px, src.opaque())), file: None, mips: RefCell::default() }))
        }
        m[n - 1].clone()
    }
}
fn span(x: u32, s: u32, d: u32) -> [(u32, u32); 3] {
    if s == 1 {
        [(0, 1), (0, 0), (0, 0)]
    } else if s % 2 == 0 || d == 0 {
        [(x * 2, 1), (x * 2 + 1, 1), (0, 0)]
    } else {
        [(x * 2, 1), (x * 2 + 1, 2), ((x * 2 + 2).min(s - 1), 1)]
    }
}

pub enum Image {
    Bitmap(Rc<Bitmap>),
    Svg(Rc<crate::svg::Doc>),
}

/// Rotation écrite dans l'image (EXIF).
fn exif(d: &[u8], f: Option<ImageFormat>) -> u8 {
    let t = match f {
        Some(ImageFormat::Jpeg) => d.windows(6).take(65536).position(|w| w == b"Exif\0\0").map(|p| &d[p + 6..]),
        // Morceaux : taille, nom, contenu (et contrôle)
        Some(ImageFormat::Png) => {
            let mut i = 8;
            loop {
                let Some(h) = d.get(i..i + 8) else { break None };
                if &h[4..] == b"eXIf" {
                    break Some(&d[i + 8..]);
                }
                i += 12 + u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as usize
            }
        }
        Some(ImageFormat::WebP) => {
            let mut i = 12;
            loop {
                let Some(h) = d.get(i..i + 8) else { break None };
                if &h[..4] == b"EXIF" {
                    let t = &d[i + 8..];
                    break Some(t.strip_prefix(b"Exif\0\0").unwrap_or(t));
                }
                let n = u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as usize;
                i += 8 + n + n % 2
            }
        }
        _ => None,
    };
    let Some(t) = t else { return 1 };
    if t.len() < 14 {
        return 1;
    }
    let le = t[0] == b'I';
    let r16 = |i: usize| t.get(i..i + 2).map(|b| if le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) }).unwrap_or(0);
    let r32 = |i: usize| t.get(i..i + 4).map(|b| if le { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) }).unwrap_or(0);
    let o = r32(4) as usize;
    for k in 0..r16(o) as usize {
        let e = o + 2 + k * 12;
        if r16(e) == 0x112 {
            return r16(e + 8) as u8;
        }
    }
    1
}

pub fn premul(px: &mut [u8]) {
    for p in px.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a < 255 {
            for c in &mut p[..3] {
                let v = *c as u32 * a + 128;
                *c = ((v + (v >> 8)) >> 8) as u8
            }
        }
    }
}

pub fn decode(d: &[u8]) -> Option<Bitmap> {
    if crate::avif::is_avif(d) {
        return crate::avif::decode(d);
    }
    let r = image::ImageReader::new(std::io::Cursor::new(d)).with_guessed_format().ok()?;
    let turn = exif(d, r.format());
    let mut r = r.into_decoder().ok()?;
    let icc = r.icc_profile().ok().flatten();
    let mut i = image::DynamicImage::from_decoder(r).ok()?;
    if turn > 1 {
        i = match turn {
            2 => i.fliph(),
            3 => i.rotate180(),
            4 => i.flipv(),
            5 => i.rotate90().fliph(),
            6 => i.rotate90(),
            7 => i.rotate270().fliph(),
            8 => i.rotate270(),
            _ => i,
        }
    }
    let i = i.into_rgba8();
    let (w, h) = i.dimensions();
    let mut px = i.into_raw();
    if let Some(p) = icc {
        crate::icc::apply(&p, &mut px)
    }
    premul(&mut px);
    Some(Bitmap::new(w, h, px))
}
/// Image dont seule la taille est lue ; les pixels attendent le premier dessin.
fn later(d: Vec<u8>) -> Option<Bitmap> {
    let (w, h) = if crate::avif::is_avif(&d) {
        crate::avif::size(&d)?
    } else {
        let r = image::ImageReader::new(std::io::Cursor::new(&d)).with_guessed_format().ok()?;
        let turned = exif(&d, r.format()) >= 5;
        let (w, h) = r.into_dimensions().ok()?;
        if turned { (h, w) } else { (w, h) }
    };
    // Petite, elle coûte moins à décoder qu'à garder
    if d.len() < 8192 && w as u64 * h as u64 <= 128 * 128 {
        return decode(&d);
    }
    Some(Bitmap { w, h, raw: OnceCell::new(), file: Some(d), mips: RefCell::default() })
}

/// Donne le contenu d'une adresse. Le moteur ne lit rien par lui-même.
pub type Loader = Box<dyn Fn(&str) -> Option<Vec<u8>>>;

pub struct Res {
    pub images: RefCell<HashMap<String, Option<Rc<Image>>>>,
    load: Loader,
    /// Polices déjà ouvertes, par adresse
    fonts: RefCell<HashMap<String, std::sync::Arc<Vec<u8>>>>,
    /// Contenus reçus après coup
    given: RefCell<HashMap<String, Rc<Vec<u8>>>>,
    /// Adresses demandées sans réponse
    pub missing: RefCell<Vec<String>>,
    /// Avance à chaque contenu reçu
    pub version: std::cell::Cell<u64>,
    /// Seules les adresses data: répondent
    pub shut: std::cell::Cell<bool>,
}
impl Res {
    pub fn new(load: Loader) -> Res {
        Res { images: RefCell::default(), load, fonts: RefCell::default(), given: RefCell::default(), missing: RefCell::default(), version: Default::default(), shut: Default::default() }
    }
    pub fn give(&self, url: &str, d: Vec<u8>) {
        let same = |u: &str| u.trim_end_matches('\0').split('#').next() == url.split('#').next();
        self.images.borrow_mut().retain(|u, _| !same(u));
        self.fonts.borrow_mut().retain(|u, _| !same(u));
        self.version.set(self.version.get() + 1);
        self.given.borrow_mut().insert(url.split('#').next().unwrap().into(), Rc::new(d));
    }
    pub fn has(&self, url: &str) -> bool {
        self.given.borrow().contains_key(url.split('#').next().unwrap())
    }
    fn miss(&self, u: &str) {
        let mut m = self.missing.borrow_mut();
        if !m.iter().any(|x| x == u) {
            m.push(u.into())
        }
    }
    /// Oublie les images et les polices que plus aucune page n'utilise.
    pub fn sweep(&self) {
        self.images.borrow_mut().retain(|_, i| i.as_ref().is_some_and(|i| Rc::strong_count(i) > 1));
        self.fonts.borrow_mut().retain(|_, f| std::sync::Arc::strong_count(f) > 1)
    }
    /// Police prête à lire, ouverte une seule fois par adresse.
    pub fn font(&self, url: &str) -> Option<std::sync::Arc<Vec<u8>>> {
        if let Some(f) = self.fonts.borrow().get(url) {
            return Some(f.clone());
        }
        let f = crate::fonts::unpack(self.fetch(url)?.0)?;
        self.fonts.borrow_mut().insert(url.into(), f.clone());
        Some(f)
    }
    pub fn fetch(&self, url: &str) -> Option<(Vec<u8>, String)> {
        if let Some(r) = url.strip_prefix("data:") {
            return inline(r);
        }
        if self.shut.get() {
            return None;
        }
        let u = url.split('#').next().unwrap();
        let g = self.given.borrow().get(u).map(|d| d.to_vec());
        match g.or_else(|| (self.load)(u)) {
            Some(d) => Some((d, mime_of(u).into())),
            None => {
                self.miss(u);
                None
            }
        }
    }
    /// Reste-t-il au moins deux images à décoder ?
    pub fn cold(&self) -> bool {
        self.images.borrow().values().filter(|i| matches!(i.as_deref(), Some(Image::Bitmap(b)) if b.waiting().is_some())).nth(1).is_some()
    }
    pub fn image(&self, url: &str) -> Option<Rc<Image>> {
        if self.shut.get() && !url.starts_with("data:") {
            return None;
        }
        if let Some(i) = self.images.borrow().get(url) {
            if i.is_none() && !url.starts_with("data:") && !self.has(url) {
                self.miss(url.split('#').next().unwrap())
            }
            return i.clone();
        }
        if let Some(u) = url.strip_suffix('\0') {
            let mut r = self.image(u);
            if let Some(Image::Svg(s)) = r.as_deref() {
                if let Some(d) = s.night() {
                    r = Some(Rc::new(Image::Svg(Rc::new(d))))
                }
            }
            // Une image pas encore arrivée sera redemandée
            if r.is_some() {
                self.images.borrow_mut().insert(url.into(), r.clone());
            }
            return r;
        }
        // Coupe les boucles d'images SVG qui se citent elles-mêmes
        self.images.borrow_mut().insert(url.into(), None);
        let r = self.fetch(url).and_then(|(d, mime)| {
            let head = &d[..d.len().min(1024)];
            let txt = String::from_utf8_lossy(head);
            if mime == "image/svg+xml" || (mime.is_empty() && txt.contains("<svg")) {
                crate::svg::Doc::load(&String::from_utf8_lossy(&d), url).map(|s| Rc::new(Image::Svg(Rc::new(s))))
            } else {
                later(d).map(|b| Rc::new(Image::Bitmap(Rc::new(b))))
            }
        });
        self.images.borrow_mut().insert(url.into(), r.clone());
        r
    }
}

/// Adresse d'une image SVG vue par un élément en thème sombre : marquée d'un caractère nul, elle a sa propre version.
pub fn themed(url: &str, dark: bool) -> std::borrow::Cow<'_, str> {
    if dark && !url.contains('#') && (url.starts_with("data:image/svg") || url.split('?').next().unwrap().ends_with(".svg")) {
        format!("{url}\0").into()
    } else {
        url.into()
    }
}
