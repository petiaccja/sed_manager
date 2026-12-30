//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

//! Utilities for UI testing.

use std::panic::{AssertUnwindSafe, resume_unwind};
use std::sync::{Mutex, OnceLock, PoisonError, mpsc};
use std::time::{Duration, Instant};

use futures::FutureExt;
use sed_async::{Runtime, SlintRuntime};
use sed_telemetry::otlp;
use sed_telemetry::test_utils::{Secret, SecretLeak, SecretLeakDetector, create_leak_report, create_subscriber};
use sed_virtual_device::credentials::all_secrets;
use tracing::subscriber::set_global_default;

static EVENT_LOOP: OnceLock<std::thread::JoinHandle<()>> = OnceLock::new();
static TEST_LOCK: Mutex<()> = Mutex::new(());
static TRACING: OnceLock<Tracing> = OnceLock::new();

struct Tracing {
    flush_guard: otlp::FlushGuard,
    leaks: Mutex<mpsc::Receiver<SecretLeak>>,
}

pub struct TimeoutError;

/// Run a GUI test and panic if the test fails, or if it leaks secrets into the traces.
pub fn run_test<T, F>(test: T)
where
    T: FnOnce() -> F + Send + 'static,
    F: Future + 'static,
    F::Output: Send,
{
    // Let only one test run at a time. The slint backend seems to get
    // overwhelmed with parallel tests and the tests start timing out.
    // A failed test poisons the lock, but that doesn't affect other tests.
    let _test_guard = TEST_LOCK.lock().unwrap_or_else(PoisonError::into_inner);

    let tracing = init_tracing();
    let _otlp_flush_guard = tracing.flush_guard.clone();

    init_event_loop();

    let (result_tx, result_rx) = oneshot::channel();
    let (handle_tx, handle_rx) = oneshot::channel();
    slint::invoke_from_event_loop(move || {
        let handle = slint::spawn_local(async move {
            let result = AssertUnwindSafe(test()).catch_unwind().await;
            result_tx.send(result).unwrap();
        })
        .unwrap();
        handle_tx.send(handle).unwrap();
    })
    .unwrap();

    let handle = handle_rx.recv_timeout(Duration::from_secs(15)).unwrap();
    let result = result_rx.recv_timeout(Duration::from_secs(120));

    let leaks = tracing.leaks.lock().unwrap_or_else(PoisonError::into_inner);
    let leak_report = create_leak_report(leaks.try_iter());

    // If the test itself failed, only print the leaks, so that they don't hide
    // the original error.
    if !matches!(result, Ok(Ok(_)))
        && let Some(leak_report) = &leak_report
    {
        eprintln!("{leak_report}");
    }

    match result {
        Ok(Ok(_)) => {
            if let Some(leak_report) = leak_report {
                panic!("{leak_report}");
            }
        }
        Ok(Err(panic)) => resume_unwind(panic),
        Err(_) => {
            handle.abort();
            panic!("the test timed out");
        }
    }
}

/// Initializes tracing with secret leak detection once per process using the [`TRACING`] static.
fn init_tracing() -> &'static Tracing {
    TRACING.get_or_init(|| {
        let (leak_tx, leak_rx) = mpsc::channel();
        let leak_detector = SecretLeakDetector::new(
            all_secrets()
                .into_iter()
                .map(|secret| Secret::try_from(secret).expect("secrets are utf-8 and contain no sentinel bytes"))
                .collect(),
            leak_tx,
        );
        let (subscriber, flush_guard) = create_subscriber(Some(leak_detector));
        set_global_default(subscriber).expect("could not set global subscriber");
        Tracing { flush_guard, leaks: Mutex::new(leak_rx) }
    })
}

/// Initializes the event loop once per process using the [`EVENT_LOOP`] static.
fn init_event_loop() {
    EVENT_LOOP.get_or_init(|| {
        let handle = std::thread::spawn(|| {
            i_slint_backend_testing::init_integration_test_with_system_time();
            slint::run_event_loop_until_quit().unwrap();
        });

        // Wait until the spawned thread eventually starts running the event loop.
        // Unfortunately the only way to poll this is by repeatedly trying to spawn
        // something on the event loop.
        while slint::invoke_from_event_loop(|| {}).is_err() {
            std::thread::yield_now();
        }

        handle
    });
}

/// Sleep until the provided condition becomes true or the timeout expires.
pub async fn sleep_until_condition(mut condition: impl FnMut() -> bool, timeout: Duration) -> Result<(), TimeoutError> {
    let deadline = Instant::now() + timeout;
    while !condition() {
        if Instant::now() >= deadline {
            return Err(TimeoutError);
        }
        SlintRuntime.timer().sleep(Duration::from_millis(20)).await;
    }
    Ok(())
}
