//! `photos folder.kalka threads disk|memory`: opens each artboard of a document full of photos, paints all of them
//! from afar, then zooms in on one artboard at a time. Gives the times and the peak memory.
#[global_allocator]
static A: mimalloc::MiMalloc = mimalloc::MiMalloc;
fn peak() -> String {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let g = |k: &str| s.lines().find_map(|l| l.strip_prefix(k)).and_then(|l| l.trim().split(' ').next()?.parse::<u64>().ok()).unwrap_or(0) >> 10;
    format!("{} MB, at most {} MB", g("VmRSS:"), g("VmHWM:"))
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
    let (n, disk) = (a[1].parse::<usize>().unwrap(), a[2] == "disk");
    println!("{} artboards, {n} threads", boards.len());
    let (all, dir): (_, &'static str) = (&all, a[0].clone().leak());
    let gate = &std::sync::Barrier::new(n + 1);
    let steps = [(0.03f32, 1, "from afar"), (0.12, 1, "at 12%"), (0.03, 1, "from afar"), (0.5, 8, "at 50%, one in eight"), (2.0, 32, "at 200%, one in 32")];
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
        println!("open: {:.2} s, {}", t.elapsed().as_secs_f32(), peak());
        for (_, _, k) in steps {
            let t = std::time::Instant::now();
            gate.wait();
            gate.wait();
            println!("{k}: {:.2} s, {}", t.elapsed().as_secs_f32(), peak())
        }
    })
}
