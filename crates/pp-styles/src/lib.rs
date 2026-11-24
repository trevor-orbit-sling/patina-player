//! Import, export and convert declarative desktop player styles.
#![forbid(unsafe_code)]
mod model;
pub use model::*;

pub fn schema() -> schemars::Schema {
    schemars::schema_for!(Style)
}

mod import;
mod input;
pub use import::{Import, Warning, export, import};
pub use input::{MAX_BYTES, MAX_DEPTH};

pub type Result<T> = std::result::Result<T, Error>;
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Invalid(String),
    #[error(
        "This is an Android icon pack (APK). Choose a Symfonium JSON colour theme or style instead."
    )]
    IconPack,
}
impl Error {
    fn invalid(s: impl Into<String>) -> Self {
        Self::Invalid(s.into())
    }
}

mod convert;
pub use convert::{Conversion, Entry, Outcome, convert};
