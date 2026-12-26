use battery_tool::history::BatteryHistory;
use battery_tool::protocol::{
    BatteryReading, BatteryState, CHERRY_UNAVAILABLE_ID, CHERRY_VID, DeviceKind, DeviceModel,
    HidEndpointCaps, ROG_MICE, ROG_UNAVAILABLE_ID, ROG_VID, ReadingDetail, cherry_query,
    is_rog_asleep_frame, is_safe_cherry_endpoint, is_safe_rog_endpoint, is_safe_vendor_usage_page,
    is_supported_cherry_channel, match_rog_profile, mouse_query, rank_rog_candidates,
    try_parse_cherry, try_parse_mouse,
};
use chrono::Local;

fn hex_to_bytes(hex: &str) -> Vec<u8> {
    hex.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let s = std::str::from_utf8(pair).unwrap();
            u8::from_str_radix(s, 16).unwrap()
        })
        .collect()
}

#[test]
fn cherry_query_is_64_bytes_with_header() {
    let query = cherry_query(64);
    assert_eq!(query.len(), 64);
    assert_eq!(&query[..5], &[4, 0x20, 0, 0x1A, 6]);
    assert!(query[5..].iter().all(|&b| b == 0));
}

#[test]
fn cherry_parse_handles_normal_charging_invalid_and_mx3_pcap_77() {
    assert_eq!(
        try_parse_cherry(&[4, 0x20, 0, 0x1A, 6, 0, 0, 0, 87, 0]),
        Some((87, false))
    );
    assert_eq!(
        try_parse_cherry(&[4, 0x20, 0, 0x1A, 6, 0, 0, 0, 100, 1]),
        Some((100, true))
    );
    assert_eq!(
        try_parse_cherry(&[4, 0x20, 0, 0x1A, 6, 0, 0, 0, 0, 0]),
        None
    );
    assert_eq!(
        try_parse_cherry(&[4, 0x20, 0, 0x1A, 6, 0, 0, 0, 101, 0]),
        None
    );
    assert_eq!(try_parse_cherry(&[4, 0x20]), None);
    assert_eq!(
        try_parse_cherry(&[5, 0x20, 0, 0x1A, 6, 0, 0, 0, 50, 0]),
        None
    );
    assert_eq!(
        try_parse_cherry(&[4, 0x20, 0, 0x1A, 6, 0, 0, 0xFF, 77, 0]),
        None
    );

    // Verified MX 3.0S real USB capture sample (0x4D = 77%)
    let mut pcap = hex_to_bytes("0420001A060000004D00");
    pcap.resize(64, 0);
    assert_eq!(try_parse_cherry(&pcap), Some((77, false)));
}

#[test]
fn cherry_channel_filter_accepts_supported_col04_and_rejects_others() {
    assert!(is_supported_cherry_channel(
        0x00EA,
        r"\\?\hid#vid_046a&pid_00ea&col04#6&263537a&0&0003"
    ));
    assert!(!is_supported_cherry_channel(
        0x00EA,
        r"\\?\hid#vid_046a&pid_00ea&col01#6&263537a&0&0000"
    ));
    assert!(is_supported_cherry_channel(
        0x01AC,
        r"\\?\hid#vid_046a&pid_01ac&COL04#..."
    ));
    assert!(!is_supported_cherry_channel(
        0x1234,
        r"\\?\hid#vid_046a&pid_1234&col04#..."
    ));
}

#[test]
fn rog_all_34_profiles_present_and_omni_profile_exact() {
    assert_eq!(ROG_MICE.len(), 34);
    let omni = ROG_MICE
        .iter()
        .find(|m| m.product_id == 0x1ACE)
        .expect("OMNI profile");
    assert_eq!(omni.interface, "mi_02&col03");
    assert_eq!(omni.report_id, 3);
    assert_eq!(omni.packet_length, 64);

    let query = mouse_query(omni, 64);
    assert_eq!(query.len(), 64);
    assert_eq!(&query[..3], &[3, 0x12, 7]);
    assert!(query[3..].iter().all(|&b| b == 0));

    assert_eq!(
        match_rog_profile(0x1ACE, r"\\?\hid#vid_0b05&pid_1ace&mi_02&col03#...")
            .map(|p| p.product_id),
        Some(0x1ACE)
    );
}

