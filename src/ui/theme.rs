use cpui::{Appearance, BaseColor, Color, Theme};

use crate::settings::ThemePreference;

/// Undocumented `uxtheme.dll` `PreferredAppMode` enum (Windows 10 1903+ / build >= 18362).
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreferredAppMode {
    Default = 0,
    AllowDark = 1,
    ForceDark = 2,
    ForceLight = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UxThemeSupport {
    Unsupported,
    AllowDarkModeForApp1809,
    SetPreferredAppMode1903Plus,
}

#[derive(Debug, Clone, Copy)]
pub struct BatteryPalette {
    pub healthy_start: Color,
    pub healthy_end: Color,
    pub medium_start: Color,
    pub medium_end: Color,
    pub critical_start: Color,
    pub critical_end: Color,
    pub charging_start: Color,
    pub charging_end: Color,
    pub stale_start: Color,
    pub stale_end: Color,
    pub track: Color,
    pub tick: Color,
}

pub fn build_themes() -> (Theme, Theme) {
    let light = Theme::light()
        .with_base_color(BaseColor::Slate)
        .with_accent(Color::hex(0x059669))
        .with_radius(8.0);
    let dark = Theme::dark()
        .with_base_color(BaseColor::Slate)
        .with_accent(Color::hex(0x10B981))
        .with_radius(8.0);
    (light, dark)
}

pub fn appearance_from_pref(pref: ThemePreference) -> Appearance {
    match pref {
        ThemePreference::System => Appearance::System,
        ThemePreference::Light => Appearance::Light,
        ThemePreference::Dark => Appearance::Dark,
    }
}

pub fn preferred_app_mode(pref: ThemePreference) -> PreferredAppMode {
    match pref {
        ThemePreference::System => PreferredAppMode::AllowDark,
        ThemePreference::Dark => PreferredAppMode::ForceDark,
        ThemePreference::Light => PreferredAppMode::ForceLight,
    }
}

pub fn allow_dark_mode_1809(pref: ThemePreference) -> bool {
    match pref {
        ThemePreference::System | ThemePreference::Dark => true,
        ThemePreference::Light => false,
    }
}

pub fn uxtheme_support_for_version(major: u32, minor: u32, build: u32) -> UxThemeSupport {
    if major > 10 || (major == 10 && (minor > 0 || build >= 18362)) {
        UxThemeSupport::SetPreferredAppMode1903Plus
    } else if major == 10 && minor == 0 && build >= 17763 {
        UxThemeSupport::AllowDarkModeForApp1809
    } else {
        UxThemeSupport::Unsupported
    }
}

/// Synchronizes native Win32 popup menu styling (including the system tray context menu)
/// with the active [`ThemePreference`]. Safe no-op on non-Windows platforms and Windows < 1809.
pub fn sync_native_menu_theme(pref: ThemePreference) {
    native::sync_menu_theme(pref);
}

/// Starts a lightweight background registry watcher (once per process) so native tray menus
/// update immediately when Windows switches Light/Dark mode while the app is minimized to tray.
pub fn watch_system_menu_theme() {
    native::watch_system_theme();
}

pub fn palette_for(theme: &Theme) -> BatteryPalette {
    if theme.is_dark() {
        BatteryPalette {
            healthy_start: Color::hex(0x10B981),
            healthy_end: Color::hex(0x34D399),
            medium_start: Color::hex(0xD97706),
            medium_end: Color::hex(0xFBBF24),
            critical_start: Color::hex(0xDC2626),
            critical_end: Color::hex(0xF87171),
            charging_start: Color::hex(0x0284C7),
            charging_end: Color::hex(0x38BDF8),
            stale_start: Color::hex(0x475569),
            stale_end: Color::hex(0x64748B),
            track: Color::hex(0x1E293B),
            tick: Color::hex(0x0F172A).alpha(0.55),
        }
    } else {
        BatteryPalette {
            healthy_start: Color::hex(0x059669),
            healthy_end: Color::hex(0x34D399),
            medium_start: Color::hex(0xD97706),
            medium_end: Color::hex(0xF59E0B),
            critical_start: Color::hex(0xDC2626),
            critical_end: Color::hex(0xEF4444),
            charging_start: Color::hex(0x0284C7),
            charging_end: Color::hex(0x38BDF8),
            stale_start: Color::hex(0x94A3B8),
            stale_end: Color::hex(0xCBD5E1),
            track: Color::hex(0xE2E8F0),
            tick: Color::hex(0xFFFFFF).alpha(0.65),
        }
    }
}

#[cfg(windows)]
mod native {
    use std::sync::{Mutex, Once, OnceLock};

    use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, NTSTATUS, WAIT_OBJECT_0};
    use windows::Win32::System::LibraryLoader::{
        GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, KEY_QUERY_VALUE, REG_NOTIFY_CHANGE_LAST_SET,
        RRF_RT_REG_DWORD, RegCloseKey, RegGetValueW, RegNotifyChangeKeyValue, RegOpenKeyExW,
    };
    use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
    use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
    use windows::core::{PCSTR, PCWSTR, s, w};

    use crate::settings::ThemePreference;

    use super::{
        UxThemeSupport, allow_dark_mode_1809, preferred_app_mode, uxtheme_support_for_version,
    };

    const PERSONALIZE_KEY: PCWSTR =
        w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    const APPS_USE_LIGHT_THEME: PCWSTR = w!("AppsUseLightTheme");

    const ORD_REFRESH_IMMERSIVE_COLOR_POLICY_STATE: usize = 104;
    const ORD_PREFERRED_APP_MODE: usize = 135;
    const ORD_FLUSH_MENU_THEMES: usize = 136;

    type RefreshImmersiveColorPolicyStateFn = unsafe extern "system" fn();
    type AllowDarkModeForApp1809Fn = unsafe extern "system" fn(bool) -> bool;
    type SetPreferredAppModeFn = unsafe extern "system" fn(i32) -> i32;
    type FlushMenuThemesFn = unsafe extern "system" fn();

    struct UxThemeApi {
        support: UxThemeSupport,
        refresh_immersive_color_policy: Option<RefreshImmersiveColorPolicyStateFn>,
        allow_dark_mode_for_app_1809: Option<AllowDarkModeForApp1809Fn>,
        set_preferred_app_mode: Option<SetPreferredAppModeFn>,
        flush_menu_themes: Option<FlushMenuThemesFn>,
    }

    static UXTHEME_API: OnceLock<UxThemeApi> = OnceLock::new();
    static THEME_SYNC_LOCK: Mutex<ThemePreference> = Mutex::new(ThemePreference::System);
    static WATCHER_STARTED: Once = Once::new();

    struct RegKey(HKEY);

    impl Drop for RegKey {
        fn drop(&mut self) {
            // SAFETY: `self.0` is an open registry key handle returned by `RegOpenKeyExW`.
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }

    struct SafeHandle(HANDLE);

    impl Drop for SafeHandle {
        fn drop(&mut self) {
            // SAFETY: `self.0` is a valid Win32 event handle returned by `CreateEventW`.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    fn windows_version() -> Option<(u32, u32, u32)> {
        type RtlGetVersionFn = unsafe extern "system" fn(*mut OSVERSIONINFOW) -> NTSTATUS;
        // SAFETY: `ntdll.dll` is always loaded in every Windows process.
        let ntdll = unsafe { GetModuleHandleW(w!("ntdll.dll")) }.ok()?;
        // SAFETY: `RtlGetVersion` is a standard ntdll export.
        let proc = unsafe { GetProcAddress(ntdll, s!("RtlGetVersion")) }?;
        // SAFETY: `proc` matches `RtlGetVersion`'s documented NT ABI signature.
        let rtl_get_version: RtlGetVersionFn = unsafe { std::mem::transmute(proc) };

        let mut info = OSVERSIONINFOW {
            dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
            ..OSVERSIONINFOW::default()
        };
        // SAFETY: `info` is initialized with its exact byte size and writable.
        let status = unsafe { rtl_get_version(&mut info) };
        if status.0 >= 0 {
            Some((info.dwMajorVersion, info.dwMinorVersion, info.dwBuildNumber))
        } else {
            None
        }
    }

    fn load_uxtheme_api() -> UxThemeApi {
        let support = windows_version()
            .map(|(major, minor, build)| uxtheme_support_for_version(major, minor, build))
            .unwrap_or(UxThemeSupport::Unsupported);

        if support == UxThemeSupport::Unsupported {
            return UxThemeApi {
                support,
                refresh_immersive_color_policy: None,
                allow_dark_mode_for_app_1809: None,
                set_preferred_app_mode: None,
                flush_menu_themes: None,
            };
        }

        // SAFETY: Loads system `uxtheme.dll` from System32 and keeps it pinned for process lifetime
        // so the resolved function pointers remain valid.
        let Ok(module) =
            (unsafe { LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) })
        else {
            return UxThemeApi {
                support: UxThemeSupport::Unsupported,
                refresh_immersive_color_policy: None,
                allow_dark_mode_for_app_1809: None,
                set_preferred_app_mode: None,
                flush_menu_themes: None,
            };
        };

        // SAFETY: Ordinals are gated by `windows_version()` above and checked for null.
        unsafe {
            let refresh_immersive_color_policy = GetProcAddress(
                module,
                PCSTR(ORD_REFRESH_IMMERSIVE_COLOR_POLICY_STATE as *const u8),
            )
            .map(|p| std::mem::transmute::<_, RefreshImmersiveColorPolicyStateFn>(p));

            let (allow_dark_mode_for_app_1809, set_preferred_app_mode) = match support {
                UxThemeSupport::SetPreferredAppMode1903Plus => (
                    None,
                    GetProcAddress(module, PCSTR(ORD_PREFERRED_APP_MODE as *const u8))
                        .map(|p| std::mem::transmute::<_, SetPreferredAppModeFn>(p)),
                ),
                UxThemeSupport::AllowDarkModeForApp1809 => (
                    GetProcAddress(module, PCSTR(ORD_PREFERRED_APP_MODE as *const u8))
                        .map(|p| std::mem::transmute::<_, AllowDarkModeForApp1809Fn>(p)),
                    None,
                ),
                UxThemeSupport::Unsupported => (None, None),
            };

            let flush_menu_themes =
                GetProcAddress(module, PCSTR(ORD_FLUSH_MENU_THEMES as *const u8))
                    .map(|p| std::mem::transmute::<_, FlushMenuThemesFn>(p));

            UxThemeApi {
                support,
                refresh_immersive_color_policy,
                allow_dark_mode_for_app_1809,
                set_preferred_app_mode,
                flush_menu_themes,
            }
        }
    }

    fn api() -> &'static UxThemeApi {
        UXTHEME_API.get_or_init(load_uxtheme_api)
    }

    fn apply(pref: ThemePreference) {
        let api = api();
        if api.support == UxThemeSupport::Unsupported {
            return;
        }
        if let Some(refresh) = api.refresh_immersive_color_policy {
            // SAFETY: Ordinal 104 (`RefreshImmersiveColorPolicyState`) takes no arguments.
            unsafe { refresh() };
        }
        match api.support {
            UxThemeSupport::SetPreferredAppMode1903Plus => {
                if let Some(set_mode) = api.set_preferred_app_mode {
                    let mode = preferred_app_mode(pref) as i32;
                    // SAFETY: Ordinal 135 (`SetPreferredAppMode`) on build >= 18362 takes a `PreferredAppMode` i32.
                    unsafe {
                        set_mode(mode);
                    }
                }
            }
            UxThemeSupport::AllowDarkModeForApp1809 => {
                if let Some(allow_app) = api.allow_dark_mode_for_app_1809 {
                    let allow = allow_dark_mode_1809(pref);
                    // SAFETY: Ordinal 135 (`AllowDarkModeForApp`) on build 17763..18362 takes a bool.
                    unsafe {
                        allow_app(allow);
                    }
                }
            }
            UxThemeSupport::Unsupported => return,
        }
        if let Some(flush) = api.flush_menu_themes {
            // SAFETY: Ordinal 136 (`FlushMenuThemes`) takes no arguments and invalidates cached menu themes.
            unsafe { flush() };
        }
    }

    pub fn sync_menu_theme(pref: ThemePreference) {
        let mut guard = THEME_SYNC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        *guard = pref;
        apply(pref);
    }

    fn refresh_if_following_system() {
        let guard = THEME_SYNC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if *guard == ThemePreference::System {
            apply(ThemePreference::System);
        }
    }

    fn read_apps_use_light_theme(hkey: HKEY) -> Option<u32> {
        let mut value: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        // SAFETY: `hkey` is open with `KEY_QUERY_VALUE` and `value` has `size` bytes for REG_DWORD.
        let status = unsafe {
            RegGetValueW(
                hkey,
                None,
                APPS_USE_LIGHT_THEME,
                RRF_RT_REG_DWORD,
                None,
                Some((&raw mut value).cast()),
                Some(&mut size),
            )
        };
        (status == ERROR_SUCCESS).then_some(value)
    }

    pub fn watch_system_theme() {
        if api().support == UxThemeSupport::Unsupported {
            return;
        }
        WATCHER_STARTED.call_once(|| {
            let _ = std::thread::Builder::new()
                .name("battery-tool-menu-theme".into())
                .spawn(watch_personalize_loop);
        });
    }

    fn watch_personalize_loop() {
        let mut hkey = HKEY::default();
        // SAFETY: Opening HKCU Personalize key for change notification and reading `AppsUseLightTheme`.
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PERSONALIZE_KEY,
                Some(0),
                KEY_NOTIFY | KEY_QUERY_VALUE,
                &mut hkey,
            )
        };
        if status != ERROR_SUCCESS {
            return;
        }
        let _key_guard = RegKey(hkey);

        // SAFETY: Creating an unnamed auto-reset event for `RegNotifyChangeKeyValue`.
        let Ok(event) = (unsafe { CreateEventW(None, false, false, None) }) else {
            return;
        };
        let _event_guard = SafeHandle(event);

        // Arm notification before initial read so no transition is missed between read and wait.
        // SAFETY: `hkey` has `KEY_NOTIFY` and `event` stays alive for the lifetime of this loop.
        if unsafe {
            RegNotifyChangeKeyValue(hkey, false, REG_NOTIFY_CHANGE_LAST_SET, Some(event), true)
        } != ERROR_SUCCESS
        {
            return;
        }
        let mut last = read_apps_use_light_theme(hkey);

        loop {
            // SAFETY: `event` is a valid event handle owned by this thread.
            let wait = unsafe { WaitForSingleObject(event, INFINITE) };
            if wait != WAIT_OBJECT_0 {
                return;
            }
            // Re-arm before reading so rapid consecutive writes (e.g. Windows + Apps keys) are never lost.
            // SAFETY: `hkey` and `event` remain valid for this thread.
            if unsafe {
                RegNotifyChangeKeyValue(hkey, false, REG_NOTIFY_CHANGE_LAST_SET, Some(event), true)
            } != ERROR_SUCCESS
            {
                return;
            }
            let now = read_apps_use_light_theme(hkey);
            if now != last {
                last = now;
                refresh_if_following_system();
            }
        }
    }
}

