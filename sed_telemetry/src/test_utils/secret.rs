//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::collections::HashSet;
use std::fmt::{Debug, Display};
use std::sync::mpsc;
use std::time::Duration;

use opentelemetry::trace::Event;
use opentelemetry::{Key, KeyValue};
use opentelemetry::{SpanId, TraceId, trace::Status};
use opentelemetry_sdk::{
    error::OTelSdkResult,
    trace::{Span, SpanData, SpanProcessor},
};
use opentelemetry_semantic_conventions::attribute::{CODE_FILE_PATH, CODE_LINE_NUMBER};

pub struct SecretLeakDetector {
    known_secrets: Vec<Secret>,
    leak_processor: Box<dyn SecretLeakProcessor + Send + Sync>,
}

impl SecretLeakDetector {
    pub fn new(known_secrets: Vec<Secret>, leak_processor: impl SecretLeakProcessor + Send + Sync + 'static) -> Self {
        Self { known_secrets, leak_processor: Box::new(leak_processor) }
    }

    fn check(&self, value: &str, create_leak: impl Fn(&Secret) -> SecretLeak) {
        // Most values are too short for any of the secrets, so don't waste time parsing them.
        if !self.known_secrets.iter().any(|secret| secret.fits_into(value)) {
            return;
        }
        let value = ParsedValue::new(value);
        for secret in self.known_secrets.iter().filter(|secret| secret.is_contained_in(&value)) {
            self.leak_processor.on_leak(create_leak(secret));
        }
    }
}

impl SpanProcessor for SecretLeakDetector {
    fn on_start(&self, _span: &mut Span, _cx: &opentelemetry::Context) {}

    fn on_end(&self, span: SpanData) {
        let SpanData { name, attributes, events, status, .. } = &span;

        // Check the span name.
        self.check(name, |secret| SecretLeak::from_span_name(&span, secret));

        // Check the span attributes.
        for KeyValue { key, value, .. } in attributes {
            let create_leak = |secret: &Secret| SecretLeak::from_span_attribute(&span, secret, key);
            self.check(key.as_str(), create_leak);
            self.check(&value.as_str(), create_leak);
        }

        // Check the span events.
        for (event_idx, event) in events.iter().enumerate() {
            // Check the event name.
            self.check(&event.name, |secret| SecretLeak::from_event_name(&span, secret, event_idx));

            // Check the event attributes.
            for KeyValue { key, value, .. } in &event.attributes {
                let create_leak = |secret: &Secret| SecretLeak::from_event_attribute(&span, secret, event_idx, key);
                self.check(key.as_str(), create_leak);
                self.check(&value.as_str(), create_leak);
            }
        }

        // Check the span status.
        if let Status::Error { description } = status {
            self.check(description, |secret| SecretLeak::from_span_status(&span, secret));
        }
    }

    fn force_flush(&self) -> OTelSdkResult {
        OTelSdkResult::Ok(())
    }

    fn shutdown_with_timeout(&self, _timeout: Duration) -> OTelSdkResult {
        OTelSdkResult::Ok(())
    }
}

impl Debug for SecretLeakDetector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecretLeakDetector")
            .field("known_secrets", &self.known_secrets)
            .field("leak_processor", &"<?>")
            .finish()
    }
}

fn get_source_file(attributes: &[KeyValue]) -> Option<String> {
    attributes.iter().find(|kvp| kvp.key.as_str() == CODE_FILE_PATH).map(|kvp| kvp.value.to_string())
}

fn get_source_line(attributes: &[KeyValue]) -> Option<u64> {
    attributes.iter().find(|kvp| kvp.key.as_str() == CODE_LINE_NUMBER).and_then(|kvp| match &kvp.value {
        opentelemetry::Value::I64(value) => Some(*value as u64),
        _ => None,
    })
}

pub struct SecretLeak {
    trace_id: TraceId,
    span_id: SpanId,
    span_name: String,
    source_file: Option<String>,
    source_line: Option<u64>,
    content: String,
    field: String,
}

