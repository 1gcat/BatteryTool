pub mod overview;
pub mod settings_view;
pub mod theme;

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use chrono::{DateTime, Local};
use cpui::{
    App, AppControl, Appearance, Bitmap, IconName, Options, Response, ScrollMetrics, Tone, Ui,
    Window, t,
};
use cpui_desktop::{SingleInstance, Tray, TrayEvent, TrayItem, TrayMenu};
use tracing::{info, warn};

use crate::autostart;
use crate::hid::BatterySource;
use crate::history::BatteryDisplay;
use crate::i18n::{LANG_EN, LANG_ZH, format_tray_tooltip, is_zh_tag};
use crate::protocol::{BatteryState, DeviceKind};
use crate::settings::{Settings, ThemePreference};
use crate::tray_icon::{create_bitmap, select_display};
use crate::worker::{PollerHandle, WorkerEvent};

pub const APP_ID: &str = "io.github.1gcat.BatteryTool";
pub const WINDOW_WIDTH: f32 = 620.0;
pub const WINDOW_HEIGHT: f32 = 436.0;
pub const WINDOW_MIN_WIDTH: f32 = 540.0;
pub const WINDOW_MIN_HEIGHT: f32 = 416.0;
pub const WINDOW_MAX_AUTO_HEIGHT: f32 = 760.0;

const HEIGHT_MATCH_TOLERANCE: f32 = 1.0;
const MANUAL_RESIZE_THRESHOLD: f32 = 2.0;
const WORK_AREA_VERTICAL_CHROME: f32 = 72.0;
const OUTER_FRAME_HEIGHT_ESTIMATE: f32 = 40.0;

const WINDOW_ICON_PNG: &[u8] = include_bytes!("../../assets/window-icon.png");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActiveTab {
    Overview,
    Settings,
}

