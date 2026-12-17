# Chassis 插件演进路线图（ROADMAP）

> 状态：规划中（仅作方向与优先级约定，具体规格与接口在开工前按 `docs/plugin-spec.md` 落文档）
> 来源：结合 Chassis 架构定位与 [`t8y2/unihub`](https://github.com/t8y2/unihub) / [`t8y2/unihub-plugins`](https://github.com/t8y2/unihub-plugins) 工具集对比调研整理。

---

## 演进原则

1. **底座零能力，插件职责单一**：不引入 40+ 工具大杂烩，每个插件聚焦一个明确场景。
2. **放大 Chassis 原生优势**：优先用 **启动台贡献型命令（`contributes: true`）** 实现「输入即出结果」，重计算与本地文件批处理落到 **Rust `script` 子进程**（遵循运行时零 Node 约束）。
3. **控制出厂包体积**：重依赖或小众场景优先作为后续插件商店的可选插件，不盲目塞入出厂 bundle。
4. **规范先行**：新插件开工前先对照 [`docs/plugin-spec.md`](docs/plugin-spec.md)、[`docs/plugin-dev-guide.md`](docs/plugin-dev-guide.md) 与 [`docs/design.md`](docs/design.md) 完成设计，不复用仅限 Chromium 的 Web API（如 macOS WKWebView 不支持的 `EyeDropper`）。

---

## 一、规划新增插件

### P0 · 高频轻量化工具（优先落地）

| 插件 id（暂定） | 名称 | 形态 | 核心能力 | Chassis 差异化切入点 |
|---|---|---|---|---|
| `timestamp-tools` | 时间戳与时区转换 | `view` + `script`（贡献型） | 秒 / 毫秒 / 纳秒与日期互转、多时区对照、时间段加减 | 启动台输入时间戳、`now` 或日期字符串直接出结果并回车复制 |
| `data-converter` | 配置与数据格式互转 | `view` | JSON / YAML / TOML / XML 四者双向实时互转、校验与缩进控制 | 与现有 `json-tools` 互补，覆盖 `Cargo.toml` / K8s YAML / XML 场景 |
| `color-picker` | 屏幕取色与色值转换 | `view` + `script` | 屏幕吸管取色、HEX / RGB / HSL / HSV / OKLCH 互转、取色历史与对比度速查 | **必须做原生取色适配**（macOS `NSColorSampler` 或区域像素采样；Windows 可用 Win32 / WebView2），并支持启动台输入色值直出转换 |

### P1 · 发挥 Rust 原生优势的媒体与文档工具

| 插件 id（暂定） | 名称 | 形态 | 核心能力 | Chassis 差异化切入点 |
|---|---|---|---|---|
| `image-compressor` | 图片压缩与格式转换 | `view` + Rust `script` | 批量压缩、JPG / PNG / WebP 互转、尺寸调整、EXIF 清理、体积对比 | 通过 `dialog.pick` / `dialog.save` + Rust 多核编解码替代浏览器 Canvas，大图批处理不卡顿 |
| `pdf-tools` | 本地 PDF 工具箱 | `view`（按需补 `script`） | 多 PDF 合并、页面拖拽排序、拆分与旋转 | 纯本地离线处理，无云端隐私泄露风险 |

### P2 · 按需推进与商店可选插件

| 插件 id（暂定） | 名称 | 定位 | 核心能力与说明 |
|---|---|---|---|
| `curl-converter` | Curl 命令转换 | 出厂或可选插件 | 从单一 `Shell -> Windows cmd curl` 扩展为多目标互转（Shell ↔ Windows cmd / PowerShell / `fetch` / Rust `reqwest`） |
| `code-formatter` | 轻量代码格式化 | 可选插件 | 合并 HTML / CSS / JS 等常见片段格式化与压缩，不拆成多个碎片插件 |
| `excalidraw` | Excalidraw 离线白板 | **商店可选插件** | 内嵌离线白板并结合独立窗口、`keepAlive` 与本地存取；因依赖体积较大，不建议打入默认出厂包 |

---

## 二、现有出厂插件的增强项（避免重复造轮子）

Chassis 现有出厂插件已覆盖密码库（`keepass`）、2FA（`totp`）、端口与进程（`process-manager`）、文本比对（`text-diff`）、笔记（`markdown-notes`）、待办（`todo`）、计算稿纸（`calc-pad`）、JSON 工具箱（`json-tools`）、Base64 工具箱（`base64-tools`）与剪贴板历史（`clipboard-history`），**不再另起重复插件**，转为针对性补强：

- **`clipboard-history` 跨平台补齐**：当前仅支持 Windows（`platforms: ["windows"]`），后续优先补齐 macOS 剪贴板监听与记录能力。
- **`markdown-notes` 渲染增强**：按需补充 KaTeX 数学公式与 Mermaid 图表预览能力。
- **`base64-tools` JWT 能力补齐**：已在内部集成 JWT 解析，按需补充 HS256 / HS384 / HS512 验签与签发能力，不单拆 `jwt-tool`。

---

## 三、明确不做（Non-goals）

- **不整体移植大杂烩式工具合集**（如 Ctool 的 40+ 工具单页集成）：打包体积大且与 Chassis 单插件克制定位冲突；如其中某项确属高频刚需（例如正则测试、独立二维码工具），按单插件模式单独评估立项。
