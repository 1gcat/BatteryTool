app-title = BatteryTool
window-title = BatteryTool — Peripheral Battery

nav-overview = Overview
nav-settings = Settings

pill-demo = Demo
pill-scanning = Reading…
pill-online = { $count ->
    [0] No devices
    [one] 1 online
   *[other] { $count } online
}

action-refresh = Refresh
    .tooltip = Poll connected peripherals now
action-hide-tray = Hide to tray
    .tooltip = Close window and keep monitoring in the system tray
action-theme-tooltip = Switch appearance (System / Light / Dark)
action-lang-tooltip = Switch language (English / 简体中文)
action-open-logs = Open logs folder
action-quit = Quit BatteryTool

card-last-read = Last read { $time }
card-never-read = Never read
card-charging-tag = Charging
card-stale-tag = Stale
card-unknown = —
card-channel-none = No active HID channel

diag-title-healthy = Device channel healthy
diag-title-attention = Attention needed
diag-hint = Click a device card to inspect its HID channel status and troubleshooting notes.

footer-tray-legend = Tray · Left keyboard / Right mouse
footer-updated = Updated { $time }
footer-ready = Ready

settings-monitoring-title = Monitoring
settings-interval-label = Auto-refresh interval
settings-interval-hint = Wireless-safe intervals prevent 2.4 GHz polling interference. Sleeping devices automatically back off up to 5 min.
interval-30s = 30s
interval-60s = 60s
interval-2m = 2m
interval-5m = 5m
interval-off = Off

settings-system-title = Window & System
settings-start-minimized = Start minimized to tray
settings-autostart = Start with Windows (current user)
settings-close-to-tray = Hide to tray when closing window

settings-appearance-title = Appearance & Language
settings-theme-label = Appearance
theme-system = System
theme-light = Light
theme-dark = Dark
settings-language-label = Language

settings-diagnostics-title = Diagnostics & About
settings-logs-hint = Daily rotating logs (keeps 7 days) at %LOCALAPPDATA%\BatteryTool\logs
settings-about-meta = v{ $version } · MITNC-1.1

tray-show = Show window
tray-refresh = Refresh now
tray-exit = Exit

toast-settings-failed = Could not save settings; changes remain active for this session.
toast-autostart-failed = Could not update Windows startup entry. Check HKCU registry permissions.
toast-logs-failed = Could not open the logs folder.
toast-cooldown = Please wait a moment before polling hardware again.
