//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::sync::{Arc, Mutex, OnceLock, PoisonError, mpsc};

use sed_virtual_device::credentials::all_secrets;
use tracing::subscriber::set_global_default;

use crate::otlp;
use crate::test_utils::{Secret, SecretLeak, SecretLeakDetector, create_leak_report, create_subscriber};

static INITIALIZED: OnceLock<(otlp::FlushGuard, LeakReporter)> = OnceLock::new();

pub fn with_tracing() -> (otlp::FlushGuard, LeakReporter) {
    INITIALIZED
        .get_or_init(|| {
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
            (flush_guard, LeakReporter { leak_rx: Arc::new(Mutex::new(leak_rx)) })
        })
        .clone()
}

#[derive(Debug, Clone)]
pub struct LeakReporter {
    leak_rx: Arc<Mutex<mpsc::Receiver<SecretLeak>>>,
}

impl Drop for LeakReporter {
    fn drop(&mut self) {
        let leak_rx = self.leak_rx.lock().unwrap_or_else(PoisonError::into_inner);
        let leak_report = create_leak_report(leak_rx.try_iter());
        if let Some(leak_report) = leak_report {
            if std::thread::panicking() {
                eprintln!("{leak_report}");
            } else {
                panic!("{leak_report}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use sed_telemetry_macros::with_tracing;

    #[test]
    #[with_tracing]
    fn blocking() {}
}
