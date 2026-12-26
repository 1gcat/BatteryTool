use cpui::{IconName, Response, Ui, t};

use crate::autostart;
use crate::i18n::{LANG_EN, LANG_ZH};
use crate::logging;
use crate::settings::ThemePreference;

use super::BatteryApp;

pub fn show(app: &mut BatteryApp, ui: &mut Ui<'_>) -> Response {
    let t_theme = ui.theme();
    let mut save_needed = false;
    let mut interval_changed = false;
    let mut autostart_toggled: Option<bool> = None;
    let mut appearance_changed: Option<ThemePreference> = None;
    let mut language_changed: Option<&'static str> = None;
    let mut open_logs_clicked = false;
    let mut quit_clicked = false;

    let mut current_lang = if app.is_zh() { LANG_ZH } else { LANG_EN };
    let mut current_appearance = app.settings.appearance;

    let (_, body_scroll) = ui.key("settings-body", |ui| {
        ui.scroll()
            .fill()
            .p(16)
            .gap(10)
            .children_with_response(|ui| {
                // Card 1: Monitoring & Wireless Polling Hygiene
                ui.column()
                    .w_fill()
                    .px(14)
                    .py(11)
                    .gap(6)
                    .bg(t_theme.surface)
                    .border(1, t_theme.border)
                    .rounded_lg()
                    .children(|ui| {
                        ui.row()
                            .w_fill()
                            .items_center()
                            .justify_between()
                            .gap(12)
                            .children(|ui| {
                                ui.text(t!("settings-interval-label")).font_semibold();
                                let changed = ui
                                    .segmented(&mut app.settings.interval_seconds)
                                    .small()
                                    .aria_label(t!("settings-interval-label"))
                                    .children(|g| {
                                        g.item(30u32, t!("interval-30s"));
                                        g.item(60u32, t!("interval-60s"));
                                        g.item(120u32, t!("interval-2m"));
                                        g.item(300u32, t!("interval-5m"));
                                        g.item(0u32, t!("interval-off"));
                                    });
                                if changed {
                                    interval_changed = true;
                                    save_needed = true;
                                }
                            });
                        ui.text(t!("settings-interval-hint")).text_sm().muted();
                    });

                // Card 2: Window & System Integration
                ui.column()
                    .w_fill()
                    .px(14)
                    .py(11)
                    .gap(4)
                    .bg(t_theme.surface)
                    .border(1, t_theme.border)
                    .rounded_lg()
                    .children(|ui| {
                        ui.text(t!("settings-system-title")).font_semibold();
                        if ui
                            .switch(
                                &mut app.settings.start_minimized,
                                t!("settings-start-minimized"),
                            )
                            .min_h(26)
                            .changed()
                        {
                            save_needed = true;
                        }
                        if ui
                            .switch(&mut app.autostart_enabled, t!("settings-autostart"))
                            .min_h(26)
                            .changed()
                        {
                            autostart_toggled = Some(app.autostart_enabled);
                        }
                        if ui
                            .switch(
                                &mut app.settings.close_to_tray,
                                t!("settings-close-to-tray"),
                            )
                            .min_h(26)
                            .changed()
                        {
                            save_needed = true;
                        }
                    });

                // Card 3: Appearance & Language
                ui.column()
                    .w_fill()
                    .px(14)
                    .py(11)
                    .gap(8)
                    .bg(t_theme.surface)
                    .border(1, t_theme.border)
                    .rounded_lg()
                    .children(|ui| {
                        ui.row()
                            .w_fill()
                            .items_center()
                            .justify_between()
                            .gap(12)
                            .children(|ui| {
                                ui.text(t!("settings-theme-label")).font_semibold();
                                let changed = ui
                                    .segmented(&mut current_appearance)
                                    .small()
                                    .aria_label(t!("settings-theme-label"))
                                    .children(|g| {
                                        g.item(ThemePreference::System, t!("theme-system"));
                                        g.item(ThemePreference::Light, t!("theme-light"));
                                        g.item(ThemePreference::Dark, t!("theme-dark"));
                                    });
                                if changed {
                                    appearance_changed = Some(current_appearance);
                                }
                            });

                        ui.row()
                            .w_fill()
                            .items_center()
                            .justify_between()
                            .gap(12)
                            .children(|ui| {
                                ui.text(t!("settings-language-label")).font_semibold();
                                let changed = ui
                                    .segmented(&mut current_lang)
                                    .small()
                                    .aria_label(t!("settings-language-label"))
                                    .children(|g| {
                                        g.item(LANG_ZH, "简体中文");
                                        g.item(LANG_EN, "English");
                                    });
                                if changed {
                                    language_changed = Some(current_lang);
                                }
                            });
                    });

                // Card 4: Diagnostics & Application
                ui.column()
                    .w_fill()
                    .px(14)
                    .py(11)
                    .gap(8)
                    .bg(t_theme.surface)
                    .border(1, t_theme.border)
                    .rounded_lg()
                    .children(|ui| {
                        ui.row()
                            .w_fill()
                            .items_center()
                            .justify_between()
                            .gap(12)
                            .children(|ui| {
                                ui.text(t!("settings-logs-hint")).text_sm().muted();
                                if ui
                                    .button(t!("action-open-logs"))
                                    .icon(IconName::FolderOpen)
                                    .outline()
                                    .small()
                                    .clicked()
                                {
                                    open_logs_clicked = true;
                                }
                            });

                        ui.separator();

                        ui.row()
                            .w_fill()
                            .items_center()
                            .justify_between()
                            .children(|ui| {
                                ui.text(t!(
                                    "settings-about-meta",
                                    version = env!("CARGO_PKG_VERSION")
                                ))
                                .text_sm()
                                .muted();
                                if ui
                                    .button(t!("action-quit"))
                                    .icon(IconName::Power)
                                    .danger()
                                    .small()
                                    .clicked()
                                {
                                    quit_clicked = true;
                                }
                            });
                    });
            })
    });

    if interval_changed && let Some(poller) = &app.poller {
        poller.set_interval(app.settings.interval_seconds);
    }
    if let Some(pref) = appearance_changed {
        app.set_appearance_pref(pref, ui);
    }
    if let Some(lang) = language_changed {
        app.set_language(lang, ui);
    }
    if let Some(enable) = autostart_toggled
        && app.persist_settings
        && let Err(err) = autostart::set_enabled(enable)
    {
        tracing::warn!(error = %err, enable, "failed to update autostart");
        app.autostart_enabled = autostart::is_enabled();
        ui.toast(t!("toast-autostart-failed"));
    }
    if save_needed {
        app.persist_if_enabled(ui);
    }
    if open_logs_clicked && let Err(err) = logging::open_logs_folder() {
        tracing::warn!(error = %err, "failed to open logs folder");
        ui.toast(t!("toast-logs-failed"));
    }
    if quit_clicked {
        app.request_quit(ui);
    }

    body_scroll
}
