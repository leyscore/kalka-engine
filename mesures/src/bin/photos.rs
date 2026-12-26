//! `photos dossier.kalka fils disque|memoire` : ouvre chaque artboard d'un document plein de photos, peint l'ensemble
//! de loin, puis s'approche d'un artboard à la fois. Donne les durées et la mémoire la plus haute.
#[global_allocator]
static A: mimalloc::MiMalloc = mimalloc::MiMalloc;
fn peak() -> String {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let g = |k: &str| s.lines().find_map(|l| l.strip_prefix(k)).and_then(|l| l.trim().split(' ').next()?.parse::<u64>().ok()).unwrap_or(0) >> 10;
    format!("{} Mo, au plus {} Mo", g("VmRSS:"), g("VmHWM:"))
}
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let html = std::fs::read_to_string(format!("{}/pages/big.html", a[0])).unwrap();
    let boards: Vec<String> = html.split('\n').filter(|l| l.starts_with("<div")).map(|l| l.to_string()).collect();
    let mut all = vec![];
    let mut own = vec![];
    for l in html.split('\n') {
        if l.starts_with("<div") {
            own = vec![l.to_string()]
        } else if l.starts_with("<img") {
            own.push(l.to_string())
        }
        if l.ends_with("</div>") {
            own.push("</div>".into());
            all.push(own.concat())
        }
    }
    let (n, disk) = (a[1].parse::<usize>().unwrap(), a[2] == "disque");
    println!("{} artboards, {n} fils", boards.len());
    let (all, dir): (_, &'static str) = (&all, a[0].clone().leak());
    let gate = &std::sync::Barrier::new(n + 1);
    let steps = [(0.03f32, 1, "de loin"), (0.12, 1, "à 12 %"), (0.03, 1, "de loin"), (0.5, 8, "à 50 %, un sur huit"), (2.0, 32, "à 200 %, un sur 32")];
    std::thread::scope(|s| {
        for t in 0..n {
            std::thread::Builder::new().stack_size(1 << 28).spawn_scoped(s, move || {
                let read = move |u: &str| u.strip_prefix("file:///pages/../").or(u.strip_prefix("file:///")).map(|u| format!("{dir}/{u}"));
                let e = if disk { kalka_engine::Engine::with(move |u| kalka_engine::Data::file(read(u)?)) } else { kalka_engine::Engine::new(move |u| std::fs::read(read(u)?).ok()) };
                let p: Vec<_> = all.iter().skip(t).step_by(n).map(|h| kalka_engine::Page::open(&e, h, "file:///pages/big.html", 1200.0, 860.0)).collect();
                gate.wait();
                for (z, every, _) in steps {
                    gate.wait();
                    let (w, h) = ((1200.0 * z) as u32, (860.0 * z) as u32);
                    let mut px = vec![0; (w * h * 4) as usize];
                    for p in p.iter().step_by(every) {
                        p.paint(0, 0, w, h, z, &mut px)
                    }
                    gate.wait();
                }
            }).unwrap();
        }
        let t = std::time::Instant::now();
        gate.wait();
        println!("ouvrir : {:.2} s, {}", t.elapsed().as_secs_f32(), peak());
        for (_, _, k) in steps {
            let t = std::time::Instant::now();
            gate.wait();
            gate.wait();
            println!("{k} : {:.2} s, {}", t.elapsed().as_secs_f32(), peak())
        }
    })
}
