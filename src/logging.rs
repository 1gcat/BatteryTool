use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{InitError, RollingFileAppender, Rotation};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::time::ChronoLocal;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::settings::Settings;

pub const MAX_LOG_FILES: usize = 7;

pub struct LogGuard {
    _guard: WorkerGuard,
}

pub fn logs_dir() -> PathBuf {
    Settings::app_data_dir().join("logs")
}

pub fn create_rolling_appender(dir: &Path) -> Result<RollingFileAppender, InitError> {
    RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("batterytool")
        .filename_suffix("log")
        .max_log_files(MAX_LOG_FILES)
        .build(dir)
}

pub fn default_filter_directive() -> &'static str {
    "BatteryTool=info,battery_tool=info,warn"
}

/// Initializes structured `tracing` with daily rotating file logs (retaining the last 7 days)
/// and local RFC-3339 timestamps. Never panics if the log directory is unwritable.
pub fn init_logging(dir: &Path) -> Option<LogGuard> {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(default_filter_directive()));

    let file_result = fs::create_dir_all(dir)
        .map_err(|err| err.to_string())
        .and_then(|()| create_rolling_appender(dir).map_err(|err| err.to_string()));

    match file_result {
        Ok(appender) => {
            let (non_blocking, guard) = tracing_appender::non_blocking(appender);
            let file_layer = tracing_subscriber::fmt::layer()
                .with_writer(non_blocking)
                .with_ansi(false)
                .with_timer(ChronoLocal::rfc_3339())
                .with_target(true);

            #[cfg(debug_assertions)]
            {
                let stderr_layer = tracing_subscriber::fmt::layer()
                    .with_writer(io::stderr)
                    .with_timer(ChronoLocal::rfc_3339())
                    .with_target(true);
                let _ = tracing_subscriber::registry()
                    .with(filter)
                    .with(file_layer)
                    .with(stderr_layer)
                    .try_init();
            }
            #[cfg(not(debug_assertions))]
            {
                let _ = tracing_subscriber::registry()
                    .with(filter)
                    .with(file_layer)
                    .try_init();
            }

            Some(LogGuard { _guard: guard })
        }
        Err(err) => {
            let stderr_layer = tracing_subscriber::fmt::layer()
                .with_writer(io::stderr)
                .with_timer(ChronoLocal::rfc_3339())
                .with_target(true);
            let _ = tracing_subscriber::registry()
                .with(filter)
                .with(stderr_layer)
                .try_init();
            tracing::warn!(dir = %dir.display(), error = %err, "file logging unavailable; falling back to stderr");
            None
        }
    }
}

pub fn open_logs_folder() -> io::Result<()> {
    let dir = logs_dir();
    fs::create_dir_all(&dir)?;
    #[cfg(windows)]
    {
        Command::new("explorer.exe").arg(&dir).spawn()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    #[test]
    fn rolling_appender_creates_daily_log_file_in_temp_dir() {
        let dir = std::env::temp_dir().join("batterytool-test-logs");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let mut appender = create_rolling_appender(&dir).expect("init rolling appender");
        writeln!(appender, "test log entry").unwrap();
        appender.flush().unwrap();

        let entries: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries.len(), 1);
        assert!(
            entries[0].starts_with("batterytool.") && entries[0].ends_with(".log"),
            "unexpected rolling log file name: {}",
            entries[0]
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn default_env_filter_captures_both_lib_and_bin_info_events() {
        let spec = default_filter_directive();
        assert!(
            spec.contains("battery_tool=info") && spec.contains("BatteryTool=info"),
            "default filter must allow info logs from both lib and bin targets, got: {spec}"
        );
        let parsed = EnvFilter::try_new(spec).expect("valid EnvFilter directive");
        assert!(parsed.to_string().contains("BatteryTool=info"));
    }
}
