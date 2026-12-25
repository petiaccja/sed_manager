//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::sync::OnceLock;

use tracing::subscriber::set_global_default;

use crate::otlp;
use crate::test_utils::create_subscriber;

static INITIALIZED: OnceLock<otlp::FlushGuard> = OnceLock::new();

pub fn with_tracing() -> otlp::FlushGuard {
    INITIALIZED
        .get_or_init(|| {
            let (subscriber, flush_guard) = create_subscriber(None);
            set_global_default(subscriber).expect("could not set global subscriber");
            flush_guard
        })
        .clone()
}

#[cfg(test)]
mod tests {
    use sed_telemetry_macros::with_tracing;

    #[test]
    #[with_tracing]
    fn blocking() {}
}
