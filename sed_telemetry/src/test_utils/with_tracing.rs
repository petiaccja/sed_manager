//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::sync::OnceLock;

use tracing::subscriber::set_global_default;

use crate::otlp;
use crate::test_utils::create_subscriber;

static INITIALIZED: OnceLock<Option<otlp::FlushGuard>> = OnceLock::new();

#[must_use]
pub fn with_tracing() -> Option<otlp::FlushGuard> {
    let maybe_guard = INITIALIZED.get_or_init(|| {
        let (subscriber, flush_guard) = create_subscriber(None);
        set_global_default(subscriber).expect("could not set global subscriber");
        Some(flush_guard)
    });

    maybe_guard.clone()
}

#[cfg(test)]
mod tests {
    use sed_telemetry_macros::with_tracing;

    #[test]
    #[with_tracing]
    fn blocking() {}
}
