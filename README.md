<div align="center">
  <img src="docs/logo.png" width="108" alt="BatteryTool">
  <h1>BatteryTool</h1>
  <p>Native Windows tray monitor for <strong>Cherry keyboard</strong> and <strong>ROG mouse</strong> battery levels.</p>
  <p>
    <strong>English</strong> · <a href="./README.zh-CN.md">简体中文</a>
  </p>
  <p>
    <a href="https://github.com/1gcat/BatteryTool/actions/workflows/ci.yml"><img src="https://github.com/1gcat/BatteryTool/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
    <a href="https://github.com/1gcat/BatteryTool/releases/latest"><img src="https://img.shields.io/github/v/release/1gcat/BatteryTool?display_name=tag" alt="Latest Release"></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-MITNC--1.1-slate.svg" alt="License: MITNC-1.1"></a>
    <a href="Cargo.toml"><img src="https://img.shields.io/badge/rust-1.89%2B-orange.svg" alt="Rust 1.89+"></a>
    <img src="https://img.shields.io/badge/platform-Windows%20x64-0078D6.svg" alt="Windows x64">
    <a href="https://github.com/1gcat/BatteryTool/stargazers"><img src="https://img.shields.io/github/stars/1gcat/BatteryTool?style=flat" alt="Stars"></a>
  </p>
</div>

