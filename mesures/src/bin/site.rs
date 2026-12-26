//! `site dossier hauteur sortie.png places.txt` : page importée (page.html, base.txt, files.tsv, N.bin), image et places des éléments.
#[global_allocator]
static A: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    std::thread::Builder::new().stack_size(1 << 30).spawn(|| {
        let a: Vec<String> = std::env::args().skip(1).collect();
        let read = |f: &str| std::fs::read(format!("{}/{f}", a[0])).unwrap();
        let base = String::from_utf8(read("base.txt")).unwrap();
        let base = base.lines().next().unwrap_or("").to_string();
        let list = String::from_utf8(read("files.tsv")).unwrap();
        let d = a[0].clone();
        let files: std::collections::HashMap<String, String> = list.lines().filter_map(|l| {
            let mut p = l.splitn(3, '\t');
            let (i, _, u) = (p.next()?, p.next()?, p.next()?);
            Some((u.split('#').next().unwrap().to_string(), format!("{d}/{i}.bin")))
        }).collect();
        let e = kalka_engine::Engine::new(move |u| std::fs::read(files.get(u.split('#').next().unwrap())?).ok());
        let t = std::time::Instant::now();
        let (w, h): (u32, u32) = (1440, a[1].parse().unwrap());
        let p = kalka_engine::Page::open(&e, &String::from_utf8_lossy(&read("page.html")), &base, w as f32, 900.0);
        let open = t.elapsed();
        let mut px = vec![0; (w * h * 4) as usize];
        p.paint(0, 0, w, h, 1.0, &mut px);
        println!("ouvrir {:.0} ms, peindre {:.0} ms, {} morceaux, contenu {:?}, {} manquent", open.as_secs_f32() * 1e3, (t.elapsed() - open).as_secs_f32() * 1e3, p.boxes().len(), p.content_size(), p.missing().len());
        let rgb: Vec<u8> = px.chunks_exact(4).flat_map(|p| [0, 1, 2].map(|i| (p[i] as u32 + 255 - p[3] as u32).min(255) as u8)).collect();
        image::save_buffer(&a[2], &rgb, w, h, image::ColorType::Rgb8).unwrap();
        let s: String = p.query_all("body *").into_iter().map(|n| match p.bounds(n) {
            Some(r) => format!("{}\t{:.2}\t{:.2}\t{:.2}\t{:.2}\n", p.name(n), r[0], r[1], r[2], r[3]),
            None => format!("{}\t-\n", p.name(n)),
        }).collect();
        std::fs::write(&a[3], s).unwrap();
        // Styles calculés des propriétés d'un fichier
        if let (Some(names), Some(to)) = (a.get(4), a.get(5)) {
            let names = std::fs::read_to_string(names).unwrap();
            let names: Vec<&str> = names.split_whitespace().collect();
            let s: Vec<String> = p.query_all("body *").into_iter().map(|n| p.styles(n, &names).into_iter().map(|v| v.unwrap_or("?".into()).replace('\n', " ")).collect::<Vec<_>>().join("\t")).collect();
            std::fs::write(to, s.join("\n")).unwrap()
        }
    }).unwrap().join().unwrap()
}
