use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use battery_tool::hid::BatterySource;
use battery_tool::history::BatteryDisplay;
use battery_tool::i18n::{LANG_EN, LANG_ZH, install_language};
use battery_tool::protocol::{
    BatteryReading, BatteryState, CHERRY_MX3_PID, CHERRY_VID, DeviceKind, DeviceModel, ROG_VID,
    ReadingDetail,
};
use battery_tool::settings::{Settings, ThemePreference};
use battery_tool::ui::{ActiveTab, BatteryApp, WINDOW_HEIGHT, WINDOW_WIDTH, theme};
use battery_tool::worker::PollerHandle;
use chrono::Local;
use cpui::{Context, Offscreen, Waker};
use cpui_test::{Harness, Role, Setup};

static I18N_TEST_LOCK: Mutex<()> = Mutex::new(());

struct CountingSpySource {
    calls: AtomicUsize,
}

impl BatterySource for CountingSpySource {
    fn read_kind(&self, _kind: DeviceKind, _cancel: &AtomicBool) -> Vec<BatteryReading> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Vec::new()
    }
}

fn sample_displays() -> Vec<BatteryDisplay> {
    let now = Local::now();
    vec![
        BatteryDisplay {
            reading: BatteryReading {
                id: "kb-1".into(),
                kind: DeviceKind::CherryKeyboard,
                model: DeviceModel::CherryMx3,
                vid: Some(CHERRY_VID),
                pid: Some(CHERRY_MX3_PID),
                state: BatteryState::Ready,
                percent: Some(87),
                charging: Some(false),
                detail: ReadingDetail::Ok,
                checked_at: now,
            },
            percent: Some(87),
            charging: Some(false),
            last_success: Some(now),
            is_stale: false,
        },
        BatteryDisplay {
            reading: BatteryReading {
                id: "ms-1".into(),
                kind: DeviceKind::RogMouse,
                model: DeviceModel::RogModel("ROG Mouse (OMNI Receiver)"),
                vid: Some(ROG_VID),
                pid: Some(0x1ACE),
                state: BatteryState::Ready,
                percent: Some(44),
                charging: Some(true),
                detail: ReadingDetail::Ok,
                checked_at: now,
            },
            percent: Some(44),
            charging: Some(true),
            last_success: Some(now),
            is_stale: false,
        },
    ]
}

#[test]
fn overview_renders_devices_and_switches_to_settings() {
    let _guard = I18N_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    install_language(LANG_EN);
    let settings = Settings {
        language: LANG_EN.into(),
        ..Settings::default()
    };
    let app = BatteryApp::new_headless(settings, sample_displays(), None, true);
    let mut harness = Harness::with(Setup::new().size(WINDOW_WIDTH, WINDOW_HEIGHT), app);

    assert!(harness.find(Role::Label, "87%").is_some());
    assert!(harness.find(Role::Label, "44%").is_some());
    assert!(
        harness
            .find(Role::Label, "Cherry MX 3.0S Wireless")
            .is_some()
    );

    harness.click(Role::RadioButton, "Settings");
    assert_eq!(harness.app.active_tab, ActiveTab::Settings);
    assert!(harness.find(Role::Label, "Auto-refresh interval").is_some());
}

