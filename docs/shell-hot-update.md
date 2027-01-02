# 应用（壳）自更新 · 集成说明（v0.1.0）

> 状态：**已实现**（2026-09-19）｜机制版本 **0.1.0**（`SHELL_HOT_VERSION`，随索引发布）
> 相关：`docs/kernel-hot-update.md`（内核通道，与本通道同构）｜`docs/permissions.md`（签名与 TCC）

壳（`Chassis.app`）是**唯一不能由内核替换的一层** —— 它就是应用本体。这条通道让它在
GitHub Action 发版后**自动检查并提示新版本**（托盘常驻「检查更新…」入口 +「关于」页更新卡片）；
下载 / 替换 / 重启只在用户确认后发生（**更新绝不自动执行**）。

---

## 1. 通道与产物

第四个独立通道（与另外三条互不顶替）：

| 通道 | tag | 产物 | 谁在用 |
|---|---|---|---|
| App 换包（给人） | `v*` | `Chassis-macos-arm64.zip` | 新机器安装 / 手动换包 |
| 插件 | `plugins-latest` | `registry.json` + 插件 zip | 「更新」页 → 插件 |
| 内核 | `kernel-latest` | `kernel-registry.json` + 内核 zip | 「更新」页 → 内核 |
| **应用（壳）** | **`app-latest`** | **`app-registry.json` + `Chassis-<版本>-<平台>-<架构>.zip`** | **自动检查 → 托盘「检查更新…」/「关于」页提示 → 「更新」页 → 应用** |

> 三条固定 tag 通道（`app-latest` / `kernel-latest` / `plugins-latest`）发布时只保留索引指向的资产，
> 规则见 [`release-channels.md`](release-channels.md) §5。
> `internal-store` 优先读 npm 的签名索引（npmmirror），失败再回落固定 tag 直链，见 `release-channels.md` §7。

索引（schema 1）与内核那份同形：

```json
{
  "schema": 1,
  "app": {
    "version": "0.1.1",
    "shellHotVersion": "0.1.0",
    "minShellHotVersion": "0.1.0",
    "notes": "…",
    "assets": [
      { "platforms": ["macos"], "arch": ["arm64"], "url": "…", "sha256": "…", "bytes": 123 },
      { "platforms": ["windows"], "arch": ["x64"], "url": "…", "sha256": "…", "bytes": 456 }
    ]
  }
}
```

- 更新包（两种形态，由 `pack-app.mjs` 按平台产出）：
  - macOS：完整 `.app` 的 zip（解压结构 `Chassis.app/Contents/…`），`ditto --keepParent` 打的，保留 unix 权限位；
  - Windows：绿色版目录的 zip（解压结构 = `Chassis.exe` + `resources/`，与 `pnpm app:win` 同源，
    由 `pack-win.mjs` 打的）。

**两种安装形态（其余机制完全共用）**：

| 形态 | 安装位置 | 候选包结构 | helper | 替换动作 |
|---|---|---|---|---|
| macOS | `X.app`（`/Applications/Chassis.app`） | `Contents/MacOS/launcher-shell` + `Info.plist` | `swap.sh`（`/bin/sh`） | 同卷 rename 整个 bundle |
| Windows | 绿色版目录（`Chassis.exe` + `resources/`） | 同左（zip 根就是该目录） | `swap.ps1`（PowerShell 5.1，脚本带 BOM） | 同卷暂存，优先整目录换位，根目录占用时交换受管组件 |

两端的共同硬前提：**替换必须发生在进程完全退出之后**（Windows 连运行中的 exe 与它所在目录都锁）。

Windows 等旧进程退出后，以安装目录的父目录为工作目录。同卷暂存完整候选，保留卸载器及非应用文件。根目录被占用时仅交换主程序、资源目录、图标，按逆序撤销未完成操作，恢复也支持根目录占用。失败时不删除唯一备份。台账绑定安装路径、目标版本和本次更新。更新中心的预期版本必须与候选自检一致；重启后用启动进程、实际版本、安装路径及内核就绪回执确认，禁止仅凭同名进程判断成功。下载、安装或回滚失败要显示原因和恢复指引，日志保留在 hot/shell/swap.log。

应用下载按签名索引及摘要校验，镜像未同步时补试 npm 官方对应包，失败可切换到 GitHub 等允许的候选源。总下载时间受宿主调用预算约束，错误说明应区分网络与校验失败。

## 2. 端到端链路