#[derive(Debug, Default)]
pub(crate) struct WindowAutoHeight {
    last_window_size: Option<(f32, f32)>,
    laid_out_key: Option<u64>,
    last_target_height: Option<f32>,
    pending_resize_height: Option<f32>,
    manual_override: bool,
    was_maximized: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum HeightAction {
    None,
    Repaint,
    Resize(f32),
}

impl WindowAutoHeight {
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn evaluate(
        &mut self,
        cur_size: (f32, f32),
        scale_factor: f32,
        maximized: bool,
        key_before: u64,
        key_after: u64,
        metrics: Option<ScrollMetrics>,
        max_height: f32,
    ) -> HeightAction {
        let (cur_w, cur_h) = cur_size;
        if cur_w <= 0.0 || cur_h <= 0.0 {
            return HeightAction::None;
        }

        if maximized {
            self.was_maximized = true;
            self.pending_resize_height = None;
            self.last_window_size = Some(cur_size);
            self.laid_out_key = None;
            return HeightAction::None;
        }

        let size_changed = self
            .last_window_size
            .is_none_or(|(pw, ph)| (pw - cur_w).abs() > 0.25 || (ph - cur_h).abs() > 0.25);

        if size_changed {
            if let Some((_, prev_h)) = self.last_window_size {
                let height_changed = (prev_h - cur_h).abs() >= MANUAL_RESIZE_THRESHOLD;
                if self.was_maximized {
                    self.was_maximized = false;
                    self.pending_resize_height = None;
                } else if self
                    .pending_resize_height
                    .is_some_and(|req| (cur_h - req).abs() <= MANUAL_RESIZE_THRESHOLD)
                {
                    self.pending_resize_height = None;
                } else if height_changed {
                    self.pending_resize_height = None;
                    self.manual_override = true;
                }
            } else {
                self.was_maximized = false;
            }
            self.last_window_size = Some(cur_size);
            self.laid_out_key = if key_before == key_after {
                Some(key_before)
            } else {
                None
            };
            return HeightAction::Repaint;
        }

        self.was_maximized = false;

        if key_before != key_after {
            self.laid_out_key = None;
            return HeightAction::Repaint;
        }

        if self.laid_out_key != Some(key_before) {
            self.laid_out_key = Some(key_before);
            return HeightAction::Repaint;
        }

        let Some(metrics) = metrics else {
            return HeightAction::Repaint;
        };

        let raw_height = cur_h + (metrics.extent - metrics.viewport);
        let target_h =
            quantize_and_clamp_height(raw_height, scale_factor, WINDOW_MIN_HEIGHT, max_height);

        let prev_target = self.last_target_height;
        self.last_target_height = Some(target_h);

        let target_grew = prev_target.is_none_or(|prev| target_h > prev + 0.01);
        let target_shrank =
            prev_target.is_none_or(|prev| prev - target_h >= HEIGHT_MATCH_TOLERANCE);

        if self.manual_override {
            let content_grew = prev_target.is_some_and(|prev| target_h > prev + 0.01);
            if content_grew && target_h > cur_h + 0.01 {
                self.pending_resize_height = Some(target_h);
                return HeightAction::Resize(target_h);
            }
            return HeightAction::None;
        }

        let needs_grow = target_grew && target_h > cur_h + 0.01;
        let needs_shrink = target_shrank && cur_h - target_h >= HEIGHT_MATCH_TOLERANCE;
        if needs_grow || needs_shrink {
            self.pending_resize_height = Some(target_h);
            return HeightAction::Resize(target_h);
        }

        HeightAction::None
    }
}

pub(crate) fn quantize_and_clamp_height(
    raw_height: f32,
    scale_factor: f32,
    min_height: f32,
    max_height: f32,
) -> f32 {
    let max_h = max_height.max(min_height);
    let clamped = raw_height.clamp(min_height, max_h);
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let quantized = (clamped * scale).ceil() / scale;
    let max_quantized = (max_h * scale).floor() / scale;
    quantized.min(max_quantized.max(min_height)).max(min_height)
}

pub struct BatteryApp {
    pub settings: Settings,
    pub displays: Vec<BatteryDisplay>,
    pub selected_id: Option<String>,
    pub active_tab: ActiveTab,
    pub scanning: bool,
    pub last_updated: Option<DateTime<Local>>,
    pub mock_mode: bool,
    pub autostart_enabled: bool,
    pub persist_settings: bool,
    pub(crate) logo_bitmap: Bitmap,
    pub(crate) tray_preview_bitmap: Bitmap,
    pub(crate) tray_available: bool,
    pub(crate) quit_requested: bool,
    pub(crate) pending_cooldown_toast: bool,
    pub(crate) source: Option<Arc<dyn BatterySource>>,
    pub(crate) poller: Option<PollerHandle>,
    pub(crate) single_instance: Option<SingleInstance>,
    pub(crate) tray: Option<Tray>,
    pub(crate) tray_initialized: bool,
    pub(crate) last_system_dark: Option<bool>,
    pub(crate) auto_height: WindowAutoHeight,
}

impl BatteryApp {
    pub fn new(
        settings: Settings,
        source: Arc<dyn BatterySource>,
        single_instance: Option<SingleInstance>,
        mock_mode: bool,
    ) -> Self {
        let logo_bitmap = load_window_icon();
        let tray_preview_bitmap = create_bitmap(None, None);
        let autostart_enabled = autostart::is_enabled();
        Self {
            settings,
            displays: Vec::new(),
            selected_id: None,
            active_tab: ActiveTab::Overview,
            scanning: true,
            last_updated: None,
            mock_mode,
            autostart_enabled,
            persist_settings: true,
            logo_bitmap,
            tray_preview_bitmap,
            tray_available: false,
            quit_requested: false,
            pending_cooldown_toast: false,
            source: Some(source),
            poller: None,
            single_instance,
            tray: None,
            tray_initialized: false,
            last_system_dark: None,
            auto_height: WindowAutoHeight::default(),
        }
    }

