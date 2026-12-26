use cpui::i18n::Translations;

use crate::history::BatteryDisplay;
use crate::protocol::{BatteryReading, BatteryState, DeviceModel, ReadingDetail};

pub const LANG_ZH: &str = "zh-CN";
pub const LANG_EN: &str = "en-US";

pub fn translations() -> Translations {
    Translations::new()
        .add(LANG_EN, include_str!("../locales/en-US/app.ftl"))
        .add(LANG_ZH, include_str!("../locales/zh-CN/app.ftl"))
}

pub fn install_language(tag: &str) {
    translations().install();
    let target = if is_zh_tag(tag) { LANG_ZH } else { LANG_EN };
    let _ = cpui::i18n::set_language(target);
}

pub fn is_zh_tag(tag: &str) -> bool {
    let lower = tag.trim().to_ascii_lowercase();
    lower == "zh" || lower.starts_with("zh-") || lower.starts_with("zh_")
}

pub fn format_device_name(model: &DeviceModel, zh: bool) -> String {
    match model {
        DeviceModel::CherryMx3 => {
            if zh {
                "Cherry MX 3.0S 无线版".into()
            } else {
                "Cherry MX 3.0S Wireless".into()
            }
        }
        DeviceModel::CherryMx2 => "Cherry MX 2.0S".into(),
        DeviceModel::CherryGeneric => {
            if zh {
                "Cherry 键盘".into()
            } else {
                "Cherry Keyboard".into()
            }
        }
        DeviceModel::RogModel(name) => {
            if !zh {
                (*name).to_owned()
            } else if *name == "ROG Mouse (OMNI Receiver)" {
                "ROG 鼠标（OMNI 接收器）".into()
            } else {
                name.replace(" (USB)", "（USB）")
            }
        }
        DeviceModel::RogGeneric => {
            if zh {
                "ROG 鼠标".into()
            } else {
                "ROG Mouse".into()
            }
        }
        DeviceModel::MockKeyboard => {
            if zh {
                "Cherry MX 3.0S 无线版（演示）".into()
            } else {
                "Cherry MX 3.0S Wireless (Demo)".into()
            }
        }
        DeviceModel::MockMouse => {
            if zh {
                "ROG 鼠标（OMNI 演示）".into()
            } else {
                "ROG Mouse (OMNI Demo)".into()
            }
        }
    }
}

pub fn format_status_label(display: &BatteryDisplay, zh: bool) -> String {
    let base = match display.reading.state {
        BatteryState::Ready => {
            if display.charging == Some(true) {
                if zh { "充电中" } else { "Charging" }
            } else if display.percent.is_some_and(|p| p <= 20) {
                if zh { "电量低" } else { "Low" }
            } else if zh {
                "正常"
            } else {
                "OK"
            }
        }
        BatteryState::NoResponse => {
            if zh {
                "休眠中"
            } else {
                "Asleep"
            }
        }
        BatteryState::Unsupported => {
            if zh {
                "不支持"
            } else {
                "Unsupported"
            }
        }
        BatteryState::Disconnected => {
            if zh {
                "未连接"
            } else {
                "Disconnected"
            }
        }
        BatteryState::Error => {
            if zh {
                "读取失败"
            } else {
                "Read failed"
            }
        }
    };

    if display.is_stale {
        if zh {
            format!("{base} · 旧数据")
        } else {
            format!("{base} · Stale")
        }
    } else {
        base.to_owned()
    }
}

pub fn format_detail(reading: &BatteryReading, zh: bool) -> String {
    let descriptor = match (reading.vid, reading.pid) {
        (Some(v), Some(p)) => Some(format!("VID {v:04X} / PID {p:04X}")),
        _ => None,
    };

    let body = match &reading.detail {
        ReadingDetail::Ok => {
            if zh {
                "只读 HID 电量通道正常；未写入灯效、DPI 或电源策略。".into()
            } else {
                "Read-only HID battery channel healthy. No lighting, DPI, or power writes.".into()
            }
        }
        ReadingDetail::CherryNotFound => {
            if zh {
                "未检测到 Cherry 设备。请连接 MX 2.0S 或 MX 3.0S 无线接收器。".into()
            } else {
                "No Cherry device found. Connect an MX 2.0S or MX 3.0S wireless receiver.".into()
            }
        }
        ReadingDetail::CherryUnsupportedChannel { pid } => {
            if zh {
                format!(
                    "检测到 Cherry PID {pid:04X}，但未找到受支持的 01AC/00EA Col04 供应商通道，未发送命令。"
                )
            } else {
                format!(
                    "Cherry PID {pid:04X} found, but no supported 01AC/00EA Col04 vendor channel is present. No command sent."
                )
            }
        }
        ReadingDetail::RogNotFound => {
            if zh {
                "未检测到支持的 ROG 鼠标通道。请连接 USB 接收器或数据线；暂不支持蓝牙。".into()
            } else {
                "No supported ROG mouse channel found. Connect a USB receiver or cable; Bluetooth is not supported.".into()
            }
        }
        ReadingDetail::MouseAsleep => {
            if zh {
                "接收器在线但鼠标未响应（FF AA）：鼠标可能已休眠或关机，唤醒后刷新。".into()
            } else {
                "Receiver is online but the mouse did not answer (FF AA). Wake the mouse and refresh.".into()
            }
        }
        ReadingDetail::NoValidBattery => {
            if zh {
                "未收到有效电量：设备可能处于休眠、关机或被其他外设软件占用，已自动退避轮询。"
                    .into()
            } else {
                "No valid battery reply. Device may be asleep, off, or busy; background polling backed off automatically.".into()
            }
        }
        ReadingDetail::DeviceDisconnected => {
            if zh {
                "设备已断开连接，当前保留上次成功读取的电量。".into()
            } else {
                "Device disconnected; retaining the last successful battery reading.".into()
            }
        }
        ReadingDetail::ReadFailed(err) => {
            if zh {
                format!("读取失败：{err}。可尝试关闭其他外设管理软件后刷新。")
            } else {
                format!("Read failed: {err}. Try closing other peripheral software and refresh.")
            }
        }
        ReadingDetail::MockKeyboard => {
            if zh {
                "演示模式：模拟 Cherry 键盘电量变化与充电周期。".into()
            } else {
                "Demo mode: simulated Cherry keyboard drain and charge cycle.".into()
            }
        }
        ReadingDetail::MockMouse => {
            if zh {
                "演示模式：模拟 ROG 鼠标实时电量。".into()
            } else {
                "Demo mode: simulated ROG mouse battery telemetry.".into()
            }
        }
        ReadingDetail::MockMouseSleep => {
            if zh {
                "演示模式：模拟鼠标休眠（FF AA），托盘自动切换为灰色旧数据。".into()
            } else {
                "Demo mode: simulated mouse sleep (FF AA); tray switches to muted stale state."
                    .into()
            }
        }
    };

    match descriptor {
        Some(desc) if zh => format!("{desc} · {body}"),
        Some(desc) => format!("{desc} · {body}"),
        None => body,
    }
}

