//! Profils de couleur ICC posés dans les images : passage vers sRGB des profils à matrice (photos, captures d'écran).
//! Un profil à tables, ou un profil d'imprimante, laisse l'image telle quelle.

/// XYZ (blanc D50) vers sRGB linéaire.
const OUT: [[f32; 3]; 3] = [[3.133_856, -1.616_866_7, -0.490_614_6], [-0.978_768_4, 1.916_141_5, 0.033_454], [0.071_945_3, -0.228_991_4, 1.405_242_7]];

fn u32_at(d: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes(d.get(i..i + 4)?.try_into().ok()?))
}
fn u16_at(d: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_be_bytes(d.get(i..i + 2)?.try_into().ok()?))
}
fn fixed(d: &[u8], i: usize) -> Option<f32> {
    Some(u32_at(d, i)? as i32 as f32 / 65536.0)
}
fn tag<'a>(d: &'a [u8], n: &[u8; 4]) -> Option<&'a [u8]> {
    let k = u32_at(d, 128)?.min(200) as usize;
    let e = (0..k).map(|i| 132 + i * 12).find(|e| d.get(*e..e + 4) == Some(n))?;
    let (o, l) = (u32_at(d, e + 4)? as usize, u32_at(d, e + 8)? as usize);
    d.get(o..o.checked_add(l)?)
}
/// Courbe d'un canal, lue pour les 256 valeurs possibles.
fn curve(t: &[u8]) -> Option<[f32; 256]> {
    let f: Box<dyn Fn(f32) -> f32> = match t.get(..4)? {
        b"curv" => match u32_at(t, 8)? as usize {
            0 => Box::new(|x| x),
            1 => {
                let g = u16_at(t, 12)? as f32 / 256.0;
                Box::new(move |x| x.powf(g))
            }
            n => {
                let v: Vec<f32> = t.get(12..12 + n.checked_mul(2)?)?.chunks_exact(2).map(|b| u16::from_be_bytes([b[0], b[1]]) as f32 / 65535.0).collect();
                Box::new(move |x| {
                    let p = x * (v.len() - 1) as f32;
                    let i = (p as usize).min(v.len() - 2);
                    v[i] + (v[i + 1] - v[i]) * (p - i as f32)
                })
            }
        },
        b"para" => {
            let k = u16_at(t, 8)? as usize;
            let p: Vec<f32> = (0..*[1, 3, 4, 5, 7].get(k)?).map(|i| fixed(t, 12 + i * 4)).collect::<Option<_>>()?;
            let q = |i: usize| p.get(i).copied().unwrap_or(0.0);
            let (g, a, b) = (q(0), if k == 0 { 1.0 } else { q(1) }, q(2));
            // En dessous de `d`, une droite c·x + f ; au-dessus, une puissance décalée de e
            let (c, d, e, f) = match k {
                0 => (0.0, 0.0, 0.0, 0.0),
                1 => (0.0, -b / a, 0.0, 0.0),
                2 => (0.0, -b / a, q(3), q(3)),
                3 => (q(3), q(4), 0.0, 0.0),
                _ => (q(3), q(4), q(5), q(6)),
            };
            Box::new(move |x| if x >= d { (a * x + b).max(0.0).powf(g) + e } else { c * x + f })
        }
        _ => return None,
    };
    Some(std::array::from_fn(|i| f(i as f32 / 255.0).clamp(0.0, 1.0)))
}
fn encode(x: f32) -> f32 {
    if x <= 0.003_130_8 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 }
}

/// Convertit des pixels RVBA non prémultipliés vers sRGB.
pub fn apply(p: &[u8], px: &mut [u8]) {
    convert(p, px);
}
fn convert(p: &[u8], px: &mut [u8]) -> Option<()> {
    if p.get(20..24)? != b"XYZ " {
        return None;
    }
    let gray = match p.get(16..20)? {
        b"RGB " => false,
        b"GRAY" => true,
        _ => return None,
    };
    let (c, m) = if gray {
        ([curve(tag(p, b"kTRC")?)?; 3], [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])
    } else {
        let xyz = |n| {
            let t = tag(p, n)?;
            Some([fixed(t, 8)?, fixed(t, 12)?, fixed(t, 16)?])
        };
        let v = [xyz(b"rXYZ")?, xyz(b"gXYZ")?, xyz(b"bXYZ")?];
        let m: [[f32; 3]; 3] = std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| OUT[i][k] * v[j][k]).sum()));
        ([curve(tag(p, b"rTRC")?)?, curve(tag(p, b"gTRC")?)?, curve(tag(p, b"bTRC")?)?], m)
    };
    let table: Vec<u8> = (0..=4096).map(|i| (encode(i as f32 / 4096.0) * 255.0 + 0.5) as u8).collect();
    let out = |r: u8, g: u8, b: u8| -> [u8; 3] {
        let v = [c[0][r as usize], c[1][g as usize], c[2][b as usize]];
        m.map(|k| {
            let x = (k[0] * v[0] + k[1] * v[1] + k[2] * v[2]).clamp(0.0, 1.0);
            // Les tons très sombres demandent plus que la table
            if x < 0.02 { (encode(x) * 255.0 + 0.5) as u8 } else { table[(x * 4096.0 + 0.5) as usize] }
        })
    };
    // Le profil est sRGB lui-même : rien à faire
    let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 1);
    if [0u8, 32, 64, 128, 192, 255].iter().all(|v| [[*v, 0, 0], [0, *v, 0], [0, 0, *v], [*v, *v, *v]].iter().all(|c| near(out(c[0], c[1], c[2]), *c))) {
        return None;
    }
    let mut last = ([0u8; 3], out(0, 0, 0));
    for q in px.chunks_exact_mut(4) {
        let k = [q[0], q[1], q[2]];
        if k != last.0 {
            last = (k, out(k[0], k[1], k[2]))
        }
        q[..3].copy_from_slice(&last.1)
    }
    Some(())
}