#[test]
fn rog_parse_handles_omni_sleep_scale25_and_strix_carry() {
    let omni = ROG_MICE.iter().find(|m| m.product_id == 0x1ACE).unwrap();
    assert_eq!(
        try_parse_mouse(&[3, 0x12, 7, 0, 0, 66, 0, 0, 0, 0, 0], omni),
        Some((66, false))
    );
    assert_eq!(
        try_parse_mouse(&[3, 0x12, 7, 0, 0, 66, 0, 0, 0, 0, 1], omni),
        Some((66, true))
    );
    assert_eq!(
        try_parse_mouse(&[3, 0x12, 7, 0, 0, 0, 0, 0, 0, 0, 0], omni),
        None
    );
    assert_eq!(
        try_parse_mouse(&[3, 0x12, 7, 0, 0, 101, 0, 0, 0, 0, 0], omni),
        None
    );
    assert_eq!(
        try_parse_mouse(&[4, 0x12, 7, 0, 0, 66, 0, 0, 0, 0, 0], omni),
        None
    );
    assert!(is_rog_asleep_frame(&[3, 0xFF, 0xAA, 0, 0, 66], omni));
    assert_eq!(
        try_parse_mouse(&[3, 0xFF, 0xAA, 0, 0, 66, 0, 0, 0, 0, 0], omni),
        None
    );

    let scaled = ROG_MICE.iter().find(|m| m.product_id == 0x18E5).unwrap();
    assert_eq!(
        try_parse_mouse(&[0, 0x12, 7, 0, 0, 3, 0, 0, 0, 0, 0], scaled),
        Some((75, false))
    );

    let carry = ROG_MICE.iter().find(|m| m.product_id == 0x18B4).unwrap();
    assert_eq!(
        try_parse_mouse(&[0, 0x12, 7, 0, 0, 0, 0, 4, 0, 0, 0], carry),
        Some((100, false))
    );
}

#[test]
fn hid_safety_rejects_standard_mouse_keyboard_and_consumer_usage_pages() {
    assert!(!is_safe_vendor_usage_page(0x0001)); // Generic Desktop (Mouse/Keyboard)
    assert!(!is_safe_vendor_usage_page(0x000C)); // Consumer Control
    assert!(!is_safe_vendor_usage_page(0x000D)); // Digitizer
    assert!(!is_safe_vendor_usage_page(0xFEFF));
    assert!(is_safe_vendor_usage_page(0xFF00));
    assert!(is_safe_vendor_usage_page(0xFF1C));

    let cherry_kbd_input = HidEndpointCaps {
        path: r"\\?\hid#vid_046a&pid_00ea&col04#fake".into(),
        vid: CHERRY_VID,
        pid: 0x00EA,
        usage_page: 0x0001,
        usage: 0x0006,
        input_report_len: 64,
        output_report_len: 64,
    };
    assert!(!is_safe_cherry_endpoint(&cherry_kbd_input));

    let cherry_vendor = HidEndpointCaps {
        usage_page: 0xFF1C,
        usage: 0x0092,
        ..cherry_kbd_input
    };
    assert!(is_safe_cherry_endpoint(&cherry_vendor));
}

#[test]
fn rog_candidate_ranker_rejects_non_vendor_and_prioritizes_exact_packet_length() {
    let chakram = ROG_MICE.iter().find(|m| m.product_id == 0x1A1A).unwrap();
    assert_eq!(chakram.interface, "mi_00");
    assert_eq!(chakram.packet_length, 65);

    let mouse_input = HidEndpointCaps {
        path: r"\\?\hid#vid_0b05&pid_1a1a&mi_00&col01#a".into(),
        vid: ROG_VID,
        pid: 0x1A1A,
        usage_page: 0x0001,
        usage: 0x0002,
        input_report_len: 65,
        output_report_len: 65,
    };
    let consumer = HidEndpointCaps {
        path: r"\\?\hid#vid_0b05&pid_1a1a&mi_00&col02#b".into(),
        usage_page: 0x000C,
        usage: 0x0001,
        ..mouse_input.clone()
    };
    let vendor_wrong_len = HidEndpointCaps {
        path: r"\\?\hid#vid_0b05&pid_1a1a&mi_00&col03#c".into(),
        usage_page: 0xFF00,
        usage: 0x0001,
        input_report_len: 32,
        output_report_len: 32,
        ..mouse_input.clone()
    };
    let vendor_exact_len = HidEndpointCaps {
        path: r"\\?\hid#vid_0b05&pid_1a1a&mi_00&col04#d".into(),
        usage_page: 0xFF00,
        usage: 0x0001,
        input_report_len: 65,
        output_report_len: 65,
        ..mouse_input.clone()
    };

    assert!(!is_safe_rog_endpoint(&mouse_input, chakram));
    assert!(!is_safe_rog_endpoint(&consumer, chakram));
    assert!(is_safe_rog_endpoint(&vendor_wrong_len, chakram));
    assert!(is_safe_rog_endpoint(&vendor_exact_len, chakram));

    let ranked = rank_rog_candidates(
        vec![mouse_input, consumer, vendor_wrong_len, vendor_exact_len],
        chakram,
    );
    assert_eq!(ranked.len(), 2);
    assert!(ranked[0].path.contains("col04"));
    assert!(ranked[1].path.contains("col03"));
}

