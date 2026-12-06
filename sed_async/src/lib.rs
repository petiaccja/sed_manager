//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

mod cancellation_token;
#[cfg(feature = "tokio")]
mod local_tokio_runtime;
mod runtime;
#[cfg(feature = "slint")]
mod slint_runtime;
mod sync_wrapper;
#[cfg(feature = "tokio")]
mod tokio_runtime;

pub use cancellation_token::{CancelSender, CancelToken, cancel_channel};
#[cfg(feature = "tokio")]
pub use local_tokio_runtime::LocalTokioRuntime;
pub use runtime::{JoinError, JoinHandle, LocalRuntime, LocalRuntimeExt, Runtime, RuntimeExt, Timer, TimerExt};
#[cfg(feature = "slint")]
pub use slint_runtime::SlintRuntime;
#[cfg(feature = "tokio")]
pub use tokio_runtime::TokioRuntime;