#[cfg(not(windows))]
mod native {
    use crate::settings::ThemePreference;

    pub fn sync_menu_theme(_pref: ThemePreference) {}

    pub fn watch_system_theme() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferred_app_mode_maps_all_theme_preferences() {
        assert_eq!(
            preferred_app_mode(ThemePreference::System),
            PreferredAppMode::AllowDark
        );
        assert_eq!(
            preferred_app_mode(ThemePreference::Dark),
            PreferredAppMode::ForceDark
        );
        assert_eq!(
            preferred_app_mode(ThemePreference::Light),
            PreferredAppMode::ForceLight
        );
        assert_eq!(PreferredAppMode::Default as i32, 0);
        assert_eq!(PreferredAppMode::AllowDark as i32, 1);
        assert_eq!(PreferredAppMode::ForceDark as i32, 2);
        assert_eq!(PreferredAppMode::ForceLight as i32, 3);
    }

    #[test]
    fn allow_dark_mode_1809_maps_preferences() {
        assert!(allow_dark_mode_1809(ThemePreference::System));
        assert!(allow_dark_mode_1809(ThemePreference::Dark));
        assert!(!allow_dark_mode_1809(ThemePreference::Light));
    }

    #[test]
    fn uxtheme_support_gates_windows_builds_safely() {
        assert_eq!(
            uxtheme_support_for_version(6, 1, 7601),
            UxThemeSupport::Unsupported
        );
        assert_eq!(
            uxtheme_support_for_version(10, 0, 17134),
            UxThemeSupport::Unsupported
        );
        assert_eq!(
            uxtheme_support_for_version(10, 0, 17763),
            UxThemeSupport::AllowDarkModeForApp1809
        );
        assert_eq!(
            uxtheme_support_for_version(10, 0, 18361),
            UxThemeSupport::AllowDarkModeForApp1809
        );
        assert_eq!(
            uxtheme_support_for_version(10, 0, 18362),
            UxThemeSupport::SetPreferredAppMode1903Plus
        );
        assert_eq!(
            uxtheme_support_for_version(10, 0, 22621),
            UxThemeSupport::SetPreferredAppMode1903Plus
        );
        assert_eq!(
            uxtheme_support_for_version(10, 0, 26300),
            UxThemeSupport::SetPreferredAppMode1903Plus
        );
        assert_eq!(
            uxtheme_support_for_version(11, 0, 0),
            UxThemeSupport::SetPreferredAppMode1903Plus
        );
    }
}