impl SecretLeak {
    pub fn from_span_name(span: &SpanData, content: &Secret) -> Self {
        Self::from_span(span, content, "name".to_owned())
    }

    pub fn from_span_attribute(span: &SpanData, content: &Secret, attribute: &Key) -> Self {
        Self::from_span(span, content, format!("attributes[{}]", attribute.as_str()))
    }

    pub fn from_span_status(span: &SpanData, content: &Secret) -> Self {
        Self::from_span(span, content, "status".to_owned())
    }

    fn from_span(span: &SpanData, content: &Secret, field: String) -> Self {
        Self {
            trace_id: span.span_context.trace_id(),
            span_id: span.span_context.span_id(),
            span_name: span.name.to_string(),
            source_file: get_source_file(&span.attributes),
            source_line: get_source_line(&span.attributes),
            content: content.to_string(),
            field,
        }
    }

    pub fn from_event_name(span: &SpanData, content: &Secret, event_idx: usize) -> Self {
        let event = &span.events[event_idx];
        Self::from_event(span, content, event, format!("event[{event_idx}].name"))
    }

    pub fn from_event_attribute(span: &SpanData, content: &Secret, event_idx: usize, attribute: &Key) -> Self {
        let event = &span.events[event_idx];
        Self::from_event(span, content, event, format!("event[{event_idx}].attributes[{}]", attribute.as_str()))
    }

    fn from_event(span: &SpanData, content: &Secret, event: &Event, field: String) -> Self {
        Self {
            trace_id: span.span_context.trace_id(),
            span_id: span.span_context.span_id(),
            span_name: span.name.to_string(),
            source_file: get_source_file(&event.attributes).or_else(|| get_source_file(&span.attributes)),
            source_line: get_source_line(&event.attributes).or_else(|| get_source_line(&span.attributes)),
            content: content.to_string(),
            field,
        }
    }
}

impl Display for SecretLeak {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let file = self.source_file.as_deref().unwrap_or("<file_unknown>");
        let line = self.source_line.unwrap_or_default();
        let trace_id = &self.trace_id;
        let id = &self.span_id;
        let name = &self.span_name;
        let field = &self.field;
        let content = &self.content;
        write!(
            f,
            "error: secret `{content}` leaked in `{field}`\n --> {file}:{line}\n trace {trace_id}\n span {name} ({id})"
        )
    }
}

/// Creates a human-readable report of the leaks, or returns `None` if there are none.
///
/// The same line of code may leak many times, but it's reported only once for
/// each field of the span.
#[must_use]
pub fn create_leak_report(leaks: impl IntoIterator<Item = SecretLeak>) -> Option<String> {
    let mut seen = HashSet::new();
    let unique_leaks: Vec<_> = leaks
        .into_iter()
        .filter(|leak| seen.insert((leak.source_file.clone(), leak.source_line, leak.field.clone())))
        .map(|leak| leak.to_string())
        .collect();
    (!unique_leaks.is_empty())
        .then(|| format!("found {} secret leak(s) in the traces:\n\n{}", unique_leaks.len(), unique_leaks.join("\n\n")))
}

#[derive(Debug)]
pub struct Secret {
    bytes: Vec<u8>,
    /// The bytes as continuous, lowercase, two-digit hexadecimal numbers.
    hex: String,
}

impl Secret {
    /// Checks if the secret appears in the value in any of the known formats.
    ///
    /// The following formats are recognized:
    /// - plain text,
    /// - a sequence of decimal or hexadecimal bytes, regardless of the
    ///   separators, letter case, or `0x` prefixes,
    /// - a continuous string of two-digit hexadecimal bytes.
    ///
    /// An empty secret never matches.
    #[must_use]
    pub fn contains_match(&self, value: &str) -> bool {
        self.fits_into(value) && self.is_contained_in(&ParsedValue::new(value))
    }

    /// Checks if the value is long enough to contain the secret.
    ///
    /// Each byte takes up at least one character in every format. An empty
    /// secret doesn't fit into anything, as it must never match.
    fn fits_into(&self, value: &str) -> bool {
        !self.bytes.is_empty() && value.len() >= self.bytes.len()
    }

