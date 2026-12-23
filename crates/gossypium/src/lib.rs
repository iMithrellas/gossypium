//! Shared semantic documents, bundle reader and optional Markdown compiler.
#![forbid(unsafe_code)]

mod bundle;
mod model;
#[cfg(feature = "compiler")]
mod profile;
mod search;

pub use bundle::Error;
pub use model::*;
#[cfg(feature = "compiler")]
pub use profile::*;
pub use search::SearchIndex;
