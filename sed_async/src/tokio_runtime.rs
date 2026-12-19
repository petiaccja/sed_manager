//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::pin::Pin;
use std::time::{Duration, Instant};

use crate::Runtime;
use crate::runtime::Timer;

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
    fn spawn_boxed(&self, future: Box<dyn Future<Output = ()> + Send + 'static>) {
        self.handle().spawn(Box::into_pin(future));
    }

    fn block_on_boxed(&self, future: Box<dyn Future<Output = ()> + Send + 'static>) {
        self.handle().block_on(Box::into_pin(future));
    }

    fn timer(&self) -> Box<dyn Timer> {
        Box::new(TokioTimer)
    }
}

#[derive(Debug)]
pub struct TokioTimer;

impl Timer for TokioTimer {
    fn sleep(&self, duration: Duration) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        Box::pin(tokio::time::sleep(duration))
    }

    fn sleep_until(&self, deadline: Instant) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        Box::pin(tokio::time::sleep_until(deadline.into()))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use googletest::assert_that;
    use googletest::matchers::*;

    use crate::runtime::{RuntimeExt as _, TimeoutError, TimerExt as _};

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
