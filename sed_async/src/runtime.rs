//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::any::Any;
use std::fmt::Debug;
use std::panic::{AssertUnwindSafe, resume_unwind};
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use futures::FutureExt as _;
use pin_project::pin_project;

pub trait Runtime {
    /// Spawn a future on the runtime. Use [`RuntimeExt::spawn`] instead.
    fn spawn_boxed(&self, future: Box<dyn Future<Output = ()> + Send + 'static>);

    /// Run the `future` to completion. Use [`RuntimeExt::block_on`] instead.
    fn block_on_boxed(&self, future: Box<dyn Future<Output = ()> + Send + 'static>);

    /// Return a [`Timer`] that works together with the runtime.
    fn timer(&self) -> Box<dyn Timer>;
}

pub trait LocalRuntime: Runtime {
    /// Spawn a `future` on the runtime. Use [`LocalRuntimeExt::spawn_local`] instead.
    fn spawn_local_boxed(&self, future: Box<dyn Future<Output = ()>>);

    /// Run the `future` to completion. Use [`LocalRuntimeExt::block_on_local`] instead.
    fn block_on_local_boxed(&self, future: Box<dyn Future<Output = ()>>);
}

pub trait Timer: Debug + Send + Sync + 'static {
    /// Return a future that will become ready in `duration` time.
    fn sleep(&self, duration: Duration) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

    /// Return a future that will become ready in at `deadline`.
    fn sleep_until(&self, deadline: Instant) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>>;
}

pub trait RuntimeExt: Runtime {
    /// Spawn a future on the runtime, returning its result and catching panics.
    fn spawn<F>(&self, future: F) -> JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static;

    /// Run the `future` to completion and return its result. The current thread
    /// is blocked until the future finishes.
    fn block_on<F>(&self, future: F) -> F::Output
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static;
}

pub trait LocalRuntimeExt: LocalRuntime {
    /// Spawn a `future` on the runtime, returning its result and catching panics.
    fn spawn_local<F>(&self, future: F) -> JoinHandle<F::Output>
    where
        F: Future + 'static;

    /// Run the `future` to completion and return its result. The current thread
    /// is blocked until the future finishes.
    fn block_on_local<F>(&self, future: F) -> F::Output
    where
        F: Future + 'static;
}

pub trait TimerExt: Timer {
    /// Wait up to `duration` for the `future` to complete. If the future is
    /// still not complete when `duration` has elapsed, the `future` is dropped
    /// and an error is returned.
    fn timeout<F>(
        &self,
        duration: Duration,
        future: F,
    ) -> TimeoutAt<F, Pin<Box<dyn Future<Output = ()> + Send + 'static>>>
    where
        F: Future;

    /// Wait at most until `deadline` for the `future` to complete. If the future is
    /// still not complete when the `deadline` has expired, the `future` is dropped
    /// and an error is returned.
    fn timeout_at<F>(
        &self,
        deadline: Instant,
        future: F,
    ) -> TimeoutAt<F, Pin<Box<dyn Future<Output = ()> + Send + 'static>>>
    where
        F: Future;
}

impl<T: Runtime + ?Sized> RuntimeExt for T {
    fn spawn<F>(&self, future: F) -> JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        let (tx, rx) = oneshot::async_channel();
        self.spawn_boxed(Box::new(async move {
            let _: Result<_, _> = match AssertUnwindSafe(future).catch_unwind().await {
                Ok(output) => tx.send(Ok(output)),
                Err(panic) => tx.send(Err(JoinError::Panicked(panic))),
            };
        }));
        JoinHandle { inner: rx }
    }

