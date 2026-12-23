#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

mod bundle;
mod model;
#[cfg(feature = "compiler")]
mod profile;
mod search;

pub use bundle::{Error, is_asset_path, is_external_url};
pub use model::*;
#[cfg(feature = "compiler")]
pub use profile::*;
pub use search::SearchIndex;

#[cfg(feature = "compiler")]
mod compiler;
#[cfg(feature = "compiler")]
pub use compiler::{Compiler, Semantic, slug};
