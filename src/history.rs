use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Local};

use crate::protocol::{
    BatteryReading, BatteryState, CHERRY_UNAVAILABLE_ID, DeviceKind, ROG_UNAVAILABLE_ID,
    ReadingDetail,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatteryDisplay {
    pub reading: BatteryReading,
    pub percent: Option<u8>,
    pub charging: Option<bool>,
    pub last_success: Option<DateTime<Local>>,
    pub is_stale: bool,
}

/// Retains last successful battery readings in memory without misrepresenting failed/asleep reads
/// as fresh values, and reconciles synthetic unavailable placeholders against historical entries.
#[derive(Debug, Default)]
pub struct BatteryHistory {
    last_good: HashMap<String, BatteryReading>,
}

impl BatteryHistory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn update(&mut self, readings: Vec<BatteryReading>) -> Vec<BatteryDisplay> {
        let mut present = HashSet::with_capacity(readings.len());
        let mut output = Vec::with_capacity(readings.len() + self.last_good.len());

        for reading in readings {
            let key = reading.id.to_ascii_lowercase();
            present.insert(key.clone());

            if reading.state == BatteryState::Ready
                && let Some(p) = reading.percent
                && (1..=100).contains(&p)
            {
                self.last_good.insert(key.clone(), reading.clone());
            }

            let previous = self.last_good.get(&key);
            let fresh = reading.state == BatteryState::Ready;
            let percent = if fresh {
                reading.percent
            } else {
                previous.and_then(|p| p.percent)
            };
            let charging = if fresh { reading.charging } else { None };
            let last_success = previous.map(|p| p.checked_at);
            let is_stale = !fresh && previous.is_some();

            output.push(BatteryDisplay {
                reading,
                percent,
                charging,
                last_success,
                is_stale,
            });
        }

        // Preserve previously seen devices that disappeared as disconnected with stale last reading.
        let mut disconnected_kinds = HashSet::new();
        let mut missing: Vec<&BatteryReading> = self
            .last_good
            .iter()
            .filter(|(k, _)| !present.contains(*k))
            .map(|(_, v)| v)
            .collect();
        missing.sort_by(|a, b| a.id.cmp(&b.id));

        for old in missing {
            disconnected_kinds.insert(old.kind);
            let mut disconnected = old.clone();
            disconnected.state = BatteryState::Disconnected;
            disconnected.percent = None;
            disconnected.charging = None;
            disconnected.detail = ReadingDetail::DeviceDisconnected;
            disconnected.checked_at = Local::now();

            output.push(BatteryDisplay {
                reading: disconnected,
                percent: old.percent,
                charging: None,
                last_success: Some(old.checked_at),
                is_stale: true,
            });
        }

        // Suppress synthetic `*-unavailable` placeholders whenever a historical disconnected
        // device of the same DeviceKind is already retained (prevents duplicate UI rows).
        if !disconnected_kinds.is_empty() {
            output.retain(|d| {
                !(is_unavailable_placeholder(&d.reading.id)
                    && disconnected_kinds.contains(&d.reading.kind))
            });
        }

        // Keep deterministic ordering: keyboards first, then mice, then by ID.
        output.sort_by_key(|d| {
            let kind_rank = match d.reading.kind {
                DeviceKind::CherryKeyboard => 0u8,
                DeviceKind::RogMouse => 1u8,
            };
            (kind_rank, d.reading.id.to_ascii_lowercase())
        });

        output
    }
}

fn is_unavailable_placeholder(id: &str) -> bool {
    id.eq_ignore_ascii_case(CHERRY_UNAVAILABLE_ID) || id.eq_ignore_ascii_case(ROG_UNAVAILABLE_ID)
}
