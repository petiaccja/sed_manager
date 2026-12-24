//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

//! Utilities related to tracing and exporting traces when the app is running.

pub mod otlp;
#[cfg(any(test, feature = "test-utils"))]
pub mod test_utils;

#[cfg(feature = "test-utils")]
pub use sed_telemetry_macros::with_tracing;

pub mod macro_support {
    #[cfg(any(test, feature = "test-utils"))]
    pub use super::test_utils::with_tracing;
}

extern crate self as sed_telemetry;
