//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::pin::Pin;
use std::task::{Context, Poll};

use pin_project::pin_project;

use crate::Runtime;
use crate::runtime::{JoinError, TimeoutError, Timer};

#[derive(Debug)]
pub enum TokioRuntime {
    Runtime(tokio::runtime::Runtime),
    Handle(tokio::runtime::Handle),
}

impl TokioRuntime {
    pub fn multi_threaded(num_threads: Option<usize>) -> Result<TokioRuntime, std::io::Error> {
        let mut builder = tokio::runtime::Builder::new_multi_thread();
        builder.enable_time();
        if let Some(num_threads) = num_threads {
            let _ = builder.worker_threads(num_threads);
        }
        builder.build().map(TokioRuntime::Runtime)
    }

    pub fn current() -> Option<TokioRuntime> {
        tokio::runtime::Handle::try_current().ok().map(TokioRuntime::Handle)
    }

    fn handle(&self) -> &tokio::runtime::Handle {
        match self {
            TokioRuntime::Runtime(runtime) => runtime.handle(),
            TokioRuntime::Handle(handle) => handle,
        }
    }
}

impl Runtime for TokioRuntime {
    type JoinHandle<T> = TokioJoinHandle<T>;
    type Timer = TokioTimer;

    fn block_on<F>(&self, f: F) -> F::Output
    where
        F: Future,
    {
        self.handle().block_on(f)
    }

    fn spawn<F>(&self, f: F) -> Self::JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        TokioJoinHandle { inner: self.handle().spawn(f) }
    }

    fn timer(&self) -> Self::Timer {
        TokioTimer
    }
}

pub struct TokioTimer;

impl Timer for TokioTimer {
    type Sleep = TokioSleep;
    type SleepUntil = TokioSleep;

    fn sleep(&self, duration: std::time::Duration) -> Self::Sleep {
        tokio::time::sleep(duration)
    }

    fn sleep_until(&self, time: std::time::Instant) -> Self::SleepUntil {
        tokio::time::sleep_until(time.into())
    }
}

#[derive(Debug)]
#[pin_project]
pub struct TokioJoinHandle<T> {
    #[pin]
    inner: tokio::task::JoinHandle<T>,
}

// SAFETY: tokio::task::JoinHandle implements `Send`.
unsafe impl<T: Send> Send for TokioJoinHandle<T> {}

impl<T> Future for TokioJoinHandle<T> {
    type Output = Result<T, JoinError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        match self.project().inner.poll(cx) {
            Poll::Ready(result) => Poll::Ready(result.map_err(|err| {
                if let Ok(panic) = err.try_into_panic() {
                    JoinError::Panicked(panic)
                } else {
                    JoinError::Cancelled
                }
            })),
            Poll::Pending => Poll::Pending,
        }
    }
}

pub type TokioSleep = tokio::time::Sleep;

#[derive(Debug)]
#[pin_project]
pub struct TokioTimeout<F> {
    #[pin]
    inner: tokio::time::Timeout<F>,
}

impl<F> Future for TokioTimeout<F>
where
    F: Future,
{
    type Output = Result<F::Output, TimeoutError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        match self.project().inner.poll(cx) {
            Poll::Ready(result) => Poll::Ready(result.map_err(|_err| TimeoutError)),
            Poll::Pending => Poll::Pending,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use googletest::assert_that;
    use googletest::matchers::*;

    use super::*;

    #[test]
    fn spawn() {
        let runtime = TokioRuntime::multi_threaded(Some(1)).unwrap();
        let (tx, rx) = oneshot::channel();
        runtime.spawn(async {
            let _ = tx.send(());
        });
        assert_that!(rx.recv_timeout(Duration::from_secs(5)), ok(anything()));
    }

    #[test]
    fn sleep() {
        let runtime = Arc::new(TokioRuntime::multi_threaded(Some(1)).unwrap());
        let (tx, rx) = oneshot::channel();
        runtime.spawn(async move {
            let start = Instant::now();
            let _ = TokioTimer.sleep(Duration::from_millis(16)).await;
            let end = Instant::now();
            let _ = tx.send(end - start);
        });
        assert_that!(rx.recv_timeout(Duration::from_secs(5)), ok(gt(Duration::from_millis(15))));
    }

    #[test]
    fn sleep_until() {
        let runtime = Arc::new(TokioRuntime::multi_threaded(Some(1)).unwrap());
        let (tx, rx) = oneshot::channel();
        runtime.spawn(async move {
            let start = Instant::now();
            let _ = TokioTimer.sleep_until(start + Duration::from_millis(16)).await;
            let end = Instant::now();
            let _ = tx.send(end - start);
        });
        assert_that!(rx.recv_timeout(Duration::from_secs(5)), ok(gt(Duration::from_millis(15))));
    }

    #[test]
    fn timeout_completed() {
        let runtime = Arc::new(TokioRuntime::multi_threaded(Some(1)).unwrap());
        let (tx, rx) = oneshot::channel();
        runtime.spawn(async move {
            let result = TokioTimer.timeout(Duration::from_millis(16), async {}).await;
            let _ = tx.send(result);
        });
        assert_that!(rx.recv_timeout(Duration::from_secs(5)), ok(ok(eq(&()))));
    }

    #[test]
    fn timeout_failed() {
        let runtime = Arc::new(TokioRuntime::multi_threaded(Some(1)).unwrap());
        let (tx, rx) = oneshot::channel();
        runtime.spawn(async move {
            let result = TokioTimer
                .timeout(Duration::from_millis(16), async {
                    std::future::pending::<()>().await;
                })
                .await;
            let _ = tx.send(result);
        });
        assert_that!(rx.recv_timeout(Duration::from_secs(5)), ok(err(eq(&TimeoutError))));
    }

    #[test]
    fn timeout_at_completed() {
        let runtime = Arc::new(TokioRuntime::multi_threaded(Some(1)).unwrap());
        let (tx, rx) = oneshot::channel();
        runtime.spawn(async move {
            let result = TokioTimer.timeout_at(Instant::now() + Duration::from_millis(16), async {}).await;
            let _ = tx.send(result);
        });
        assert_that!(rx.recv_timeout(Duration::from_secs(5)), ok(ok(eq(&()))));
    }

    #[test]
    fn timeout_at_failed() {
        let runtime = Arc::new(TokioRuntime::multi_threaded(Some(1)).unwrap());
        let (tx, rx) = oneshot::channel();
        runtime.spawn(async move {
            let result = TokioTimer
                .timeout_at(Instant::now() + Duration::from_millis(16), async {
                    std::future::pending::<()>().await;
                })
                .await;
            let _ = tx.send(result);
        });
        assert_that!(rx.recv_timeout(Duration::from_secs(5)), ok(err(eq(&TimeoutError))));
    }
}
