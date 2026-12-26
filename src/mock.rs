use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use chrono::Local;

use crate::hid::BatterySource;
use crate::protocol::{
    BatteryReading, BatteryState, CHERRY_MX3_PID, CHERRY_VID, DeviceKind, DeviceModel, ROG_VID,
    ReadingDetail,
};

/// Demo data source simulating one Cherry keyboard and one ROG mouse without real HID hardware.
#[derive(Debug, Default)]
pub struct MockBatterySource {
    kb_tick: AtomicU32,
    ms_tick: AtomicU32,
}

impl MockBatterySource {
    pub fn new() -> Self {
        Self::default()
    }
}

impl BatterySource for MockBatterySource {
    fn read_kind(&self, kind: DeviceKind, cancel: &AtomicBool) -> Vec<BatteryReading> {
        if cancel.load(Ordering::Relaxed) {
            return Vec::new();
        }
        match kind {
            DeviceKind::CherryKeyboard => {
                let tick = self.kb_tick.fetch_add(1, Ordering::Relaxed) + 1;
                let cycle = tick % 40;
                let percent = if cycle < 20 {
                    100 - cycle * 4
                } else {
                    20 + (cycle - 20) * 4
                } as u8;
                let charging = cycle >= 20;
                vec![BatteryReading {
                    id: "mock-keyboard".into(),
                    kind: DeviceKind::CherryKeyboard,
                    model: DeviceModel::MockKeyboard,
                    vid: Some(CHERRY_VID),
                    pid: Some(CHERRY_MX3_PID),
                    state: BatteryState::Ready,
                    percent: Some(percent),
                    charging: Some(charging),
                    detail: ReadingDetail::MockKeyboard,
                    checked_at: Local::now(),
                }]
            }
            DeviceKind::RogMouse => {
                let tick = self.ms_tick.fetch_add(1, Ordering::Relaxed) + 1;
                let asleep = tick.is_multiple_of(11);
                let percent = (55 - (tick % 8)) as u8;
                if asleep {
                    vec![BatteryReading {
                        id: "mock-mouse".into(),
                        kind: DeviceKind::RogMouse,
                        model: DeviceModel::MockMouse,
                        vid: Some(ROG_VID),
                        pid: Some(0x1ACE),
                        state: BatteryState::NoResponse,
                        percent: None,
                        charging: None,
                        detail: ReadingDetail::MockMouseSleep,
                        checked_at: Local::now(),
                    }]
                } else {
                    vec![BatteryReading {
                        id: "mock-mouse".into(),
                        kind: DeviceKind::RogMouse,
                        model: DeviceModel::MockMouse,
                        vid: Some(ROG_VID),
                        pid: Some(0x1ACE),
                        state: BatteryState::Ready,
                        percent: Some(percent),
                        charging: Some(false),
                        detail: ReadingDetail::MockMouse,
                        checked_at: Local::now(),
                    }]
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_source_produces_keyboard_and_mouse_and_exercises_sleep_state() {
        let src = MockBatterySource::new();
        let cancel = AtomicBool::new(false);

        let kb = src.read_kind(DeviceKind::CherryKeyboard, &cancel);
        assert_eq!(kb.len(), 1);
        assert_eq!(kb[0].state, BatteryState::Ready);
        assert!(kb[0].percent.unwrap() <= 100);

        let mut saw_ready = false;
        let mut saw_sleep = false;
        for _ in 0..15 {
            let ms = src.read_kind(DeviceKind::RogMouse, &cancel);
            assert_eq!(ms.len(), 1);
            match ms[0].state {
                BatteryState::Ready => saw_ready = true,
                BatteryState::NoResponse if ms[0].detail == ReadingDetail::MockMouseSleep => {
                    saw_sleep = true;
                }
                other => panic!("unexpected mock mouse state: {other:?}"),
            }
        }
        assert!(saw_ready && saw_sleep);
    }
}