#[test]
fn switching_language_updates_ui_without_triggering_hid_poll() {
    let _guard = I18N_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    install_language(LANG_EN);
    let spy = Arc::new(CountingSpySource {
        calls: AtomicUsize::new(0),
    });
    let settings = Settings {
        language: LANG_EN.into(),
        ..Settings::default()
    };
    let mut app = BatteryApp::new_headless(settings, sample_displays(), Some(spy.clone()), false);
    // Attach a live poller with zero cooldown so any refresh call genuinely hits the spy.
    app.attach_poller(PollerHandle::start_with_cooldown(
        spy.clone(),
        0,
        Waker::new(|| {}),
        Duration::ZERO,
    ));

    // Wait for initial startup scan (1 keyboard + 1 mouse = 2 calls).
    let deadline = Instant::now() + Duration::from_secs(2);
    while spy.calls.load(Ordering::SeqCst) < 2 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    let baseline = spy.calls.load(Ordering::SeqCst);
    assert_eq!(baseline, 2, "expected initial startup poll on live poller");

    let mut harness = Harness::with(Setup::new().size(WINDOW_WIDTH, WINDOW_HEIGHT), app);
    assert!(
        harness
            .find(Role::Label, "Cherry MX 3.0S Wireless")
            .is_some()
    );

    // Toggle language (EN -> ZH) and appearance via header buttons
    harness.click(Role::Button, "中");
    harness.click(Role::Button, "主题外观");
    thread::sleep(Duration::from_millis(40));

    assert_eq!(harness.app.settings.language, LANG_ZH);
    assert!(harness.find(Role::Label, "Cherry MX 3.0S 无线版").is_some());
    assert_eq!(
        spy.calls.load(Ordering::SeqCst),
        baseline,
        "switching UI language or theme must NEVER trigger a hardware HID poll"
    );

    // Prove the live spy actually increments when the user clicks Refresh
    harness.click(Role::Button, "刷新");
    let refresh_deadline = Instant::now() + Duration::from_secs(2);
    while spy.calls.load(Ordering::SeqCst) <= baseline && Instant::now() < refresh_deadline {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(
        spy.calls.load(Ordering::SeqCst) > baseline,
        "expected Refresh button to invoke the attached live poller"
    );
}

#[test]
fn changing_appearance_and_interval_updates_app_state() {
    let _guard = I18N_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    install_language(LANG_EN);
    let settings = Settings {
        language: LANG_EN.into(),
        ..Settings::default()
    };
    let app = BatteryApp::new_headless(settings, sample_displays(), None, true);
    let mut harness = Harness::with(Setup::new().size(WINDOW_WIDTH, WINDOW_HEIGHT), app);

    harness.click(Role::RadioButton, "Settings");
    harness.click(Role::RadioButton, "2m");
    assert_eq!(harness.app.settings.interval_seconds, 120);

    harness.click(Role::RadioButton, "Dark");
    assert_eq!(harness.app.settings.appearance, ThemePreference::Dark);
}

#[cfg(windows)]
#[test]
fn switching_appearance_updates_windows_native_tray_menu_dark_mode() {
    use battery_tool::ui::theme::PreferredAppMode;
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };
    use windows::core::{PCSTR, w};

    type RefreshImmersiveColorPolicyStateFn = unsafe extern "system" fn();
    type ShouldAppsUseDarkModeFn = unsafe extern "system" fn() -> u8;
    type SetPreferredAppModeFn = unsafe extern "system" fn(i32) -> i32;
    type IsDarkModeAllowedForAppFn = unsafe extern "system" fn() -> u8;

    let uxtheme = unsafe { LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
        .expect("load uxtheme.dll");
    let (Some(proc_139), Some(proc_135), Some(proc_132)) = (unsafe {
        (
            GetProcAddress(uxtheme, PCSTR(139usize as *const u8)),
            GetProcAddress(uxtheme, PCSTR(135usize as *const u8)),
            GetProcAddress(uxtheme, PCSTR(132usize as *const u8)),
        )
    }) else {
        // Older Windows builds (< 1903) do not export IsDarkModeAllowedForApp (ordinal 139)
        // and SetPreferredAppMode (ordinal 135).
        return;
    };
    let refresh_color_policy: Option<RefreshImmersiveColorPolicyStateFn> = unsafe {
        GetProcAddress(uxtheme, PCSTR(104usize as *const u8))
            .map(|p| std::mem::transmute::<_, RefreshImmersiveColorPolicyStateFn>(p))
    };
    let is_dark_allowed_raw: IsDarkModeAllowedForAppFn = unsafe { std::mem::transmute(proc_139) };
    let set_preferred_app_mode: SetPreferredAppModeFn = unsafe { std::mem::transmute(proc_135) };
    let should_apps_use_dark_raw: ShouldAppsUseDarkModeFn =
        unsafe { std::mem::transmute(proc_132) };

    struct RestoreAppMode {
        set_mode: SetPreferredAppModeFn,
        mode: i32,
    }

    impl Drop for RestoreAppMode {
        fn drop(&mut self) {
            unsafe {
                let _ = (self.set_mode)(self.mode);
            }
        }
    }

    let _guard = I18N_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // Reset to Default before reading the host OS baseline so earlier tests cannot bias
    // ShouldAppsUseDarkMode (which honors ForceDark/ForceLight overrides), and restore on drop.
    let initial_mode = unsafe { set_preferred_app_mode(PreferredAppMode::Default as i32) };
    let _restore_mode = RestoreAppMode {
        set_mode: set_preferred_app_mode,
        mode: initial_mode,
    };
    if let Some(refresh) = refresh_color_policy {
        unsafe { refresh() };
    }
    let system_apps_use_dark = unsafe { should_apps_use_dark_raw() != 0 };

    let peek_preferred_app_mode = || -> i32 {
        // SetPreferredAppMode (ordinal 135) atomically swaps and returns the previous mode.
        unsafe {
            let current = set_preferred_app_mode(PreferredAppMode::Default as i32);
            let _ = set_preferred_app_mode(current);
            current
        }
    };
    let is_dark_allowed = || unsafe { is_dark_allowed_raw() != 0 };
    let apps_use_dark = || unsafe { should_apps_use_dark_raw() != 0 };

    install_language(LANG_EN);
    let settings = Settings {
        language: LANG_EN.into(),
        appearance: ThemePreference::System,
        ..Settings::default()
    };
    let app = BatteryApp::new_headless(settings, sample_displays(), None, true);
    let mut harness = Harness::with(Setup::new().size(WINDOW_WIDTH, WINDOW_HEIGHT), app);

    harness.click(Role::RadioButton, "Settings");

    // Switching to Dark must set ForceDark, allowing and forcing dark Win32 tray menus.
    harness.click(Role::RadioButton, "Dark");
    assert_eq!(harness.app.settings.appearance, ThemePreference::Dark);
    assert_eq!(
        peek_preferred_app_mode(),
        PreferredAppMode::ForceDark as i32,
        "Dark appearance must set uxtheme PreferredAppMode::ForceDark"
    );
    assert!(
        is_dark_allowed(),
        "Dark appearance must allow dark mode for Win32 tray context menus"
    );
    assert!(
        apps_use_dark(),
        "Dark appearance must force dark Win32 app/menu styling regardless of system theme"
    );

    // Switching to Light must set ForceLight, disabling dark Win32 tray menus.
    harness.click(Role::RadioButton, "Light");
    assert_eq!(harness.app.settings.appearance, ThemePreference::Light);
    assert_eq!(
        peek_preferred_app_mode(),
        PreferredAppMode::ForceLight as i32,
        "Light appearance must set uxtheme PreferredAppMode::ForceLight"
    );
    assert!(
        !is_dark_allowed(),
        "Light appearance must disable dark mode for Win32 tray context menus"
    );
    assert!(
        !apps_use_dark(),
        "Light appearance must force light Win32 app/menu styling regardless of system theme"
    );

    // Switching back to System must set AllowDark: IsDarkModeAllowedForApp() stays true even on
    // Light-mode Windows (because dark mode is *permitted*), while ShouldAppsUseDarkMode() tracks
    // the host OS app theme.
    harness.click(Role::RadioButton, "System");
    assert_eq!(harness.app.settings.appearance, ThemePreference::System);
    assert_eq!(
        peek_preferred_app_mode(),
        PreferredAppMode::AllowDark as i32,
        "System appearance must set uxtheme PreferredAppMode::AllowDark"
    );
    assert!(
        is_dark_allowed(),
        "System appearance must allow dark mode (AllowDark) so Win32 menus can follow system theme"
    );
    assert_eq!(
        apps_use_dark(),
        system_apps_use_dark,
        "System appearance must make Win32 tray context menus follow system theme"
    );

    // Header theme toggle button cycles System -> Light -> Dark -> System and syncs each step.
    harness.click(Role::Button, "Appearance");
    assert_eq!(harness.app.settings.appearance, ThemePreference::Light);
    assert_eq!(
        peek_preferred_app_mode(),
        PreferredAppMode::ForceLight as i32
    );
    assert!(!is_dark_allowed());
    assert!(!apps_use_dark());

    harness.click(Role::Button, "Appearance");
    assert_eq!(harness.app.settings.appearance, ThemePreference::Dark);
    assert_eq!(
        peek_preferred_app_mode(),
        PreferredAppMode::ForceDark as i32
    );
    assert!(is_dark_allowed());
    assert!(apps_use_dark());

    harness.click(Role::Button, "Appearance");
    assert_eq!(harness.app.settings.appearance, ThemePreference::System);
    assert_eq!(
        peek_preferred_app_mode(),
        PreferredAppMode::AllowDark as i32
    );
    assert!(is_dark_allowed());
    assert_eq!(apps_use_dark(), system_apps_use_dark);
}

fn asleep_displays() -> Vec<BatteryDisplay> {
    let now = Local::now();
    vec![
        BatteryDisplay {
            reading: BatteryReading {
                id: "kb-1".into(),
                kind: DeviceKind::CherryKeyboard,
                model: DeviceModel::CherryMx3,
                vid: Some(CHERRY_VID),
                pid: Some(CHERRY_MX3_PID),
                state: BatteryState::NoResponse,
                percent: None,
                charging: None,
                detail: ReadingDetail::NoValidBattery,
                checked_at: now,
            },
            percent: Some(95),
            charging: Some(false),
            last_success: Some(now),
            is_stale: true,
        },
        BatteryDisplay {
            reading: BatteryReading {
                id: "ms-1".into(),
                kind: DeviceKind::RogMouse,
                model: DeviceModel::RogModel("ROG Mouse (OMNI Receiver)"),
                vid: Some(ROG_VID),
                pid: Some(0x1ACE),
                state: BatteryState::NoResponse,
                percent: None,
                charging: None,
                detail: ReadingDetail::MouseAsleep,
                checked_at: now,
            },
            percent: Some(84),
            charging: Some(false),
            last_success: Some(now),
            is_stale: true,
        },
    ]
}

fn settle_window_resize(harness: &mut Harness<BatteryApp>) -> (f32, f32) {
    let mut size = (
        harness.snapshot().width as f32,
        harness.snapshot().height as f32,
    );
    let mut output = harness.output().clone();
    for _ in 0..8 {
        if let Some((w, h)) = output.window_size {
            size = (w, h);
            output = harness.resize(w, h);
            continue;
        }
        if output.repaint {
            output = harness.settle();
            continue;
        }
        break;
    }
    assert!(
        output.window_size.is_none(),
        "window auto-resize failed to converge; last requested size: {:?}",
        output.window_size
    );
    size
}

#[test]
fn overview_with_alert_resizes_window_so_footer_is_not_clipped() {
    let _guard = I18N_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    install_language(LANG_ZH);
    let settings = Settings {
        language: LANG_ZH.into(),
        ..Settings::default()
    };
    let app = BatteryApp::new_headless(settings, asleep_displays(), None, false);
    let mut harness = Harness::with(Setup::new().size(WINDOW_WIDTH, WINDOW_HEIGHT), app);

    let (final_w, final_h) = settle_window_resize(&mut harness);
    assert!(
        (final_w - WINDOW_WIDTH).abs() <= 0.5,
        "auto-resize must preserve window width: got {final_w}"
    );
    assert!(
        final_h > WINDOW_HEIGHT,
        "window height must grow above {WINDOW_HEIGHT} when warning alert expands content; got {final_h}"
    );

    let hide_btn = harness.get(Role::Button, "收到托盘");
    assert!(
        hide_btn.rect().bottom() + 12.0 <= final_h,
        "footer button bottom ({}) must fit comfortably inside resized window height ({final_h})",
        hide_btn.rect().bottom()
    );

    // Steady state must not emit further resize or repaint requests.
    let steady = harness.frame();
    assert!(steady.window_size.is_none());
    assert!(!steady.repaint);
}

#[test]
fn window_resizes_for_settings_and_shrinks_back_for_overview() {
    let _guard = I18N_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    install_language(LANG_EN);
    let settings = Settings {
        language: LANG_EN.into(),
        ..Settings::default()
    };
    let app = BatteryApp::new_headless(settings, sample_displays(), None, false);
    let mut harness = Harness::with(Setup::new().size(WINDOW_WIDTH, WINDOW_HEIGHT), app);

    let (_, overview_h) = settle_window_resize(&mut harness);

    harness.click(Role::RadioButton, "Settings");
    let (_, settings_h) = settle_window_resize(&mut harness);
    assert!(
        settings_h > overview_h,
        "Settings tab ({settings_h}) should expand window beyond Overview ({overview_h})"
    );
    let quit_btn = harness.get(Role::Button, "Quit BatteryTool");
    assert!(
        quit_btn.rect().bottom() + 12.0 <= settings_h,
        "Settings bottom button ({}) must fit inside resized window ({settings_h})",
        quit_btn.rect().bottom()
    );

    harness.click(Role::RadioButton, "Overview");
    let (_, returned_h) = settle_window_resize(&mut harness);
    assert!(
        (returned_h - overview_h).abs() <= 1.0,
        "returning to Overview should restore height (~{overview_h}), got {returned_h}"
    );
}

#[test]
fn window_resizes_when_selected_device_toggles_between_healthy_and_alert() {
    let _guard = I18N_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    install_language(LANG_ZH);
    let now = Local::now();
    let displays = vec![
        sample_displays().remove(0),
        BatteryDisplay {
            reading: BatteryReading {
                id: "ms-asleep".into(),
                kind: DeviceKind::RogMouse,
                model: DeviceModel::RogModel("ROG Mouse (OMNI Receiver)"),
                vid: Some(ROG_VID),
                pid: Some(0x1ACE),
                state: BatteryState::NoResponse,
                percent: None,
                charging: None,
                detail: ReadingDetail::NoValidBattery,
                checked_at: now,
            },
            percent: Some(84),
            charging: Some(false),
            last_success: Some(now),
            is_stale: true,
        },
    ];
    let settings = Settings {
        language: LANG_ZH.into(),
        ..Settings::default()
    };
    let app = BatteryApp::new_headless(settings, displays, None, false);
    let mut harness = Harness::with(Setup::new().size(WINDOW_WIDTH, WINDOW_HEIGHT), app);

    let (_, healthy_h) = settle_window_resize(&mut harness);

    // Select the asleep mouse card -> alert banner expands content -> window grows.
    harness.click(Role::Label, "84%");
    let (_, alert_h) = settle_window_resize(&mut harness);
    assert!(
        alert_h > healthy_h,
        "selecting asleep device with alert ({alert_h}) must grow window above healthy ({healthy_h})"
    );
    let hide_btn = harness.get(Role::Button, "收到托盘");
    assert!(hide_btn.rect().bottom() + 12.0 <= alert_h);

    // Select the healthy keyboard card again -> window shrinks cleanly back.
    harness.click(Role::Label, "87%");
    let (_, restored_h) = settle_window_resize(&mut harness);
    assert!(
        (restored_h - healthy_h).abs() <= 1.0,
        "returning to healthy device should shrink back to ~{healthy_h}, got {restored_h}"
    );
}

#[test]
fn manual_vertical_resize_is_respected_and_not_fought() {
    let _guard = I18N_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    install_language(LANG_EN);
    let settings = Settings {
        language: LANG_EN.into(),
        ..Settings::default()
    };
    let app = BatteryApp::new_headless(settings, sample_displays(), None, false);
    let mut harness = Harness::with(Setup::new().size(WINDOW_WIDTH, WINDOW_HEIGHT), app);

    let (_, auto_h) = settle_window_resize(&mut harness);

    // User manually drags the window much taller.
    let manual_tall = auto_h + 180.0;
    let out = harness.resize(WINDOW_WIDTH, manual_tall);
    assert!(
        out.window_size.is_none(),
        "manual tall resize must not be reverted by auto-height: got {:?}",
        out.window_size
    );
    let (_, settled_after_tall) = settle_window_resize(&mut harness);
    assert!(
        (settled_after_tall - manual_tall).abs() <= 0.5,
        "window must remain at user's manual height {manual_tall}, got {settled_after_tall}"
    );

    // Switching to Settings (which fits inside manual_tall) must not shrink the user's window.
    harness.click(Role::RadioButton, "Settings");
    let (_, settings_h) = settle_window_resize(&mut harness);
    assert!(
        (settings_h - manual_tall).abs() <= 0.5,
        "content fitting within user's tall height must not shrink window: expected {manual_tall}, got {settings_h}"
    );

    // User manually drags the window shorter on Settings -> must not fight their drag.
    let short_h = 416.0;
    let out_short = harness.resize(WINDOW_WIDTH, short_h);
    assert!(
        out_short.window_size.is_none(),
        "manual shorter resize must not be reverted: got {:?}",
        out_short.window_size
    );
    let (_, settled_short) = settle_window_resize(&mut harness);
    assert!(
        (settled_short - short_h).abs() <= 0.5,
        "window must remain at user's manual short height {short_h}, got {settled_short}"
    );
}

#[test]
fn background_display_updates_resize_window_without_user_input() {
    let _guard = I18N_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    install_language(LANG_ZH);
    let settings = Settings {
        language: LANG_ZH.into(),
        ..Settings::default()
    };
    let app = BatteryApp::new_headless(settings, sample_displays(), None, false);
    let mut harness = Harness::with(Setup::new().size(WINDOW_WIDTH, WINDOW_HEIGHT), app);

    let (_, healthy_h) = settle_window_resize(&mut harness);

    // Simulate background poller updating displays to asleep (triggers multi-line warning alert).
    harness.app.displays = asleep_displays();
    harness.frame();
    let (_, alert_h) = settle_window_resize(&mut harness);
    assert!(
        alert_h > healthy_h,
        "background scan alert ({alert_h}) must grow window beyond healthy ({healthy_h})"
    );
    let hide_btn = harness.get(Role::Button, "收到托盘");
    assert!(hide_btn.rect().bottom() + 12.0 <= alert_h);

    // Simulate devices waking back up on a later background scan -> window shrinks back cleanly.
    harness.app.displays = sample_displays();
    harness.frame();
    let (_, recovered_h) = settle_window_resize(&mut harness);
    assert!(
        (recovered_h - healthy_h).abs() <= 1.0,
        "background recovery should shrink height back to ~{healthy_h}, got {recovered_h}"
    );
}

#[test]
fn narrowing_window_width_expands_height_to_keep_wrapped_content_unclipped() {
    let _guard = I18N_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    install_language(LANG_ZH);
    let settings = Settings {
        language: LANG_ZH.into(),
        ..Settings::default()
    };
    let app = BatteryApp::new_headless(settings, asleep_displays(), None, false);
    let mut harness = Harness::with(Setup::new().size(WINDOW_WIDTH, WINDOW_HEIGHT), app);

    let (_, wide_h) = settle_window_resize(&mut harness);

    // User drags window narrower to minimum width (540px) while keeping current height.
    harness.resize(540.0, wide_h);
    let (narrow_w, narrow_h) = settle_window_resize(&mut harness);
    assert!(
        (narrow_w - 540.0).abs() <= 0.5,
        "narrow width must be preserved: got {narrow_w}"
    );
    assert!(
        narrow_h >= wide_h,
        "narrowing width must not shrink height below wrapped content: wide={wide_h}, narrow={narrow_h}"
    );
    let hide_btn = harness.get(Role::Button, "收到托盘");
    assert!(
        hide_btn.rect().bottom() + 12.0 <= narrow_h,
        "footer must remain unclipped at minimum width: bottom={}, height={narrow_h}",
        hide_btn.rect().bottom()
    );
}

#[test]
fn reopening_after_close_to_tray_resyncs_window_height() {
    let _guard = I18N_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    install_language(LANG_ZH);
    let settings = Settings {
        language: LANG_ZH.into(),
        ..Settings::default()
    };
    let app = BatteryApp::new_headless(settings, asleep_displays(), None, false);
    let mut harness = Harness::with(Setup::new().size(WINDOW_WIDTH, WINDOW_HEIGHT), app);

    let (_, alert_h) = settle_window_resize(&mut harness);
    assert!(alert_h > WINDOW_HEIGHT);

    // Simulate closing window via native X to tray, then reopening at default WINDOW_HEIGHT.
    use cpui::{App, Window};
    assert!(harness.app.close_requested(Window::MAIN));
    harness.resize(WINDOW_WIDTH, WINDOW_HEIGHT);
    let (_, reopened_h) = settle_window_resize(&mut harness);
    assert!(
        (reopened_h - alert_h).abs() <= 1.0,
        "reopened window must resize back to fit active alert (~{alert_h}), got {reopened_h}"
    );
}

#[test]
fn many_devices_cap_auto_height_and_still_keep_footer_visible() {
    let _guard = I18N_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    install_language(LANG_EN);
    let now = Local::now();
    let displays: Vec<BatteryDisplay> = (0..8)
        .map(|i| BatteryDisplay {
            reading: BatteryReading {
                id: format!("dev-{i}"),
                kind: if i % 2 == 0 {
                    DeviceKind::CherryKeyboard
                } else {
                    DeviceKind::RogMouse
                },
                model: if i % 2 == 0 {
                    DeviceModel::CherryMx3
                } else {
                    DeviceModel::RogModel("ROG Mouse (OMNI Receiver)")
                },
                vid: Some(if i % 2 == 0 { CHERRY_VID } else { ROG_VID }),
                pid: Some(0x1000 + i as u16),
                state: BatteryState::Ready,
                percent: Some(70),
                charging: Some(false),
                detail: ReadingDetail::Ok,
                checked_at: now,
            },
            percent: Some(70),
            charging: Some(false),
            last_success: Some(now),
            is_stale: false,
        })
        .collect();
    let settings = Settings {
        language: LANG_EN.into(),
        ..Settings::default()
    };
    let app = BatteryApp::new_headless(settings, displays, None, false);
    let mut harness = Harness::with(Setup::new().size(WINDOW_WIDTH, WINDOW_HEIGHT), app);

    let (_, final_h) = settle_window_resize(&mut harness);
    assert!(
        final_h > WINDOW_HEIGHT && final_h <= 760.0,
        "many devices should grow window up to max cap (<= 760), got {final_h}"
    );
    let hide_btn = harness.get(Role::Button, "Hide to tray");
    assert!(
        hide_btn.rect().bottom() + 12.0 <= final_h,
        "pinned footer button must remain visible when capped: bottom={}, final_h={final_h}",
        hide_btn.rect().bottom()
    );
}

/// Renders real pixel-exact 2× screenshots (`docs/ui.png` & `docs/ui-dark.png`) from the live
/// `BatteryApp` interface using `cpui::Offscreen` and system fonts.
#[test]
#[ignore = "regenerates docs/ui.png and docs/ui-dark.png screenshots"]
fn render_docs_ui_screenshots() {
    let _guard = I18N_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs");
    let (light_theme, dark_theme) = theme::build_themes();

    install_language(LANG_EN);
    render_offscreen_png(
        light_theme,
        ThemePreference::Light,
        LANG_EN,
        &docs.join("ui.png"),
    );
    render_offscreen_png(
        dark_theme,
        ThemePreference::Dark,
        LANG_EN,
        &docs.join("ui-dark.png"),
    );
}

fn render_offscreen_png(
    cpui_theme: cpui::Theme,
    pref: ThemePreference,
    lang: &str,
    out_path: &Path,
) {
    let settings = Settings {
        language: lang.into(),
        appearance: pref,
        ..Settings::default()
    };
    let mut app = BatteryApp::new_headless(settings, sample_displays(), None, false);
    let mut target = Offscreen::new(WINDOW_WIDTH, WINDOW_HEIGHT, 2.0).expect("offscreen surface");
    let mut ctx = Context::new(cpui_theme);
    // Run 2 frames so canvas sizing from layout settles on frame 2.
    ctx.frame(&mut target, &mut app);
    ctx.frame(&mut target, &mut app);

    let snap = target.snapshot();
    // Snapshot pixels are packed 0xAARRGGBB (BGRA u32 in little-endian memory) — decode to RGBA.
    let mut rgba = Vec::with_capacity(snap.pixels.len() * 4);
    for &px in &snap.pixels {
        let a = ((px >> 24) & 0xFF) as u8;
        let r = ((px >> 16) & 0xFF) as u8;
        let g = ((px >> 8) & 0xFF) as u8;
        let b = (px & 0xFF) as u8;
        rgba.extend_from_slice(&[r, g, b, a]);
    }

    let file = File::create(out_path).expect("create screenshot png");
    let writer = BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, snap.width, snap.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png_writer = encoder.write_header().expect("png header");
    png_writer.write_image_data(&rgba).expect("png data");
}
