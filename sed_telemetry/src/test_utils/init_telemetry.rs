//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::io::Write;

use opentelemetry_sdk::trace::SpanExporter;
use tracing_subscriber::Registry;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::otlp;
use crate::test_utils::secret::SecretLeakDetector;

/// Initializes the network OTLP exporter with optional secret leak detection.
///
/// The network exporter may fail to initialize. In that case, a dummy exporter
/// is initialized so that leak detection can still work. If the dummy exporter
/// fails too, [`None`] is returned, and there is no fallback to stdout.
#[must_use]
pub fn init_telemetry(secret_detector: Option<SecretLeakDetector>) -> Option<otlp::FlushGuard> {
    match otlp::create_network_exporter() {
        Ok(exporter) => init_with_exporter(exporter, secret_detector),
        // Span processors only work when there is an exporter. In case the network
        // exporter is not usable, initialize a file exporter that simply discards
        // everything.
        Err(_) if secret_detector.is_some() => match otlp::create_file_exporter(NoopFile) {
            Ok(_) => todo!(),
            Err(err) => {
                // Log that setting up the noop exporter failed.
                eprintln!("create_file_exporter(noop) failed: {err}");
                None
            }
        },
        Err(err) => {
            // Log that setting up the network exporter failed.
            eprintln!("create_network_exporter failed: {err}");
            None
        }
    }
}

fn init_with_exporter(
    exporter: impl SpanExporter + 'static,
    secret_detector: Option<SecretLeakDetector>,
) -> Option<otlp::FlushGuard> {
    let builder = otlp::LayerBuilder::new()
        .with_batch_exporter(exporter)
        .with_service_name("with_tracing")
        .with_service_version(env!("CARGO_PKG_VERSION"));
    let builder = if let Some(secret_detector) = secret_detector {
        builder.with_span_processor(secret_detector)
    } else {
        builder
    };
    let (layer, sdk_tracer_provider) = builder.build();
    let registry = Registry::default().with(layer);
    registry.init();
    Some(otlp::FlushGuard::new(sdk_tracer_provider))
}

#[derive(Debug)]
struct NoopFile;

impl Write for NoopFile {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
