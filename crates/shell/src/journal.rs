//! Journal lines that systemd can filter, with places and coordinates removed.
//!
//! `journalctl -p warning` only shows lines whose syslog priority is warning
//! or higher. A unit that captures stdout stores every line as info unless
//! the line starts with `<N>`. This formatter writes that prefix and strips
//! a street, a place name, or a coordinate before the line is emitted.

use std::fmt;
use std::io::{self, Write};
use std::sync::{Arc, Mutex};

use tracing::{Event, Subscriber};
use tracing_subscriber::fmt::format::{Format, FormatEvent, FormatFields, Full, Writer};
use tracing_subscriber::fmt::{FmtContext, MakeWriter};
use tracing_subscriber::registry::LookupSpan;

/// Starts the process log. `targets` keeps the module path (the web
/// server wants it; the BLE services do not). `stderr` matches the
/// BLE action tool, which has always written its log there.
pub fn init_journal_tracing(default_filter: &str, targets: bool, stderr: bool) {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| default_filter.into());
    let format = JournalFormat::new(Format::default().with_target(targets).with_ansi(false));
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .event_format(format);
    if stderr {
        builder.with_writer(io::stderr).init();
    } else {
        builder.init();
    }
}

/// Runs `log` with the production journal formatter and returns the text
/// that would have been written. Tests use this to fail when a place or a
/// coordinate reaches the log.
#[doc(hidden)]
pub fn capture_journal_for_test(log: impl FnOnce()) -> String {
    let buf = SharedBuf(Arc::new(Mutex::new(Vec::new())));
    let format = JournalFormat::new(Format::default().with_target(false).with_ansi(false));
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_max_level(tracing::Level::TRACE)
        .event_format(format)
        .with_writer(buf.clone())
        .finish();
    tracing::subscriber::with_default(subscriber, log);
    String::from_utf8(buf.0.lock().expect("log buffer").clone()).unwrap_or_default()
}

#[derive(Clone)]
struct SharedBuf(Arc<Mutex<Vec<u8>>>);

struct Buf(SharedBuf);

impl Write for Buf {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.0.lock().expect("log buffer").extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for SharedBuf {
    type Writer = Buf;
    fn make_writer(&'a self) -> Self::Writer {
        Buf(self.clone())
    }
}

pub struct JournalFormat<F = Format<Full>> {
    inner: F,
}

impl<F> JournalFormat<F> {
    pub fn new(inner: F) -> Self {
        Self { inner }
    }
}

impl<S, N, F> FormatEvent<S, N> for JournalFormat<F>
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
    F: FormatEvent<S, N>,
{
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let mut raw = String::new();
        self.inner.format_event(ctx, Writer::new(&mut raw), event)?;
        let priority = syslog_priority(*event.metadata().level());
        write!(writer, "<{priority}>{}", redact_for_log(&raw))
    }
}

fn syslog_priority(level: tracing::Level) -> u8 {
    match level {
        tracing::Level::ERROR => 3,
        tracing::Level::WARN => 4,
        tracing::Level::INFO => 6,
        tracing::Level::DEBUG | tracing::Level::TRACE => 7,
    }
}

/// Removes a street, a place name, or a coordinate from a log line.
/// `location=present` and `location=absent` stay, because those words are
/// not a place.
pub fn redact_for_log(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while !rest.is_empty() {
        match next_secret(rest) {
            Some(hit) => {
                out.push_str(&rest[..hit.copy]);
                out.push_str(hit.insert);
                rest = &rest[hit.resume..];
            }
            None => {
                out.push_str(rest);
                break;
            }
        }
    }
    out
}

struct Hit {
    /// Bytes of `rest` to copy unchanged before the replacement.
    copy: usize,
    /// Bytes of `rest` consumed, including `copy`.
    resume: usize,
    insert: &'static str,
}

fn next_secret(rest: &str) -> Option<Hit> {
    let (at, key) = find_key(rest)?;
    let after_key = at + key.len();
    let tail = &rest[after_key..];
    let Some((value_at, value_len, safe)) = take_value(key, tail) else {
        // The word is not a field. Copy through it so the scan moves on.
        return Some(Hit { copy: after_key, resume: after_key, insert: "" });
    };
    if safe {
        return Some(Hit {
            copy: after_key + value_at + value_len,
            resume: after_key + value_at + value_len,
            insert: "",
        });
    }
    Some(Hit {
        copy: after_key + value_at,
        resume: after_key + value_at + value_len,
        insert: "redacted",
    })
}

/// Longer keys first so `location_name` wins over `location`, and
/// `latitude` wins over `lat`.
const KEYS: &[&str] = &[
    "optional_active_route_destination",
    "optional_location_name",
    "active_route_destination",
    "corrected_latitude",
    "corrected_longitude",
    "native_latitude",
    "native_longitude",
    "optional_latitude",
    "optional_longitude",
    "geo_latitude",
    "geo_longitude",
    "location_name",
    "street_address",
    "LocationName",
    "latitude",
    "longitude",
    "location",
    "lat",
    "lon",
];