    fn block_on<F>(&self, future: F) -> F::Output
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        let (tx, rx) = oneshot::channel();
        self.block_on_boxed(Box::new(async move {
            let _: Result<_, _> = match AssertUnwindSafe(future).catch_unwind().await {
                Ok(output) => tx.send(Ok(output)),
                Err(panic) => tx.send(Err(JoinError::Panicked(panic))),
            };
        }));
        match rx.recv() {
            Ok(Ok(output)) => output,
            Ok(Err(JoinError::Panicked(panic))) => resume_unwind(panic),
            Ok(Err(JoinError::Cancelled)) | Err(_) => unreachable!("blocking the thread ensures the future completes"),
        }
    }
}

impl<T: LocalRuntime + ?Sized> LocalRuntimeExt for T {
    fn spawn_local<F>(&self, future: F) -> JoinHandle<F::Output>
    where
        F: Future + 'static,
    {
        let (tx, rx) = oneshot::async_channel();
        self.spawn_local_boxed(Box::new(async move {
            let _: Result<_, _> = match AssertUnwindSafe(future).catch_unwind().await {
                Ok(output) => tx.send(Ok(output)),
                Err(panic) => tx.send(Err(JoinError::Panicked(panic))),
            };
        }));
        JoinHandle { inner: rx }
    }

    fn block_on_local<F>(&self, future: F) -> F::Output
    where
        F: Future + 'static,
    {
        let (tx, rx) = oneshot::channel();
        self.block_on_local_boxed(Box::new(async move {
            let _: Result<_, _> = match AssertUnwindSafe(future).catch_unwind().await {
                Ok(output) => tx.send(Ok(output)),
                Err(panic) => tx.send(Err(JoinError::Panicked(panic))),
            };
        }));
        match rx.recv() {
            Ok(Ok(output)) => output,
            Ok(Err(JoinError::Panicked(panic))) => resume_unwind(panic),
            Ok(Err(JoinError::Cancelled)) | Err(_) => unreachable!("blocking the thread ensures the future completes"),
        }
    }
}

impl<T: Timer + ?Sized> TimerExt for T {
    fn timeout<F>(
        &self,
        duration: Duration,
        future: F,
    ) -> TimeoutAt<F, Pin<Box<dyn Future<Output = ()> + Send + 'static>>>
    where
        F: Future,
    {
        TimeoutAt { future, sleep: self.sleep(duration) }
    }

    fn timeout_at<F>(
        &self,
        deadline: Instant,
        future: F,
    ) -> TimeoutAt<F, Pin<Box<dyn Future<Output = ()> + Send + 'static>>>
    where
        F: Future,
    {
        TimeoutAt { future, sleep: self.sleep_until(deadline) }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum JoinError {
    #[error("the task was cancelled")]
    Cancelled,
    #[error("the task panicked: {}", 0)]
    Panicked(Box<dyn Any + Send + 'static>),
}

#[pin_project]
pub struct JoinHandle<T> {
    #[pin]
    inner: oneshot::AsyncReceiver<Result<T, JoinError>>,
}

impl<T> Future for JoinHandle<T> {
    type Output = Result<T, JoinError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        match self.project().inner.poll(cx) {
            Poll::Ready(Ok(result)) => Poll::Ready(result),
            Poll::Ready(Err(_)) => Poll::Ready(Err(JoinError::Cancelled)),
            Poll::Pending => Poll::Pending,
        }
    }
}

unsafe impl<T: Send> Sync for JoinHandle<T> {}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("timed out")]
pub struct TimeoutError;

#[pin_project::pin_project]
pub struct TimeoutAt<F: Future, S: Future<Output = ()>> {
    #[pin]
    future: F,
    #[pin]
    sleep: S,
}

impl<F: Future, S: Future<Output = ()>> Future for TimeoutAt<F, S> {
    type Output = Result<F::Output, TimeoutError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let projected = self.project();
        if let Poll::Ready(output) = projected.future.poll(cx) {
            Poll::Ready(Ok(output))
        } else if let Poll::Ready(()) = projected.sleep.poll(cx) {
            Poll::Ready(Err(TimeoutError))
        } else {
            Poll::Pending
        }
    }
}
