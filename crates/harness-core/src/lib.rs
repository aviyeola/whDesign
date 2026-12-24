//! Core of the harness designer: model, library, resolution, checks, BOM and drawings.

pub mod bom;
pub mod checks;
pub mod drawing;
pub mod edit;
pub mod geometry;
pub mod library;
pub mod model;
pub mod project;
pub mod resolve;
pub mod svg;

pub use drawing::Sheet;
pub use model::Project;
pub use resolve::Resolved;
