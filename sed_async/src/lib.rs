//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

mod cancellation_token;
mod runtime;
#[cfg(feature = "slint")]
mod slint_runtime;
mod sync_wrapper;
#[cfg(feature = "tokio")]
mod tokio_runtime;

pub use cancellation_token::{CancelSender, CancelToken, cancel_channel};
pub use runtime::{JoinError, Runtime, Timer};
#[cfg(feature = "slint")]
pub use slint_runtime::{SlintJoinHandle, SlintRuntime, SlintSleep, SlintTimeout, SlintTimer};
#[cfg(feature = "tokio")]
pub use tokio_runtime::{TokioJoinHandle, TokioRuntime, TokioSleep, TokioTimeout, TokioTimer};