pub fn format_tray_tooltip(
    kb: Option<&BatteryDisplay>,
    ms: Option<&BatteryDisplay>,
    zh: bool,
) -> String {
    let kb_str = describe_tray_half(kb, zh);
    let ms_str = describe_tray_half(ms, zh);
    if zh {
        format!("BatteryTool · 左·键盘 {kb_str} / 右·鼠标 {ms_str}")
    } else {
        format!("BatteryTool · KB {kb_str} / MS {ms_str}")
    }
}

fn describe_tray_half(display: Option<&BatteryDisplay>, zh: bool) -> String {
    match display.and_then(|d| d.percent.map(|p| (p, d.is_stale, d.charging == Some(true)))) {
        Some((p, stale, charging)) => {
            let suffix = if stale {
                if zh { "（旧）" } else { " stale" }
            } else if charging {
                if zh { "（充电）" } else { " chg" }
            } else {
                ""
            };
            format!("{p}%{suffix}")
        }
        None => {
            if zh {
                "未知".into()
            } else {
                "n/a".into()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::Local;

    use super::*;
    use crate::protocol::{BatteryState, DeviceKind, ReadingDetail};

    #[test]
    fn translations_are_complete() {
        let issues = translations().check();
        assert!(issues.is_empty(), "Fluent translation issues: {issues:?}");
    }

    #[test]
    fn device_names_and_tray_tooltip_localize_cleanly_in_zh_and_en() {
        assert_eq!(
            format_device_name(&DeviceModel::RogModel("ROG Mouse (OMNI Receiver)"), true),
            "ROG 鼠标（OMNI 接收器）"
        );
        assert_eq!(
            format_device_name(&DeviceModel::RogModel("ROG Mouse (OMNI Receiver)"), false),
            "ROG Mouse (OMNI Receiver)"
        );
        assert_eq!(
            format_device_name(&DeviceModel::RogModel("ROG Chakram X (USB)"), true),
            "ROG Chakram X（USB）"
        );
        assert_eq!(
            format_device_name(&DeviceModel::CherryMx3, true),
            "Cherry MX 3.0S 无线版"
        );
        assert_eq!(
            format_device_name(&DeviceModel::CherryMx3, false),
            "Cherry MX 3.0S Wireless"
        );

        let kb = BatteryDisplay {
            reading: BatteryReading {
                id: "kb".into(),
                kind: DeviceKind::CherryKeyboard,
                model: DeviceModel::CherryMx3,
                vid: Some(0x046A),
                pid: Some(0x00EA),
                state: BatteryState::Ready,
                percent: Some(85),
                charging: Some(true),
                detail: ReadingDetail::Ok,
                checked_at: Local::now(),
            },
            percent: Some(85),
            charging: Some(true),
            last_success: Some(Local::now()),
            is_stale: false,
        };
        let ms = BatteryDisplay {
            reading: BatteryReading {
                id: "ms".into(),
                kind: DeviceKind::RogMouse,
                model: DeviceModel::RogModel("ROG Mouse (OMNI Receiver)"),
                vid: Some(0x0B05),
                pid: Some(0x1ACE),
                state: BatteryState::NoResponse,
                percent: None,
                charging: None,
                detail: ReadingDetail::MouseAsleep,
                checked_at: Local::now(),
            },
            percent: Some(66),
            charging: None,
            last_success: Some(Local::now()),
            is_stale: true,
        };

        let zh_tip = format_tray_tooltip(Some(&kb), Some(&ms), true);
        assert!(zh_tip.contains("85%"));
        assert!(zh_tip.contains("充电"));
        assert!(zh_tip.contains("66%"));
        assert!(zh_tip.contains("旧"));

        let en_tip = format_tray_tooltip(Some(&kb), Some(&ms), false);
        assert!(en_tip.contains("85%"));
        assert!(en_tip.contains("chg"));
        assert!(en_tip.contains("66%"));
        assert!(en_tip.contains("stale"));
    }
}