    fn is_contained_in(&self, value: &ParsedValue) -> bool {
        self.fits_into(value.text)
            && (self.matches_text(value.text)
                || self.matches_byte_sequence(&value.decimal_words)
                || self.matches_byte_sequence(&value.hex_words)
                || value.lowercase.contains(&self.hex))
    }

    fn matches_text(&self, value: &str) -> bool {
        str::from_utf8(&self.bytes).is_ok_and(|text| value.contains(text))
    }

    /// Checks if the words, starting from any of them, are equal to the secret's bytes.
    ///
    /// Compares whole numbers instead of their text, so that `15, 101` is not
    /// found in `115, 101`. Words that are not bytes interrupt the sequence.
    fn matches_byte_sequence(&self, words: &[Option<u8>]) -> bool {
        words
            .windows(self.bytes.len())
            .any(|candidate| candidate.iter().zip(&self.bytes).all(|(word, byte)| *word == Some(*byte)))
    }
}

/// A traced value converted to the formats in which it's compared to the secrets.
///
/// The detector runs on the thread that ends the span, so it must be fast to not
/// disturb the timing of the tests. The conversions are the expensive part, therefore
/// they are done only once per value, and not for each secret.
struct ParsedValue<'a> {
    text: &'a str,
    lowercase: String,
    /// The words of the text as decimal bytes, `None` for words that are not.
    decimal_words: Vec<Option<u8>>,
    /// The words of the text as hexadecimal bytes, `None` for words that are not.
    hex_words: Vec<Option<u8>>,
}

impl<'a> ParsedValue<'a> {
    fn new(text: &'a str) -> Self {
        let words = text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty());
        let (decimal_words, hex_words) = words.map(|word| (word.parse().ok(), parse_hex_byte(word))).unzip();
        Self { text, lowercase: text.to_ascii_lowercase(), decimal_words, hex_words }
    }
}

/// Parses a hexadecimal byte with an optional `0x` prefix.
fn parse_hex_byte(word: &str) -> Option<u8> {
    let digits = word.strip_prefix("0x").or_else(|| word.strip_prefix("0X")).unwrap_or(word);
    u8::from_str_radix(digits, 16).ok()
}

impl From<&str> for Secret {
    fn from(value: &str) -> Self {
        Self::from(value.as_bytes().to_owned())
    }
}

impl From<Vec<u8>> for Secret {
    fn from(bytes: Vec<u8>) -> Self {
        let hex = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        Self { bytes, hex }
    }
}

impl Display for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&String::from_utf8_lossy(&self.bytes))
    }
}

pub trait SecretLeakProcessor {
    fn on_leak(&self, leak: SecretLeak);
}

impl SecretLeakProcessor for mpsc::Sender<SecretLeak> {
    fn on_leak(&self, leak: SecretLeak) {
        let _: Result<_, _> = self.send(leak);
    }
}

#[cfg(test)]
mod tests {
    use std::marker::PhantomData;
    use std::time::SystemTime;

    use googletest::{assert_that, matchers::*};
    use opentelemetry::trace::{SpanContext, SpanKind};
    use opentelemetry::{Array, InstrumentationScope, StringValue, Value};
    use opentelemetry_sdk::trace::{SpanEvents, SpanLinks};
    use rstest::rstest;
    use sed_packet::{
        packet::{ComPacket, Packet, SubPacket, SubPacketKind},
        token_stream::ToTokens,
    };
    use sorbit::ser_de::ToBytes;
    use tracing::{info, instrument, subscriber::set_default};

    use crate::test_utils::create_subscriber;

    use super::*;

    const SECRET: &str = "secret:bce0e4ff-5543-423e-8fce-72f2762e152f";

    #[instrument]
    fn leak_string() {
        info!(secret = %SECRET);
    }

    #[instrument]
    fn leak_decimal_bytes_debug() {
        info!(secret = ?SECRET.as_bytes());
    }

