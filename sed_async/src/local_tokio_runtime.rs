//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::pin::Pin;
use std::time::{Duration, Instant};

use crate::runtime::Timer;
use crate::{LocalRuntime, Runtime};

#[derive(Debug)]
pub struct LocalTokioRuntime {
    inner: tokio::runtime::LocalRuntime,
}

impl LocalTokioRuntime {
    pub fn new() -> Result<LocalTokioRuntime, std::io::Error> {
        let runtime = tokio::runtime::LocalRuntime::new()?;
        Ok(LocalTokioRuntime { inner: runtime })
    }
}

impl Runtime for LocalTokioRuntime {
    fn spawn_boxed(&self, future: Box<dyn Future<Output = ()> + Send + 'static>) {
        self.inner.spawn_local(Box::into_pin(future));
    }

    fn block_on_boxed(&self, future: Box<dyn Future<Output = ()> + Send + 'static>) {
        self.inner.block_on(Box::into_pin(future));
    }

    fn timer(&self) -> Box<dyn Timer> {
        Box::new(TokioTimer)
    }
}

impl LocalRuntime for LocalTokioRuntime {
    fn spawn_local_boxed(&self, future: Box<dyn Future<Output = ()>>) {
        self.inner.spawn_local(Box::into_pin(future));
    }

    fn block_on_local_boxed(&self, future: Box<dyn Future<Output = ()>>) {
        self.inner.block_on(Box::into_pin(future));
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
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use googletest::assert_that;
    use googletest::matchers::*;

    use crate::runtime::{RuntimeExt as _, TimeoutError, TimerExt as _};

    use super::*;

    #[test]
    fn spawn() {
        let runtime = LocalTokioRuntime::new().unwrap();
        let (tx, rx) = oneshot::channel();
        let task = runtime.spawn(async {
            let _ = tx.send(());
        });
        runtime.block_on(task).unwrap();
        assert_that!(rx.recv_timeout(Duration::from_secs(5)), ok(anything()));
    }

    #[test]
    fn sleep() {
        let runtime = Rc::new(LocalTokioRuntime::new().unwrap());
        let (tx, rx) = oneshot::channel();
        runtime.block_on(async move {
            let start = Instant::now();
            let _ = TokioTimer.sleep(Duration::from_millis(16)).await;
            let end = Instant::now();
            let _ = tx.send(end - start);
        });
        assert_that!(rx.recv_timeout(Duration::from_secs(5)), ok(gt(Duration::from_millis(15))));
    }

    #[test]
    fn sleep_until() {
        let runtime = Rc::new(LocalTokioRuntime::new().unwrap());
        let (tx, rx) = oneshot::channel();
        runtime.block_on(async move {
            let start = Instant::now();
            let _ = TokioTimer.sleep_until(start + Duration::from_millis(16)).await;
            let end = Instant::now();
            let _ = tx.send(end - start);
        });
        assert_that!(rx.recv_timeout(Duration::from_secs(5)), ok(gt(Duration::from_millis(15))));
    }

    #[test]
    fn timeout_completed() {
        let runtime = Rc::new(LocalTokioRuntime::new().unwrap());
        let (tx, rx) = oneshot::channel();
        runtime.block_on(async move {
            let result = TokioTimer.timeout(Duration::from_millis(16), async {}).await;
            let _ = tx.send(result);
        });
        assert_that!(rx.recv_timeout(Duration::from_secs(5)), ok(ok(eq(&()))));
    }

    #[test]
    fn timeout_failed() {
        let runtime = Rc::new(LocalTokioRuntime::new().unwrap());
        let (tx, rx) = oneshot::channel();
        runtime.block_on(async move {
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
        let runtime = Rc::new(LocalTokioRuntime::new().unwrap());
        let (tx, rx) = oneshot::channel();
        runtime.block_on(async move {
            let result = TokioTimer.timeout_at(Instant::now() + Duration::from_millis(16), async {}).await;
            let _ = tx.send(result);
        });
        assert_that!(rx.recv_timeout(Duration::from_secs(5)), ok(ok(eq(&()))));
    }

    #[test]
    fn timeout_at_failed() {
        let runtime = Rc::new(LocalTokioRuntime::new().unwrap());
        let (tx, rx) = oneshot::channel();
        runtime.block_on(async move {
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
