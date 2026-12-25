//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::fs::OpenOptions;
use std::path::{Path, PathBuf};

use tracing::Subscriber;
use tracing_subscriber::Registry;
use tracing_subscriber::layer::SubscriberExt;

use crate::otlp;
use crate::test_utils::secret::SecretLeakDetector;

/// The environment variable that controls the file into which JSONL traces are exported.
const TRACE_FILE_ENV_VAR: &str = "SED_MANAGER_TEST_TRACE_FILE";

/// The OTel semantic convention for the name of the Rust unit/integration test.
const TEST_CASE_NAME: &str = "test.case.name";

/// Creates a tracing subscriber that exports to the network OTLP endpoint and/or
/// to a file. Optionally, secret leak detection can be added.
///
/// To perform OTLP export, set the usual OTLP environment variables. To perform
/// file export, set the `SED_MANAGER_TEST_TRACE_FILE` env var to an absolute path.
/// The PID is appended to the file's name for uniqueness, so `/tmp/trace.jsonl`
/// becomes `/tmp/trace_<pid>.jsonl`.
///
/// When neither exporters are set, or they both failed to initialize, the traces
/// aren't exported, but the leak detection still works.
///
/// The subscriber is not installed, the caller has to set it as the global or the
/// thread-local default subscriber. Drop the returned guard only after the
/// subscriber is no longer in use, so that all spans are flushed.
pub fn create_subscriber(secret_detector: Option<SecretLeakDetector>) -> (impl Subscriber, otlp::FlushGuard) {
    let builder = otlp::LayerBuilder::new()
        .with_service_name("with_tracing")
        .with_service_version(env!("CARGO_PKG_VERSION"));

    let (builder, result) = add_network_exporter(builder);
    match result {
        Ok(()) | Err(otlp::Error::EndpointNotSpecified) => (),
        Err(err) => eprintln!("create_network_exporter failed: {err}"),
    }

    let (builder, result) = add_file_exporter(builder);
    let _ = result.inspect_err(|err| eprintln!("create_file_exporter failed: {err}"));

    let builder = match std::env::var("NEXTEST_TEST_NAME") {
        Ok(test_name) => builder.with_attribute(TEST_CASE_NAME, test_name),
        Err(_) => builder,
    };

    let builder = match secret_detector {
        Some(secret_detector) => builder.with_span_processor(secret_detector),
        None => builder,
    };

    let (layer, sdk_tracer_provider) = builder.build();
    let registry = Registry::default().with(layer);
    (registry, otlp::FlushGuard::new(sdk_tracer_provider))
}

fn add_network_exporter(builder: otlp::LayerBuilder) -> (otlp::LayerBuilder, Result<(), otlp::Error>) {
    match otlp::create_network_exporter() {
        Ok(exporter) => (builder.with_batch_exporter(exporter), Ok(())),
        Err(err) => (builder, Err(err)),
    }
}

fn add_file_exporter(builder: otlp::LayerBuilder) -> (otlp::LayerBuilder, Result<(), otlp::Error>) {
    let Ok(trace_file) = std::env::var(TRACE_FILE_ENV_VAR) else {
        return (builder, Ok(()));
    };

    let path = append_pid(Path::new(&trace_file), std::process::id());
    let file = match OpenOptions::new().truncate(true).create(true).write(true).open(path) {
        Ok(file) => file,
        Err(err) => return (builder, Err(err.into())),
    };

    // The simple exporter writes each span as soon as it ends, so the spans are
    // not lost if the test hangs or gets killed.
    match otlp::create_file_exporter(file) {
        Ok(exporter) => (builder.with_simple_exporter(exporter), Ok(())),
        Err(err) => (builder, Err(err)),
    }
}

/// Appends the PID to the file's name, but before its extension.
fn append_pid(path: &Path, pid: u32) -> PathBuf {
    let mut file_name = path.file_stem().unwrap_or_default().to_owned();
    file_name.push(format!("_{pid}"));
    if let Some(extension) = path.extension() {
        file_name.push(".");
        file_name.push(extension);
    }
    path.with_file_name(file_name)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::extension("/tmp/trace.jsonl", "/tmp/trace_42.jsonl")]
    #[case::no_extension("/tmp/trace", "/tmp/trace_42")]
    #[case::multiple_dots("/tmp.d/trace.before.jsonl", "/tmp.d/trace.before_42.jsonl")]
    fn append_pid_to_file_name(#[case] path: &str, #[case] expected: &str) {
        assert_eq!(append_pid(Path::new(path), 42), Path::new(expected));
    }
}
