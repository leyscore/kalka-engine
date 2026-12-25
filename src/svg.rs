//! SVG.
use crate::dom::*;
use crate::fonts::Seg;
use crate::geom::*;
use crate::paint::Painter;
use crate::raster::*;
use crate::res::Bitmap;
use crate::style::*;
use std::rc::Rc;
pub struct Doc;
impl Doc {
    pub fn load(_s: &str, _u: &str) -> Option<Doc> {
        None
    }
    pub fn size(&self) -> (Option<f32>, Option<f32>, Option<f32>) {
        (None, None, None)
    }
    pub fn render(&self, _p: &Painter, pw: u32, ph: u32, _w: f32, _h: f32) -> Bitmap {
        Bitmap::new(pw, ph, vec![0; (pw * ph * 4) as usize])
    }
    pub fn draw(&self, _p: &Painter, _o: &mut Layer, _m: &H, _c: &crate::raster::Clip, _r: &Rect) {}
}
pub fn intrinsic(_d: &Dom, _n: NodeId, _s: &Style) -> (Option<f32>, Option<f32>, Option<f32>) {
    (None, None, None)
}
pub fn inline(_p: &Painter, _o: &mut Layer, _n: NodeId, _st: &Rc<Style>, _r: &Rect, _m: &H, _c: &crate::raster::Clip) {}
pub fn clip_path(_p: &Painter, _u: &str, _r: &Rect, _m: &H, _c: &crate::raster::Clip) -> Option<crate::raster::Clip> {
    None
}
pub fn mask(_p: &Painter, _u: &str, _r: &Rect, _m: &H, _c: &crate::raster::Clip) -> Option<(Layer, bool)> {
    None
}
pub fn filter(_p: &Painter, _u: &str, l: Layer, _h: &H, _r: &Rect, _s: &Style) -> Layer {
    l
}
/// Lit les données d'un tracé.
pub fn path(_d: &str) -> Vec<Seg> {
    vec![]
}
