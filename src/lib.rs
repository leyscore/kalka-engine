//! Moteur d'affichage HTML et CSS.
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
mod html;
mod icc;
mod inline;
mod brk;
mod layout;
mod media;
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
mod stroke;
mod style;
mod smil;
mod svg;
mod table;
mod text;
mod tile;


mod vif;
pub use fonts::builtin;
pub use paint::{Arrondi, Kind, Trou};
pub use fonts::Seg;
pub use read::{Forme, Lettre, Ligne, Trait};
pub use photos::{Data, photo_bytes, set_photo_budget};
pub use vif::{Boite, Engine, Node, Page, STACK};
#[doc(hidden)]
pub use page::{Tools, disk, shot};
#[doc(hidden)]
pub use cascade::css_text as decode_text;
