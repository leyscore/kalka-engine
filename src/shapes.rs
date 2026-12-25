//! Contours pour shape-outside.
use crate::boxes::*;
use crate::layout::*;
use crate::style::*;

/// Pour chaque pixel de hauteur de la boîte de marge, bornes x du contour (repère de la boîte de marge).
pub fn outside(l: &L, k: &Bx, f: &Frag, ma: &[f32; 4], wm: Wm, cbw: f32) -> Option<Vec<Option<(f32, f32)>>> {
    let _ = (l, k, f, ma, wm, cbw);
    None
}
