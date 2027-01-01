//! Local preview and editor: the static SVG/HTML preview (`preview`) and the
//! local editor server (`serve`).

pub mod server;
mod core;
pub use core::{pages_svg, preview_html};
