# Changelog — ocr

本文件由 `pnpm ship` 维护，格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)。

## [Unreleased]

### Changed

- 主搜索主动选择「图片识字」时直接处理剪贴板图片，仍需剪贴板读取授权。
- 减少图片预览和识别结果区域的多层边框，用浅色背景区分编辑区和操作区。

### Fixed

- 改善 Windows 中英文混排识别，减少数字、小数点和 IP 地址被错误拆分的情况。

## [0.1.0] - 2026-12-28

### Added

- 初始版本：本地离线 OCR（macOS Vision Framework / Windows WinRT `Windows.Media.Ocr`），支持截图识字、选择图片识字、剪贴板图片识字
- 结果可编辑、复制与重新识别；支持语言选择、语言包/权限/引擎缺失的明确引导
- 历史默认关闭，可选明文保存到本机插件数据目录，并支持清空与临时图片清理