#[test]
fn history_keeps_stale_reading_on_no_response() {
    let mut history = BatteryHistory::new();
    let now = Local::now();
    let good = BatteryReading {
        id: "dev1".into(),
        kind: DeviceKind::RogMouse,
        model: DeviceModel::RogModel("ROG Mouse (OMNI Receiver)"),
        vid: Some(ROG_VID),
        pid: Some(0x1ACE),
        state: BatteryState::Ready,
        percent: Some(80),
        charging: Some(false),
        detail: ReadingDetail::Ok,
        checked_at: now,
    };

    let first = history.update(vec![good.clone()]);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].percent, Some(80));
    assert!(!first[0].is_stale);

    let fail = BatteryReading {
        state: BatteryState::NoResponse,
        percent: None,
        charging: None,
        detail: ReadingDetail::MouseAsleep,
        ..good
    };
    let second = history.update(vec![fail]);
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].percent, Some(80));
    assert_eq!(second[0].charging, None);
    assert!(second[0].is_stale);
}

#[test]
fn history_suppresses_unavailable_placeholder_when_disconnected_history_exists() {
    let mut history = BatteryHistory::new();
    let now = Local::now();
    let good_mouse = BatteryReading {
        id: r"\\?\hid#vid_0b05&pid_1ace&mi_02&col03#1".into(),
        kind: DeviceKind::RogMouse,
        model: DeviceModel::RogModel("ROG Mouse (OMNI Receiver)"),
        vid: Some(ROG_VID),
        pid: Some(0x1ACE),
        state: BatteryState::Ready,
        percent: Some(80),
        charging: Some(false),
        detail: ReadingDetail::Ok,
        checked_at: now,
    };
    let missing_kb = BatteryReading {
        id: CHERRY_UNAVAILABLE_ID.into(),
        kind: DeviceKind::CherryKeyboard,
        model: DeviceModel::CherryGeneric,
        vid: None,
        pid: None,
        state: BatteryState::Disconnected,
        percent: None,
        charging: None,
        detail: ReadingDetail::CherryNotFound,
        checked_at: now,
    };
    let _ = history.update(vec![missing_kb.clone(), good_mouse]);

    // Now the mouse is unplugged, so the HID reader emits synthetic rog-unavailable
    let missing_mouse = BatteryReading {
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
    };
    let displays = history.update(vec![missing_kb, missing_mouse]);

    // Must be 1 keyboard placeholder + 1 historical disconnected mouse (NOT 2 mouse rows!)
    let mice: Vec<_> = displays
        .iter()
        .filter(|d| d.reading.kind == DeviceKind::RogMouse)
        .collect();
    assert_eq!(mice.len(), 1);
    assert_eq!(mice[0].percent, Some(80));
    assert!(mice[0].is_stale);
    assert_eq!(mice[0].reading.state, BatteryState::Disconnected);
    assert_eq!(mice[0].reading.detail, ReadingDetail::DeviceDisconnected);

    let keyboards: Vec<_> = displays
        .iter()
        .filter(|d| d.reading.kind == DeviceKind::CherryKeyboard)
        .collect();
    assert_eq!(keyboards.len(), 1);
    assert_eq!(keyboards[0].percent, None);
}