```
app-release.yml（CI 双平台：macos = build-all → pack-local-app（**签名**）→ pack-app；windows = pack-win → pack-app --platform windows → 发 app-latest）
        ▼
内核守护（启动 90s 后按 12h 周期判定）：并行编排 exec.run('internal-store', update, check-app / check-kernel / check) → 写 update-state.json + 广播 update/summary
        ▼ 有新版
展开态底栏左侧轻胶囊 / 托盘「发现 N 项更新…」/ 设置侧栏徽标（只检查，不自动下载）
        ▼ 用户确认后触发
   download-app（下载 → sha256 → 解压 → 结构校验）→ applyShellUpdate → shell.applyUpdate（原语）
        ▼
壳：候选包自检（--hot-probe）→ 写台账 pending.json → 生成 helper → 退出（连带停掉内核）
        ▼
helper（脱离壳进程树：macOS /bin/sh、Windows PowerShell）：等壳退出 → 备份旧安装 → 落新包 → 重新启动
        ▼
新壳启动：boot_guard 记 attempts → 走到「内核就绪」⇒ mark_boot_success
        ▼ 连续两次没走到就绪
   boot_guard 交 helper restore：备份换回 → 重新 open（下次启动即回到旧版本）
```

## 3. 分工（谁做什么，不越界）

| 环节 | 归谁 | 落点 |
|---|---|---|
| 检查 / 下载 / 解压 | 内核 → `internal-store` 的 `update` 命令（同一套代理降级 / 域名白名单 / sha256） | `plugins/internal-store/src/bin/update.rs`（`check-app` / `download-app`） |
| 检查与提示 | 内核守护（`spawn_app_update_check`）：启动 90s 后核对 `<dataRoot>/hot/update-state.json`，之后**每 12h** 联合检查应用 / 内核 / 出厂插件三条通道，只检查并缓存摘要（广播 `update/summary`）；展开态底栏左侧轻胶囊（折叠态零红点，可按版本签名忽略）、托盘第一项常驻汇总入口（`handle_tray_menu("app-update")`）、设置侧栏徽标与「关于与更新」卡片三处联动 | `apps/kernel/src/kernel.rs`、`apps/launcher-ui/src/App.vue` |
| 候选包校验 / 台账 / 替换 / 重启 | 壳（**用户确认后**才走到这里） | `apps/shell/src/update.rs` |
| 界面（提示 + 统一更新中心） | 设置「关于与更新」页（自动检查开关 + 三通道摘要 + 一键跳转更新中心）与更新中心（`internal-store:updates`，顶部状态英雄卡 + 自动检查开关 + 底座与内核双列卡 + 出厂插件紧凑网格，检查与更新完成后同步回写内核缓存） | `plugins/internal-settings/src/view/main.ts`、`plugins/internal-store/src/App.vue` |

自动检查可在设置「关于与更新」页、更新中心或 `config.json` 用 `autoUpdateCheck: false` 关掉（≤0.1.3 的旧键 `autoUpdateApp` 兼容）；
关掉后仍可在「关于与更新」页 / 更新中心手动检查。**更新（下载 / 替换 / 重启）只在用户确认后执行。**

## 4. 三重保险（失败不会让应用消失）

1. **候选包自检**（壳，`--hot-probe`）：结构 → `Info.plist` 版本与二进制自报版本**一致** → 自检能跑通；
   任一不过直接拒绝，当前安装一动不动。
2. **重启确认**：macOS 仍用 8 秒启动检查。Windows 在退出前、同卷暂存后和安装后核对版本及必要资源（内核、启动台、非空插件清单和入口）。重启后最长等待 35 秒，确认进程 ID、安装路径、版本、更新请求时间与内核就绪回执匹配；提前退出或未确认则撤销。
3. **启动守卫**（`boot_guard`）：新版本启动时台账 attempts+1，连续两次没走到「内核就绪」⇒ 交 helper
   换回备份并重启；走到就绪则清台账。台账带**版本校验**（对不上即视为过期台账丢弃），且**只在打包态生效**
   （开发态与 `/Applications` 那份共用数据目录，dev 跑一遍绝不能去回滚生产安装）。

如果文件被持续独占，连撤销操作也无法完成，则保留备份并在日志中说明手工恢复路径。

## 5. 签名是硬前提

macOS 的 TCC 授权按代码签名身份记账，原因与导出步骤见 [`permissions.md`](permissions.md) §1。
CI 须配置 `MACOS_SIGN_P12` 与 `MACOS_SIGN_P12_PASSWORD`（由 `node scripts/export-signing-cert.mjs` 导出），日志应打印 `Authority=Chassis Local Signing`；缺失时回落 ad-hoc 并打 warning。

## 6. 数据布局

```
<dataRoot>/hot/shell/
├── pending.json    # 待验证台账（from/to/target/backup/attempts）
├── swap.sh         # macOS helper（由壳生成，唯一能在壳退出后动手的角色）
├── swap.ps1        # Windows helper（同上；脚本带 UTF-8 BOM，PS 5.1 才按 UTF-8 读）
├── ready.json      # Windows 本次启动回执
├── failure.txt     # 上次失败原因，供更新中心显示
├── failure-notified.txt # 已通知过的错误
└── swap.log        # 每次替换 / 回滚一行（排障入口）
```

