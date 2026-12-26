//! `ouvrir page.html [fois]` : durées médianes pour lire, ouvrir, peindre et libérer une page.
#[global_allocator]
static A: mimalloc::MiMalloc = mimalloc::MiMalloc;
fn main() {
    std::thread::Builder::new().stack_size(1 << 30).spawn(|| {
        let a: Vec<String> = std::env::args().skip(1).collect();
        let n: usize = a.get(1).and_then(|v| v.parse().ok()).unwrap_or(10);
        let html = std::fs::read_to_string(&a[0]).unwrap();
        let load = kalka_engine::disk();
        let e = kalka_engine::Engine::new(move |u| load(u));
        let mut v = [const { vec![] }; 5];
        let mut size = 0;
        for _ in 0..n {
            let t = std::time::Instant::now();
            let p = kalka_engine::Page::open(&e, &html, "file:///p.html", 1440.0, 900.0);
            v[0].push(t.elapsed().as_secs_f64() * 1e3);
            size = p.boxes().len();
            let mut px = vec![0; 1440 * 900 * 4];
            let t = std::time::Instant::now();
            p.paint(0, 0, 1440, 900, 1.0, &mut px);
            v[1].push(t.elapsed().as_secs_f64() * 1e3);
            for (i, z) in if std::env::var("SANS").is_ok() { &[][..] } else { &[(3, 0.5f32), (4, 0.04)][..] } {
                let (i, z) = (*i, *z);
                let k = (4000.0 * z).min(1024.0) as u32;
                let mut px = vec![0; (k * k * 4) as usize];
                let t = std::time::Instant::now();
                p.paint(0, 0, k, k, z, &mut px);
                v[i].push(t.elapsed().as_secs_f64() * 1e3)
            }
            let t = std::time::Instant::now();
            drop(p);
            v[2].push(t.elapsed().as_secs_f64() * 1e3)
        }
        let m = v.map(|mut v| {
            v.sort_by(f64::total_cmp);
            v.get(if std::env::var("MIN").is_ok() { 0 } else { v.len() / 2 }).copied().unwrap_or(0.0)
        });
        println!("{size} morceaux : ouvrir {:.2} ms, peindre {:.2} ms, à 50 % {:.2}, à 4 % {:.2}, libérer {:.2} ms", m[0], m[1], m[3], m[4], m[2])
    }).unwrap().join().unwrap()
}
