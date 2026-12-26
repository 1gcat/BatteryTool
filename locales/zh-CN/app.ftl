app-title = BatteryTool
window-title = BatteryTool — 外设电量

nav-overview = 概览
nav-settings = 设置

pill-demo = 演示模式
pill-scanning = 读取中…
pill-online = { $count ->
    [0] 无在线设备
   *[other] { $count } 台在线
}

action-refresh = 刷新
    .tooltip = 立即读取已连接外设的电量
action-hide-tray = 收到托盘
    .tooltip = 关闭窗口并在系统托盘持续监测
action-theme-tooltip = 切换外观（跟随系统 / 浅色 / 深色）
action-lang-tooltip = 切换语言（简体中文 / English）
action-open-logs = 打开日志目录
action-quit = 退出 BatteryTool

card-last-read = 上次读取 { $time }
card-never-read = 尚未读取
card-charging-tag = 充电中
card-stale-tag = 旧数据
card-unknown = —
card-channel-none = 无活跃 HID 通道

diag-title-healthy = 设备通道正常
diag-title-attention = 状态说明
diag-hint = 点击任意设备卡片可查看 HID 通道信息与排查说明。

footer-tray-legend = 托盘 · 左键右鼠
footer-updated = 更新于 { $time }
footer-ready = 就绪

settings-monitoring-title = 轮询与省电
settings-interval-label = 自动刷新间隔
settings-interval-hint = 采用无线友好轮询间隔，避免干扰 2.4GHz 键鼠响应；休眠设备自动退避至最长 5 分钟。
interval-30s = 30秒
interval-60s = 60秒
interval-2m = 2分
interval-5m = 5分
interval-off = 关闭

settings-system-title = 窗口与系统
settings-start-minimized = 启动时隐藏到托盘
settings-autostart = 开机自动启动（当前用户）
settings-close-to-tray = 点击关闭按钮时隐藏到托盘

settings-appearance-title = 外观与语言
settings-theme-label = 主题外观
theme-system = 跟随系统
theme-light = 浅色
theme-dark = 深色
settings-language-label = 界面语言

settings-diagnostics-title = 日志与关于
settings-logs-hint = 日志按天轮转（保留最近 7 天），位于 %LOCALAPPDATA%\BatteryTool\logs
settings-about-meta = v{ $version } · MITNC-1.1

tray-show = 显示窗口
tray-refresh = 立即刷新
tray-exit = 退出

toast-settings-failed = 无法保存设置；本次更改仍然有效，但重启后可能丢失。
toast-autostart-failed = 无法修改开机自启动配置，请检查当前用户的注册表权限。
toast-logs-failed = 无法打开日志目录。
toast-cooldown = 硬件轮询冷却中，请稍后再试。