    /// Headless constructor for deterministic `cpui-test` UI tests and doc screenshot capture.
    pub fn new_headless(
        settings: Settings,
        displays: Vec<BatteryDisplay>,
        source: Option<Arc<dyn BatterySource>>,
        mock_mode: bool,
    ) -> Self {
        let logo_bitmap = load_window_icon();
        let kb = select_display(&displays, DeviceKind::CherryKeyboard);
        let ms = select_display(&displays, DeviceKind::RogMouse);
        let tray_preview_bitmap = create_bitmap(kb, ms);
        let selected_id = displays.first().map(|d| d.reading.id.clone());
        let last_updated = displays.iter().filter_map(|d| d.last_success).max();
        Self {
            settings,
            displays,
            selected_id,
            active_tab: ActiveTab::Overview,
            scanning: false,
            last_updated,
            mock_mode,
            autostart_enabled: false,
            persist_settings: false,
            logo_bitmap,
            tray_preview_bitmap,
            tray_available: true,
            quit_requested: false,
            pending_cooldown_toast: false,
            source,
            poller: None,
            single_instance: None,
            tray: None,
            tray_initialized: true,
            last_system_dark: None,
            auto_height: WindowAutoHeight::default(),
        }
    }

    /// Attaches an active background poller (used by headless UI tests verifying poll behavior).
    pub fn attach_poller(&mut self, poller: PollerHandle) {
        self.poller = Some(poller);
    }

    pub fn window_options(title: String, appearance: Appearance) -> Options {
        let (light, dark) = theme::build_themes();
        let mut opts = Options::new(title)
            .app_id(APP_ID)
            .size(WINDOW_WIDTH, WINDOW_HEIGHT)
            .min_size(WINDOW_MIN_WIDTH, WINDOW_MIN_HEIGHT)
            .centered()
            .appearance(appearance)
            .themes(light, dark);
        if let Ok(icon) = Bitmap::from_png(WINDOW_ICON_PNG) {
            opts = opts.icon(icon);
        }
        opts
    }

    pub fn is_zh(&self) -> bool {
        is_zh_tag(self.settings.resolved_language())
    }

    pub fn set_appearance_pref(&mut self, pref: ThemePreference, ui: &mut Ui<'_>) {
        if self.settings.appearance == pref {
            return;
        }
        self.settings.appearance = pref;
        if pref != ThemePreference::System {
            self.last_system_dark = None;
        }
        ui.set_appearance(theme::appearance_from_pref(pref));
        theme::sync_native_menu_theme(pref);
        self.persist_if_enabled(ui);
    }

    pub fn cycle_appearance(&mut self, ui: &mut Ui<'_>) {
        let next = match self.settings.appearance {
            ThemePreference::System => ThemePreference::Light,
            ThemePreference::Light => ThemePreference::Dark,
            ThemePreference::Dark => ThemePreference::System,
        };
        self.set_appearance_pref(next, ui);
    }

    /// Switches UI & tray language immediately in memory without polling HID hardware.
    pub fn set_language(&mut self, tag: &'static str, ui: &mut Ui<'_>) {
        if self.settings.resolved_language() == tag && self.settings.language == tag {
            return;
        }
        self.settings.language = tag.to_owned();
        ui.set_language(tag);
        ui.set_title(t!("window-title"));
        self.sync_tray_visuals();
        self.persist_if_enabled(ui);
    }

    pub fn persist_if_enabled(&self, ui: &mut Ui<'_>) {
        if !self.persist_settings {
            return;
        }
        if let Err(err) = self.settings.save() {
            warn!(error = %err, "failed to save settings");
            ui.toast(t!("toast-settings-failed"));
        }
    }

    pub fn request_refresh(&mut self) {
        if let Some(poller) = &self.poller {
            poller.request_refresh();
        }
    }

    pub fn request_quit(&mut self, ui: &mut Ui<'_>) {
        self.quit_requested = true;
        if let Some(poller) = &self.poller {
            poller.shutdown();
        }
        ui.quit();
    }

    fn build_tray_menu(&self) -> TrayMenu {
        let zh = self.is_zh();
        let (show, refresh, exit) = if zh {
            ("显示窗口", "立即刷新", "退出")
        } else {
            ("Show window", "Refresh now", "Exit")
        };
        TrayMenu::new()
            .item(TrayItem::new("show", show))
            .item(TrayItem::new("refresh", refresh))
            .separator()
            .item(TrayItem::new("quit", exit))
    }

