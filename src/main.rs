#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::Arc;

use battery_tool::hid::{BatterySource, WinHidBatterySource};
use battery_tool::i18n::install_language;
use battery_tool::logging;
use battery_tool::mock::MockBatterySource;
use battery_tool::settings::Settings;
use battery_tool::tray_icon;
use battery_tool::ui::{APP_ID, BatteryApp, theme};
use cpui::t;
use cpui_desktop::{Acquired, SingleInstance};
use tracing::{error, info, warn};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();

    // CLI helper: render 6 canonical tray icon previews to PNGs and exit immediately.
    if let Some(flag_idx) = args
        .iter()
        .position(|a| a.eq_ignore_ascii_case("--preview-tray"))
    {
        let out_dir = args
            .get(flag_idx + 1)
            .filter(|a| !a.starts_with('-'))
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("BatteryToolTrayPreview"));
        let files = tray_icon::export_preview_set(&out_dir)?;
        for file in files {
            println!("saved {}", file.display());
        }
        return Ok(());
    }

    // Initialize daily-rotating structured logs (keeps 7 days in %LOCALAPPDATA%\BatteryTool\logs).
    let _log_guard = logging::init_logging(&logging::logs_dir());
    info!(target: "battery_tool", version = env!("CARGO_PKG_VERSION"), "starting BatteryTool");

    // Enforce single running instance and raise the active window on second launch.
    let single_instance = match SingleInstance::acquire(APP_ID) {
        Ok(Acquired::Held(instance)) => Some(instance),
        Ok(Acquired::Forwarded) => {
            info!(target: "battery_tool", "another instance is already running; forwarded activation");
            return Ok(());
        }
        Err(err) => {
            warn!(target: "battery_tool", error = %err, "single-instance lock unavailable; continuing anyway");
            None
        }
    };

    let mock_mode = args.iter().any(|a| a.eq_ignore_ascii_case("--mock"));
    let settings = Settings::load();
    install_language(settings.resolved_language());

    let source: Arc<dyn BatterySource> = if mock_mode {
        info!(target: "battery_tool", "running in --mock demo mode");
        Arc::new(MockBatterySource::new())
    } else {
        Arc::new(WinHidBatterySource::new())
    };

    let appearance = theme::appearance_from_pref(settings.appearance);
    theme::sync_native_menu_theme(settings.appearance);
    theme::watch_system_menu_theme();
    let title = t!("window-title").to_string();
    let start_minimized = settings.start_minimized;
    let options = BatteryApp::window_options(title, appearance);
    let app = BatteryApp::new(settings, source, single_instance, mock_mode);

    let run_result = if start_minimized {
        info!(target: "battery_tool", "starting minimized in background tray mode");
        cpui::run_in_background(options, app)
    } else {
        cpui::run(options, app)
    };

    if let Err(err) = run_result {
        error!(target: "battery_tool", error = %err, "UI event loop exited with error");
        return Err(err.into());
    }
    info!(target: "battery_tool", "BatteryTool exited cleanly");
    Ok(())
}
