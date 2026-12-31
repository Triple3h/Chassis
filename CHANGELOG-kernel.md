# Changelog

本文件由 `pnpm ship` 维护，格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)。

## [Unreleased]

### Added

- 插件清单 `windowSize` 新增语义体量档位（`compact` / `standard` / `wide` / `large`）与最小/最大尺寸提示，并兼容旧版固定宽高声明

### Changed

- 主搜索默认只匹配应用和插件入口。开启扩展搜索后可恢复动态建议和最近使用的匹配项。

- 窗口几何与可见性桥接统一透传壳层裁决后的宿主档位与插件默认/生效尺寸，移除旧版硬编码高度上限

## [0.1.17] - 2026-12-17

### Added

- **kernel,ui**: 升级 12 小时全通道后台更新检测与三层联动提醒

### Fixed

- **ui,shell**: 优化液态玻璃表面同步与输入框点击展开态布局

## [0.1.16] - 2026-12-16

### Changed

- 插件页保活（keepAlive）：仅 view 命令可声明，离开或隐藏后保留 iframe 与会话，窗口隐藏 2 分钟内再次唤出直接恢复；同步新增 SDK onViewVisibility 与宿主主题同步事件。

## [0.1.15] - 2026-12-03

### Changed

- 插件页窗口：清单 windowSize 预设尺寸、显式保存/恢复、独立窗口（原生标题栏，关窗即结束会话）

## [0.1.14] - 2026-12-03

### Changed

- 新增 window.setResizable 转发；移除宿主窗口跨重启的 window.restoreBounds。
- config.pinnedShortcuts 上限收到 4，且只在没有任何固定项时作为圆钮的回退来源。

## [0.1.13] - 2026-12-02

### Changed

- 新增 pinnedShortcuts 配置、window.setShadow 转发与 64px 折叠高度；配合 App 0.1.20 的 Spotlight 折叠搜索行。

## [0.1.11] - 2026-11-27

### Added

- **shell**: 新增原生文件选择原语（dialog.pick）

## [0.1.10] - 2026-11-02

### Changed

- 内核更新源新增 npm/npmmirror（签名索引），国内更新优先走 npm；移除 Gitee 镜像

## [0.1.9] - 2026-11-02

### Added

- 新增桥方法 `ctx.window.startDrag`：插件页可在自己的标题栏 `mousedown` 时请求拖动窗口；宿主发起后立即回执，不受 macOS 拖动阻塞影响。
