use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{reload, EnvFilter, Layer};

const MAX_ENTRIES: usize = 2000;

const LOG_TARGETS: &[&str] = &[
    "nero_desktop",
    "nero_extensions",
    "nero_wasi_logging",
    "nero_media_proxy",
    "nero_portal",
    "nero_keyvalue_ttl",
    "nero_file_store",
    "anifile",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

impl LogLevel {
    pub const ALL: [LogLevel; 5] = [
        LogLevel::Error,
        LogLevel::Warn,
        LogLevel::Info,
        LogLevel::Debug,
        LogLevel::Trace,
    ];

    fn build_filter(self) -> EnvFilter {
        let level = match self {
            LogLevel::Error => "error",
            LogLevel::Warn => "warn",
            LogLevel::Info => "info",
            LogLevel::Debug => "debug",
            LogLevel::Trace => "trace",
        };
        LOG_TARGETS
            .iter()
            .fold(EnvFilter::new("warn"), |filter, target| {
                filter.add_directive(
                    format!("{target}={level}")
                        .parse()
                        .expect("valid directive"),
                )
            })
    }
}

impl fmt::Display for LogLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            LogLevel::Error => "Error",
            LogLevel::Warn => "Warn",
            LogLevel::Info => "Info",
            LogLevel::Debug => "Debug",
            LogLevel::Trace => "Trace",
        };
        f.write_str(label)
    }
}

impl From<&Level> for LogLevel {
    fn from(level: &Level) -> Self {
        match *level {
            Level::ERROR => LogLevel::Error,
            Level::WARN => LogLevel::Warn,
            Level::INFO => LogLevel::Info,
            Level::DEBUG => LogLevel::Debug,
            Level::TRACE => LogLevel::Trace,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub elapsed_secs: u64,
    pub level: LogLevel,
    pub target: String,
    pub spans: String,
    pub message: String,
}

impl LogEntry {
    pub fn formatted_time(&self) -> String {
        let hours = self.elapsed_secs / 3600;
        let minutes = (self.elapsed_secs % 3600) / 60;
        let seconds = self.elapsed_secs % 60;
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    }
}

struct Shared {
    started: Instant,
    entries: Mutex<VecDeque<LogEntry>>,
    level: Mutex<LogLevel>,
    version: AtomicU64,
}

#[derive(Clone)]
pub struct LogHandle {
    shared: Arc<Shared>,
    reload: Arc<dyn Fn(EnvFilter) + Send + Sync>,
}

impl LogHandle {
    pub fn entries(&self) -> Vec<LogEntry> {
        self.shared
            .entries
            .lock()
            .expect("log store lock poisoned")
            .iter()
            .cloned()
            .collect()
    }

    pub fn level(&self) -> LogLevel {
        *self.shared.level.lock().expect("log level lock poisoned")
    }

    pub fn set_level(&self, level: LogLevel) {
        *self.shared.level.lock().expect("log level lock poisoned") = level;
        (self.reload)(level.build_filter());
        self.shared.version.fetch_add(1, Ordering::Relaxed);
    }

    pub fn clear(&self) {
        self.shared
            .entries
            .lock()
            .expect("log store lock poisoned")
            .clear();
        self.shared.version.fetch_add(1, Ordering::Relaxed);
    }

    pub fn version(&self) -> u64 {
        self.shared.version.load(Ordering::Relaxed)
    }
}

struct StoreLayer {
    shared: Arc<Shared>,
}

struct MessageVisitor {
    message: Option<String>,
    fields: Vec<String>,
}

impl Visit for MessageVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == "message" {
            self.message = Some(format!("{value:?}"));
        } else {
            self.fields.push(format!("{}={value:?}", field.name()));
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message = Some(value.to_string());
        } else {
            self.fields.push(format!("{}={value}", field.name()));
        }
    }
}

struct SpanFields(Vec<(String, String)>);

impl SpanFields {
    fn format(&self) -> String {
        self.0
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

struct SpanVisitor<'a>(&'a mut Vec<(String, String)>);

impl Visit for SpanVisitor<'_> {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.record(field.name(), format!("{value:?}"));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.record(field.name(), value.to_string());
    }
}

impl SpanVisitor<'_> {
    fn record(&mut self, name: &str, value: String) {
        if let Some(existing) = self.0.iter_mut().find(|(k, _)| k == name) {
            existing.1 = value;
        } else {
            self.0.push((name.to_string(), value));
        }
    }
}

impl<S> Layer<S> for StoreLayer
where
    S: Subscriber + for<'lookup> LookupSpan<'lookup>,
{
    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else {
            return;
        };
        let mut fields = Vec::new();
        attrs.record(&mut SpanVisitor(&mut fields));
        span.extensions_mut().insert(SpanFields(fields));
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else {
            return;
        };
        let mut extensions = span.extensions_mut();
        if let Some(fields) = extensions.get_mut::<SpanFields>() {
            values.record(&mut SpanVisitor(&mut fields.0));
        }
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        let mut visitor = MessageVisitor {
            message: None,
            fields: Vec::new(),
        };
        event.record(&mut visitor);

        let message = match (visitor.message, visitor.fields.is_empty()) {
            (Some(msg), true) => msg,
            (Some(msg), false) => format!("{msg} {}", visitor.fields.join(" ")),
            (None, false) => visitor.fields.join(" "),
            (None, true) => String::new(),
        };

        let spans = ctx
            .event_scope(event)
            .map(|scope| {
                scope
                    .from_root()
                    .map(|span| {
                        let ext = span.extensions();
                        let fields = ext
                            .get::<SpanFields>()
                            .map(SpanFields::format)
                            .unwrap_or_default();
                        if fields.is_empty() {
                            span.name().to_string()
                        } else {
                            format!("{}{{{fields}}}", span.name())
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(":")
            })
            .unwrap_or_default();

        let meta = event.metadata();
        let entry = LogEntry {
            elapsed_secs: self.shared.started.elapsed().as_secs(),
            level: LogLevel::from(meta.level()),
            target: meta.target().to_string(),
            spans,
            message,
        };

        let mut entries = self.shared.entries.lock().expect("log store lock poisoned");
        if entries.len() >= MAX_ENTRIES {
            entries.pop_front();
        }
        entries.push_back(entry);
        self.shared.version.fetch_add(1, Ordering::Relaxed);
    }
}

pub fn init() -> LogHandle {
    let default_level = LogLevel::Debug;
    let initial_filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| default_level.build_filter());

    let (filter_layer, reload_handle) = reload::Layer::new(initial_filter);
    let shared = Arc::new(Shared {
        started: Instant::now(),
        entries: Mutex::new(VecDeque::with_capacity(MAX_ENTRIES)),
        level: Mutex::new(default_level),
        version: AtomicU64::new(0),
    });

    let store_layer = StoreLayer {
        shared: shared.clone(),
    };

    tracing_subscriber::registry()
        .with(filter_layer)
        .with(tracing_subscriber::fmt::layer())
        .with(store_layer)
        .init();

    LogHandle {
        shared,
        reload: Arc::new(move |filter| {
            let _ = reload_handle.reload(filter);
        }),
    }
}
