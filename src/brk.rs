//! Coupure des enfants de flex, de grille et de tableau entre deux colonnes.
use crate::boxes::*;
use crate::layout::*;
use crate::style::*;
use std::rc::Rc;

pub fn forced(b: BreakK) -> bool {
    matches!(b, BreakK::Column | BreakK::Always)
}
/// Position dans sa colonne : 0 = tout en haut.
pub fn within(fr: (f32, f32), y: f32) -> f32 {
    let r = fr.1 + y - col_at(fr, y).1;
    if r < 0.02 { 0.0 } else { r }
}
thread_local! {
    /// Bandes de colonnes de hauteurs différentes : débuts, puis hauteur de toutes les suivantes.
    static BANDS: std::cell::RefCell<Vec<Rc<(Vec<f32>, f32, bool)>>> = const { std::cell::RefCell::new(vec![]) };
}
/// Bande faite de colonnes de ces hauteurs, la dernière se répétant sans fin.
/// Rend la hauteur commune, ou un numéro négatif de bande.
pub fn band(hs: &[f32]) -> f32 {
    band2(hs, true)
}
/// `wait` : un morceau trop haut peut attendre une colonne plus haute.
pub fn band2(hs: &[f32], wait: bool) -> f32 {
    let l = *hs.last().unwrap();
    if hs.iter().all(|h| *h == l) {
        return l.max(1.0);
    }
    let mut v = vec![];
    let mut x = 0.0;
    for h in &hs[..hs.len() - 1] {
        v.push(x);
        x += h.max(1.0)
    }
    v.push(x);
    BANDS.with(|b| {
        let mut b = b.borrow_mut();
        let i = b.iter().rposition(|o| o.0 == v && o.1 == l.max(1.0) && o.2 == wait).unwrap_or_else(|| {
            b.push(Rc::new((v, l.max(1.0), wait)));
            b.len() - 1
        });
        -(i as f32 + 1.0)
    })
}
/// Colonne où tombe la place y : (rang, début dans la bande, hauteur).
pub fn col_at(fr: (f32, f32), y: f32) -> (usize, f32, f32) {
    let p = (fr.1 + y).max(0.0);
    if fr.0 > 0.0 {
        let i = ((p + 0.01) / fr.0).floor();
        return (i as usize, i * fr.0, fr.0);
    }
    BANDS.with(|b| {
        let b = b.borrow()[(-fr.0) as usize - 1].clone();
        let n = b.0.len() - 1;
        let l = b.0[n];
        if p >= l - 0.02 {
            let i = ((p - l + 0.01) / b.1).floor().max(0.0);
            return (n + i as usize, l + i * b.1, b.1);
        }
        let i = b.0.partition_point(|s| *s <= p + 0.02) - 1;
        (i, b.0[i], b.0[i + 1] - b.0[i])
    })
}
/// Une colonne plus haute que celle de y vient-elle après ?
pub fn grows(fr: (f32, f32), y: f32) -> bool {
    fr.0 < 0.0 && {
        let c = col_at(fr, y);
        BANDS.with(|b| {
            let b = b.borrow()[(-fr.0) as usize - 1].clone();
            b.2 && (b.1 > c.2 + 0.02 || b.0.windows(2).any(|w| w[0] > c.1 && w[1] - w[0] > c.2 + 0.02))
        })
    }
}
/// Place prise dans le flux par un morceau insécable plus haut que sa colonne : il en déborde.
pub fn taken(fr: (f32, f32), y: f32, h: f32) -> f32 {
    let c = col_at(fr, y);
    // Ce qui déborde au-dessus de la première colonne n'y prend pas de place
    let up = (-fr.1 - y).max(0.0);
    if within(fr, y) == 0.0 && h > c.2 + up + 0.02 { c.2 + up } else { h }
}
/// Début et hauteur de la colonne de rang i.
pub fn col_n(h: f32, i: usize) -> (f32, f32) {
    if h > 0.0 {
        return (i as f32 * h, h);
    }
    BANDS.with(|b| {
        let b = b.borrow()[(-h) as usize - 1].clone();
        let n = b.0.len() - 1;
        if i >= n { (b.0[n] + (i - n) as f32 * b.1, b.1) } else { (b.0[i], b.0[i + 1] - b.0[i]) }
    })
}
/// Lignes d'un flex, d'après les tailles écrites, dans l'ordre du document.
fn rows(k: &Bx) -> Vec<Vec<B>> {
    let row = matches!(k.st.fdir, FlexDir::Row | FlexDir::RowRev);
    let mv = row == k.st.wm.vertical();
    let px = |s: &Style| match if mv { &s.height } else { &s.width } {
        Size::Len(l) if !l.has_pct() => Some(l.get(0.0)),
        _ => None,
    };
    let max = if k.st.fwrap == FlexWrap::No { f32::MAX } else { match px(&k.st) { Some(m) => m, None => return vec![] } };
    let mut v: Vec<B> = k.kids.iter().filter(|k| !k.oof()).cloned().collect();
    v.sort_by_key(|k| k.st.order);
    let mut lines: Vec<Vec<B>> = vec![];
    let mut x = 0.0;
    for t in v {
        let w = px(&t.st).unwrap_or(0.0);
        if lines.is_empty() || x + w > max + 0.01 {
            lines.push(vec![]);
            x = 0.0
        }
        x += w;
        lines.last_mut().unwrap().push(t)
    }
    lines
}
/// Enfants au bord d'un flex, tels qu'on les voit.
fn rim(k: &Bx, before: bool) -> Vec<B> {
    let mut lines = rows(k);
    if matches!(k.st.fdir, FlexDir::Row | FlexDir::RowRev) {
        let first = before != (k.st.fwrap == FlexWrap::Rev);
        return (if first { lines.into_iter().next() } else { lines.pop() }).unwrap_or_default();
    }
    let first = before != (k.st.fdir == FlexDir::ColRev);
    lines.iter().filter_map(|l| if first { l.first() } else { l.last() }).cloned().collect()
}
/// Enfants de la première ou de la dernière rangée d'une grille remplie dans l'ordre.
fn band_of(k: &Bx, before: bool) -> Vec<B> {
    let v: Vec<B> = k.kids.iter().filter(|k| !k.oof()).cloned().collect();
    let n = k.st.tcols.list.iter().filter(|t| matches!(t, Tl::Track(_))).count().max(1);
    if k.st.gflow_col || k.st.tcols.list.iter().any(|t| matches!(t, Tl::Repeat(..))) || !k.st.areas.is_empty() || v.iter().any(|k| k.st.order != 0 || k.st.gline.iter().any(|l| *l != GridLine::AUTO)) {
        return vec![];
    }
    if before { v.into_iter().take(n).collect() } else { v.chunks(n).last().map(|v| v.to_vec()).unwrap_or_default() }
}
pub fn avoid(b: BreakK) -> bool {
    matches!(b, BreakK::Avoid | BreakK::AvoidCol)
}
/// Coupure demandée au bord d'une boîte, la sienne ou celle de son premier (ou
/// dernier) enfant : (imposée, à éviter).
pub fn edge(k: &Bx, before: bool) -> (bool, bool) {
    let mut k = k;
    let mut r = (false, false);
    for _ in 0..60 {
        let b = if before { k.st.br_before } else { k.st.br_after };
        r = (r.0 || forced(b), r.1 || avoid(b));
        if k.is_repl() || k.st.scrolls() || k.st.contain & (1 | 2) != 0 || k.inline_level() || k.ctl.is_some() || k.has_lines() {
            break;
        }
        let flow = |k: &&B| !k.oof() && !k.floating();
        if k.st.display == Disp::Row {
            // Toutes les cellules touchent les deux bords de la rangée
            return k.kids.iter().filter(flow).map(|c| edge(c, before)).fold(r, |a, b| (a.0 || b.0, a.1 || b.1));
        }
        let multi = k.st.display.is_flex() || k.st.display.is_grid();
        if k.st.display.is_flex() {
            for t in rim(k, before) {
                let b = if before { t.st.br_before } else { t.st.br_after };
                r = (r.0 || forced(b), r.1 || avoid(b))
            }
        }
        if k.st.display.is_grid() {
            for t in band_of(k, before) {
                let b = if before { t.st.br_before } else { t.st.br_after };
                r = (r.0 || forced(b), r.1 || avoid(b))
            }
        }
        let n = if multi {
            let v = k.kids.iter().filter(flow);
            if before { v.min_by_key(|k| k.st.order) } else { v.max_by_key(|k| k.st.order) }
        } else if before {
            k.kids.iter().find(flow)
        } else {
            k.kids.iter().rev().find(flow)
        };
        let Some(n) = n else { break };
        k = n
    }
    r
}
/// Le dernier enfant commence-t-il avant la fin de sa boîte ? Sinon il en déborde, et couper
/// avant lui ne déplacerait pas la suite.
pub fn ends_in(f: &Frag, wm: Wm) -> bool {
    let pos = |k: &Kid| if wm.vertical() { if wm.flipped() { f.w - k.x - k.f.w } else { k.x } } else { k.y };
    let flow = |k: &&Kid| !k.f.st.is_abs() && !matches!(k.f.k, FK::Text(_)) && k.f.bx.as_ref().is_none_or(|b| !b.floating());
    let Some(k) = f.kids.iter().filter(flow).last() else { return true };
    k.f.bs(wm) < 0.02 || pos(k) < f.bs(wm) - 0.02
}
/// Enfant posé : place, coupure à éviter avant, imposée avant, peut se couper avant sa fin.
pub type Seq = (f32, bool, bool, bool);
/// Coupure tombée entre deux boîtes qui doivent rester ensemble : la boîte d'avant
/// laquelle couper à la place, ou (true) dans laquelle couper avant sa fin.
pub fn back(l: &[Seq], fr: (f32, f32)) -> Option<(usize, bool)> {
    let n = l.len() - 1;
    if !l[n].1 || l[n].2 || n == 0 || within(fr, l[n].0) > 0.0 || fr.1 + l[n].0 < 0.02 {
        return None;
    }
    // La place d'avant doit être dans la colonne d'avant
    if (fr.1 + l[n - 1].0) >= fr.1 + l[n].0 - 0.02 {
        return None;
    }
    for j in (0..n).rev() {
        if l[j].3 {
            return Some((j, true));
        }
        if j == 0 || within(fr, l[j].0) == 0.0 || l[j].2 {
            return None;
        }
        // Commencée dans une colonne encore plus haut : la couper avant n'y changerait rien
        if fr.1 + l[j].0 < col_at(fr, l[n].0 - 0.05).1 - 0.02 {
            return None;
        }
        if !l[j].1 {
            return Some((j, false));
        }
    }
    None
}
/// La coupure est tombée là où elle était à éviter, faute de mieux.
pub fn viol(l: &[Seq], fr: (f32, f32)) -> bool {
    let n = l.len() - 1;
    n > 0 && l[n].1 && !l[n].2 && within(fr, l[n].0) == 0.0 && l[n - 1].0 < l[n].0 - 0.02
}
/// Début d'un enfant en `s0 + dl`, précédé d'un espace `gap` : l'espace qui touche une
/// coupure disparaît. `first` : une coupure imposée vaut même en haut de colonne.
pub fn skip_gap(fr: (f32, f32), s0: f32, gap: f32, must: bool, first: bool, dl: &mut f32) {
    let p = s0 + *dl - gap;
    let w = within(fr, p);
    if must {
        if w > 0.0 || first {
            *dl = L::next_col(fr, p) - s0
        } else if fr.1 + p > 0.01 {
            *dl -= gap
        }
    } else if gap > 0.0 {
        if w == 0.0 && fr.1 + p > 0.01 {
            *dl -= gap
        } else if L::next_col(fr, p) <= s0 + *dl + 0.01 {
            *dl = L::next_col(fr, p) - s0
        }
    }
}
/// Veuves et orphelines : ligne avant laquelle couper pour en laisser assez de
/// chaque côté. `log` : la ligne commence-t-elle une colonne ? `head` : le bloc aussi.
pub fn lonely(log: &[bool], orphans: usize, widows: usize, head: bool) -> Option<usize> {
    let n = log.len();
    let b: Vec<usize> = (1..n).filter(|i| log[*i]).collect();
    let (first, last) = (*b.first()?, *b.last()?);
    let start = head || log[0];
    if first < orphans && !start {
        return Some(0);
    }
    if n - last < widows {
        let prev = if b.len() > 1 { b[b.len() - 2] } else { 0 };
        // Les orphelines passent avant les veuves
        let want = if prev > 0 { n.saturating_sub(widows).max(prev + orphans.max(1)) } else { n.saturating_sub(widows).max(orphans.max(1)) };
        if want > prev && want < last {
            return Some(want);
        }
    }
    None
}
impl L<'_> {
    /// Cette boîte peut-elle se couper juste avant son dernier enfant ?
    pub fn can_tail(&self, k: &Bx) -> bool {
        let oof = k.oof();
        if self.solid(k) && (!oof || k.st.br_inside == BreakK::Auto) || k.has_lines() || matches!(k.st.display, Disp::Table | Disp::InlineTable) || k.st.wm.vertical() && !matches!(k.k, K::Box) {
            return false;
        }
        if k.st.display.is_flex() && matches!(k.st.fdir, FlexDir::Row | FlexDir::RowRev) {
            // Des enfants côte à côte : seule la dernière ligne peut partir
            let v = rows(k);
            let n = v.len();
            // Largeur inconnue : chaque enfant compte pour une ligne
            if n > 0 { return n > 1 && !v[n - 1].iter().any(|k| edge(k, true).1) && !v[n - 2].iter().any(|k| edge(k, false).1) }
        }
        let v: Vec<&B> = k.kids.iter().filter(|k| !k.oof() && !k.floating()).collect();
        let Some(l) = v.last() else { return false };
        self.can_tail(l) || v.len() > 1 && !edge(l, true).1 && !edge(v[v.len() - 2], false).1
    }
    /// Le dernier texte de cette boîte a-t-il assez de lignes pour se couper avant les dernières ?
    pub fn lines_tail(&self, k: &Bx, f: &Frag) -> bool {
        if self.solid(k) || k.st.wm.vertical() != f.st.wm.vertical() {
            return false;
        }
        if k.has_lines() {
            return f.kids.iter().filter(|k| matches!(k.f.k, FK::Line)).count() >= (k.st.orphans.max(1) + k.st.widows.max(1)) as usize;
        }
        if k.st.display.is_flex() || k.st.display.is_grid() || matches!(k.st.display, Disp::Table | Disp::InlineTable) {
            return false;
        }
        let Some(l) = k.kids.iter().rev().find(|k| !k.oof() && !k.floating()) else { return false };
        f.kids.iter().rev().find(|x| x.f.bx.as_ref().is_some_and(|b| b.id == l.id)).is_some_and(|x| self.lines_tail(l, &x.f))
    }
    /// Le tout premier contenu est-il parti seul dans la colonne suivante ?
    /// Une boîte ne se coupe pas avant son premier enfant : elle part avec lui.
    /// `prev` : un frère la précède, une coupure est donc permise ici.
    pub fn stuck(&self, f: &Frag, wm: Wm, fr: (f32, f32), y: f32, prev: bool) -> bool {
        !f.st.is_abs() && self.gone(f, wm, fr, y, prev)
    }
    /// Son premier contenu est parti dans la colonne suivante.
    fn gone(&self, f: &Frag, wm: Wm, fr: (f32, f32), y: f32, prev: bool) -> bool {
        let r = within(fr, y);
        if r == 0.0 {
            return false;
        }
        let room = col_at(fr, y).2 - r;
        let a = Ax::new(wm, Dir::Ltr);
        // Le bord haut d'une boîte ne se coupe pas
        let e = f.bor[a.bs] + f.pad[a.bs];
        if matches!(f.k, FK::Box) && !f.st.scrolls() && e > room + 0.02 {
            return true;
        }
        let (mut f, mut o, mut edge) = (f, 0f32, 0f32);
        // Marges du haut qui ne sortent pas de leur parent
        let mut gap = 0f32;
        for _ in 0..60 {
            // Son bord bas ne tient pas sous un contenu qui, lui, tenait
            let foot = f.bor[a.be] + f.pad[a.be];
            let low = o + f.bs(wm) - foot;
            let hollow = f.bs(wm) - foot - f.bor[a.bs] - f.pad[a.bs] < 0.02 && low < room && low + foot > room + 0.02;
            if prev && matches!(f.k, FK::Box) && foot > 0.0 && !f.st.box_deco_clone && f.st.wm.vertical() == wm.vertical() && ((low - room).abs() < 0.03 || hollow) && o < room - 0.03 {
                return true;
            }
            if matches!(f.k, FK::Line | FK::Repl | FK::Col(..)) || f.kids.is_empty() {
                let gone = (o - room).abs() < 0.03 && edge < room - 0.03;
                if gone && matches!(f.k, FK::Line | FK::Repl) {
                    // Ce qui manquait pour qu'il tienne sous le bord haut
                    let need = f.bs(wm) + edge + gap - room;
                    if need > 0.0 {
                        self.short_top.set(self.short_top.get().min(need))
                    }
                }
                return gone;
            }
            if f.st.scrolls() {
                return false;
            }
            edge += f.bor[a.bs] + f.pad[a.bs];
            let pos = |k: &Kid| if wm.vertical() { if wm.flipped() { f.w - k.x - k.f.w } else { k.x } } else { k.y };
            let flow = |k: &&Kid| !k.f.st.is_abs() && !matches!(k.f.k, FK::Text(_)) && k.f.bx.as_ref().is_none_or(|b| !b.floating());
            let blank = |k: &&Kid| k.f.bs(wm) == 0.0 && k.f.bx.as_ref().is_some_and(|b| b.anon && crate::layout::hollow(b));
            let real = f.kids.iter().filter(flow).any(|k| !blank(&k));
            let Some(k) = f.kids.iter().filter(flow).filter(|k| !real || !blank(k)).min_by(|a, b| pos(a).total_cmp(&pos(b))) else { return false };
            o += pos(k);
            // Une légende ne se coupe pas
            if k.f.bx.as_ref().is_some_and(|b| b.legend) && o + k.f.bs(wm) > room + 0.02 {
                return true;
            }
            // Descendu sous un flottant : l'espace laissé au-dessus permet la coupure
            if let Some(b) = k.f.bx.as_ref().filter(|b| b.st.clear != ClearK::None || bfc_root(b)) {
                let side = |x: &Kid| if wm.vertical() { (x.y, x.y + x.f.h) } else { (x.x, x.x + x.f.w) };
                let (s, top) = (side(k), o - pos(k));
                let over = f.kids.iter().take_while(|x| !std::ptr::eq(*x, k)).any(|x| {
                    let fl = x.f.bx.as_ref().is_some_and(|b| b.floating());
                    let (z, p) = (side(x), pos(x));
                    fl && x.f.bs(wm) > 0.02 && top + p + x.f.bs(wm) <= room + 0.02 && (b.st.clear != ClearK::None || z.0 < s.1 && s.0 < z.1)
                });
                if over {
                    return false;
                }
            }
            if matches!(k.f.k, FK::Line) {
                // Une ligne descendue sous un flottant aussi large que son bloc
                let (wide, top) = (f.is(wm), o - pos(k));
                if f.kids.iter().any(|x| x.f.bx.as_ref().is_some_and(|b| b.floating()) && x.f.is(wm) > wide - 0.5 && x.f.bs(wm) > 0.02 && top + pos(x) + x.f.bs(wm) <= room + 0.02) {
                    return false;
                }
            }
            // Posé après une rangée vide : la grille a déjà commencé
            if f.st.display.is_grid() && !matches!(k.f.st.gline[0].n, 0 | 1) && !k.f.st.gline[0].span {
                return false;
            }
            // Dans un flex ou une grille, une grande marge l'amène là sans qu'il ait été poussé
            if f.st.display.is_flex() || f.st.display.is_grid() {
                if let Size::Len(l) = &k.f.st.margin[a.bs] {
                    if l.get(0.0) > 0.02 && o - l.get(0.0) < room - 0.02 && (o - room).abs() < 0.03 && !matches!(k.f.k, FK::Line) {
                        return false;
                    }
                }
            }
            if f.bx.as_ref().is_some_and(|b| crate::layout::bfc_root(b)) || f.bor[a.bs] + f.pad[a.bs] > 0.0 {
                if let (Some(b), Size::Len(l)) = (&k.f.bx, &k.f.st.margin[a.bs]) {
                    gap += if matches!(b.k, K::Box) { l.get(0.0).max(0.0) } else { 0.0 }
                }
            }
            f = &k.f
        }
        false
    }
    /// Pose un enfant de hauteur h en y dans la bande de colonnes. `lay` le met en
    /// page pour une hauteur et une place données ; `auto` : sa hauteur suit son contenu.
    #[allow(clippy::too_many_arguments)]
    pub fn lay_brk(&self, k: &B, wm: Wm, fr: (f32, f32), y: f32, h: f32, auto: bool, fix: bool, old: &Rc<Frag>, lay: &dyn Fn(Option<f32>, Option<(f32, f32)>) -> Rc<Frag>) -> (f32, Rc<Frag>) {
        let mut y = y;
        if self.solid(k) || k.st.wm.vertical() != wm.vertical() {
            if Self::crosses(fr, y, h) {
                if k.oof() {
                    // Un positionné insécable déborde de la colonne où il commence
                    self.lacks(fr, y, h);
                    self.tied.set(true);
                    return (y, dup(old));
                }
                y = Self::push(fr, y, h)
            }
            return (y, dup(old));
        }
        let at = |y: f32| Some((fr.0, fr.1 + y));
        let mut nat = lay(if auto { None } else { Some(h) }, at(y));
        if self.stuck(&nat, wm, fr, y, false) {
            y = Self::next_col(fr, y);
            nat = lay(if auto { None } else { Some(h) }, at(y))
        } else if k.oof() && !self.loose.get() && self.gone(&nat, wm, fr, y, false) {
            // Un positionné ne change pas de colonne : ses premières lignes y restent, même trop seules
            self.loose.set(true);
            nat = lay(if auto { None } else { Some(h) }, at(y));
            self.loose.set(false)
        }
        if auto && fix {
            let g = nat.bs(wm).max(h);
            nat = lay(Some(g), at(y))
        }
        (y, nat)
    }
}
