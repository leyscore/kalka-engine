//! `places page.html [largeur]` : place à l'écran de chaque élément qui a un id.
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let e = moteur::Engine::new(|u| std::fs::read(u.strip_prefix("file://")?).ok());
    let w = a.get(1).and_then(|w| w.parse().ok()).unwrap_or(900.0);
    let p = moteur::Page::open(&e, &std::fs::read_to_string(&a[0]).unwrap(), &format!("file://{}", a[0]), w, 600.0);
    for n in p.query_all("[id]") {
        let mut r = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for b in p.boxes().filter(|b| b.node == n && b.kind == moteur::Kind::Element) {
            let (m, [x, y, w, h]) = (b.matrix, b.rect);
            for (x, y) in [(x, y), (x + w, y), (x, y + h), (x + w, y + h)] {
                let k = m[6] * x + m[7] * y + m[8];
                let q = [(m[0] * x + m[1] * y + m[2]) / k, (m[3] * x + m[4] * y + m[5]) / k];
                r = [r[0].min(q[0]), r[1].min(q[1]), r[2].max(q[0]), r[3].max(q[1])]
            }
        }
        if r[0] < f32::MAX {
            println!("{} {:.2} {:.2} {:.2} {:.2}", p.attr(n, "id").unwrap_or_default(), r[0], r[1], r[2] - r[0], r[3] - r[1])
        }
    }
}
