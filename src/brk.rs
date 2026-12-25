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
    let p = fr.1 + y;
    let r = p - (p / fr.0 + 1e-4).floor() * fr.0;
    if r < 0.02 { 0.0 } else { r }
}
/// Enfants au bord d'un flex à plusieurs lignes, d'après les tailles écrites.
fn rim(k: &Bx, before: bool) -> Vec<B> {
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
    if row {
        return (if before { lines.into_iter().next() } else { lines.pop() }).unwrap_or_default();
    }
    lines.iter().filter_map(|l| if before { l.first() } else { l.last() }).cloned().collect()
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
        if k.is_repl() || k.st.scrolls() || k.st.contain & 1 != 0 || k.inline_level() || k.ctl.is_some() || k.has_lines() {
            break;
        }
        let flow = |k: &&B| !k.oof() && !k.floating();
        let multi = k.st.display.is_flex() || k.st.display.is_grid();
        if k.st.display.is_flex() {
            let row = matches!(k.st.fdir, FlexDir::Row | FlexDir::RowRev);
            for t in rim(k, before) {
                let b = if before { t.st.br_before } else { t.st.br_after };
                r = (r.0 || row && forced(b), r.1 || avoid(b))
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
        if !l[j].1 {
            return Some((j, false));
        }
    }
    None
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
        let want = n.saturating_sub(widows);
        if want > prev && (prev > 0 || want >= orphans || start && orphans > n) {
            return Some(want);
        }
        if prev == 0 && !start {
            return Some(0);
        }
    }
    None
}
impl L<'_> {
    /// Cette boîte peut-elle se couper juste avant son dernier enfant ?
    pub fn can_tail(&self, k: &Bx) -> bool {
        if self.solid(k) || k.has_lines() || matches!(k.st.display, Disp::Table | Disp::InlineTable) || k.st.wm.vertical() && !matches!(k.k, K::Box) {
            return false;
        }
        let v: Vec<&B> = k.kids.iter().filter(|k| !k.oof() && !k.floating()).collect();
        let Some(l) = v.last() else { return false };
        self.can_tail(l) || v.len() > 1 && !edge(l, true).1 && !edge(v[v.len() - 2], false).1
    }
    /// Le tout premier contenu est-il parti seul dans la colonne suivante ?
    /// Une boîte ne se coupe pas avant son premier enfant : elle part avec lui.
    pub fn stuck(&self, f: &Frag, wm: Wm, fr: (f32, f32), y: f32) -> bool {
        let r = within(fr, y);
        if r == 0.0 || f.st.is_abs() {
            return false;
        }
        let room = fr.0 - r;
        let a = Ax::new(wm, Dir::Ltr);
        let (mut f, mut o, mut edge) = (f, 0f32, 0f32);
        for _ in 0..60 {
            if matches!(f.k, FK::Line | FK::Repl | FK::Col(..)) || f.kids.is_empty() {
                return (o - room).abs() < 0.03 && edge < room - 0.03;
            }
            if f.st.scrolls() {
                return false;
            }
            edge += f.bor[a.bs] + f.pad[a.bs];
            let pos = |k: &Kid| if wm.vertical() { if wm.flipped() { f.w - k.x - k.f.w } else { k.x } } else { k.y };
            let flow = |k: &&Kid| !k.f.st.is_abs() && !matches!(k.f.k, FK::Text(_)) && k.f.bx.as_ref().is_none_or(|b| !b.floating());
            let Some(k) = f.kids.iter().filter(flow).min_by(|a, b| pos(a).total_cmp(&pos(b))) else { return false };
            o += pos(k);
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
                y = Self::next_col(fr, y)
            }
            return (y, dup(old));
        }
        let at = |y: f32| Some((fr.0, fr.1 + y));
        let mut nat = lay(if auto { None } else { Some(h) }, at(y));
        if self.stuck(&nat, wm, fr, y) {
            y = Self::next_col(fr, y);
            nat = lay(if auto { None } else { Some(h) }, at(y))
        }
        if auto && fix {
            let g = nat.bs(wm).max(h);
            nat = lay(Some(g), at(y))
        }
        (y, nat)
    }
}
