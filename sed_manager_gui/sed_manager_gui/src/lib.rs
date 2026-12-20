//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

mod algorithm;
mod associative_model;
pub mod command_;
mod diff_model;
mod error;
mod session;
pub mod telemetry;
mod toast;
mod ui_conv;

pub mod application;

pub use error::Error;