    #[instrument]
    fn leak_decimal_bytes_comma() {
        let decimal = SECRET.as_bytes().iter().map(|byte| format!("{byte}")).collect::<Vec<_>>().join(", ");
        info!(secret = %decimal);
    }

    #[instrument]
    fn leak_decimal_bytes_space() {
        let decimal = SECRET.as_bytes().iter().map(|byte| format!("{byte}")).collect::<Vec<_>>().join(" ");
        info!(secret = %decimal);
    }

    #[instrument]
    fn leak_hex_bytes_comma() {
        let hex = SECRET.as_bytes().iter().map(|byte| format!("{byte:X}")).collect::<Vec<_>>().join(", ");
        info!(secret = %hex);
    }

    #[instrument]
    fn leak_hex_bytes_space() {
        let hex = SECRET.as_bytes().iter().map(|byte| format!("{byte:X}")).collect::<Vec<_>>().join(" ");
        info!(secret = %hex);
    }

    #[instrument]
    fn leak_hex_bytes_continuous() {
        let hex = SECRET.as_bytes().iter().map(|byte| format!("{byte:X}")).collect::<Vec<_>>().join("");
        info!(secret = %hex);
    }

    #[instrument]
    fn leak_tokens() {
        let tokens = SECRET.to_tokens().unwrap();
        info!(secret = ?tokens);
    }

    #[instrument]
    fn leak_sub_packet() {
        let tokens = SECRET.to_tokens().unwrap();
        let sub_packet = SubPacket { kind: SubPacketKind::Data, length: PhantomData, payload: tokens };
        info!(secret = ?sub_packet);
    }

    #[instrument]
    fn leak_packet() {
        let tokens = SECRET.to_tokens().unwrap();
        let sub_packet = SubPacket { kind: SubPacketKind::Data, length: PhantomData, payload: tokens };
        let packet = Packet { payload: vec![sub_packet], ..Default::default() };
        info!(secret = ?packet);
    }

    #[instrument]
    fn leak_com_packet() {
        let tokens = SECRET.to_tokens().unwrap();
        let sub_packet = SubPacket { kind: SubPacketKind::Data, length: PhantomData, payload: tokens };
        let packet = Packet { payload: vec![sub_packet], ..Default::default() };
        let com_packet = ComPacket { payload: vec![packet], ..Default::default() };
        info!(secret = ?com_packet);
    }

    #[instrument]
    fn leak_ioctl() {
        let tokens = SECRET.to_tokens().unwrap();
        let sub_packet = SubPacket { kind: SubPacketKind::Data, length: PhantomData, payload: tokens };
        let packet = Packet { payload: vec![sub_packet], ..Default::default() };
        let com_packet = ComPacket { payload: vec![packet], ..Default::default() };
        let data = com_packet.to_bytes().unwrap();
        info!(secret = ?data);
    }

    #[rstest]
    #[case::string(leak_string)]
    #[case::decimal_bytes(leak_decimal_bytes_debug)]
    #[case::decimal_bytes(leak_decimal_bytes_comma)]
    #[case::decimal_bytes(leak_decimal_bytes_space)]
    #[case::hex_bytes(leak_hex_bytes_comma)]
    #[case::hex_bytes(leak_hex_bytes_space)]
    #[case::hex_bytes(leak_hex_bytes_continuous)]
    #[case::tokens(leak_tokens)]
    #[case::sub_packet(leak_sub_packet)]
    #[case::packet(leak_packet)]
    #[case::com_packet(leak_com_packet)]
    #[case::ioctl(leak_ioctl)]
    fn detect_leak(#[case] leak_fn: impl FnOnce()) {
        let (tx, rx) = mpsc::channel();
        {
            let leak_detector = SecretLeakDetector::new(vec![Secret::from(SECRET)], tx);
            let (registry, _otlp_guard) = create_subscriber(Some(leak_detector));
            let _subscriber_guard = set_default(registry);
            leak_fn();
        }

        let leak = rx.try_recv().expect("a secret leak is expected");
        assert_that!(leak.content, eq(SECRET));
    }