    fn sync_tray_visuals(&mut self) {
        let kb = select_display(&self.displays, DeviceKind::CherryKeyboard);
        let ms = select_display(&self.displays, DeviceKind::RogMouse);
        let next_bmp = create_bitmap(kb, ms);
        if next_bmp != self.tray_preview_bitmap {
            self.tray_preview_bitmap = next_bmp;
        }
        let tip = format_tray_tooltip(kb, ms, self.is_zh());
        let menu = self.build_tray_menu();
        if let Some(tray) = &self.tray {
            tray.set_icon(&self.tray_preview_bitmap);
            tray.set_tooltip(&tip);
            tray.set_menu(&menu);
        }
    }

    pub(crate) fn reset_window_auto_height(&mut self) {
        self.auto_height.reset();
    }

    fn layout_key(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.active_tab.hash(&mut h);
        self.selected_id.hash(&mut h);
        self.settings.resolved_language().hash(&mut h);
        self.scanning.hash(&mut h);
        self.mock_mode.hash(&mut h);
        self.tray_available.hash(&mut h);
        self.last_updated.is_some().hash(&mut h);
        self.displays.len().hash(&mut h);
        for d in &self.displays {
            d.reading.id.hash(&mut h);
            d.reading.kind.hash(&mut h);
            d.reading.model.hash(&mut h);
            d.reading.vid.hash(&mut h);
            d.reading.pid.hash(&mut h);
            d.reading.state.hash(&mut h);
            d.reading.detail.hash(&mut h);
            d.percent.hash(&mut h);
            d.charging.hash(&mut h);
            d.is_stale.hash(&mut h);
            d.last_success.is_some().hash(&mut h);
        }
        h.finish()
    }

    fn sync_window_height(&mut self, ui: &mut Ui<'_>, body_scroll: &Response, key_before: u64) {
        let key_after = self.layout_key();
        let cur_size = ui.window_size();
        let scale_factor = ui.scale_factor();
        let maximized = ui.window_maximized();
        let metrics = ui.scroll_metrics(body_scroll);
        let monitor = ui.window_monitor();
        let max_height = monitor.map_or(WINDOW_MAX_AUTO_HEIGHT, |m| {
            WINDOW_MAX_AUTO_HEIGHT
                .min((m.work_area.h - WORK_AREA_VERTICAL_CHROME).max(WINDOW_MIN_HEIGHT))
        });

        match self.auto_height.evaluate(
            cur_size,
            scale_factor,
            maximized,
            key_before,
            key_after,
            metrics,
            max_height,
        ) {
            HeightAction::None => {}
            HeightAction::Repaint => ui.request_repaint(),
            HeightAction::Resize(target_h) => {
                ui.set_window_size(cur_size.0, target_h);
                if target_h > cur_size.1
                    && let (Some((wx, wy)), Some(mon)) = (ui.window_position(), monitor)
                {
                    let overflow_bottom =
                        wy + target_h + OUTER_FRAME_HEIGHT_ESTIMATE - mon.work_area.bottom();
                    if overflow_bottom > 0.0 {
                        let new_y = (wy - overflow_bottom).max(mon.work_area.y);
                        ui.set_window_position(wx, new_y);
                    }
                }
            }
        }
    }

    fn open_main_window(&mut self, app: &mut AppControl<'_>) {
        if !app.windows().contains(&Window::MAIN) {
            self.reset_window_auto_height();
        }
        let appearance = theme::appearance_from_pref(self.settings.appearance);
        let title = t!("window-title").to_string();
        app.open_window(Window::MAIN, Self::window_options(title, appearance));
    }

