# 双重验证器（totp）样式审计

对象：`plugins/totp/src/`（App.vue 961 行 + 3 个对话框 + app.css）。
入口：启动台搜索「验证器」→ 命令结果「双重验证码」。截图数据：`/tmp/chassis-totp-shots/data` 里的 5 个演示账户（GitHub / Google / 公司 VPN / 支付 / 备份卡），**没有使用任何真实密钥**。

## 1. 命中盘点（改前）

| 类型 | 次数 | 说明 |
|---|---|---|
| `text-[11px]` | 2 | 顶栏计数、导入页 rawText |
| `text-[11.5px]` | 25 | 元信息、表单标签、提示、chip 覆盖 |
| `text-[12.5px]` | 12 | 导入页工具条、设置分组标题 |
| `text-[13px]` | 8 | 页标题、账户名、解锁标题 |
| `min-w-[120px]` | 1 | 搜索框最小宽 |
| `w-[330px]` | 1 | 解锁卡片 |
| R2 合计 | **48** | 47 字号 + 2 尺寸（`!text-[11.5px]` 计入字号） |
| R1 | 4 | 头像白字 + 三层阴影；另有一处动态 hsl 底色 |
| R3 | 0 | 圆角都在白名单内 |

单文件：ImportDialog 16、SettingsDialog 12、App.vue 10、AccountDialog 10。

## 2. 结构性问题

1. **七档字号**：10（环内秒数）/ 11 / 11.5 / 12（共享按钮）/ 12.5 / 13 / 14 / 22（验证码）。插件自己写 11–13 四档，共享控件又叠 12 与 11。
2. **共享控件字号未并档**：`.launcher-btn` 12px、`.launcher-chip` 11px，与页面 11.5 / 12.5 / 13 不一致。
3. **10 处 `.5` 间距**：`gap-2.5` 2、`gap-1.5` 2、`py-1.5` 2、`px-2.5`、`px-1.5`、`mt-0.5`。
4. **R1 散落**：头像的 `#fff` 与三层 rgba 阴影写在规则里；动态色相用 hsl(hash …) 拼在 TS 里。
5. **焦点不可见**：`theme.css` 关掉 button outline，插件没补 `focus-visible`。
6. **任意尺寸**：搜索框 `min-w-[120px]`、解锁卡 `w-[330px]`。

## 3. 收口规则

| 原值 | 新值 | 依据 |
|---|---|---|
| 11 / 11.5 | `text-caption` 11.5 | 元信息一档 |
| 12.5 | `text-ui` 12.5 | 控件 / 工具条 |
| 13 | `text-body` 13 | 标题、账户名 |
| 120 / 330px | `min-w-30` / `w-82` | 120 / 328px（4px 刻度，330 就近 −2） |
| `.launcher-btn` / `.launcher-chip` | 12.5 / 11.5 | 与 keepass / host-manager 同一桥接 |
| `.5` 间距 | 8 / 12 | `gap-2/3`、`px-3`、`py-2`、`mt-1` |
| 头像色相 | `--avatar-hue` 注入 + `--avatar-bg` 令牌 | 色相仍由服务名散列，视觉不变 |
| 头像白字 / 阴影 | `--avatar-ink/ring/shade/drop` | 令牌定义不算使用处 |

组件例外：环内秒数 10px（26px 圆环的刻度）、快捷键帽 11px（共享 `.launcher-kbd`）、头像 14px、验证码 22px。

共享/局部样式：
- `app.css` 顶部补 `button:focus-visible` 2px accent 环。
- `.launcher-btn` = `--launcher-text-ui`、`.launcher-chip` = `--launcher-text-caption`。
- 头像规则内声明 `--avatar-*` 令牌并改用 `var()`；`App.vue` 只返回 `--avatar-hue`。

## 4. 结果

- totp：R2 48 → **0**，R1 4 → **0**；R3 仍 0；模板/CSS 里 `text-[…]` / `w-[…]` / `.5` 间距为 0。
- allowlist：293 → **241**（−52 / +0），目标页 0。
- 截图：`design/shots/{light,dark}-totp-main-{before,after}.png`。
- 未覆盖：添加/导入/设置对话框、解锁页、搜索过滤与空态；只做编译与静态替换。