备份落在安装位置旁边（失败时被换回来）：macOS `/Applications/Chassis.app.chassis-backup`、
Windows `<安装目录>.chassis-backup`（与安装目录同卷 ⇒ rename 即完成备份）。

### Windows 离线替换验收

在 Windows x64 的项目根执行 `pnpm win:update-test`。开发依赖、Cargo 包准备好后，测试不依赖线上发布。脚本用当前源码生成两份同版本的独立安装目录，用不同标记辨认旧包和候选包。目录均位于 `.dev-data/windows` 下本次新建的测试目录，不能传入现有安装路径。

1. 自检测试壳和候选包。仅在内核报告的数据根及壳报告的安装目录均匹配时，调用管理面的 `applyShellUpdate`。
2. 核对原生 PowerShell 替换、旧目录备份、候选启动标记、内核就绪与待验证台账清理。其他正在运行的同名进程不计为成功。
3. 在测试目录内模拟已有一次未就绪记录，重启触发第二次启动保护，核对旧包恢复及内核重新就绪。测试数据与日志保留用于排查。
4. 持续占用安装目录，再锁定图标文件，分别验证组件替换与中途失败撤销。用测试专用候选程序模拟安装后版本不符、启动即退出。每轮都检查卸载器、用户文件和实际运行版本。

范围从本地候选包校验开始，不改变任何生产校验，不测试远端索引、版本发布、下载或签名服务。

### Windows 本机部署

Windows 更新助手以 `<dataRoot>/hot/shell` 为工作目录。即使启动台从安装目录启动，助手也不能继承该目录，否则 PowerShell 在整个重试期间都占用要移动的目录。隔离测试从安装目录启动以覆盖此场景。旧版遇到目录占用并恢复原版本时，先从托盘退出旧版，再重新执行本机部署命令。

`pnpm win:deploy` 使用当前用户的 NSIS 安装位置。检查本地包与版本、安装目录和运行中实例的数据目录；未运行时先启动已安装的 Chassis。由已安装的壳按正常自更新流程验证候选、备份、替换和重启。保留卸载程序和旧备份，不按进程名批量退出。更新前应保存工作；调试版无需退出。

- 默认构建后部署。`--skip-build` 仅用于已经构建且核对过的本地包。禁止降级和覆盖未完成的更新。同版本部署也要刷新外置内核与 UI，并核对安装后的文件和就绪状态。
- `--migrate-local` 只合并调试版应用启动器 `local-launch-v1` 中的手工启动项；按 Windows 路径去重，已有项、开关和排除记录优先，保留调试版原件。先备份目标插件存储，再经正式版插件会话保存，核对读取结果与磁盘，不复制调试版应用索引、密钥和其他插件数据。
- 本机部署不推送 Git、不发布 Release。发布操作仍走 `pnpm ship app`，两者独立。

## 7. 发版与客户端交互

版本唯一真源与发版命令见 [`release-channels.md`](release-channels.md) §2 / §6（日常使用 `pnpm ship app`；需传自定义 `notes` 或 `min_shell_hot_version` 时运行 `gh workflow run app-release.yml --ref main -f notes="…"`）。

客户端会在下一次守护轮次（启动 90s 后 / 每 6h）**检查**，新版本在托盘菜单（「检查更新…」→
「发现新版本 vX.Y.Z · 打开更新页…」）与「关于」页提示；下载 / 替换 / 重启只在用户在**更新页**或
「关于」页确认后发生（托盘只负责把用户送到更新页）。

> 管理面两个页面（`internal-store` 的更新页、`internal-settings` 的设置 / 插件管理）在清单里声明
> `hidden`：首页与搜索都不出现它们，固定入口是托盘（「检查更新…」「设置…」「插件管理…」）/ 搜索栏齿轮 / `⌘,`。

## 8. 有意不做

- **自动应用更新**：更新只**检查 + 提示**（托盘常驻入口 / 「关于」页），下载 / 替换 / 重启一律等用户确认 ——
  不做静默下载与无人值守替换（更新时机由用户自己决定）。
- **Windows 系统级安装**：目前仅提供 NSIS 按用户安装版和绿色 ZIP，不提供机器级安装包。
- **Windows 的 Authenticode 签名**：替换不涉及签名身份（不像 macOS 的 TCC 按签名记账），暂不接。
- **增量包 / dmg / 公证**：整包替换足够（17 MB 级），公证与分发面的事随 `v*` 通道另议。
- **多版本回退选择**：自动恢复只使用本次备份。Windows 遇到已有备份时将其另存，不覆盖历史备份。
- **壳内网络栈**：检查 / 下载仍在插件侧（`internal-store`），壳只做「校验 + 替换 + 重启」——
  壳要在内核起不来时也能更新自己，所以这条链路不依赖内核，但也不重复造一套网络代码。
