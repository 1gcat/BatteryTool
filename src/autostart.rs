use std::io;
use std::path::Path;

pub fn format_run_command(exe_path: &Path) -> String {
    format!("\"{}\"", exe_path.display())
}

pub fn commands_match(stored: &str, exe_path: &Path) -> bool {
    let normalized_stored = stored.trim().trim_matches('"');
    let normalized_exe = exe_path.to_string_lossy();
    normalized_stored.eq_ignore_ascii_case(normalized_exe.trim().trim_matches('"'))
}

#[cfg(windows)]
mod platform {
    use std::io;

    use tracing::warn;
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
        REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW,
        RegQueryValueExW, RegSetValueExW,
    };
    use windows::core::{PCWSTR, w};

    use super::{commands_match, format_run_command};

    const RUN_KEY_PATH: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
    const VALUE_NAME: PCWSTR = w!("BatteryTool");

    struct RegKey(HKEY);

    impl Drop for RegKey {
        fn drop(&mut self) {
            // SAFETY: `self.0` is an open HKEY returned by RegOpenKeyExW / RegCreateKeyExW.
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }

    pub fn is_enabled() -> bool {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };

        let mut hkey = HKEY::default();
        // SAFETY: `RUN_KEY_PATH` is a valid static null-terminated UTF-16 string.
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                RUN_KEY_PATH,
                Some(0),
                KEY_QUERY_VALUE,
                &mut hkey,
            )
        };
        if status != ERROR_SUCCESS {
            return false;
        }
        let _guard = RegKey(hkey);

        let mut value_type = REG_VALUE_TYPE::default();
        let mut byte_len: u32 = 0;
        // SAFETY: Querying required buffer size for `VALUE_NAME` on open `hkey`.
        let status = unsafe {
            RegQueryValueExW(
                hkey,
                VALUE_NAME,
                None,
                Some(&mut value_type),
                None,
                Some(&mut byte_len),
            )
        };
        if status != ERROR_SUCCESS || value_type != REG_SZ || byte_len < 2 {
            return false;
        }

        let mut buf = vec![0u16; (byte_len as usize).div_ceil(2)];
        let mut actual_len = (buf.len() * 2) as u32;
        // SAFETY: `buf` has at least `actual_len` bytes allocated for UTF-16 registry data.
        let status = unsafe {
            RegQueryValueExW(
                hkey,
                VALUE_NAME,
                None,
                Some(&mut value_type),
                Some(buf.as_mut_ptr().cast::<u8>()),
                Some(&mut actual_len),
            )
        };
        if status != ERROR_SUCCESS {
            return false;
        }

        let unit_count = (actual_len as usize) / 2;
        let trimmed = &buf[..unit_count.min(buf.len())];
        let nul_pos = trimmed
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(trimmed.len());
        let stored = String::from_utf16_lossy(&trimmed[..nul_pos]);
        commands_match(&stored, &exe)
    }

    pub fn set_enabled(enable: bool) -> io::Result<()> {
        let exe = std::env::current_exe()?;
        let mut hkey = HKEY::default();
        // SAFETY: Creating/opening HKCU Run key with write access.
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                RUN_KEY_PATH,
                Some(0),
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE | KEY_QUERY_VALUE,
                None,
                &mut hkey,
                None,
            )
        };
        if status != ERROR_SUCCESS {
            let err = io::Error::from_raw_os_error(status.0 as i32);
            warn!(error = %err, "failed to open HKCU Run registry key");
            return Err(err);
        }
        let _guard = RegKey(hkey);

        if enable {
            let cmd = format_run_command(&exe);
            let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes =
                // SAFETY: `wide` is contiguous UTF-16 units with valid byte length `wide.len() * 2`.
                unsafe { std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2) };
            // SAFETY: `hkey` is open with `KEY_SET_VALUE` and `bytes` is null-terminated UTF-16.
            let status = unsafe { RegSetValueExW(hkey, VALUE_NAME, Some(0), REG_SZ, Some(bytes)) };
            if status != ERROR_SUCCESS {
                return Err(io::Error::from_raw_os_error(status.0 as i32));
            }
        } else {
            // SAFETY: `hkey` is open with `KEY_SET_VALUE`.
            let status = unsafe { RegDeleteValueW(hkey, VALUE_NAME) };
            if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
                return Err(io::Error::from_raw_os_error(status.0 as i32));
            }
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod platform {
    use std::io;

    pub fn is_enabled() -> bool {
        false
    }

    pub fn set_enabled(_enable: bool) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "autostart is only supported on Windows",
        ))
    }
}

pub fn is_enabled() -> bool {
    platform::is_enabled()
}

pub fn set_enabled(enable: bool) -> io::Result<()> {
    platform::set_enabled(enable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_match_handles_quotes_and_windows_case_insensitivity() {
        let exe = Path::new(r"C:\Program Files\BatteryTool\BatteryTool.exe");
        assert_eq!(
            format_run_command(exe),
            r#""C:\Program Files\BatteryTool\BatteryTool.exe""#
        );
        assert!(commands_match(
            r#""c:\program files\batterytool\batterytool.exe""#,
            exe
        ));
        assert!(commands_match(
            r"C:\Program Files\BatteryTool\BatteryTool.exe",
            exe
        ));
        assert!(!commands_match(r#""D:\Other\BatteryTool.exe""#, exe));
    }
}
