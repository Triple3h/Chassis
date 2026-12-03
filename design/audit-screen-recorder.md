# 录屏助手（screen-recorder）样式审计

对象：`plugins/screen-recorder/src/App.vue`（25 处 R2）+ app.css。
入口：启动台搜索「录屏」→「录屏助手」。截图数据根指向空目录，**无本机录制文件**。

## 1. 命中盘点（改前）

| 类型 | 次数 |
|---|---|
| `text-[11px]` | 9 |
| `text-[11.5px]` | 12 |
| `text-[12.5px]` | 6 |
| `text-[13px]` | 1 |
| `w-[104/124/190px]` | 3 |
| R2 合计 | **25** |
| R1 / R3 | 0 / 0 |

## 2. 收口规则

- 字号：13→`text-body`，12.5→`text-ui`，11/11.5→`text-caption`。
- 尺寸：104/124/190 → `w-26` / `w-31` / `w-48`（104/124/192，原 190 就近 +2）。
- 间距：`gap-1.5→2`、`gap-0.5→1`、`mt-0.5→1`、`mt-1.5→2`、`mb-1.5→2`、`py-1.5→2`。
- `app.css` 补 `button:focus-visible`；`.launcher-btn`=12.5、`.launcher-chip`=11.5。

## 3. 结果

- R2 25 → **0**；allowlist 213 → **188**（−25 / +0）。
- 截图：`design/shots/{light,dark}-screen-recorder-main-{before,after}.png`；实测字号 11.5/11/12.5/12/13 → 11.5/11/12.5/13。
- 未覆盖：录制中 / 交互式选区 / 环境异常态；对话框无。
