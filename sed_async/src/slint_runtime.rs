//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::pin::Pin;
use std::time::{Duration, Instant};

use futures::FutureExt;

use crate::runtime::Timer;
use crate::{LocalRuntime, Runtime};

#[derive(Debug)]
pub struct SlintRuntime;

impl Runtime for SlintRuntime {
    fn spawn_boxed(&self, future: Box<dyn Future<Output = ()> + Send + 'static>) {
        let future = Box::into_pin(future);
        slint::invoke_from_event_loop(move || {
            slint::spawn_local(future).expect("cannot fail: always called from the event loop");
        })
        .expect("must only be called when the Slint event loop is active");
    }

    fn block_on_boxed(&self, _future: Box<dyn Future<Output = ()> + Send + 'static>) {
        panic!("the Slint runtime cannot block on a future because all futures run in the UI event loop")
    }

    fn timer(&self) -> Box<dyn Timer> {
        Box::new(SlintTimer)
    }
}

impl LocalRuntime for SlintRuntime {
    fn spawn_local_boxed(&self, future: Box<dyn Future<Output = ()>>) {
        slint::spawn_local(Box::into_pin(future)).expect("must call this from the UI thread");
    }

    fn block_on_local_boxed(&self, _future: Box<dyn Future<Output = ()>>) {
        panic!("the Slint runtime cannot block on a future because all futures run in the UI event loop")
    }
}

#[derive(Debug)]
pub struct SlintTimer;

impl Timer for SlintTimer {
    fn sleep(&self, duration: Duration) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        let (tx, rx) = oneshot::async_channel();
        if duration == Duration::ZERO {
            let _ = tx.send(());
        } else {
            let invoke_result = slint::invoke_from_event_loop(move || {
                slint::Timer::single_shot(duration, move || {
                    let _ = tx.send(());
                })
            });
            match invoke_result {
                Ok(_) => (),
                Err(error) => panic!("the event loop is not running: {error}"),
            };
        }
        Box::pin(rx.map(|_| ()))
    }

    fn sleep_until(&self, deadline: Instant) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        let duration = deadline.saturating_duration_since(Instant::now());
        self.sleep(duration)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, OnceLock};

    use googletest::assert_that;
    use googletest::matchers::*;

    use crate::runtime::TimeoutError;
    use crate::runtime::{RuntimeExt as _, TimerExt as _};

    use super::*;

    static EVENT_LOOP_INITIALIZED: OnceLock<std::thread::JoinHandle<()>> = OnceLock::new();

    fn init_event_loop() {
        EVENT_LOOP_INITIALIZED.get_or_init(|| {
            std::thread::spawn(|| {
                // Use the headless testing backend instead of a real windowing backend, so
                // these tests don't need a display (or GPU) to run, e.g. in CI. The testing
                // backend's queue binds to whatever thread creates it, so it must be
                // initialized on the same thread that then runs the event loop.
                i_slint_backend_testing::init_integration_test_with_system_time();
                slint::run_event_loop_until_quit().unwrap()
            })
        });
        while slint::invoke_from_event_loop(|| {}).is_err() {
            std::thread::sleep(Duration::from_millis(16));
        }
    }

    #[test]
    fn spawn() {
        init_event_loop();

        let runtime = SlintRuntime;
        let (tx, rx) = oneshot::channel();
        runtime.spawn(async {
            let _ = tx.send(());
        });
        assert_that!(rx.recv_timeout(Duration::from_secs(5)), ok(anything()));
    }

    #[test]
    fn spawn_child() {
        init_event_loop();

        let runtime = Arc::new(SlintRuntime);
        let runtime_ = runtime.clone();
        let (tx, rx) = oneshot::channel();
        runtime.spawn(async move {
            let result = runtime_.spawn(async {}).await;
            let _ = tx.send(result);
        });
        assert_that!(rx.recv_timeout(Duration::from_secs(5)), ok(ok(eq(&()))));
    }

    #[test]
    fn sleep() {
        init_event_loop();

        let runtime = Arc::new(SlintRuntime);
        let (tx, rx) = oneshot::channel();
        runtime.clone().spawn(async move {
            let start = Instant::now();
            let _ = SlintTimer.sleep(Duration::from_millis(32)).await;
            let end = Instant::now();
            let _ = tx.send(end - start);
        });
        assert_that!(rx.recv_timeout(Duration::from_secs(5)), ok(gt(Duration::from_millis(2))));
    }

    #[test]
    fn sleep_until() {
        init_event_loop();

        let runtime = Arc::new(SlintRuntime);
        let (tx, rx) = oneshot::channel();
        runtime.clone().spawn(async move {
            let start = Instant::now();
            let _ = SlintTimer.sleep_until(start + Duration::from_millis(32)).await;
            let end = Instant::now();
            let _ = tx.send(end - start);
        });
        assert_that!(rx.recv_timeout(Duration::from_secs(5)), ok(gt(Duration::from_millis(2))));
    }

    #[test]
    fn timeout_completed() {
        init_event_loop();

        let runtime = Arc::new(SlintRuntime);
        let (tx, rx) = oneshot::channel();
        runtime.clone().spawn(async move {
            let result = SlintTimer.timeout(Duration::from_millis(16), async {}).await;
            let _ = tx.send(result);
        });
        assert_that!(rx.recv_timeout(Duration::from_secs(5)), ok(ok(eq(&()))));
    }

    #[test]
    fn timeout_failed() {
        init_event_loop();

        let runtime = Arc::new(SlintRuntime);
        let (tx, rx) = oneshot::channel();
        runtime.clone().spawn(async move {
            let result = SlintTimer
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
        init_event_loop();

        let runtime = Arc::new(SlintRuntime);
        let (tx, rx) = oneshot::channel();
        runtime.clone().spawn(async move {
            let result = SlintTimer.timeout_at(Instant::now() + Duration::from_millis(16), async {}).await;
            let _ = tx.send(result);
        });
        assert_that!(rx.recv_timeout(Duration::from_secs(5)), ok(ok(eq(&()))));
    }

    #[test]
    fn timeout_at_failed() {
        init_event_loop();

        let runtime = Arc::new(SlintRuntime);
        let (tx, rx) = oneshot::channel();
        runtime.clone().spawn(async move {
            let result = SlintTimer
                .timeout_at(Instant::now() + Duration::from_millis(16), async {
                    std::future::pending::<()>().await;
                })
                .await;
            let _ = tx.send(result);
        });
        assert_that!(rx.recv_timeout(Duration::from_secs(5)), ok(err(eq(&TimeoutError))));
    }
}
