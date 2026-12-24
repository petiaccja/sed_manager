//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use tracing::Subscriber;
use tracing_subscriber::Registry;
use tracing_subscriber::layer::SubscriberExt;

use crate::otlp;
use crate::test_utils::secret::SecretLeakDetector;

/// Creates a tracing registry that exports to the network OTLP endpoint, with
/// optional secret leak detection.
///
/// The registry is not installed, the caller has to set it as the global or the
/// thread-local default subscriber. Drop the returned guard only after the
/// registry is no longer in use, so that all spans are flushed.
///
/// If the network exporter cannot be created (e.g. no live endpoint), nothing is
/// exported, but the registry and the secret leak detection still work.
pub fn create_telemetry_registry(secret_detector: Option<SecretLeakDetector>) -> (impl Subscriber, otlp::FlushGuard) {
    let builder = otlp::LayerBuilder::new()
        .with_service_name("with_tracing")
        .with_service_version(env!("CARGO_PKG_VERSION"));

    let builder = match otlp::create_network_exporter() {
        Ok(exporter) => builder.with_batch_exporter(exporter),
        Err(err) => {
            eprintln!("create_network_exporter failed: {err}");
            builder
        }
    };

    let builder = match secret_detector {
        Some(secret_detector) => builder.with_span_processor(secret_detector),
        None => builder,
    };

    let (layer, sdk_tracer_provider) = builder.build();
    let registry = Registry::default().with(layer);
    (registry, otlp::FlushGuard::new(sdk_tracer_provider))
}
