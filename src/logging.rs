use chrono::Local;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::EnvFilter;

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub timestamp: String,
    pub level: String,
    pub message: String,
}

#[derive(Clone)]
pub struct LogBuffer {
    inner: Arc<Mutex<VecDeque<LogEntry>>>,
    capacity: usize,
}

impl LogBuffer {
    pub fn new(capacity: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(VecDeque::with_capacity(capacity))),
            capacity,
        }
    }

    pub fn push(&self, level: &str, message: String) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if guard.len() >= self.capacity {
            guard.pop_front();
        }
        guard.push_back(LogEntry {
            timestamp: Local::now().format("%H:%M:%S").to_string(),
            level: level.to_string(),
            message,
        });
    }

    pub fn snapshot(&self) -> Vec<LogEntry> {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.iter().cloned().collect()
    }

    pub fn clear(&self) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.clear();
    }

    pub fn preload_from_dir(&self, logs_dir: &Path, max_lines: usize) {
        let Ok(entries) = std::fs::read_dir(logs_dir) else {
            return;
        };
        let mut files: Vec<_> = entries
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("scanqr.log")
            })
            .collect();
        files.sort_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
        let Some(latest) = files.last() else {
            return;
        };
        let Ok(content) = std::fs::read_to_string(latest.path()) else {
            return;
        };
        let lines: Vec<&str> = content.lines().filter(|l| !l.trim().is_empty()).collect();
        let start = lines.len().saturating_sub(max_lines);
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        for line in &lines[start..] {
            if guard.len() >= self.capacity {
                guard.pop_front();
            }
            let level = if line.contains(" ERROR ") {
                "ERROR"
            } else if line.contains(" WARN ") {
                "WARN"
            } else {
                "INFO"
            };
            guard.push_back(LogEntry {
                timestamp: "Lịch sử".to_string(),
                level: level.to_string(),
                message: line.trim().to_string(),
            });
        }
    }
}

struct GuiLogWriter {
    buffer: LogBuffer,
    line_acc: Vec<u8>,
}

impl GuiLogWriter {
    fn flush_line(&mut self, line: &str) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return;
        }
        let level = if trimmed.contains(" ERROR ") {
            "ERROR"
        } else if trimmed.contains(" WARN ") {
            "WARN"
        } else {
            "INFO"
        };
        self.buffer.push(level, trimmed.to_string());
    }
}

impl Drop for GuiLogWriter {
    fn drop(&mut self) {
        if !self.line_acc.is_empty() {
            let rem = String::from_utf8_lossy(&self.line_acc).to_string();
            self.line_acc.clear();
            self.flush_line(&rem);
        }
    }
}

impl std::io::Write for GuiLogWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.line_acc.extend_from_slice(buf);
        while let Some(pos) = self.line_acc.iter().position(|&b| b == b'\n') {
            let line_bytes: Vec<u8> = self.line_acc.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&line_bytes).to_string();
            self.flush_line(&line);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[derive(Clone)]
struct GuiMakeWriter {
    buffer: LogBuffer,
}

impl<'a> MakeWriter<'a> for GuiMakeWriter {
    type Writer = GuiLogWriter;

    fn make_writer(&'a self) -> Self::Writer {
        GuiLogWriter {
            buffer: self.buffer.clone(),
            line_acc: Vec::new(),
        }
    }
}

pub fn init_logging(logs_dir: &Path) -> (LogBuffer, WorkerGuard) {
    let buffer = LogBuffer::new(500);
    buffer.preload_from_dir(logs_dir, 200);
    let file_appender = tracing_appender::rolling::daily(logs_dir, "scanqr.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("scanqr=info,axum=info,tower_http=info,warn"));

    let file_layer = tracing_subscriber::fmt::layer()
        .with_writer(non_blocking)
        .with_ansi(false)
        .with_target(false);

    let gui_layer = tracing_subscriber::fmt::layer()
        .with_writer(GuiMakeWriter {
            buffer: buffer.clone(),
        })
        .with_ansi(false)
        .with_target(false);

    tracing_subscriber::registry()
        .with(env_filter)
        .with(file_layer)
        .with(gui_layer)
        .init();

    (buffer, guard)
}
