# Changelog — keepass

本文件由 `pnpm ship` 维护，格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)。

## [0.1.0] - 2026-11-27

### Added

- 首个版本：解锁本地 KeePass 密码库（KDBX 3.1 / 4.x），分组树、条目搜索与详情。
- 复制用户名 / 密码 / 网址，TOTP 验证码，密码生成器。
- 新建、编辑、删除条目与分组（删除进回收站），修改后自动保存。
- 写盘前 `.bak` 备份、外部修改检测、原子写入；闲置自动锁定与剪贴板定时清空。