BatteryTool is a lightweight Rust desktop utility built on [CPUI](https://cpui.io). It sends strictly read-only HID battery queries over vendor-defined channels—never writing lighting, DPI, pairing, or power profiles, and never opening standard keyboard or mouse input endpoints.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/ui-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/ui.png">
    <img src="docs/ui.png" width="640" alt="BatteryTool interface">
  </picture>
</p>

## Tray Icon

A single system tray icon reports both devices at once: **left = keyboard**, **right = mouse**. Battery bars sit in the upper zone with a dual-contrast rim (legible on both Light and Dark Windows taskbars), separated cleanly from the lower device glyphs so low-battery bars are never obscured.

| Normal | Charging | Low |
| :---: | :---: | :---: |
| <img src="docs/tray/normal.png" width="56" alt="Normal"> | <img src="docs/tray/charging.png" width="56" alt="Charging"> | <img src="docs/tray/low.png" width="56" alt="Low"> |
| 87% / 66% | Charging | ≤20% alert |

| Stale | Unknown | Keyboard only |
| :---: | :---: | :---: |
| <img src="docs/tray/stale.png" width="56" alt="Stale"> | <img src="docs/tray/unknown.png" width="56" alt="Unknown"> | <img src="docs/tray/mixed.png" width="56" alt="Keyboard only"> |
| Last good reading | Disconnected | Mouse missing |

## Features

- **Zero-interference HID design**: Two-stage enumeration inspects `UsagePage` before opening for I/O and strictly rejects non-vendor (`< 0xFF00`) collections; handles are opened transiently and closed immediately after each query.
- **Wireless-friendly polling**: Safe intervals (`30s` / `60s` / `2m` / `5m` / `Off`), manual-refresh cooldown, immediate stop on ROG sleep (`FF AA`), and automatic exponential backoff for sleeping peripherals.
- **Native & self-contained**: Compiled to a single native Windows executable via Rust and CPU-rendered `cpui`—no .NET runtime, WebView, or GPU dependency.
- **Adaptive UI & localization**: System / Light / Dark themes, English and Simplified Chinese UI (instant switch without hardware re-polling), single-instance window activation, and per-user logon autostart.
- **Rotating diagnostics**: Daily-rotating `tracing` logs (retains the latest 7 days) accessible directly from Settings.

## Supported Devices

### Cherry Keyboards

VID `046A`, `Col04` vendor channel (`UsagePage >= 0xFF00`).

- Cherry MX 2.0S (`01AC`)
- Cherry MX 3.0S Wireless (`00EA`)

### ROG Mice

VID `0B05`, USB receiver or wired USB cable (Bluetooth is not supported).

<details>
<summary>View all 34 supported ROG mouse profiles</summary>

- **OMNI & Harpe**: ROG Mouse (OMNI Receiver), ROG Harpe II, ROG Harpe II Ace (USB), ROG Harpe Ace Aim Lab, ROG Harpe Ace Aim Lab (USB), ROG Harpe Ace Extreme (USB), ROG Harpe Ace Mini (USB)
- **Chakram**: ROG Chakram X, ROG Chakram X (USB), ROG Chakram, ROG Chakram (USB)
- **Gladius**: ROG Gladius III Wireless, ROG Gladius III (USB), ROG Gladius III Aimpoint, ROG Gladius III Aimpoint (USB), ROG Gladius III EVA-02, ROG Gladius III EVA-02 (USB), ROG Gladius II Wireless
- **Keris**: ROG Keris Aimpoint, ROG Keris Aimpoint (USB), ROG Keris II Ace (USB), ROG Keris Wireless, ROG Keris (USB), ROG Keris EVA, ROG Keris EVA (USB), ROG Keris II Origin (USB), ROG Keris II Origin KJP (USB)
- **Spatha, Pugio & Strix**: ROG Spatha X, ROG Spatha X (USB), ROG Pugio II, ROG Pugio II (USB), ROG Strix Impact II Wireless, ROG Strix Impact II (USB), ROG Strix Carry

</details>

## Download

Windows **x64** only (Windows 10 / 11). Download from the [latest release](https://github.com/1gcat/BatteryTool/releases/latest) and verify against `SHA256SUMS.txt`.

| File | Variant | Notes |
| --- | --- | --- |
| `BatteryTool-{ver}-win-x64.exe` | Single executable | Standalone native binary. Download and run directly. |
| `BatteryTool-{ver}-win-x64-portable.zip` | Portable archive | Contains `BatteryTool.exe`, `LICENSE`, and documentation. |

## Building from Source

Requires Windows 10/11 (x64) and Rust `1.89+` (`x86_64-pc-windows-msvc`).

```bash
git clone https://github.com/1gcat/BatteryTool.git
cd BatteryTool
cargo build --release
```

Run tests and lints:

```bash
cargo test --all-targets
cargo clippy --all-targets -- -D warnings
```

## Usage

| Action | Behavior |
| --- | --- |
| Refresh | Header button, tray menu, or configured auto-refresh interval |
| Hide to tray | Close window (`×`, configurable in Settings) or click **Hide to tray** |
| Restore | Click the tray icon, pick **Show window**, or launch the executable again |
| Exit | Pick **Exit** from the tray menu or **Quit BatteryTool** in Settings |
| Demo mode (no hardware) | `BatteryTool.exe --mock` |
| Render tray previews | `BatteryTool.exe --preview-tray [output_dir]` |

## Configuration & Logs

- **Settings**: `%LOCALAPPDATA%\BatteryTool\settings.json` (auto-refresh interval, startup behavior, close-to-tray, appearance, language).
- **Rotating logs**: `%LOCALAPPDATA%\BatteryTool\logs\batterytool.YYYY-MM-DD.log` (daily rotation, keeps last 7 files; set `RUST_LOG=battery_tool=debug` for raw HID hex traces).
- **Autostart**: Written to current-user `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`; administrator privileges are not required.

## Acknowledgments

- [zcmk123/cherry-battery-state](https://github.com/zcmk123/cherry-battery-state)
- [seerge/g-helper](https://github.com/seerge/g-helper)
- [DEEIX-AI/cpui](https://github.com/DEEIX-AI/cpui)

## License

Licensed under the [MIT + No Capture License (MITNC-1.1)](LICENSE) (`LicenseRef-MITNC-1.1`, source-available).

## Star History

<a href="https://star-history.com/#1gcat/BatteryTool&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=1gcat/BatteryTool&type=Date&theme=dark">
    <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=1gcat/BatteryTool&type=Date">
    <img alt="Star History Chart" src="https://api.star-history.com/svg?repos=1gcat/BatteryTool&type=Date">
  </picture>
</a>