    fn show_header(&mut self, ui: &mut Ui<'_>) {
        let t_theme = ui.theme();
        let zh = self.is_zh();
        let ready_count = self
            .displays
            .iter()
            .filter(|d| d.reading.state == BatteryState::Ready)
            .count();

        let mut cycle_theme = false;
        let mut toggle_lang = false;
        let mut trigger_refresh = false;

        ui.row()
            .w_fill()
            .px(20)
            .py(12)
            .gap(10)
            .items_center()
            .bg(t_theme.surface)
            .children(|ui| {
                // Brand identity cluster
                ui.image(&self.logo_bitmap).size(26, 26);
                ui.text(t!("app-title")).font_semibold().text_size(15.0);

                if self.mock_mode {
                    ui.badge(t!("pill-demo")).primary();
                } else if self.scanning && self.displays.is_empty() {
                    ui.badge(t!("pill-scanning"));
                } else {
                    let tone = if ready_count > 0 {
                        Tone::Success
                    } else {
                        Tone::Neutral
                    };
                    ui.badge(t!("pill-online", count = ready_count)).tone(tone);
                }

                ui.spacer();

                // Page switcher
                ui.segmented(&mut self.active_tab).small().children(|g| {
                    g.item(ActiveTab::Overview, t!("nav-overview"));
                    g.item(ActiveTab::Settings, t!("nav-settings"));
                });

                // Compact utility controls
                let theme_icon = match self.settings.appearance {
                    ThemePreference::System => IconName::Monitor,
                    ThemePreference::Light => IconName::Sun,
                    ThemePreference::Dark => IconName::Moon,
                };
                if ui
                    .button(t!("settings-theme-label"))
                    .icon(theme_icon)
                    .icon_only()
                    .ghost()
                    .small()
                    .tooltip(t!("action-theme-tooltip"))
                    .clicked()
                {
                    cycle_theme = true;
                }

                let lang_btn_label = if zh { "EN" } else { "中" };
                if ui
                    .button(lang_btn_label)
                    .ghost()
                    .small()
                    .tooltip(t!("action-lang-tooltip"))
                    .clicked()
                {
                    toggle_lang = true;
                }

                if ui
                    .button(t!("action-refresh"))
                    .icon(IconName::Refresh)
                    .small()
                    .loading(self.scanning)
                    .tooltip(t!("action-refresh.tooltip"))
                    .clicked()
                {
                    trigger_refresh = true;
                }
            });

        ui.separator();

        if cycle_theme {
            self.cycle_appearance(ui);
        }
        if toggle_lang {
            let next_lang = if zh { LANG_EN } else { LANG_ZH };
            self.set_language(next_lang, ui);
        }
        if trigger_refresh {
            self.request_refresh();
        }
    }
}

impl App for BatteryApp {
    fn close_requested(&mut self, _window: Window) -> bool {
        // Native close (X) quits unless tray is available and close_to_tray is enabled.
        // In-app "Hide to tray" calls `ui.close_window()`, which bypasses `close_requested`.
        if !self.tray_available || !self.settings.close_to_tray {
            self.quit_requested = true;
        }
        self.reset_window_auto_height();
        true
    }