    #[test]
    fn detect_no_leak() {
        let (tx, rx) = mpsc::channel();
        {
            let leak_detector = SecretLeakDetector::new(vec![Secret::from("another secret"), Secret::from("")], tx);
            let (registry, _otlp_guard) = create_subscriber(Some(leak_detector));
            let _subscriber_guard = set_default(registry);
            leak_string();
            leak_ioctl();
        }

        assert!(rx.try_recv().is_err());
    }

    fn create_leak(source_line: u64, field: &str) -> SecretLeak {
        SecretLeak {
            trace_id: TraceId::INVALID,
            span_id: SpanId::INVALID,
            span_name: "span".into(),
            source_file: Some("src/lib.rs".into()),
            source_line: Some(source_line),
            content: SECRET.into(),
            field: field.into(),
        }
    }

    #[test]
    fn leak_report_empty() {
        assert_that!(create_leak_report([]), none());
    }

    #[test]
    fn leak_report_lists_each_source_once() {
        let leaks = [
            create_leak(1, "field_a"),
            create_leak(1, "field_a"),
            create_leak(1, "field_b"),
            create_leak(2, "field_a"),
        ];
        let report = create_leak_report(leaks).unwrap();
        assert_that!(report, starts_with("found 3 secret leak(s)"));
        assert_that!(report.matches("src/lib.rs:1\n").count(), eq(2));
        assert_that!(report.matches("src/lib.rs:2\n").count(), eq(1));
    }

    /// Creates a span with all the scanned components filled in, but without secrets.
    fn create_span_data() -> SpanData {
        let create_attributes = || {
            vec![
                KeyValue::new("key_0", "value_0"),
                KeyValue::new("key_1", "value_1"),
            ]
        };
        let create_event = |name: &'static str| Event::new(name, SystemTime::UNIX_EPOCH, create_attributes(), 0);
        let mut events = SpanEvents::default();
        events.events = vec![create_event("event_0"), create_event("event_1")];

        SpanData {
            span_context: SpanContext::NONE,
            parent_span_id: SpanId::INVALID,
            parent_span_is_remote: false,
            span_kind: SpanKind::Internal,
            name: "span".into(),
            start_time: SystemTime::UNIX_EPOCH,
            end_time: SystemTime::UNIX_EPOCH,
            attributes: create_attributes(),
            dropped_attributes_count: 0,
            events,
            links: SpanLinks::default(),
            status: Status::error("description"),
            instrumentation_scope: InstrumentationScope::default(),
        }
    }

    /// Runs the detector on the span and returns the field of each reported leak.
    fn find_leaked_fields(span: SpanData) -> Vec<String> {
        let (tx, rx) = mpsc::channel();
        SecretLeakDetector::new(vec![Secret::from(SECRET)], tx).on_end(span);
        rx.try_iter().map(|leak| leak.field).collect()
    }

    fn secret_string_array() -> Value {
        Value::Array(Array::String(vec![StringValue::from("other"), StringValue::from(SECRET)]))
    }

    fn secret_integer_array() -> Value {
        Value::Array(Array::I64(SECRET.bytes().map(i64::from).collect()))
    }

