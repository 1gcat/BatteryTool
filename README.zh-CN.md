<div align="center">
  <img src="docs/logo.png" width="108" alt="BatteryTool">
  <h1>BatteryTool</h1>
  <p>在 Windows 系统托盘显示 <strong>Cherry 键盘</strong> 与 <strong>ROG 鼠标</strong> 电量的轻量原生工具。</p>
  <p>
    <a href="./README.md">English</a> · <strong>简体中文</strong>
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

BatteryTool 基于 Rust 与 [CPUI](https://cpui.io/zh-cn/) 构建，仅通过供应商自定义 HID 通道发送只读电量查询——不修改灯效、DPI、配对或电源策略，也不会打开标准键鼠输入通道。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/ui-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/ui.png">
    <img src="docs/ui.png" width="640" alt="BatteryTool 界面预览">
  </picture>
</p>

## 托盘图标

一枚图标同时显示两台设备：**左键盘 / 右鼠标**。上部为带深浅双层对比边框的电量胶囊（在 Windows 浅色与深色任务栏均清晰锐利），下部独立显示键鼠标识，低电量红条不会被图标遮挡。

| 正常 | 充电中 | 电量低 |
| :---: | :---: | :---: |
| <img src="docs/tray/normal.png" width="56" alt="正常"> | <img src="docs/tray/charging.png" width="56" alt="充电中"> | <img src="docs/tray/low.png" width="56" alt="电量低"> |
| 87% / 66% | 充电中 | ≤20% 警示 |

| 旧数据 | 未知 | 仅键盘 |
| :---: | :---: | :---: |
| <img src="docs/tray/stale.png" width="56" alt="旧数据"> | <img src="docs/tray/unknown.png" width="56" alt="未知"> | <img src="docs/tray/mixed.png" width="56" alt="仅键盘"> |
| 上次成功读数 | 未连接 | 鼠标缺失 |

## 特性

- **零干扰 HID 探测**：两阶段枚举在打开读写前先校验 `UsagePage`，严格过滤非供应商集合（`< 0xFF00`）；单次查询后立即释放句柄，不占用键鼠输入通道。
- **无线友好轮询**：提供 `30秒` / `60秒` / `2分` / `5分` / `关闭` 档位、手动刷新冷却防抖、ROG 休眠帧（`FF AA`）零重试即停，以及休眠设备自动指数退避（最长 5 分钟）。
- **原生单文件**：Rust + CPU 渲染的 `cpui` 编译为单个本机可执行文件，无需 .NET 运行时、WebView 或 GPU。
- **自适应界面与双语**：支持跟随系统 / 浅色 / 深色主题，中 / 英实时切换且不触发硬件重新轮询；支持单实例唤醒与当前用户开机自启。
- **日志轮转**：基于 `tracing` 套件按天轮转日志（自动保留最近 7 天），可在设置中一键打开日志目录。

## 支持的设备

### Cherry 键盘

VID `046A`，`Col04` 供应商通道（`UsagePage >= 0xFF00`）。

- Cherry MX 2.0S（`01AC`）
- Cherry MX 3.0S 无线版（`00EA`）

### ROG 鼠标

VID `0B05`，支持 USB 接收器或数据线连接（不支持蓝牙）。

<details>
<summary>展开查看全部 34 款支持的 ROG 鼠标型号</summary>

- **OMNI 与 Harpe 系列**：ROG 鼠标（OMNI 接收器）、ROG Harpe II、ROG Harpe II Ace（USB）、ROG Harpe Ace Aim Lab、ROG Harpe Ace Aim Lab（USB）、ROG Harpe Ace Extreme（USB）、ROG Harpe Ace Mini（USB）
- **Chakram 系列**：ROG Chakram X、ROG Chakram X（USB）、ROG Chakram、ROG Chakram（USB）
- **Gladius 系列**：ROG Gladius III Wireless、ROG Gladius III（USB）、ROG Gladius III Aimpoint、ROG Gladius III Aimpoint（USB）、ROG Gladius III EVA-02、ROG Gladius III EVA-02（USB）、ROG Gladius II Wireless
- **Keris 系列**：ROG Keris Aimpoint、ROG Keris Aimpoint（USB）、ROG Keris II Ace（USB）、ROG Keris Wireless、ROG Keris（USB）、ROG Keris EVA、ROG Keris EVA（USB）、ROG Keris II Origin（USB）、ROG Keris II Origin KJP（USB）
- **Spatha、Pugio 与 Strix 系列**：ROG Spatha X、ROG Spatha X（USB）、ROG Pugio II、ROG Pugio II（USB）、ROG Strix Impact II Wireless、ROG Strix Impact II（USB）、ROG Strix Carry

</details>

## 下载

仅支持 **Windows 10 / 11（x64）**（不提供 32 位版本）。请从 [最新 Release](https://github.com/1gcat/BatteryTool/releases/latest) 下载，并通过 `SHA256SUMS.txt` 校验文件完整性。

| 文件 | 形式 | 说明 |
| --- | --- | --- |
| `BatteryTool-{ver}-win-x64.exe` | 单可执行文件 | 独立本机程序，下载后直接运行，无需安装额外运行时。 |
| `BatteryTool-{ver}-win-x64-portable.zip` | 便携压缩包 | 包含 `BatteryTool.exe`、`LICENSE` 与说明文档。 |

## 从源码编译

需要 Windows 10 / 11（64 位）以及 Rust `1.89+`（`x86_64-pc-windows-msvc`）。

```bash
git clone https://github.com/1gcat/BatteryTool.git
cd BatteryTool
cargo build --release
```

运行测试与静态检查：

```bash
cargo test --all-targets
cargo clippy --all-targets -- -D warnings
```

## 用法

| 操作 | 说明 |
| --- | --- |
| 刷新电量 | 顶栏刷新按钮、托盘右键菜单，或自动刷新定时器 |
| 隐藏到托盘 | 点击窗口关闭按钮（默认收起到托盘，可在设置中修改）或点 **收到托盘** |
| 恢复窗口 | 左键点击托盘图标、托盘菜单 **显示窗口**，或再次启动程序自动唤醒 |
| 退出程序 | 托盘菜单 **退出**，或设置页 **退出 BatteryTool** |
| 无硬件演示 | `BatteryTool.exe --mock` |
| 导出托盘预览图 | `BatteryTool.exe --preview-tray [输出目录]` |

## 配置与日志

- **配置文件**：`%LOCALAPPDATA%\BatteryTool\settings.json`（自动刷新间隔、启动隐藏、关闭收起到托盘、外观、语言）。
- **轮转日志**：`%LOCALAPPDATA%\BatteryTool\logs\batterytool.YYYY-MM-DD.log`（按天轮转，保留最近 7 天；需要原始 HID 报文调试时可设置环境变量 `RUST_LOG=battery_tool=debug`）。
- **开机自启**：写入当前用户 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`，不需要管理员权限。

## 致谢

- [zcmk123/cherry-battery-state](https://github.com/zcmk123/cherry-battery-state)
- [seerge/g-helper](https://github.com/seerge/g-helper)
- [DEEIX-AI/cpui](https://github.com/DEEIX-AI/cpui)

## 许可证

采用 [MIT + No Capture License (MITNC-1.1)](LICENSE)（`LicenseRef-MITNC-1.1`，源代码可用许可）。

## Star 走势

<a href="https://star-history.com/#1gcat/BatteryTool&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=1gcat/BatteryTool&type=Date&theme=dark">
    <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=1gcat/BatteryTool&type=Date">
    <img alt="Star History Chart" src="https://api.star-history.com/svg?repos=1gcat/BatteryTool&type=Date">
  </picture>
</a>
