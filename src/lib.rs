//! HTML and CSS display engine.
#![allow(dead_code)]
mod thin;
mod tree;
mod vars;
mod anchor;
mod anim;
mod border;
mod contour;
mod bshape;
mod avif;
mod boxes;
mod cascade;
mod color;
mod colr;
mod controls;
mod copy;
mod counter;
mod css;
mod dom;
mod entities;
mod flex;
mod fonts;
mod fx;
mod geom;
mod gaps;
mod grid;
mod hints;
mod hash;
mod hyph;
mod html;
mod icc;
mod inline;
mod brk;
mod layout;
mod math;
mod maths;
mod media;
mod motion;
mod page;
mod jpeg;
mod photos;
mod paint;
mod phrase;
mod props;
mod fill;
mod raster;
pub mod trace;
mod quotes;
mod read;
mod res;
mod shapes;
mod snap;
mod stroke;
mod style;
mod smil;
mod svg;
mod table;
mod text;
mod tile;


mod vif;
mod zoom;
pub use fonts::builtin;
pub use paint::{Arrondi as Rounded, Kind, Trou as Hole};
pub use fonts::Seg;
pub use read::{Forme as Shape, Lettre as Letter, Ligne as TextRun, Trait as TextLine};
pub use photos::{Data, photo_bytes, set_photo_budget};
pub use vif::{Boite as Piece, Engine, Node, Page, STACK};
#[doc(hidden)]
pub use page::{Tools, disk, shot};
#[doc(hidden)]
pub use cascade::css_text as decode_text;
// First names of these types, kept for the programs that use them
#[doc(hidden)]
pub use paint::{Arrondi, Trou};
#[doc(hidden)]
pub use read::{Forme, Lettre, Ligne, Trait};
#[doc(hidden)]
pub use vif::Boite;
