# 进程与端口（process-manager）样式审计

对象：`plugins/process-manager/src/`（App.vue + DetailDialog / KillDialog + app.css）。
入口：启动台搜索「进程与端口」。**进程名 / 用户 / 路径属本机隐私，本轮不生成列表截图**；验证靠编译与静态替换。

## 1. 命中盘点（改前）

| 类型 | 次数 |
|---|---|
| `text-[11px]` | 4（表头、自身徽标） |
| `text-[11.5px]` | 14 |
| `text-[12.5px]` | 9 |
| `text-[13px]` | 1 |
| R2 合计 | **28** |
| R1 / R3 | 0 / 0 |

## 2. 收口规则

| 原值 | 新值 |
|---|---|
| 13 | `text-body` |
| 12.5 | `text-ui` |
| 11 / 11.5 | `text-caption` |
| `.5` 间距（36 处） | `gap-1/2`、`py-1/2`、`px-2`、`p-3`、`mt-1`、`gap-y-2` |

共享/局部样式：`app.css` 补 `button:focus-visible`；`.launcher-btn`=12.5、`.launcher-chip`=11.5。

## 3. 结果

- R2 28 → **0**；R1/R3 维持 0；模板无任意值与 `.5` 间距。
- allowlist：241 → **213**（−28 / +0）。
- 未覆盖：进程/端口列表真实数据（隐私）、详情/终止对话框；只做编译与静态替换。
