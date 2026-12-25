//! Placement par ancres.
use crate::geom::Rect;
use crate::layout::*;
use crate::style::*;

pub fn resolve(_l: &L, _o: &Oof, cb: Rect) -> (Rect, Option<Style>) {
    (cb, None)
}