    fn ui(&mut self, ui: &mut Ui<'_>) {
        if self.settings.appearance == ThemePreference::System {
            let is_dark = ui.theme().is_dark();
            if self
                .last_system_dark
                .replace(is_dark)
                .is_some_and(|prev| prev != is_dark)
            {
                theme::sync_native_menu_theme(ThemePreference::System);
            }
        }

        if self.pending_cooldown_toast {
            self.pending_cooldown_toast = false;
            ui.toast(t!("toast-cooldown"));
        }

        let key_before = self.layout_key();
        let body_scroll = ui.column().fill().children(|ui| {
            self.show_header(ui);
            match self.active_tab {
                ActiveTab::Overview => overview::show(self, ui),
                ActiveTab::Settings => settings_view::show(self, ui),
            }
        });
        self.sync_window_height(ui, &body_scroll, key_before);
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        let mut opening_window = false;

        // 1. Wire SingleInstance activations (second launch brings existing window forward)
        if let Some(instance) = &self.single_instance {
            instance.wake_with(app.waker());
            let mut activated = false;
            let mut token: Option<String> = None;
            for activation in instance.activations() {
                activated = true;
                if let Some(t) = activation.activation_token() {
                    token = Some(t.to_owned());
                }
            }
            if activated {
                info!("second launch forwarded; raising main window");
                if app.windows().contains(&Window::MAIN) {
                    app.focus_window_with_token(Window::MAIN, token.as_deref());
                } else {
                    self.open_main_window(app);
                    opening_window = true;
                }
            }
        }

        // 2. Lazily create the Windows notification area tray icon once the event loop runs
        if !self.tray_initialized {
            self.tray_initialized = true;
            theme::sync_native_menu_theme(self.settings.appearance);
            match Tray::new(APP_ID, &self.tray_preview_bitmap) {
                Ok(tray) => {
                    tray.wake_with(app.waker());
                    self.tray_available = true;
                    self.tray = Some(tray);
                    self.sync_tray_visuals();
                    info!("system tray icon initialized");
                }
                Err(err) => {
                    warn!(error = %err, "system tray unavailable; falling back to window mode");
                    self.tray_available = false;
                    if app.windows().is_empty() {
                        self.open_main_window(app);
                        opening_window = true;
                    }
                }
            }
        }

        // 3. Start background HID poller once
        if self.poller.is_none()
            && let Some(source) = self.source.clone()
        {
            self.poller = Some(PollerHandle::start(
                source,
                self.settings.interval_seconds,
                app.waker(),
            ));
        }

        // 4. Drain background poller events and update UI + Tray
        if let Some(poller) = &self.poller {
            let events = poller.drain_events();
            let mut updated_displays = false;
            for event in events {
                match event {
                    WorkerEvent::ScanStarted => {
                        self.scanning = true;
                    }
                    WorkerEvent::ScanCompleted {
                        displays,
                        completed_at,
                        ..
                    } => {
                        self.scanning = false;
                        self.last_updated = Some(completed_at);
                        let keep_selection = self
                            .selected_id
                            .as_deref()
                            .is_some_and(|id| displays.iter().any(|d| d.reading.id == id));
                        if !keep_selection {
                            self.selected_id = displays.first().map(|d| d.reading.id.clone());
                        }
                        self.displays = displays;
                        updated_displays = true;
                    }
                    WorkerEvent::CooldownSkipped { .. } => {
                        self.pending_cooldown_toast = true;
                    }
                }
            }
            if updated_displays {
                self.sync_tray_visuals();
            }
        }

        // 5. Handle Tray click & context menu events
        let tray_events: Vec<TrayEvent> = self.tray.iter().flat_map(Tray::events).collect();
        for event in tray_events {
            match event {
                TrayEvent::Clicked => {
                    self.open_main_window(app);
                    opening_window = true;
                }
                TrayEvent::Menu(id) if id == "show" => {
                    self.open_main_window(app);
                    opening_window = true;
                }
                TrayEvent::Menu(id) if id == "refresh" => {
                    self.request_refresh();
                }
                TrayEvent::Menu(id) if id == "quit" => {
                    self.quit_requested = true;
                }
                _ => {}
            }
        }

        // 6. Clean exit semantics:
        //    - Explicit quit or native X close (when !close_to_tray || !tray_available) sets quit_requested.
        //    - If tray is unavailable and no window is open or currently opening, exit cleanly.
        //    - Background launch (start_minimized) and in-app "Hide to tray" remain alive in tray
        //      regardless of `close_to_tray`.
        if should_quit_after_update(
            self.quit_requested,
            app.windows().is_empty(),
            self.tray_available,
            opening_window,
        ) {
            if let Some(poller) = &self.poller {
                poller.shutdown();
            }
            app.quit();
        }
    }
}

fn should_quit_after_update(
    quit_requested: bool,
    windows_empty: bool,
    tray_available: bool,
    opening_window: bool,
) -> bool {
    quit_requested || (windows_empty && !tray_available && !opening_window)
}

fn load_window_icon() -> Bitmap {
    Bitmap::from_png(WINDOW_ICON_PNG).unwrap_or_else(|_| create_bitmap(None, None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn native_close_button_with_close_to_tray_false_requests_quit() {
        let settings = Settings {
            close_to_tray: false,
            ..Settings::default()
        };
        let mut app = BatteryApp::new_headless(settings, Vec::new(), None, false);
        assert!(app.tray_available);
        assert!(!app.quit_requested);

        // Native window X invokes App::close_requested
        assert!(app.close_requested(Window::MAIN));
        assert!(
            app.quit_requested,
            "closing via native X when close_to_tray=false must request quit"
        );
    }

    #[test]
    fn native_close_button_with_close_to_tray_true_keeps_running_in_tray() {
        let settings = Settings {
            close_to_tray: true,
            ..Settings::default()
        };
        let mut app = BatteryApp::new_headless(settings, Vec::new(), None, false);
        assert!(app.close_requested(Window::MAIN));
        assert!(
            !app.quit_requested,
            "closing via native X when close_to_tray=true and tray is available must stay alive"
        );
    }

    #[test]
    fn start_minimized_and_hide_to_tray_never_quit_even_when_close_to_tray_is_false() {
        // Case 1: start_minimized=true, close_to_tray=false, tray available, windows empty
        assert!(!should_quit_after_update(false, true, true, false));
        // Case 2: Hide to tray button clicked (close_requested NOT called), tray available, windows empty
        assert!(!should_quit_after_update(false, true, true, false));
        // Case 3: Tray::new failed on start_minimized=true and fallback window open was just queued
        assert!(!should_quit_after_update(false, true, false, true));
        // Case 4: Tray unavailable and no window open or queued -> must quit
        assert!(should_quit_after_update(false, true, false, false));
        // Case 5: Explicit quit requested -> always quit
        assert!(should_quit_after_update(true, false, true, false));
    }

    #[test]
    fn quantize_and_clamp_height_prevents_subpixel_overflow_across_dpi_scales() {
        for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
            for raw in [416.0f32, 436.2, 480.9, 523.4, 700.1] {
                let q = quantize_and_clamp_height(raw, scale, WINDOW_MIN_HEIGHT, 760.0);
                let realized = (q * scale).round() / scale;
                assert!(
                    realized + 1e-4 >= raw,
                    "scale={scale}, raw={raw}: quantized={q} realized={realized} rounded down below content height"
                );
                assert!((WINDOW_MIN_HEIGHT..=760.0).contains(&q));
            }
        }
        assert_eq!(
            quantize_and_clamp_height(300.0, 1.25, WINDOW_MIN_HEIGHT, 760.0),
            WINDOW_MIN_HEIGHT
        );
        assert_eq!(
            quantize_and_clamp_height(999.0, 1.25, WINDOW_MIN_HEIGHT, 640.0),
            640.0
        );
    }

    #[test]
    fn maximized_window_skips_auto_resize_and_restore_preserves_auto_mode() {
        let mut ah = WindowAutoHeight::default();
        // Initial layout pass -> Repaint
        assert_eq!(
            ah.evaluate((620.0, 436.0), 1.0, false, 1, 1, None, 760.0),
            HeightAction::Repaint
        );
        // Maximized: must never emit Resize and must not mark manual override.
        assert_eq!(
            ah.evaluate((1920.0, 1040.0), 1.0, true, 1, 1, None, 760.0),
            HeightAction::None
        );
        assert!(!ah.manual_override);

        // Restoring from maximized triggers a fresh layout pass, NOT manual override.
        assert_eq!(
            ah.evaluate((620.0, 436.0), 1.0, false, 2, 2, None, 760.0),
            HeightAction::Repaint
        );
        assert!(!ah.manual_override);
    }

    #[test]
    fn width_only_drag_does_not_enable_manual_height_override() {
        let mut ah = WindowAutoHeight::default();
        let _ = ah.evaluate((620.0, 436.0), 1.0, false, 1, 1, None, 760.0);
        // Drag width narrower without changing height.
        assert_eq!(
            ah.evaluate((540.0, 436.0), 1.0, false, 1, 1, None, 760.0),
            HeightAction::Repaint
        );
        assert!(
            !ah.manual_override,
            "horizontal-only resize must keep auto-height enabled so wrapped text can expand height"
        );
    }
}
