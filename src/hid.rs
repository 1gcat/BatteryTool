use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::protocol::{BatteryReading, DeviceKind, HidEndpointCaps};

/// Shared contract for hardware HID and mock battery data sources.
pub trait BatterySource: Send + Sync {
    fn read_kind(&self, kind: DeviceKind, cancel: &AtomicBool) -> Vec<BatteryReading>;
}

/// Orders ranked vendor endpoints for a ROG `(vid, pid, interface)` group:
/// if a previously winning endpoint path is still present, probe ONLY that endpoint;
/// otherwise fall back to probing all ranked vendor candidates in order.
pub fn select_probe_order(
    ranked_candidates: Vec<HidEndpointCaps>,
    cached_path: Option<&str>,
) -> Vec<HidEndpointCaps> {
    if let Some(cached) = cached_path
        && let Some(hit) = ranked_candidates
            .iter()
            .find(|c| c.path.eq_ignore_ascii_case(cached))
    {
        return vec![hit.clone()];
    }
    ranked_candidates
}

type EndpointCacheKey = (u16, u16, &'static str);

#[derive(Debug, Default)]
pub struct WinHidBatterySource {
    rog_endpoint_cache: Mutex<HashMap<EndpointCacheKey, String>>,
}

impl WinHidBatterySource {
    pub fn new() -> Self {
        Self::default()
    }

    fn cached_rog_path(&self, key: EndpointCacheKey) -> Option<String> {
        self.rog_endpoint_cache
            .lock()
            .ok()
            .and_then(|map| map.get(&key).cloned())
    }

    fn remember_rog_path(&self, key: EndpointCacheKey, path: String) {
        if let Ok(mut map) = self.rog_endpoint_cache.lock() {
            map.insert(key, path);
        }
    }

    fn forget_rog_path(&self, key: EndpointCacheKey) {
        if let Ok(mut map) = self.rog_endpoint_cache.lock() {
            map.remove(&key);
        }
    }
}

impl BatterySource for WinHidBatterySource {
    fn read_kind(&self, kind: DeviceKind, cancel: &AtomicBool) -> Vec<BatteryReading> {
        if cancel.load(Ordering::Relaxed) {
            return Vec::new();
        }
        platform::read_kind(self, kind, cancel)
    }
}

#[cfg(windows)]
mod platform {
    use std::collections::{BTreeMap, HashSet};
    use std::ffi::OsStr;
    use std::fmt::Write as _;
    use std::io;
    use std::mem::{offset_of, size_of};
    use std::os::windows::ffi::OsStrExt;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    use chrono::Local;
    use tracing::{debug, warn};
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, HDEVINFO, SP_DEVICE_INTERFACE_DATA,
        SP_DEVICE_INTERFACE_DETAIL_DATA_W, SetupDiDestroyDeviceInfoList,
        SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
    };
    use windows::Win32::Devices::HumanInterfaceDevice::{
        HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FlushQueue, HidD_FreePreparsedData,
        HidD_GetAttributes, HidD_GetHidGuid, HidD_GetPreparsedData, HidP_GetCaps,
        PHIDP_PREPARSED_DATA,
    };
    use windows::Win32::Foundation::{
        CloseHandle, ERROR_IO_PENDING, ERROR_NO_MORE_ITEMS, GENERIC_READ, GENERIC_WRITE, HANDLE,
        WAIT_OBJECT_0,
    };
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_OVERLAPPED, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ,
        FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile, WriteFile,
    };
    use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
    use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
    use windows::core::{HRESULT, PCWSTR};

    use super::{EndpointCacheKey, WinHidBatterySource, select_probe_order};
    use crate::protocol::{
        BatteryReading, BatteryState, CHERRY_MX3_PID, CHERRY_UNAVAILABLE_ID, CHERRY_VID,
        DeviceKind, DeviceModel, HidEndpointCaps, MouseProfile, ROG_UNAVAILABLE_ID, ROG_VID,
        ReadingDetail, cherry_query, is_rog_asleep_frame, is_safe_cherry_endpoint,
        match_rog_profile, mouse_query, rank_rog_candidates, try_parse_cherry, try_parse_mouse,
    };

    const WRITE_TIMEOUT: Duration = Duration::from_millis(500);
    const CHERRY_READ_DEADLINE: Duration = Duration::from_millis(1500);
    const ROG_READ_DEADLINE: Duration = Duration::from_millis(600);
    const ROG_RETRY_YIELD: Duration = Duration::from_millis(120);
    const CANCEL_SLICE_MS: u32 = 50;

    struct DevInfoSet(HDEVINFO);

    impl Drop for DevInfoSet {
        fn drop(&mut self) {
            // SAFETY: `self.0` was returned by SetupDiGetClassDevsW and is valid until destroyed.
            unsafe {
                let _ = SetupDiDestroyDeviceInfoList(self.0);
            }
        }
    }

    struct SafeHandle(HANDLE);

    impl Drop for SafeHandle {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: `self.0` is an owned Win32 HANDLE opened by CreateFileW / CreateEventW.
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    struct PreparsedData(PHIDP_PREPARSED_DATA);

    impl Drop for PreparsedData {
        fn drop(&mut self) {
            if self.0.0 != 0 {
                // SAFETY: `self.0` was allocated by HidD_GetPreparsedData.
                unsafe {
                    let _ = HidD_FreePreparsedData(self.0);
                }
            }
        }
    }

    pub fn read_kind(
        source: &WinHidBatterySource,
        kind: DeviceKind,
        cancel: &AtomicBool,
    ) -> Vec<BatteryReading> {
        let paths = enumerate_hid_paths();
        match kind {
            DeviceKind::CherryKeyboard => read_cherry(&paths, cancel),
            DeviceKind::RogMouse => read_rog(source, &paths, cancel),
        }
    }

    fn read_cherry(paths: &[String], cancel: &AtomicBool) -> Vec<BatteryReading> {
        let mut results = Vec::new();
        let mut any_cherry_pid: Option<u16> = None;

        for path in paths {
            if cancel.load(Ordering::Relaxed) {
                return results;
            }
            let Some(caps) = probe_metadata(path, CHERRY_VID) else {
                continue;
            };
            any_cherry_pid.get_or_insert(caps.pid);

            if is_safe_cherry_endpoint(&caps) {
                let model = if caps.pid == CHERRY_MX3_PID {
                    DeviceModel::CherryMx3
                } else {
                    DeviceModel::CherryMx2
                };
                results.push(query_cherry_endpoint(&caps, model, cancel));
            } else {
                debug!(
                    path = %caps.path,
                    pid = format_args!("{:04X}", caps.pid),
                    usage_page = format_args!("{:04X}", caps.usage_page),
                    out_len = caps.output_report_len,
                    in_len = caps.input_report_len,
                    "skipping non-vendor or unsupported Cherry HID collection"
                );
            }
        }

        if results.is_empty() && !cancel.load(Ordering::Relaxed) {
            let (state, detail) = match any_cherry_pid {
                Some(pid) => (
                    BatteryState::Unsupported,
                    ReadingDetail::CherryUnsupportedChannel { pid },
                ),
                None => (BatteryState::Disconnected, ReadingDetail::CherryNotFound),
            };
            results.push(BatteryReading {
                id: CHERRY_UNAVAILABLE_ID.into(),
                kind: DeviceKind::CherryKeyboard,
                model: DeviceModel::CherryGeneric,
                vid: any_cherry_pid.map(|_| CHERRY_VID),
                pid: any_cherry_pid,
                state,
                percent: None,
                charging: None,
                detail,
                checked_at: Local::now(),
            });
        }

        results
    }

    fn read_rog(
        source: &WinHidBatterySource,
        paths: &[String],
        cancel: &AtomicBool,
    ) -> Vec<BatteryReading> {
        let mut grouped: BTreeMap<EndpointCacheKey, (&'static MouseProfile, Vec<HidEndpointCaps>)> =
            BTreeMap::new();

        for path in paths {
            if cancel.load(Ordering::Relaxed) {
                return Vec::new();
            }
            let Some(caps) = probe_metadata(path, ROG_VID) else {
                continue;
            };
            let Some(profile) = match_rog_profile(caps.pid, &caps.path) else {
                continue;
            };
            let key: EndpointCacheKey = (caps.vid, caps.pid, profile.interface);
            grouped
                .entry(key)
                .or_insert_with(|| (profile, Vec::new()))
                .1
                .push(caps);
        }

        let mut results = Vec::new();
        for (key, (profile, raw_candidates)) in grouped {
            if cancel.load(Ordering::Relaxed) {
                return results;
            }
            let ranked = rank_rog_candidates(raw_candidates, profile);
            if ranked.is_empty() {
                debug!(
                    pid = format_args!("{:04X}", profile.product_id),
                    interface = profile.interface,
                    "no safe vendor-defined (UsagePage >= 0xFF00) ROG HID collection found"
                );
                continue;
            }

            let cached = source.cached_rog_path(key);
            let probe_list = select_probe_order(ranked.clone(), cached.as_deref());
            let used_cache = cached.is_some() && probe_list.len() == 1 && ranked.len() > 1;

            let mut best: Option<BatteryReading> = None;
            let mut confirmed = false;

            for caps in &probe_list {
                if cancel.load(Ordering::Relaxed) {
                    return results;
                }
                let reading = query_rog_endpoint(caps, profile, cancel);
                let is_definitive = reading.state == BatteryState::Ready
                    || reading.detail == ReadingDetail::MouseAsleep;
                if is_definitive {
                    source.remember_rog_path(key, caps.path.clone());
                    best = Some(reading);
                    confirmed = true;
                    break;
                }
                if best.is_none() {
                    best = Some(reading);
                }
            }

            // If a previously cached path failed silently while siblings exist, clear cache so
            // the next discovery can re-evaluate siblings cleanly.
            if used_cache && !confirmed {
                source.forget_rog_path(key);
            }

            if let Some(reading) = best {
                results.push(reading);
            }
        }

        if results.is_empty() && !cancel.load(Ordering::Relaxed) {
            results.push(BatteryReading {
                id: ROG_UNAVAILABLE_ID.into(),
                kind: DeviceKind::RogMouse,
                model: DeviceModel::RogGeneric,
                vid: None,
                pid: None,
                state: BatteryState::Disconnected,
                percent: None,
                charging: None,
                detail: ReadingDetail::RogNotFound,
                checked_at: Local::now(),
            });
        }

        results
    }

    fn enumerate_hid_paths() -> Vec<String> {
        // SAFETY: HidD_GetHidGuid has no preconditions and returns the HID interface GUID.
        let hid_guid = unsafe { HidD_GetHidGuid() };
        // SAFETY: Querying present HID device interfaces.
        let Ok(dev_info) = (unsafe {
            SetupDiGetClassDevsW(
                Some(&hid_guid),
                PCWSTR::null(),
                None,
                DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
            )
        }) else {
            return Vec::new();
        };
        let _guard = DevInfoSet(dev_info);

        let mut paths = Vec::new();
        let mut seen = HashSet::new();
        let mut index = 0u32;

        loop {
            let mut iface_data = SP_DEVICE_INTERFACE_DATA {
                cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };
            // SAFETY: Enumerating device interfaces on valid `dev_info`.
            let ok = unsafe {
                SetupDiEnumDeviceInterfaces(dev_info, None, &hid_guid, index, &mut iface_data)
            };
            if let Err(err) = ok {
                if err.code() != HRESULT::from_win32(ERROR_NO_MORE_ITEMS.0) {
                    debug!(error = %err, index, "SetupDiEnumDeviceInterfaces ended");
                }
                break;
            }
            index += 1;

            let mut required_size = 0u32;
            // SAFETY: First call requests required buffer size in bytes.
            let _ = unsafe {
                SetupDiGetDeviceInterfaceDetailW(
                    dev_info,
                    &iface_data,
                    None,
                    0,
                    Some(&mut required_size),
                    None,
                )
            };
            if required_size < size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 {
                continue;
            }

            // Allocate u32-aligned backing storage to satisfy SP_DEVICE_INTERFACE_DETAIL_DATA_W alignment.
            let words = (required_size as usize).div_ceil(size_of::<u32>());
            let mut raw = vec![0u32; words];
            let detail_ptr = raw.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
            // SAFETY: `raw` is properly aligned and at least `required_size` bytes large.
            unsafe {
                (*detail_ptr).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
                if SetupDiGetDeviceInterfaceDetailW(
                    dev_info,
                    &iface_data,
                    Some(detail_ptr),
                    required_size,
                    None,
                    None,
                )
                .is_err()
                {
                    continue;
                }
            }

            let path_offset = offset_of!(SP_DEVICE_INTERFACE_DETAIL_DATA_W, DevicePath);
            let byte_slice =
                // SAFETY: `raw` is initialized up to `required_size` bytes by SetupDiGetDeviceInterfaceDetailW.
                unsafe { std::slice::from_raw_parts(raw.as_ptr().cast::<u8>(), required_size as usize) };
            if path_offset >= byte_slice.len() {
                continue;
            }
            let wide_bytes = &byte_slice[path_offset..];
            let units: Vec<u16> = wide_bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .take_while(|&u| u != 0)
                .collect();
            let path = String::from_utf16_lossy(&units);
            if !path.is_empty() && seen.insert(path.to_ascii_lowercase()) {
                paths.push(path);
            }
        }

        paths
    }

    /// Stage 1 metadata probe: opens with `dwDesiredAccess = 0` so live keyboard/mouse I/O queues
    /// are NEVER opened or disturbed while inspecting VID, PID, UsagePage, and report lengths.
    fn probe_metadata(path: &str, expected_vid: u16) -> Option<HidEndpointCaps> {
        let wide = encode_wide(path);
        // SAFETY: Zero desired access queries metadata only and shares read/write non-exclusively.
        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
        }
        .ok()?;
        let _guard = SafeHandle(handle);

        let mut attrs = HIDD_ATTRIBUTES {
            Size: size_of::<HIDD_ATTRIBUTES>() as u32,
            ..Default::default()
        };
        // SAFETY: `handle` is an open HID device handle and `attrs.Size` is set.
        if unsafe { !HidD_GetAttributes(handle, &mut attrs) } {
            return None;
        }
        if attrs.VendorID != expected_vid {
            return None;
        }

        let mut preparsed = PHIDP_PREPARSED_DATA::default();
        // SAFETY: `handle` is a valid HID handle.
        if unsafe { !HidD_GetPreparsedData(handle, &mut preparsed) } {
            return None;
        }
        let _preparsed_guard = PreparsedData(preparsed);

        let mut caps = HIDP_CAPS::default();
        // SAFETY: `preparsed` was returned by HidD_GetPreparsedData.
        let status = unsafe { HidP_GetCaps(preparsed, &mut caps) };
        if status != HIDP_STATUS_SUCCESS {
            return None;
        }

        Some(HidEndpointCaps {
            path: path.to_owned(),
            vid: attrs.VendorID,
            pid: attrs.ProductID,
            usage_page: caps.UsagePage,
            usage: caps.Usage,
            input_report_len: caps.InputReportByteLength,
            output_report_len: caps.OutputReportByteLength,
        })
    }

    fn open_overlapped_vendor(path: &str) -> io::Result<SafeHandle> {
        let wide = encode_wide(path);
        // SAFETY: Non-exclusive shared overlapped open on verified vendor-defined HID endpoint.
        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                None,
            )
        }
        .map_err(win_err_to_io)?;
        Ok(SafeHandle(handle))
    }

    fn create_event() -> io::Result<SafeHandle> {
        // SAFETY: Manual-reset unnamed Win32 event.
        let event =
            unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.map_err(win_err_to_io)?;
        Ok(SafeHandle(event))
    }

    fn query_cherry_endpoint(
        caps: &HidEndpointCaps,
        model: DeviceModel,
        cancel: &AtomicBool,
    ) -> BatteryReading {
        let handle = match open_overlapped_vendor(&caps.path) {
            Ok(h) => h,
            Err(err) => {
                warn!(
                    pid = format_args!("{:04X}", caps.pid),
                    error = %err,
                    "failed to open Cherry vendor HID endpoint"
                );
                return reading_error(
                    caps,
                    DeviceKind::CherryKeyboard,
                    model,
                    ReadingDetail::ReadFailed(err.to_string()),
                );
            }
        };
        let event = match create_event() {
            Ok(ev) => ev,
            Err(err) => {
                return reading_error(
                    caps,
                    DeviceKind::CherryKeyboard,
                    model,
                    ReadingDetail::ReadFailed(err.to_string()),
                );
            }
        };

        // Flush ONLY our newly opened handle's private ring buffer (0 ms).
        // SAFETY: `handle.0` is an open HID device handle.
        unsafe {
            let _ = HidD_FlushQueue(handle.0);
        }

        let tx = cherry_query(caps.output_report_len as usize);
        debug!(
            pid = format_args!("{:04X}", caps.pid),
            tx = %hex_preview(&tx),
            "Cherry HID TX"
        );
        if let Err(err) = overlapped_write(handle.0, event.0, &tx, WRITE_TIMEOUT, cancel) {
            warn!(
                pid = format_args!("{:04X}", caps.pid),
                error = %err,
                "Cherry HID write failed"
            );
            return reading_error(
                caps,
                DeviceKind::CherryKeyboard,
                model,
                ReadingDetail::ReadFailed(err.to_string()),
            );
        }

        let mut rx = vec![0u8; usize::from(caps.input_report_len).max(64)];
        let deadline = Instant::now() + CHERRY_READ_DEADLINE;
        while Instant::now() < deadline && !cancel.load(Ordering::Relaxed) {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match overlapped_read(handle.0, event.0, &mut rx, remaining, cancel) {
                Ok(n) if n > 0 => {
                    let frame = &rx[..n];
                    debug!(
                        pid = format_args!("{:04X}", caps.pid),
                        rx = %hex_preview(frame),
                        "Cherry HID RX"
                    );
                    if let Some((percent, charging)) = try_parse_cherry(frame) {
                        return BatteryReading {
                            id: caps.path.clone(),
                            kind: DeviceKind::CherryKeyboard,
                            model,
                            vid: Some(caps.vid),
                            pid: Some(caps.pid),
                            state: BatteryState::Ready,
                            percent: Some(percent),
                            charging: Some(charging),
                            detail: ReadingDetail::Ok,
                            checked_at: Local::now(),
                        };
                    }
                }
                Ok(_) => continue,
                Err(err) if err.kind() == io::ErrorKind::TimedOut => break,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => break,
                Err(err) => {
                    warn!(
                        pid = format_args!("{:04X}", caps.pid),
                        error = %err,
                        "Cherry HID read failed"
                    );
                    return reading_error(
                        caps,
                        DeviceKind::CherryKeyboard,
                        model,
                        ReadingDetail::ReadFailed(err.to_string()),
                    );
                }
            }
        }

        BatteryReading {
            id: caps.path.clone(),
            kind: DeviceKind::CherryKeyboard,
            model,
            vid: Some(caps.vid),
            pid: Some(caps.pid),
            state: BatteryState::NoResponse,
            percent: None,
            charging: None,
            detail: ReadingDetail::NoValidBattery,
            checked_at: Local::now(),
        }
    }

    fn query_rog_endpoint(
        caps: &HidEndpointCaps,
        profile: &'static MouseProfile,
        cancel: &AtomicBool,
    ) -> BatteryReading {
        let model = DeviceModel::RogModel(profile.name);
        let handle = match open_overlapped_vendor(&caps.path) {
            Ok(h) => h,
            Err(err) => {
                warn!(
                    name = profile.name,
                    pid = format_args!("{:04X}", caps.pid),
                    error = %err,
                    "failed to open ROG vendor HID endpoint"
                );
                return reading_error(
                    caps,
                    DeviceKind::RogMouse,
                    model,
                    ReadingDetail::ReadFailed(err.to_string()),
                );
            }
        };
        let event = match create_event() {
            Ok(ev) => ev,
            Err(err) => {
                return reading_error(
                    caps,
                    DeviceKind::RogMouse,
                    model,
                    ReadingDetail::ReadFailed(err.to_string()),
                );
            }
        };

        // SAFETY: `handle.0` is an open HID device handle.
        unsafe {
            let _ = HidD_FlushQueue(handle.0);
        }

        let tx = mouse_query(profile, caps.output_report_len as usize);
        let mut rx = vec![0u8; usize::from(caps.input_report_len).max(64)];

        // Max 2 attempts: 0 retries on `FF AA` asleep response, at most 1 retry after 120 ms yield
        // on silent timeout (prevents 2.4 GHz RF congestion on high-polling gaming mice).
        for attempt in 0..2 {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            if attempt > 0 && sleep_cancelable(ROG_RETRY_YIELD, cancel) {
                break;
            }
            debug!(
                name = profile.name,
                attempt,
                tx = %hex_preview(&tx),
                "ROG HID TX"
            );
            if let Err(err) = overlapped_write(handle.0, event.0, &tx, WRITE_TIMEOUT, cancel) {
                warn!(
                    name = profile.name,
                    pid = format_args!("{:04X}", caps.pid),
                    error = %err,
                    "ROG HID write failed"
                );
                return reading_error(
                    caps,
                    DeviceKind::RogMouse,
                    model,
                    ReadingDetail::ReadFailed(err.to_string()),
                );
            }

            let deadline = Instant::now() + ROG_READ_DEADLINE;
            while Instant::now() < deadline && !cancel.load(Ordering::Relaxed) {
                let remaining = deadline.saturating_duration_since(Instant::now());
                match overlapped_read(handle.0, event.0, &mut rx, remaining, cancel) {
                    Ok(n) if n > 0 => {
                        let frame = &rx[..n];
                        debug!(
                            name = profile.name,
                            rx = %hex_preview(frame),
                            "ROG HID RX"
                        );
                        if is_rog_asleep_frame(frame, profile) {
                            return BatteryReading {
                                id: caps.path.clone(),
                                kind: DeviceKind::RogMouse,
                                model,
                                vid: Some(caps.vid),
                                pid: Some(caps.pid),
                                state: BatteryState::NoResponse,
                                percent: None,
                                charging: None,
                                detail: ReadingDetail::MouseAsleep,
                                checked_at: Local::now(),
                            };
                        }
                        if let Some((percent, charging)) = try_parse_mouse(frame, profile) {
                            return BatteryReading {
                                id: caps.path.clone(),
                                kind: DeviceKind::RogMouse,
                                model,
                                vid: Some(caps.vid),
                                pid: Some(caps.pid),
                                state: BatteryState::Ready,
                                percent: Some(percent),
                                charging: Some(charging),
                                detail: ReadingDetail::Ok,
                                checked_at: Local::now(),
                            };
                        }
                    }
                    Ok(_) => continue,
                    Err(err) if err.kind() == io::ErrorKind::TimedOut => break,
                    Err(err) if err.kind() == io::ErrorKind::Interrupted => break,
                    Err(err) => {
                        warn!(
                            name = profile.name,
                            pid = format_args!("{:04X}", caps.pid),
                            error = %err,
                            "ROG HID read failed"
                        );
                        return reading_error(
                            caps,
                            DeviceKind::RogMouse,
                            model,
                            ReadingDetail::ReadFailed(err.to_string()),
                        );
                    }
                }
            }
        }

        BatteryReading {
            id: caps.path.clone(),
            kind: DeviceKind::RogMouse,
            model,
            vid: Some(caps.vid),
            pid: Some(caps.pid),
            state: BatteryState::NoResponse,
            percent: None,
            charging: None,
            detail: ReadingDetail::NoValidBattery,
            checked_at: Local::now(),
        }
    }

    fn overlapped_write(
        handle: HANDLE,
        event: HANDLE,
        data: &[u8],
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> io::Result<usize> {
        // SAFETY: `event` is a valid manual-reset Win32 event.
        unsafe { ResetEvent(event) }.map_err(win_err_to_io)?;
        let mut ov = OVERLAPPED {
            hEvent: event,
            ..Default::default()
        };
        // SAFETY: `handle` is open with `FILE_FLAG_OVERLAPPED`; `ov` and `data` remain alive
        // until synchronous completion or `CancelIoEx` + `GetOverlappedResult(..., true)`.
        match unsafe { WriteFile(handle, Some(data), None, Some(&mut ov)) } {
            Ok(()) => {
                let mut written = 0u32;
                // SAFETY: Operation completed synchronously; query transferred byte count.
                unsafe { GetOverlappedResult(handle, &ov, &mut written, false) }
                    .map_err(win_err_to_io)?;
                Ok(written as usize)
            }
            Err(err) if err.code() == HRESULT::from_win32(ERROR_IO_PENDING.0) => {
                wait_or_cancel_overlapped(handle, event, &mut ov, timeout, cancel)
            }
            Err(err) => Err(win_err_to_io(err)),
        }
    }

    fn overlapped_read(
        handle: HANDLE,
        event: HANDLE,
        buf: &mut [u8],
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> io::Result<usize> {
        // SAFETY: `event` is a valid manual-reset Win32 event.
        unsafe { ResetEvent(event) }.map_err(win_err_to_io)?;
        let mut ov = OVERLAPPED {
            hEvent: event,
            ..Default::default()
        };
        // SAFETY: `handle` is open with `FILE_FLAG_OVERLAPPED`; `ov` and `buf` remain alive
        // until synchronous completion or `CancelIoEx` + `GetOverlappedResult(..., true)`.
        match unsafe { ReadFile(handle, Some(buf), None, Some(&mut ov)) } {
            Ok(()) => {
                let mut read = 0u32;
                // SAFETY: Operation completed synchronously.
                unsafe { GetOverlappedResult(handle, &ov, &mut read, false) }
                    .map_err(win_err_to_io)?;
                Ok(read as usize)
            }
            Err(err) if err.code() == HRESULT::from_win32(ERROR_IO_PENDING.0) => {
                wait_or_cancel_overlapped(handle, event, &mut ov, timeout, cancel)
            }
            Err(err) => Err(win_err_to_io(err)),
        }
    }

    fn wait_or_cancel_overlapped(
        handle: HANDLE,
        event: HANDLE,
        ov: &mut OVERLAPPED,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> io::Result<usize> {
        let deadline = Instant::now() + timeout;
        loop {
            if cancel.load(Ordering::Relaxed) {
                cancel_and_drain(handle, ov);
                return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
            }
            let now = Instant::now();
            if now >= deadline {
                cancel_and_drain(handle, ov);
                return Err(io::Error::new(io::ErrorKind::TimedOut, "HID I/O timed out"));
            }
            let remaining_ms = deadline
                .saturating_duration_since(now)
                .as_millis()
                .min(u128::from(CANCEL_SLICE_MS)) as u32;
            // SAFETY: Waiting on valid manual-reset `event`.
            let wait = unsafe { WaitForSingleObject(event, remaining_ms.max(1)) };
            if wait == WAIT_OBJECT_0 {
                let mut transferred = 0u32;
                // SAFETY: `event` is signaled; query final overlapped I/O result.
                unsafe { GetOverlappedResult(handle, ov, &mut transferred, false) }
                    .map_err(win_err_to_io)?;
                return Ok(transferred as usize);
            }
        }
    }

    /// Cancels pending overlapped I/O and blocks until the kernel finishes referencing `ov` and
    /// the caller's buffer, preventing any use-after-free when the stack frame unwinds.
    fn cancel_and_drain(handle: HANDLE, ov: &mut OVERLAPPED) {
        let mut transferred = 0u32;
        // SAFETY: `handle` and `ov` are valid and remain pinned on the caller's stack until
        // `GetOverlappedResult(..., true)` returns.
        unsafe {
            let _ = CancelIoEx(handle, Some(ov));
            let _ = GetOverlappedResult(handle, ov, &mut transferred, true);
        }
    }

    fn sleep_cancelable(duration: Duration, cancel: &AtomicBool) -> bool {
        let deadline = Instant::now() + duration;
        while Instant::now() < deadline {
            if cancel.load(Ordering::Relaxed) {
                return true;
            }
            let step = deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(20));
            thread::sleep(step);
        }
        cancel.load(Ordering::Relaxed)
    }

    fn reading_error(
        caps: &HidEndpointCaps,
        kind: DeviceKind,
        model: DeviceModel,
        detail: ReadingDetail,
    ) -> BatteryReading {
        BatteryReading {
            id: caps.path.clone(),
            kind,
            model,
            vid: Some(caps.vid),
            pid: Some(caps.pid),
            state: BatteryState::Error,
            percent: None,
            charging: None,
            detail,
            checked_at: Local::now(),
        }
    }

    fn encode_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn win_err_to_io(err: windows::core::Error) -> io::Error {
        io::Error::other(err.message())
    }

    fn hex_preview(bytes: &[u8]) -> String {
        let shown = bytes.len().min(16);
        let mut out = String::with_capacity(shown * 2 + 4);
        for &b in &bytes[..shown] {
            let _ = write!(out, "{b:02X}");
        }
        if bytes.len() > shown {
            let _ = write!(out, "..({})", bytes.len());
        }
        out
    }
}

#[cfg(not(windows))]
mod platform {
    use std::sync::atomic::AtomicBool;

    use super::WinHidBatterySource;
    use crate::protocol::{BatteryReading, DeviceKind};

    pub fn read_kind(
        _source: &WinHidBatterySource,
        _kind: DeviceKind,
        _cancel: &AtomicBool,
    ) -> Vec<BatteryReading> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::ROG_VID;

    fn sample_cap(path: &str, len: u16) -> HidEndpointCaps {
        HidEndpointCaps {
            path: path.into(),
            vid: ROG_VID,
            pid: 0x1A1A,
            usage_page: 0xFF00,
            usage: 0x0001,
            input_report_len: len,
            output_report_len: len,
        }
    }

    #[test]
    fn rog_discovery_uses_cached_winning_path_without_probing_siblings() {
        let c1 = sample_cap(r"\\?\hid#vid_0b05&pid_1a1a&mi_00&col03#1", 65);
        let c2 = sample_cap(r"\\?\hid#vid_0b05&pid_1a1a&mi_00&col04#2", 65);

        let selected = select_probe_order(
            vec![c1, c2.clone()],
            Some(r"\\?\HID#VID_0B05&PID_1A1A&MI_00&COL04#2"),
        );
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].path, c2.path);
    }

    #[test]
    fn rog_discovery_falls_back_when_cached_path_unplugged() {
        let c1 = sample_cap(r"\\?\hid#vid_0b05&pid_1a1a&mi_00&col03#1", 65);
        let c2 = sample_cap(r"\\?\hid#vid_0b05&pid_1a1a&mi_00&col04#2", 65);

        let selected = select_probe_order(
            vec![c1.clone(), c2.clone()],
            Some(r"\\?\hid#vid_0b05&pid_1a1a&mi_00&col99#old"),
        );
        assert_eq!(selected.len(), 2);
        assert_eq!(selected[0].path, c1.path);
        assert_eq!(selected[1].path, c2.path);
    }

    /// Real hardware read-only smoke test (ignored by default for CI; run locally with
    /// `cargo test --lib hid::tests::live_hardware_read_only_smoke -- --ignored --nocapture`).
    #[test]
    #[ignore = "requires physical Cherry/ROG HID devices"]
    fn live_hardware_read_only_smoke() {
        let src = WinHidBatterySource::new();
        let cancel = AtomicBool::new(false);
        for kind in [DeviceKind::CherryKeyboard, DeviceKind::RogMouse] {
            for reading in src.read_kind(kind, &cancel) {
                println!(
                    "[{:?}] {:?}: percent={:?} charging={:?} detail={:?} vid={:?} pid={:?}",
                    reading.state,
                    reading.model,
                    reading.percent,
                    reading.charging,
                    reading.detail,
                    reading.vid.map(|v| format!("{v:04X}")),
                    reading.pid.map(|p| format!("{p:04X}")),
                );
            }
        }
    }
}
