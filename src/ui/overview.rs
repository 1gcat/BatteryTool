use cpui::{
    Color, ColorStop, CursorIcon, GradientShape, IconName, Rect, Response, Sizing, Tone, Ui, t,
};

use crate::history::BatteryDisplay;
use crate::i18n::{format_detail, format_device_name, format_status_label, format_tray_tooltip};
use crate::protocol::{BatteryState, DeviceKind};
use crate::tray_icon::select_display;

use super::BatteryApp;
use super::theme::{BatteryPalette, palette_for};

pub fn show(app: &mut BatteryApp, ui: &mut Ui<'_>) -> Response {
    let t_theme = ui.theme();
    let palette = palette_for(&t_theme);
    let zh = app.is_zh();

    let displays = app.displays.clone();
    let selected_id = app
        .selected_id
        .clone()
        .or_else(|| displays.first().map(|d| d.reading.id.clone()));

    let mut newly_selected: Option<String> = None;
    let mut hide_clicked = false;

    // 1 & 2. Scrollable hardware deck + contextual diagnostics banner.
    // Using a dedicated scroll container keeps header & footer pinned and lets
    // `BatteryApp` read exact intrinsic content height via `ui.scroll_metrics`.
    let (_, body_scroll) = ui.key("overview-body", |ui| {
        ui.scroll()
            .fill()
            .px(20)
            .pt(20)
            .pb(14)
            .gap(14)
            .children_with_response(|ui| {
                // 1. Hardware Device Deck (2-column grid, wraps cleanly for >2 devices)
                if displays.is_empty() {
                    ui.card()
                        .w_fill()
                        .items_center()
                        .py(36)
                        .gap(8)
                        .children(|ui| {
                            ui.icon(IconName::Battery)
                                .text_color(t_theme.muted_foreground);
                            ui.text(if app.scanning {
                                t!("pill-scanning").to_string()
                            } else {
                                t!("pill-online", count = 0).to_string()
                            })
                            .muted();
                        });
                } else {
                    render_card_rows(
                        ui,
                        &displays,
                        selected_id.as_deref(),
                        zh,
                        &palette,
                        &mut newly_selected,
                    );
                }

                // 2. Contextual Diagnostics Banner for Selected Device
                let active_display = selected_id
                    .as_deref()
                    .and_then(|id| displays.iter().find(|d| d.reading.id == id))
                    .or_else(|| displays.first());
                show_diagnostics_banner(ui, active_display, zh);
            })
    });

    // 3. Pinned Live Tray Preview & Footer Strip
    let kb = select_display(&displays, DeviceKind::CherryKeyboard);
    let ms = select_display(&displays, DeviceKind::RogMouse);
    let tip_summary = format_tray_tooltip(kb, ms, zh);
    let preview_bmp = app.tray_preview_bitmap.clone();
    let can_hide = app.tray_available;
    let updated_str = app.last_updated.map(|ts| ts.format("%H:%M:%S").to_string());

    ui.column().w_fill().px(20).pb(20).children(|ui| {
        ui.row()
            .w_fill()
            .px(14)
            .py(10)
            .gap(12)
            .items_center()
            .bg(t_theme.surface)
            .border(1, t_theme.border)
            .rounded_lg()
            .children(|ui| {
                // Neutral framed tile showing the real live dual-bar tray icon
                let tile_bg = if t_theme.is_dark() {
                    Color::hex(0x0B1220)
                } else {
                    Color::hex(0xE2E8F0)
                };
                ui.row()
                    .size(36, 36)
                    .items_center()
                    .justify_center()
                    .bg(tile_bg)
                    .rounded_md()
                    .children(|ui| {
                        ui.image(&preview_bmp).size(26, 26);
                    });

                ui.column().w_fill().gap(2).children(|ui| {
                    ui.row().w_fill().items_center().gap(8).children(|ui| {
                        ui.text(t!("footer-tray-legend")).text_sm().font_semibold();
                        if let Some(ref ts) = updated_str {
                            ui.text(t!("footer-updated", time = ts.as_str()))
                                .text_sm()
                                .muted()
                                .tabular_nums(true);
                        }
                    });
                    ui.text(tip_summary).text_sm().muted().tabular_nums(true);
                });

                let hide_btn = ui
                    .button(t!("action-hide-tray"))
                    .icon(IconName::EyeOff)
                    .outline()
                    .small()
                    .disabled(!can_hide)
                    .tooltip(t!("action-hide-tray.tooltip"));
                if hide_btn.clicked() {
                    hide_clicked = true;
                }
            });
    });

    if let Some(id) = newly_selected {
        app.selected_id = Some(id);
    }
    if hide_clicked && app.tray_available {
        app.reset_window_auto_height();
        ui.close_window();
    }

    body_scroll
}

