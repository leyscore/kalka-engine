//! Moteur d'affichage HTML et CSS.
#![allow(dead_code)]
mod anchor;
mod anim;
mod border;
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
mod inline;
mod brk;
mod layout;
mod page;
mod paint;
mod props;
mod raster;
mod res;
mod shapes;
mod stroke;
mod style;
mod svg;
mod table;
mod text;
mod tile;


pub mod vif;
#[doc(hidden)]
pub use page::{Tools, disk, shot};
