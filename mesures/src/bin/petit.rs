//! `petit page.html échelle fois` : peint une page réduite, pour les mesures.
#[global_allocator]
static A: mimalloc::MiMalloc = mimalloc::MiMalloc;
fn main() {
    std::thread::Builder::new().stack_size(1 << 30).spawn(|| {
        let a: Vec<String> = std::env::args().skip(1).collect();
        let html = std::fs::read_to_string(&a[0]).unwrap();
        let e = kalka_engine::Engine::new(|_| None);
        let p = kalka_engine::Page::open(&e, &html, "file:///p.html", 1440.0, 900.0);
        let z: f32 = a[1].parse().unwrap();
        let k = (4000.0 * z).min(1024.0) as u32;
        let mut px = vec![0; (k * k * 4) as usize];
        for _ in 0..a[2].parse().unwrap() {
            p.paint(0, 0, k, k, z, &mut px)
        }
        if let Some(o) = a.get(3) {
            image::save_buffer(o, &px, k, k, image::ColorType::Rgba8).unwrap()
        }
    }).unwrap().join().unwrap()
}
