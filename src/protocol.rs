use chrono::{DateTime, Local};

pub const CHERRY_VID: u16 = 0x046A;
pub const ROG_VID: u16 = 0x0B05;

pub const CHERRY_MX2_PID: u16 = 0x01AC;
pub const CHERRY_MX3_PID: u16 = 0x00EA;

pub const CHERRY_UNAVAILABLE_ID: &str = "cherry-unavailable";
pub const ROG_UNAVAILABLE_ID: &str = "rog-unavailable";

pub const MIN_CHERRY_TX_LEN: u16 = 64;
pub const MIN_CHERRY_RX_LEN: u16 = 10;
pub const MIN_ROG_TX_LEN: u16 = 3;
pub const MIN_ROG_RX_LEN: u16 = 11;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeviceKind {
    CherryKeyboard,
    RogMouse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BatteryState {
    Ready,
    NoResponse,
    Unsupported,
    Disconnected,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum DeviceModel {
    CherryMx3,
    CherryMx2,
    CherryGeneric,
    RogModel(&'static str),
    RogGeneric,
    MockKeyboard,
    MockMouse,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ReadingDetail {
    Ok,
    CherryNotFound,
    CherryUnsupportedChannel { pid: u16 },
    RogNotFound,
    MouseAsleep,
    NoValidBattery,
    DeviceDisconnected,
    ReadFailed(String),
    MockKeyboard,
    MockMouse,
    MockMouseSleep,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatteryReading {
    pub id: String,
    pub kind: DeviceKind,
    pub model: DeviceModel,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
    pub state: BatteryState,
    pub percent: Option<u8>,
    pub charging: Option<bool>,
    pub detail: ReadingDetail,
    pub checked_at: DateTime<Local>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MouseProfile {
    pub product_id: u16,
    pub name: &'static str,
    pub interface: &'static str,
    pub report_id: u8,
    pub packet_length: u16,
    pub battery_offset: usize,
    pub scale: u8,
}

impl MouseProfile {
    const fn standard(product_id: u16, name: &'static str) -> Self {
        Self {
            product_id,
            name,
            interface: "mi_00",
            report_id: 0,
            packet_length: 65,
            battery_offset: 5,
            scale: 1,
        }
    }

    const fn scaled(product_id: u16, name: &'static str) -> Self {
        Self {
            scale: 25,
            ..Self::standard(product_id, name)
        }
    }

    const fn packet64(product_id: u16, name: &'static str) -> Self {
        Self {
            packet_length: 64,
            ..Self::standard(product_id, name)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidEndpointCaps {
    pub path: String,
    pub vid: u16,
    pub pid: u16,
    pub usage_page: u16,
    pub usage: u16,
    pub input_report_len: u16,
    pub output_report_len: u16,
}

// Protocol facts from cherry-battery-state and G-Helper; strictly read-only battery queries.
pub const ROG_MICE: &[MouseProfile] = &[
    MouseProfile {
        product_id: 0x1ACE,
        name: "ROG Mouse (OMNI Receiver)",
        interface: "mi_02&col03",
        report_id: 3,
        packet_length: 64,
        battery_offset: 5,
        scale: 1,
    },
    MouseProfile {
        product_id: 0x1AD0,
        name: "ROG Harpe II",
        interface: "mi_02&col03",
        report_id: 3,
        packet_length: 64,
        battery_offset: 5,
        scale: 1,
    },
    MouseProfile::standard(0x1A1A, "ROG Chakram X"),
    MouseProfile::standard(0x1A18, "ROG Chakram X (USB)"),
    MouseProfile::standard(0x197F, "ROG Gladius III Wireless"),
    MouseProfile::standard(0x197D, "ROG Gladius III (USB)"),
    MouseProfile::standard(0x1A72, "ROG Gladius III Aimpoint"),
    MouseProfile::standard(0x1A70, "ROG Gladius III Aimpoint (USB)"),
    MouseProfile::standard(0x1B0C, "ROG Gladius III EVA-02"),
    MouseProfile::standard(0x1B0A, "ROG Gladius III EVA-02 (USB)"),
    MouseProfile::standard(0x1A94, "ROG Harpe Ace Aim Lab"),
    MouseProfile::standard(0x1A92, "ROG Harpe Ace Aim Lab (USB)"),
    MouseProfile::standard(0x1B67, "ROG Harpe Ace Extreme (USB)"),
    MouseProfile::standard(0x1A68, "ROG Keris Aimpoint"),
    MouseProfile::standard(0x1A66, "ROG Keris Aimpoint (USB)"),
    MouseProfile::standard(0x1B16, "ROG Keris II Ace (USB)"),
    MouseProfile::standard(0x1979, "ROG Spatha X"),
    MouseProfile::standard(0x1977, "ROG Spatha X (USB)"),
    MouseProfile::scaled(0x18E5, "ROG Chakram"),
    MouseProfile::scaled(0x18E3, "ROG Chakram (USB)"),
    MouseProfile::scaled(0x1908, "ROG Pugio II"),
    MouseProfile::scaled(0x1906, "ROG Pugio II (USB)"),
    MouseProfile::scaled(0x1960, "ROG Keris Wireless"),
    MouseProfile::scaled(0x195E, "ROG Keris (USB)"),
    MouseProfile::scaled(0x1A59, "ROG Keris EVA"),
    MouseProfile::scaled(0x1A57, "ROG Keris EVA (USB)"),
    MouseProfile::scaled(0x1949, "ROG Strix Impact II Wireless"),
    MouseProfile::scaled(0x1947, "ROG Strix Impact II (USB)"),
    MouseProfile {
        product_id: 0x18A0,
        name: "ROG Gladius II Wireless",
        interface: "mi_02",
        report_id: 0,
        packet_length: 65,
        battery_offset: 5,
        scale: 25,
    },
    MouseProfile {
        product_id: 0x18B4,
        name: "ROG Strix Carry",
        interface: "mi_01",
        report_id: 0,
        packet_length: 65,
        battery_offset: 7,
        scale: 25,
    },
    MouseProfile::packet64(0x1B63, "ROG Harpe Ace Mini (USB)"),
    MouseProfile::packet64(0x1C69, "ROG Harpe II Ace (USB)"),
    MouseProfile::packet64(0x1C0C, "ROG Keris II Origin (USB)"),
    MouseProfile::packet64(0x1D4C, "ROG Keris II Origin KJP (USB)"),
];

/// Hard safety guard: only vendor-defined HID usage pages (`>= 0xFF00`) may ever be opened for
/// read/write battery queries. Standard Keyboard/Mouse (`0x0001`), Consumer (`0x000C`), and
/// Digitizer (`0x000D`) collections are strictly rejected so live input channels are never touched.
pub fn is_safe_vendor_usage_page(usage_page: u16) -> bool {
    usage_page >= 0xFF00
}

pub fn contains_ascii_case_insensitive(haystack: &str, needle: &str) -> bool {
    haystack
        .to_ascii_lowercase()
        .contains(&needle.to_ascii_lowercase())
}

pub fn is_supported_cherry_channel(pid: u16, path: &str) -> bool {
    matches!(pid, CHERRY_MX2_PID | CHERRY_MX3_PID) && contains_ascii_case_insensitive(path, "col04")
}

pub fn is_safe_cherry_endpoint(caps: &HidEndpointCaps) -> bool {
    caps.vid == CHERRY_VID
        && is_supported_cherry_channel(caps.pid, &caps.path)
        && is_safe_vendor_usage_page(caps.usage_page)
        && caps.output_report_len >= MIN_CHERRY_TX_LEN
        && caps.input_report_len >= MIN_CHERRY_RX_LEN
}

pub fn match_rog_profile(pid: u16, path: &str) -> Option<&'static MouseProfile> {
    ROG_MICE.iter().find(|profile| {
        profile.product_id == pid && contains_ascii_case_insensitive(path, profile.interface)
    })
}

pub fn is_safe_rog_endpoint(caps: &HidEndpointCaps, profile: &MouseProfile) -> bool {
    caps.vid == ROG_VID
        && caps.pid == profile.product_id
        && contains_ascii_case_insensitive(&caps.path, profile.interface)
        && is_safe_vendor_usage_page(caps.usage_page)
        && caps.output_report_len >= MIN_ROG_TX_LEN
        && caps.input_report_len >= MIN_ROG_RX_LEN
}

/// Filters to safe vendor-defined endpoints and ranks them so exact `packet_length` matches are
/// tried first during discovery.
pub fn rank_rog_candidates(
    candidates: Vec<HidEndpointCaps>,
    profile: &MouseProfile,
) -> Vec<HidEndpointCaps> {
    let mut safe: Vec<HidEndpointCaps> = candidates
        .into_iter()
        .filter(|caps| is_safe_rog_endpoint(caps, profile))
        .collect();
    safe.sort_by_key(|caps| {
        let exact_out = caps.output_report_len == profile.packet_length;
        let exact_in = caps.input_report_len == profile.packet_length;
        let enough_out = caps.output_report_len >= profile.packet_length;
        (
            !exact_out,
            !exact_in,
            !enough_out,
            caps.path.to_ascii_lowercase(),
        )
    });
    safe
}

/// Cherry MX 2.0S / 3.0S battery query: Output Report ID 4, 64 bytes (`04 20 00 1A 06 ...`).
pub fn cherry_query(output_len: usize) -> Vec<u8> {
    let len = output_len.max(MIN_CHERRY_TX_LEN as usize);
    let mut packet = vec![0u8; len];
    packet[0] = 4;
    packet[1] = 0x20;
    packet[2] = 0x00;
    packet[3] = 0x1A;
    packet[4] = 0x06;
    packet
}

/// ROG mouse battery query: `[report_id, 0x12, 0x07, 0, ...]`.
pub fn mouse_query(profile: &MouseProfile, output_len: usize) -> Vec<u8> {
    let len = output_len.max(MIN_ROG_TX_LEN as usize);
    let mut packet = vec![0u8; len];
    packet[0] = profile.report_id;
    packet[1] = 0x12;
    packet[2] = 0x07;
    packet
}

pub fn try_parse_cherry(data: &[u8]) -> Option<(u8, bool)> {
    // Verified response: 04 20 00 1A 06 00 00 00 <percent> <charging?> ...
    // byte[3] echoes the query command; byte[7] == 0xFF denotes a firmware error.
    if data.len() < MIN_CHERRY_RX_LEN as usize
        || data[0] != 4
        || data[1] != 0x20
        || data[3] != 0x1A
        || data[7] == 0xFF
    {
        return None;
    }
    let percent = data[8];
    if percent == 0 || percent > 100 {
        return None;
    }
    Some((percent, data[9] != 0))
}

pub fn is_rog_asleep_frame(data: &[u8], profile: &MouseProfile) -> bool {
    data.len() >= 3 && data[0] == profile.report_id && data[1] == 0xFF && data[2] == 0xAA
}

pub fn try_parse_mouse(data: &[u8], profile: &MouseProfile) -> Option<(u8, bool)> {
    if data.len() < MIN_ROG_RX_LEN as usize
        || data[0] != profile.report_id
        || data[1] != 0x12
        || data[2] != 0x07
    {
        return None;
    }
    let raw = *data.get(profile.battery_offset)?;
    let value = u16::from(raw) * u16::from(profile.scale);
    // Zero is treated as unavailable/asleep, never a reliable 0% reading.
    if value == 0 || value > 100 {
        return None;
    }
    Some((value as u8, data[10] != 0))
}
