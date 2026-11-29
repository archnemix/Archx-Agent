//! Purpose: The Iced UI layer: shared chrome (rail, topbar, cards, rows) plus one file per screen (setup, train, monitor, playground, docs); the R1 redesign re-lands these under pipeline/lab screens.

pub mod charts;
pub mod chrome;
pub mod pipeline_canvas;
pub mod screen_docs;
pub mod screen_lab_home;
pub mod screen_monitor;
pub mod screen_playground;
pub mod screen_setup;
pub mod screen_train;

pub use self::chrome::*;