fn render_card_rows(
    ui: &mut Ui<'_>,
    displays: &[BatteryDisplay],
    selected_id: Option<&str>,
    zh: bool,
    palette: &BatteryPalette,
    newly_selected: &mut Option<String>,
) {
    for pair in displays.chunks(2) {
        ui.row().w_fill().gap(14).children(|ui| {
            for display in pair {
                let selected = selected_id == Some(display.reading.id.as_str());
                if device_card(ui, display, selected, zh, palette) {
                    *newly_selected = Some(display.reading.id.clone());
                }
            }
        });
    }
}

fn device_card(
    ui: &mut Ui<'_>,
    display: &BatteryDisplay,
    selected: bool,
    zh: bool,
    palette: &BatteryPalette,
) -> bool {
    let t_theme = ui.theme();
    let is_kb = display.reading.kind == DeviceKind::CherryKeyboard;
    let icon = if is_kb {
        IconName::Keyboard
    } else {
        IconName::Mouse
    };
    let name = format_device_name(&display.reading.model, zh);
    let status = format_status_label(display, zh);
    let tone = badge_tone(display);

    let accent_color = bar_primary_color(display, palette);
    let icon_bg = accent_color.alpha(if t_theme.is_dark() { 0.16 } else { 0.12 });
    let border_color = if selected {
        t_theme.accent
    } else {
        t_theme.border
    };
    let hover_border = if selected {
        t_theme.accent
    } else {
        t_theme.border_strong
    };

    let channel_text = match (display.reading.vid, display.reading.pid) {
        (Some(v), Some(p)) => format!("VID {v:04X} · PID {p:04X}"),
        _ => t!("card-channel-none").to_string(),
    };
    let percent_text = match display.percent {
        Some(p) => format!("{p}%"),
        None => t!("card-unknown").to_string(),
    };
    let percent_color = if display.is_stale || display.percent.is_none() {
        t_theme.muted_foreground
    } else if display.percent.is_some_and(|p| p <= 20) {
        palette.critical_end
    } else {
        t_theme.foreground
    };
    let last_read_text = match display.last_success {
        Some(ts) => {
            let formatted = ts.format("%H:%M:%S").to_string();
            t!("card-last-read", time = formatted.as_str()).to_string()
        }
        None => t!("card-never-read").to_string(),
    };

    let card = ui
        .column()
        .w_fill()
        .p(16)
        .gap(12)
        .bg(t_theme.surface)
        .border(if selected { 1.5 } else { 1.0 }, border_color)
        .rounded_lg()
        .shadow(10, 2, t_theme.shadow)
        .hover(|s| s.border(if selected { 1.5 } else { 1.0 }, hover_border));

    let is_charging = display.charging == Some(true) && !display.is_stale;
    let (_, resp) = card.children_with_response(|ui| {
        // Row 1: Tinted hardware icon badge on left, semantic status pill on right
        ui.row()
            .w_fill()
            .items_center()
            .justify_between()
            .children(|ui| {
                ui.row()
                    .size(34, 34)
                    .items_center()
                    .justify_center()
                    .bg(icon_bg)
                    .rounded_md()
                    .children(|ui| {
                        ui.icon(icon).text_color(accent_color);
                    });

                if is_charging {
                    let chip_bg =
                        palette
                            .charging_end
                            .alpha(if t_theme.is_dark() { 0.16 } else { 0.12 });
                    let chip_fg = if t_theme.is_dark() {
                        palette.charging_end
                    } else {
                        palette.charging_start
                    };
                    ui.row()
                        .px(9)
                        .py(3)
                        .gap(4)
                        .items_center()
                        .bg(chip_bg)
                        .rounded(999.0)
                        .children(|ui| {
                            ui.icon(IconName::Zap).text_color(chip_fg);
                            ui.text(status)
                                .text_sm()
                                .font_semibold()
                                .text_color(chip_fg);
                        });
                } else {
                    ui.badge(status).tone(tone);
                }
            });

        // Row 2: Full-width device model name & monospace VID/PID (zero clipping/wrapping)
        ui.column().w_fill().gap(2).children(|ui| {
            ui.text(name).font_semibold().truncate();
            ui.text(channel_text).text_sm().muted().mono().truncate();
        });

        // Row 3: Hero tabular battery percentage + last read timestamp
        ui.row().w_fill().items_end().gap(8).children(|ui| {
            ui.text(percent_text)
                .text_size(34.0)
                .font_bold()
                .tabular_nums(true)
                .text_color(percent_color);

            ui.spacer();
            ui.column().pb(4).items_end().children(|ui| {
                ui.text(last_read_text).text_sm().muted().tabular_nums(true);
            });
        });

        // Row 4: Precision horizontal battery gauge with quartile instrument ticks
        battery_gauge(ui, display, *palette);
    });

    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

fn battery_gauge(ui: &mut Ui<'_>, display: &BatteryDisplay, palette: BatteryPalette) {
    let percent = display.percent;
    let is_stale = display.is_stale;
    let charging = display.charging == Some(true) && !is_stale;

    ui.canvas(Sizing::FILL, 14).paint(move |p| {
        let (w, h) = p.size();
        if w <= 1.0 {
            return;
        }
        let bar_h = 10.0f32;
        let bar_y = (h - bar_h) * 0.5;
        let r = bar_h * 0.5;

        // Track background
        p.rounded(Rect::new(0.0, bar_y, w, bar_h), r, palette.track);

        // Filled bar
        if let Some(pct) = percent {
            let frac = f32::from(pct.clamp(1, 100)) / 100.0;
            let fill_w = (w * frac).max(bar_h).min(w);
            let (start, end) = if is_stale {
                (palette.stale_start, palette.stale_end)
            } else if charging {
                (palette.charging_start, palette.charging_end)
            } else if pct <= 20 {
                (palette.critical_start, palette.critical_end)
            } else if pct <= 50 {
                (palette.medium_start, palette.medium_end)
            } else {
                (palette.healthy_start, palette.healthy_end)
            };
            let stops = [ColorStop::new(start, 0.0), ColorStop::new(end, 1.0)];
            p.fill_gradient(
                Rect::new(0.0, bar_y, fill_w, bar_h),
                r,
                GradientShape::Linear(90.0),
                &stops,
            );
        }

        // Subtle 25% / 50% / 75% precision gauge ticks
        for q in [0.25f32, 0.50, 0.75] {
            let tx = (w * q).round();
            p.line(
                (tx, bar_y + 2.0),
                (tx, bar_y + bar_h - 2.0),
                1.0,
                palette.tick,
            );
        }
    });
}

fn show_diagnostics_banner(ui: &mut Ui<'_>, display: Option<&BatteryDisplay>, zh: bool) {
    let t_theme = ui.theme();
    let Some(display) = display else {
        ui.row()
            .w_fill()
            .px(14)
            .py(10)
            .gap(8)
            .items_center()
            .bg(t_theme.muted)
            .rounded_md()
            .children(|ui| {
                ui.icon(IconName::Info).text_color(t_theme.muted_foreground);
                ui.text(t!("diag-hint")).text_sm().muted();
            });
        return;
    };

    let detail = format_detail(&display.reading, zh);
    let device_name = format_device_name(&display.reading.model, zh);
    let (tone, is_alert) = match display.reading.state {
        BatteryState::Ready => {
            if display.percent.is_some_and(|p| p <= 20) && display.charging != Some(true) {
                (Tone::Danger, true)
            } else {
                (Tone::Neutral, false)
            }
        }
        BatteryState::NoResponse | BatteryState::Disconnected => (Tone::Warning, true),
        BatteryState::Unsupported | BatteryState::Error => (Tone::Danger, true),
    };

    if is_alert {
        ui.alert(detail).tone(tone).title(device_name);
    } else {
        ui.row()
            .w_fill()
            .px(14)
            .py(10)
            .gap(10)
            .items_center()
            .bg(t_theme.muted)
            .border(1, t_theme.border)
            .rounded_md()
            .children(|ui| {
                ui.icon(IconName::Info).text_color(t_theme.accent);
                ui.text(format!("{device_name} — {detail}"))
                    .text_sm()
                    .muted();
            });
    }
}

fn badge_tone(display: &BatteryDisplay) -> Tone {
    if display.is_stale {
        return Tone::Neutral;
    }
    match display.reading.state {
        BatteryState::Ready => {
            if display.charging == Some(true) {
                Tone::Accent
            } else if display.percent.is_some_and(|p| p <= 20) {
                Tone::Danger
            } else if display.percent.is_some_and(|p| p <= 50) {
                Tone::Warning
            } else {
                Tone::Success
            }
        }
        BatteryState::NoResponse => Tone::Warning,
        BatteryState::Disconnected => Tone::Neutral,
        BatteryState::Unsupported | BatteryState::Error => Tone::Danger,
    }
}

fn bar_primary_color(display: &BatteryDisplay, palette: &BatteryPalette) -> Color {
    if display.is_stale || display.percent.is_none() {
        return palette.stale_end;
    }
    if display.charging == Some(true) {
        return palette.charging_end;
    }
    match display.percent {
        Some(p) if p <= 20 => palette.critical_end,
        Some(p) if p <= 50 => palette.medium_end,
        Some(_) => palette.healthy_end,
        None => palette.stale_end,
    }
}
