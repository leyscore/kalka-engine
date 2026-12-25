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
/// Coupure tombée entre deux boîtes qui doivent rester ensemble : la boîte d'avant
/// laquelle couper à la place. `l` : (place, coupure à éviter avant, imposée avant).
pub fn back(l: &[(f32, bool, bool)], fr: (f32, f32)) -> Option<usize> {
    let n = l.len() - 1;
    if !l[n].1 || l[n].2 || n == 0 || within(fr, l[n].0) > 0.0 || fr.1 + l[n].0 < 0.02 {
        return None;
    }
    // La place d'avant doit être dans la colonne d'avant
    if (fr.1 + l[n - 1].0) >= fr.1 + l[n].0 - 0.02 {
        return None;
    }
    for j in (1..n).rev() {
        if within(fr, l[j].0) == 0.0 || l[j].2 {
            return None;
        }
        if !l[j].1 {
            return Some(j);
        }
    }
    None
}
impl L<'_> {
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
            if Self::crosses(fr, y, h) && h <= fr.0 + 0.02 {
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
            let g = if lay(None, None).bs(wm) <= h + 0.01 { nat.bs(wm).max(h) } else { h };
            nat = lay(Some(g), at(y))
        }
        (y, nat)
    }
}