fn find_key(text: &str) -> Option<(usize, &'static str)> {
    let mut best: Option<(usize, &'static str)> = None;
    for key in KEYS {
        let mut start = 0;
        while let Some(rel) = text[start..].find(key) {
            let idx = start + rel;
            if is_boundary(text, idx) {
                let replace = match best {
                    None => true,
                    Some((at, previous)) => idx < at || (idx == at && key.len() > previous.len()),
                };
                if replace {
                    best = Some((idx, key));
                }
                break;
            }
            start = idx + key.len();
            if start > text.len() {
                break;
            }
        }
    }
    best
}

fn is_boundary(text: &str, idx: usize) -> bool {
    idx == 0
        || text.as_bytes().get(idx - 1).is_some_and(|b| !b.is_ascii_alphanumeric() && *b != b'_')
}

/// `(offset of the value, length of the value, safe to keep)`.
/// `None` when this key is not followed by a value.
fn take_value(key: &str, tail: &str) -> Option<(usize, usize, bool)> {
    let bytes = tail.as_bytes();
    let mut i = 0;
    while bytes.get(i).is_some_and(|b| b.is_ascii_whitespace()) {
        i += 1;
    }
    let sep = *bytes.get(i)?;
    if sep != b'=' && sep != b':' && sep != b'(' {
        return None;
    }
    i += 1;
    while bytes.get(i).is_some_and(|b| b.is_ascii_whitespace()) {
        i += 1;
    }
    if i >= bytes.len() {
        return None;
    }
    let value = &tail[i..];
    let coordinate = key == "lat"
        || key == "lon"
        || key.ends_with("latitude")
        || key.ends_with("longitude");
    let (len, safe) = if value.starts_with('"') || value.starts_with('\'') {
        (quoted_len(value), false)
    } else if key == "location" && is_presence(value) {
        (presence_len(value), true)
    } else if coordinate && looks_numeric(value) {
        (number_len(value), false)
    } else if coordinate {
        // A coordinate key with no number is not a location value.
        return None;
    } else {
        // A place can start with a house number. Take the whole phrase,
        // not just that number.
        (place_len(value), false)
    };
    if len == 0 {
        return None;
    }
    Some((i, len, safe))
}

fn is_presence(value: &str) -> bool {
    value.starts_with("present") || value.starts_with("absent") || value.starts_with("redacted")
}

fn presence_len(value: &str) -> usize {
    if value.starts_with("present") {
        "present".len()
    } else if value.starts_with("absent") {
        "absent".len()
    } else {
        "redacted".len()
    }
}

fn quoted_len(value: &str) -> usize {
    let quote = value.as_bytes()[0];
    let mut chars = value.char_indices().skip(1);
    let mut escaped = false;
    while let Some((idx, ch)) = chars.next() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch as u32 == quote as u32 {
            return idx + ch.len_utf8();
        }
    }
    value.len()
}

fn looks_numeric(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some('-' | '+') => chars.next().is_some_and(|c| c.is_ascii_digit()),
        Some(c) => c.is_ascii_digit(),
        None => false,
    }
}

fn number_len(value: &str) -> usize {
    let bytes = value.as_bytes();
    let mut i = 0;
    if bytes.first().is_some_and(|b| *b == b'-' || *b == b'+') {
        i = 1;
    }
    let mut saw_digit = false;
    let mut saw_dot = false;
    while let Some(b) = bytes.get(i) {
        if b.is_ascii_digit() {
            saw_digit = true;
            i += 1;
        } else if *b == b'.' && !saw_dot {
            saw_dot = true;
            i += 1;
        } else {
            break;
        }
    }
    if saw_digit { i } else { 0 }
}

fn place_len(value: &str) -> usize {
    if let Some(idx) = value.find(" via ") {
        return idx;
    }
    value
        .find(['\n', ')', ','])
        .unwrap_or(value.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: &str = "LOCATIONVALUE";

    #[test]
    fn a_location_value_does_not_reach_the_journal() {
        let text = capture_journal_for_test(|| {
            tracing::info!(
                "state-poll: drive=ok({}ms) location=\"{}\" lat={} lon={}",
                12,
                PLACE,
                1.25,
                -2.5
            );
            tracing::warn!(
                "state drive reply unreadable (LocationName(\"{}\") latitude: {} longitude: {})",
                PLACE,
                1.25,
                -2.5
            );
        });
        assert!(!text.contains(PLACE), "{text}");
        assert!(!text.contains("1.25"), "{text}");
        assert!(!text.contains("-2.5"), "{text}");
        assert!(text.contains("location=redacted"), "{text}");
        assert!(text.contains("<6>"), "{text}");
        assert!(text.contains("<4>"), "{text}");
    }

    #[test]
    fn presence_words_are_not_places() {
        let line = "state-poll: drive=ok(12ms) location=present via in-process BLE\n";
        assert_eq!(redact_for_log(line), line);
        let absent = "state-poll: location gps=absent\n";
        assert_eq!(redact_for_log(absent), absent);
    }

    #[test]
    fn an_unquoted_place_after_location_is_removed() {
        let line = format!("state-poll: drive=ok(12ms) location={PLACE} via in-process BLE\n");
        let cleaned = redact_for_log(&line);
        assert!(!cleaned.contains(PLACE), "{cleaned}");
        assert!(cleaned.contains("location=redacted via"), "{cleaned}");
    }
}