    #[rstest]
    #[case::name(|span: &mut SpanData| span.name = SECRET.into(), "name")]
    #[case::status(|span: &mut SpanData| span.status = Status::error(SECRET), "status")]
    #[case::attribute_key(|span: &mut SpanData| span.attributes[0].key = SECRET.into(), &format!("attributes[{SECRET}]"))]
    #[case::attribute_value(|span: &mut SpanData| span.attributes[0].value = SECRET.into(), "attributes[key_0]")]
    #[case::attribute_value_last(|span: &mut SpanData| span.attributes[1].value = SECRET.into(), "attributes[key_1]")]
    #[case::attribute_string_array(|span: &mut SpanData| span.attributes[0].value = secret_string_array(), "attributes[key_0]")]
    #[case::attribute_integer_array(|span: &mut SpanData| span.attributes[0].value = secret_integer_array(), "attributes[key_0]")]
    #[case::event_name(|span: &mut SpanData| span.events.events[0].name = SECRET.into(), "event[0].name")]
    #[case::event_name_last(|span: &mut SpanData| span.events.events[1].name = SECRET.into(), "event[1].name")]
    #[case::event_attribute_key(|span: &mut SpanData| span.events.events[0].attributes[0].key = SECRET.into(), &format!("event[0].attributes[{SECRET}]"))]
    #[case::event_attribute_value(|span: &mut SpanData| span.events.events[0].attributes[0].value = SECRET.into(), "event[0].attributes[key_0]")]
    #[case::event_attribute_value_last(|span: &mut SpanData| span.events.events[1].attributes[1].value = SECRET.into(), "event[1].attributes[key_1]")]
    fn detect_leak_in_span_data(#[case] insert_secret: fn(&mut SpanData), #[case] expected_field: &str) {
        let mut span = create_span_data();
        insert_secret(&mut span);
        assert_that!(find_leaked_fields(span), elements_are![eq(expected_field)]);
    }

    #[test]
    fn detect_no_leak_in_span_data() {
        assert_that!(find_leaked_fields(create_span_data()), is_empty());
    }

    #[rstest]
    #[case::text("secret", "the secret is out")]
    #[case::decimal_no_space("secret", "[115,101,99,114,101,116]")]
    #[case::decimal_pretty("secret", &format!("{:#?}", Some(b"secret")))]
    #[case::decimal_surrounded("secret", "[208, 6, 115, 101, 99, 114, 101, 116, 0]")]
    #[case::hex_lowercase("jklmno", "6a 6b 6c 6d 6e 6f")]
    #[case::hex_uppercase("jklmno", "6A 6B 6C 6D 6E 6F")]
    #[case::hex_prefix("secret", "[0x73, 0x65, 0x63, 0x72, 0x65, 0x74]")]
    #[case::hex_colon("secret", "73:65:63:72:65:74")]
    #[case::hex_debug("secret", &format!("{:02x?}", b"secret"))]
    #[case::hex_unpadded("\x01\x0a\x7f", "1, a, 7f")]
    #[case::hex_padded("\x01\x0a\x7f", "01, 0a, 7f")]
    #[case::hex_continuous_lowercase("jklmno", "6a6b6c6d6e6f")]
    #[case::hex_continuous_uppercase("jklmno", "6A6B6C6D6E6F")]
    #[case::hex_continuous_prefix("secret", "0x736563726574")]
    #[case::hex_continuous_padded("\x01\x0a\x7f", "010a7f")]
    #[case::non_ascii("jelszó", &format!("{:?}", "jelszó".as_bytes()))]
    fn contains_match(#[case] secret: &str, #[case] value: &str) {
        assert!(Secret::from(secret).contains_match(value), "`{secret:?}` should be found in `{value}`");
    }

    #[rstest]
    #[case::empty_value("secret", "")]
    #[case::empty_secret("", "[115, 101, 99]")]
    #[case::empty_secret_and_value("", "")]
    #[case::unrelated_text("secret", "take_ownership")]
    #[case::unrelated_bytes("secret", "[1, 2, 3, 4, 5, 6, 7, 8]")]
    #[case::text_case_differs("secret", "SECRET")]
    #[case::truncated("secret", "[115, 101, 99, 114, 101]")]
    #[case::reordered("secret", "[101, 115, 99, 114, 101, 116]")]
    #[case::interrupted_by_byte("secret", "[115, 101, 99, 0, 114, 101, 116]")]
    #[case::interrupted_by_word("secret", "[115, 101, 99], other: [114, 101, 116]")]
    #[case::first_number_longer("\x0fe", "[115, 101]")]
    #[case::last_number_longer("e\x0b", "[101, 116]")]
    #[case::number_too_large("secret", "[371, 357, 355, 370, 357, 372]")]
    fn contains_no_match(#[case] secret: &str, #[case] value: &str) {
        assert!(!Secret::from(secret).contains_match(value), "`{secret:?}` should not be found in `{value}`");
    }
}
