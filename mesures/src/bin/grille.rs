//! `grille éléments [couleur|texte|taille] [fois]` : durée médiane d'un petit changement dans une grande grille.
#[global_allocator]
static A: mimalloc::MiMalloc = mimalloc::MiMalloc;
fn main() {
    std::thread::Builder::new().stack_size(1 << 30).spawn(|| {
        let a: Vec<String> = std::env::args().skip(1).collect();
        let n: usize = a[0].parse().unwrap();
        let k = a.get(1).map_or("couleur", |s| s);
        let f: usize = a.get(2).map_or(15, |s| s.parse().unwrap());
        let mut h = String::from("<!doctype html><style>body{margin:0;font:14px sans-serif}.g{display:grid;grid-template-columns:repeat(8,1fr);gap:8px;padding:8px}.c{border:1px solid #ddd;border-radius:6px;padding:8px}.t{font-weight:600}.d{color:#666}</style><div class=g>");
        for i in 0..n / 5 {
            h += &format!("<div class=c><div class=t>Carte {i}</div><div class=d>Un texte <b>court</b></div><span>{}</span></div>", i * 7 % 100)
        }
        h += "</div>";
        let e = kalka_engine::Engine::new(|_| None);
        let t = std::time::Instant::now();
        let mut p = kalka_engine::Page::open(&e, &h, "file:///p.html", 1280.0, 800.0);
        let o = t.elapsed().as_secs_f64() * 1e3;
        let l = p.query_all(".t");
        let mut v = vec![];
        for i in 0..f {
            let x = l[10 + i];
            let t = std::time::Instant::now();
            match k {
                "couleur" => p.set_style(x, "color", ["red", "blue"][i % 2]),
                "texte" => p.set_text(x, &format!("Autre {i}")),
                _ => p.set_style(x, "padding-top", ["3px", "9px"][i % 2]),
            }
            p.update();
            v.push(t.elapsed().as_secs_f64() * 1e3)
        }
        v.sort_by(f64::total_cmp);
        println!("{n} éléments, ouvrir {o:.0} ms, {k} {:.2} ms", v[v.len() / 2])
    }).unwrap().join().unwrap()
}
