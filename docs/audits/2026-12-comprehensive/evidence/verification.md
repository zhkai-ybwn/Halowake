# 验证记录与复测方法

[返回总览](../00-summary.md) · [审计清单](findings.csv) · [性能章节](../04-performance.md) · [发布章节](../07-release.md)

## 1.7.0 提交前复核 · 2026-12-30

[版本说明](../../../releases/v1.7.0.md)已备妥。本轮仅准备代码提交，未创建版本标签或发布安装包。

- **依赖复核**　按上一版[输入摘要](second-batch-inputs.json)逐项核对。除应用版本变化外，Rust 将原有的 `memchr 2.8.4` 列为直接依赖，并调整该库的开发构建优化等级。Windows x64、Linux x64、Mac Intel 和 Mac ARM 的常规依赖分别为 331、387、333、333 项，与[已审组件](second-batch-components.csv)的名称和版本逐项一致。更新两份依赖声明及两份锁文件的摘要，未变更 76 组公告的处置与期限。`verify-release.py review` 通过，最早复查截止日仍为 2027-01-09。
- **构建与分发**　隔离副本使用 Windows x64、Node 24.22.3、Rust 1.90.0。生产构建、资源增长检查、分发检查及编译后的离线许可嵌入测试均通过。Windows 清单含 416 个组件，来源、完整性摘要、许可选择和声明正文编号与审计记录一致。Vite 仍提示部分分块超过 500 kB。
- **回归与范围**　前端 237 项、Rust 222 项库测试和 18 项集成测试通过。沿用隔离用户目录、4 个 Rust 测试线程，排除两项依赖真实数据库的评测，两个性能基准默认忽略。类型检查、ESLint、Stylelint 通过，Rust 质量基线无新增问题。由当前模型自查，未执行桌面交互、跨平台打包、签名或升级安装。

<a id="batch4-p3"></a>

## 第四批 P3 · A04 与 B05 · 2026-12-28

按[整改顺序](../08-remediation.md)只处理 A04、B05。**常规回归 472 项通过，0 失败**，较[第四批 P2](#batch4-p2)新增 11 项。另有生产资源嵌入检查 1 项通过。负向测试的预期拒绝、定向重跑与重复构建不计入常规回归数。

Windows 11 x64，Halowake 1.6.3，`main` 的 `ae9b954` 叠加既有本地改动。由当前模型自查，与本批开始时的文件哈希、清单和仓库状态比对。只改两项检查所需的脚本、基线、CI、既有回归文件和审计文档。未改应用业务代码、依赖、锁文件或发布流程，未提交或发布。

<a id="p4-a04"></a>

### A04 · 新增 Rust 问题检查

[检查脚本](../../../../scripts/check-rust-quality.py) · [本批基线](../../../../scripts/baselines/rust-quality.json) · [检查方法](../05-architecture.md#a04)

固定宿主 `x86_64-pc-windows-msvc`、Rust 1.90.0、Clippy 0.1.90、rustfmt 1.8.0-stable。CI 在完成锁定依赖的原生构建和测试后安装同工具链组件，执行 `python -X utf8 scripts/check-rust-quality.py`。本地复验也使用这条命令，需要已缓存的锁定依赖。

| 检查 | 输入和结果 |
|---|---|
| 实际项目 | `cargo clippy --locked --offline --manifest-path src-tauri/Cargo.toml --all-targets --message-format=json` 返回 46 条带主定位的警告，项目调用点去重后为 11 个文件 27 处。`cargo fmt --manifest-path src-tauri/Cargo.toml --check -- --color never` 返回 1，58 个文件有 1,070 个历史差异区块。对比本批起点，两类均无新增 |
| 独立样例 | 先在最小 Rust 库上建立零告警、零差异基线，再加入未使用变量和不规范的空格。检查返回 1，同时定位到 `src/lib.rs` 第 1 行的 `unused_variables` 和格式差异 |
| 四项回归 | 覆盖多目标重复报告、行号移动、问题消失、宏展开路径、等量替换、重复次数增加、工具链不匹配和不完整诊断。安装路径不同的同一宏调用归入项目文件，不记录本机工具目录 |

**复验过程**　最初在临时项目副本注入负向样本时，编译器报告副本不是有效 UTF-8。原文件哈希未变。改用独立最小库验证拦截逻辑，并使脚本输出编译错误。重新逐文件核对项目副本后再执行生产嵌入检查。没有将编译失败计为成功拦截。

**基线维护**　初审和本批起点相隔多轮业务修改，初审 789 个区块仅供追溯。检查不会自动刷新基线。清理存量或更换工具链后，可在独立变更中运行 `python -X utf8 scripts/check-rust-quality.py --write-baseline`，核对增删内容，并用默认命令再次验证。

<a id="p4-b05"></a>

### B05 · 构建资源与 10% 阈值

[分阶段结果表](../04-performance.md#b05) · [构建检查](../../../../scripts/check-frontend-performance.mjs) · [16 项字节基线](../../../../scripts/baselines/frontend-resources.json)

在 Windows x64、Node.js 24.22.3、Vite 7.3.6 和当前锁文件下，先构建带清单的生产资源，再以相同输入复建。CI 在 Windows 的 Node.js 24.22.3 任务上执行资源比较。默认命令只读基线。

| 检查 | 结果 |
|---|---|
| 正常构建 | `npm run build -- --manifest --outDir <临时目录>/dist`、`node scripts/check-frontend-performance.mjs <临时目录>/dist` 和 `node scripts/check-distribution.mjs <临时目录>/dist` 通过。保留 128 个 Solar 图标、1 个 MDI 图标和 416 个组件声明。三个超过 500 kB 的 JS 块仍有构建提示 |
| 独立测量构建 | `node scripts/check-frontend-performance.mjs --build` 通过。原始字节和 gzip 共 16 项与基线一致。87 个 JS 文件、17 个 CSS 文件、入口 HTML 及两个 JSON 清单与正常构建逐字节一致。仅测量目录增加 `measure.html` 和 `measure-interactions.mjs` |
| 超限样例 | 在一次性构建副本的 DevDock 块中加入 8,255 字节，单项 `devdockJsBytes` 从 82,542 增到 90,797，检查返回 1。自动化另验 9.9% 允许、正好 10% 拒绝，以及其他指标下降不能抵消该项增长 |
| 七项回归 | 验证共享文件去重、缺失依赖、错误提前加载、逐项阈值、仅允许固定样例、图表就绪条件、交互状态和同环境五轮中位数。使用单元测试的模拟 DOM，未将其中的用时计入页面记录 |

达到阈值时先查看失败指标对应的文件列表，核对路由边界、压缩前后和依赖变化。只有在分析增长来源并接受取舍后，才用 `node scripts/check-frontend-performance.mjs <构建目录> --write-baseline` 另行更新资源基线。当前生产资源没有触及增长阈值。

<a id="p4-timing"></a>

### B05 · 用户手测交互时间

**待测。** 按用户选择，本轮没有连接或启动浏览器，也未启动预览服务。[计时页脚本](../../../../scripts/measure-interactions.mjs)使用本地生产 JS 和 CSS，配合空项目列表与内置 `flowchart TD` 文档。它不连接原生文件系统或真实项目，不测 Rust 进程启动、真实磁盘读取、系统文件选择器和桌面 WebView 的耗时。

1. 在仓库根目录执行 `node scripts/check-frontend-performance.mjs --preview`。构建完成后手动打开[本机计时页](http://127.0.0.1:4186/measure.html)。服务仅监听本机，端口占用时退出。普通首页不带测量控件。
2. 固定机器、浏览器版本、窗口尺寸、缩放与缓存条件，页面保持前台。建议在开始前打开开发者工具并固定其位置，保持禁用缓存，第一轮与后四轮条件一致。
3. 依次点击 DevDock 的“显示进程”、测量面板的“打开示例流程图”和图表内的“查看源码”。确认进程面板可展开、图表正常显示、源码可切换。点击“下一轮”，完成五次。切到后台、窗口变化或界面未在 30 秒内就绪的样本不计入。
4. 记录五次有效样本的各项中位数。第一次点击“保存本机基线”保存在当前浏览器的本机站点存储中。复测沿用同一站点和环境，增幅达到 10% 的指标会被标出。先检查加载清单和性能记录，再决定是否接受变化。完成后在终端按 `Ctrl+C` 停止服务。

| 指标 | 起点及终点 | 首组中位数 |
|---|---|---|
| 主界面就绪 | 导航起点到命令按钮可用 | 待测 |
| DevDock 就绪 | 导航起点到显示进程按钮可用 | 待测 |
| 显示进程响应 | 实际点击到进程面板展开 | 待测 |
| 首次打开流程图 | 点击示例到 SVG 插入、无图表错误且源码开关可用 | 待测 |
| 查看源码响应 | 实际点击到源码取消隐藏 | 待测 |

终点条件须连续两帧成立，点击响应从事件时间戳开始。用户阅读提示和等待点击的时间不计入响应。跨环境的结果分开保存，不用资源字节数推算时间。

### 整体验证与限制

- [既有审计回归文件](../../../../src/test/audit-evidence-baseline.test.ts)新增 11 项。`npm run test:unit` 共 21 个文件、235 项通过。`npm run lint` 的类型检查、ESLint 和 Stylelint 通过。
- `cargo test --locked --offline --manifest-path src-tauri/Cargo.toml -- --skip test_6_real_ --skip test_9_production_` 通过 237 项，含 219 项库测试及 11 + 7 项集成测试。使用隔离用户目录和本地 Git 协议，沿用上批范围，排除两项真实数据评测，另有一项性能基准默认忽略。
- 核对 139 个原生构建输入后，在隔离副本执行 `cargo test --locked --offline --manifest-path src-tauri/Cargo.toml --features tauri/custom-protocol --lib production_context_contains_offline_notices_and_manifest`，1 项通过。
- [CI 配置](../../../../.github/workflows/ci.yml)通过 actionlint 1.7.12。`python scripts/verify-release.py review` 核对 76 组分发公告，`git diff --check` 通过。未触发远程 CI，不代替跨平台、签名、平台配置及实机验收。

<a id="p4-cache"></a>

### 本批项目缓存清理

核对临时目录绝对路径并预演后，Cargo 实际清理 6,130 个文件，2,741,531,790 字节。另清理本次生成的前端构建和计时页、Vitest 与 TypeScript 缓存、原生副本和负向样例。自动审批拦截了批量递归删除，随后按构建清单、文件路径和哈希逐项核对并清理，最后确认目录已空。

删除前的逻辑文件大小合计 **2,769,042,862 字节，约 2.58 GiB**。仓库原有 `dist` 和 `src-tauri/target` 内 111 个文件的 SHA-256 未变，保留依赖、工具链、审计日志和此前的核对材料。未清理系统级缓存。后续手测将重新生成项目内 `node_modules/.tmp/halowake-performance`。

<a id="batch4-p2"></a>

## 第四批 P2 修复复验 · 2026-12-28

本轮只处理 [A03](../05-architecture.md#a03)。**常规回归 461 项通过，0 失败**，其中前端 224 项、Rust 237 项。相比[上一批](#batch3-p2)增加 14 项。另有 1 项生产资源嵌入检查通过。分步测试、失败后重跑和重复的生产检查不重复计数。A04、B05 仍为待处理的 P3。

<a id="p4-a03"></a>

### A03 · 分步拆分与行为核对

在 Windows 11 x64 的 Halowake 1.6.3 工作区，保留 `ae9b954` 之后已有的本地改动。先在拆分前跑通 90 项前端和 44 项原生对照，再补充关键场景，按[八处职责](../05-architecture.md#a03)分别调整和复测。下表中的定向检查用于定位问题。

| 对照或职责 | 本次核验的场景 | 证据 |
|---|---|---|
| F01 · 选中提交 | 目录中存在与工作区不一致的暂存版本时拒绝提交，保留 HEAD、原暂存对象与同级文件。慢钩子、并发暂存、中断前后恢复也通过 | [提交回归](../../../../src-tauri/src/git/runner.rs)定向 24 项，慢钩子另在全套执行 |
| F05、U01 · 请求失效 | 仓库 A 切到 B 再切回 A，旧生成结果不能覆盖草稿。关闭再打开端口确认框，即使进程号相同，原确认也不能执行 | [生成请求](../../../../src/views/git-assistant/__tests__/selected-commit.test.ts)和[端口确认](../../../../src/services/__tests__/report-and-log-ipc.test.ts)各增加一个场景，前端对照组 92 项通过 |
| F07 · 会话归并 | 同项目的路径别名、时区换算、时间边界和重复消息可正确处理。相同会话 ID 在不同项目或提供者间保持独立 | [会话回归](../../../../src-tauri/src/commands/codex_report.rs) 27 项通过 |
| F10 · 启动与更新 | 不同命令可独立占位。取消退出后可再次启动。更新期间，取消退出或重复停止不能绕过启动限制 | [运行时回归](../../../../src-tauri/src/commands/project_process/process_runtime.rs) 33 项通过 |
| 安装和更新事务 | 暂存缺失时恢复原内容。强制更新后保留用户备份。已在目标暂存位置的输入曾被提前清理，复现后改为仅在从其他路径搬入内容时清理旧暂存 | [技能命令回归](../../../../src-tauri/src/commands/skills.rs)最终 35 项通过 |
| 候选和分页 | 同一组目录数据按阶段、类别、允许列表筛选，核对浏览、全文和回退的顺序、命中总数、下一页标志和越界空页 | [目录仓储回归](../../../../src-tauri/src/storage/skill_registry_repository.rs) 7 项通过 |
| Markdown 图表 | 先完成深色主题的图表，再返回旧的浅色结果，旧图曾覆盖新图。现在只接受当前请求，卸载后不再写入原节点 | [阅读器](../../../../src/views/markdown-preview/__tests__/open-file.test.ts)和[渲染服务](../../../../src/services/__tests__/markdown-rendering.test.ts)共 13 项通过 |
| 技能发现检索 | 销毁 Store 后原有防抖计时器仍发请求，未完成的分页也能追加结果。修复后排队请求取消，迟到页面不能添加命中和分数 | [检索回归](../../../../src/test/audit-evidence-baseline.test.ts)新增两例，连同安装计划与更新卸载共 47 项通过 |
| 已安装技能筛选 | 同一技能由设计阶段改入测试阶段，原有缓存曾继续计入设计阶段。刷新目录后保留选项，计数、徽标与可见行使用同一目录 | [阶段与标签切换](../../../../src/test/audit-evidence-baseline.test.ts)定向 2 项通过 |

**接口和兼容性**　本批没有修改数据库结构、配置格式、Tauri 命令签名或依赖清单。旧目录请求不带修订号和技术栈也能读取，新响应可由旧字段结构反序列化。旧版活动锁可防止错误清理，新写操作锁可由旧结构读取。技能发现 Store 前后 71 个公开成员名称一致，检索调度函数仍为内部调用。上述兼容性用合成样本核对，未执行两个安装版本之间的实机升级。

### 最终验证与限制

| 检查 | 方式和结果 |
|---|---|
| 前端 | `npm run test:unit` 的 21 个文件共 224 项通过，新增 6 项。`npm run lint` 中的类型检查、ESLint 和 Stylelint 均通过 |
| Rust | `cargo test --locked --offline --manifest-path src-tauri/Cargo.toml -- --skip test_6_real_ --skip test_9_production_` 通过。库测试 219 项，集成测试 11 + 7 项，新增 8 项。排除 2 项真实目录数据评测，另有 1 项合成历史查询性能基准默认忽略 |
| 构建与分发 | 使用现有图标集执行 `node node_modules/vite/bin/vite.js build --outDir <临时目录>/dist` 和 `node scripts/check-distribution.mjs <临时目录>/dist`。416 个组件声明核对通过，声明摘要与第三批一致。保留 3 个超过 500 kB 的 JS 块提示 |
| 生产嵌入 | 逐文件核对 139 个原生输入，在与临时 `dist` 相邻的副本运行 `cargo test --locked --offline --manifest-path src-tauri/Cargo.toml --features tauri/custom-protocol --lib production_context_contains_offline_notices_and_manifest`，1 项通过 |
| 静态与文档检查 | `cargo clippy --locked --offline --manifest-path src-tauri/Cargo.toml --all-targets --message-format=json` 完成，按文件、规则、消息和主定位代码与上批比对，仍为原有 27 条。`python scripts/verify-release.py review` 核对 76 组分发公告。`git diff --check` 通过。新增或修改行中的 41 处本地引用均可解析，清单仍为 46 项，只改 A03 的“下一步” |

**复跑说明**　首次并发运行原生对照时，长耗时 Git 测试仍占用测试程序，链接报 `LNK1104`。改为串行后 5 项定向对照通过。技能事务模块接入期间有一次类型未解析，补齐模块引用后重跑通过。前端用例在隔离的 DOM 测试环境运行，图表异步顺序使用可控返回值。当前模型对照本批修改前的文件副本自查变更、接口和恢复分支。原生测试使用临时用户目录，Git 仅允许本地文件协议。未操作真实业务数据、桌面应用、浏览器或安装器，未做跨平台实机验收，未提交或发布。

<a id="batch4-cache"></a>

### 本批项目缓存清理

本次以单个临时 Cargo 目录完成测试和嵌入检查，关闭增量编译与开发、测试配置的调试信息。所有验证进程结束后，先核对绝对路径并预演，再按目录清理。按删除前的文件长度合计，构建和测试缓存、临时副本共约 **2.57 GiB**。这个数字不代表 C 盘可用空间的净变化。

| 清理对象 | 结果 |
|---|---|
| 本批临时 Cargo 目录 | 6,115 个文件，共 2,742,340,620 字节。`cargo clean` 预演和实际删除数量一致，已确认临时 `target` 不再存在 |
| 本批生产构建与原生副本 | 清理临时 `dist` 和 `src-tauri`，共 250 个文件。原生输入已先与工作区逐文件核对 |
| 前端缓存 | 清理项目 `node_modules/.vite` 下的 Vitest 结果和两份 `tsbuildinfo`，保留已安装依赖 |
| 保留项 | 仓库原有 `dist`、`Halowake.exe` 和调试符号合计 107 个文件，清理后 SHA-256 与本批开始时一致。未清理全局 Cargo、npm 缓存或以往审计记录 |

**额外保留的核对材料**　本批临时审计目录中的修改前对照副本（384 个文件，约 4.48 MiB）和空测试用户目录仍在。额外清理这两个目录时，自动审批以策略限制为由拦截了递归删除，未给出更具体的原因。这些材料未计入上面的清理量。

日常运行软件不需要这些构建缓存。清理后下次运行完整验证会重新编译，耗时和临时空间会增加。连续开发可复用一个构建目录，有空间压力时再清理。[上批占用及复用建议](#batch3-cache)

<a id="batch3-p2"></a>

## 第三批 P2 修复复验 · 2026-12-28

本次按[整改顺序](../08-remediation.md)处理 B02、B04、F08、F09、F11、F12、U03、U04。**常规回归 447 项通过，0 失败**，比第二批 P2 增加 26 项。另验生产资源嵌入 1 项通过。定向重跑和不同时区下的同一测试只计一次。第四批 A03、A04、B05 未动。

**复验环境**　Windows 11 x64，Halowake 1.6.3，`main` 基线 `ae9b954` 叠加此前未提交改动。复用单个临时 Rust 构建目录，原生测试使用隔离用户目录与合成数据。Git 测试限本机文件协议。未打开真实业务库，未启动桌面应用、浏览器或安装器，未提交或发布。由当前模型对照本轮开始时的文件副本自查，核对了改动范围、错误分支、历史兼容、清理路径和文档索引。新增或改写行中的 75 处本地引用均可解析，46 项清单仅更新本批 8 行的“下一步”字段。

| 检查 | 复验方式 | 结果 |
|---|---|---|
| 前端 | Node.js 24.22.3，npm 11.19.1，`npm run test:unit` 和 `npm run lint` | 21 个文件、218 项通过，新增 15 项。类型检查、ESLint 和 Stylelint 通过 |
| 原生与集成 | Rust 1.90.0，`cargo test --locked --offline --manifest-path src-tauri/Cargo.toml -- --skip test_6_real_ --skip test_9_production_` | 库测试 211 项，集成测试 11 + 7 项，共 229 项，新增 11 项。沿用既有边界，跳过 2 个真实数据评测和 1 个默认忽略的独立性能基准 |
| 构建与分发 | 使用现有图标集运行 `node node_modules/vite/bin/vite.js build --outDir <临时目录>/dist`，再运行 `node scripts/check-distribution.mjs <临时目录>/dist` | 生产构建通过，416 个组件声明核对通过，声明 SHA-256 为 `403894ea8dbcac95a4b7cdb0f31766846bbb832c7a00482b906ed528a852e4c4`。3 个 JS 块仍超过 500 kB，按原计划留给 B05 |
| 生产嵌入 | 在隔离副本执行 `cargo test --locked --offline --manifest-path src-tauri/Cargo.toml --features tauri/custom-protocol --lib production_context_contains_offline_notices_and_manifest` | 首次单独覆盖资源路径时未读到清单。核对 134 个原生构建输入后，按默认相邻目录 `src-tauri` 与 `dist` 重跑通过。最后一次调整草稿提醒仅改动前端。重新构建并核对清单版本、声明正文、摘要与许可标识，沿用原生嵌入通过记录 |
| 静态与材料检查 | `cargo clippy --locked --offline --manifest-path src-tauri/Cargo.toml --all-targets --message-format=json`、`python scripts/verify-release.py review`、`git diff --check` | 均通过。Clippy 沿用上一批的 27 处告警，含一处因日志容器类型变化而变更签名的既有参数数量告警。76 组公告均有处置记录 |

<a id="p3b-b02"></a>

### B02　全局热度和截断边界

[技能检索](../../../../src-tauri/src/storage/skill_registry_repository.rs)采用全局热度口径。关键词检索、空查询和回退检索均按索引中的仓库星数从高到低选取候选。阶段、类别、允许的技能集合及回退检索的子串条件在计数前生效。可翻阅上限仍是 10,000 条，读到额外一条时才提示截断。`totalMatched` 表示本次可翻阅的结果数。关键词结果同星时再按得分、名称和 ID 排序，浏览与回退以名称和 ID 保持同分稳定。

`popularity_boundaries_global_top_and_stable_pages` 用 SQLite 和 FTS 合成同一关键词、嵌套星数从 0 递增的目录。修复前恰好一万条也报告截断，超过一万时可能遗漏最高星项。修复后逐档核对首尾、下一页状态、同星偏移、两项白名单与无结果回退。下表为独立测试进程中一次调试构建的首个查询，页长 3。原审计返回 500 条的计时保留在[性能基线](../04-performance.md#b02)，两种计时不可直接比较。

| 匹配条数 | 可翻阅数 | 截断 | 首项星数 | 可翻阅末项星数 | 本次耗时 |
|---:|---:|:---:|---:|---:|---:|
| 9,999 | 9,999 | 否 | 9,998 | 0 | 70.1 ms |
| 10,000 | 10,000 | 否 | 9,999 | 0 | 68.9 ms |
| 10,001 | 10,000 | 是 | 10,000 | 1 | 66.6 ms |
| 100,000 | 10,000 | 是 | 99,999 | 90,000 | 227.1 ms |

<a id="p3b-b04"></a>

### B04　长日志、文档和安装历史

| 对象 | 本次采用的限制和超限行为 | 合成数据复验 |
|---|---|---|
| [进程日志](../../../../src-tauri/src/commands/project_process/process_runtime.rs) | 每行保留至多 8 KiB 原始前缀，继续消费至换行，显示省略标记并沿用诊断脱敏。每个进程最多保留 500 行、256 KiB，全部日志缓冲区合计 16 MiB，按文本与流名称的字节计量。淘汰和释放缓冲区时归还额度 | 4 KiB、8 KiB、8 MiB 行均能读出下一行。连续追加 600 行后仍满足字节上限并保留最后一行 |
| [Markdown 读取](../../../../src-tauri/src/commands/markdown.rs)与[渲染](../../../../src/services/markdown/markdown-service.ts) | 同时最多两个预览读取。最多取前 1 MiB，额外读 1 字节判断截断，保留原大小。超过 262,144 个 UTF-16 码元显示转义纯文本，超过 32,768 个码元的代码块跳过高亮和图表。复制限已预览内容，截断文件不从预览入口交给外部编辑器 | 4 KiB、1 MiB、8 MiB、中文边界及受保护文件标记用例通过。取消、换文档和迟到响应不会恢复旧内容 |
| [安装历史](../../../../src-tauri/src/commands/skills.rs)与[翻页](../../../../src/components/skills/installed/SkillInstallHistoryView.vue) | 数据库先筛选，按时间与 ID 排序，每页至多 50 条和 1 MiB 序列化预算。单条超限时显示跳过条数并计入已读偏移，原记录保留。支持上一页、下一页及取消 | 1,001 条等时记录、筛选、字面百分号、末页和单条 2 MiB 样本通过。整页超限仍可继续，取消后旧响应不会回填 |

**测量范围**　四个回归分别用独立的 Windows 测试进程运行，单线程，以进程峰值工作集计量。日志 26.6 MiB、Markdown 34.7 MiB、安装历史 32.6 MiB、含十万条检索的 B02 用例 42.3 MiB。峰值包括测试框架、造数和断言。16 MiB 限制仅约束留存的日志字符串。预览和历史页取消后立即停止采用旧结果，已进入原生侧的有界读取仍可能完成。窗口交互与关闭后工作集回落待[实机复验](../06-ux-compatibility.md)。

<a id="p3b-f08"></a>

### F08　草稿与复制范围

[报告视图](../../../../src/views/codex-report/CodexReportView.vue)以实际载入的起止时间、来源、项目路径集合、月份和输出语言定位草稿。[编辑器](../../../../src/views/codex-report/components/CodexReportEditor.vue)显示当前日期和来源。切换加载时暂停编辑与复制，范围变动时取消待生成的整份报告。手动修改后调整筛选会保留草稿并提示重新生成。复查曾发现分语言存稿后漏掉提示，已统一草稿查找和提醒所用的范围，并验证中英文均能提示，未编辑的语言不误报。草稿仅在当前页面会话中保留。

[组件回归](../../../../src/views/codex-report/__tests__/CodexReportView.test.ts)覆盖 A 日 → B 日 → A 日、同日切换来源、同名项目、不同月份和中英文草稿。返回原范围可恢复原稿，加载失败时清空当前复制来源。当前记录复制使用编辑内容，完整范围复制从当前纳入会话重新生成。

<a id="p3b-f09"></a>

### F09　跨月会话归属

保留按会话统计。用查询范围内的本地开始月归属，每条会话只计一次，跨月时在[输出](../../../../src/utils/codex-report.ts)标明规则和实际日期跨度。会话不会按消息拆成两个月。样本从 2026-12-31 23:55 跨至 2027-01-01 00:10，目录中仅归入 12 月，正文显示次年日期，项目只出现一次。另分别设置 `TZ=America/Los_Angeles` 和 `TZ=Pacific/Kiritimati`，核对运行时区后各复跑 5 项时间与草稿用例，均通过。

<a id="p3b-f11"></a>

### F11　同一路径与不同目录

[原生路径处理](../../../../src-tauri/src/project_path.rs)优先查询文件系统的实际目录名。[前端](../../../../src/utils/project-path.ts)保留各级目录的大小写，统一 Windows 盘符与分隔符。对不存在或暂时不可访问的路径保留拼写。历史查询先确定可能的旧路径，再按实际身份精确筛选，避免对不同目录一起执行清理。旧行保留原有字段和路径。

[存储回归](../../../../src-tauri/src/storage/history_repository.rs)验证合成的 `App` 和 `app` 独立查询、删除及清理，Windows 临时目录按实际卷行为核对别名。复查时补入旧版反斜杠路径，修复了切换到规范路径后旧历史无法查回的问题。另验 [Git 切换](../../../../src/composables/git-assistant/__tests__/useGitSnapshot.test.ts)及进程启动预留。macOS、Linux、离线网络卷与大小写敏感卷上的真实交互仍待确认。

<a id="p3b-f12"></a>

### F12　历史重跑与旧数据库

[重跑入口](../../../../src/views/devdock/DevDockView.vue)先读取同一命令 ID 当前的执行器、命令预览、目录和版本。[命令解析](../../../../src-tauri/src/commands/project_executor.rs)按实际程序、参数、目录、执行器、排序后的环境配置及适用的 package 脚本计算版本。项目子目录无 `package.json` 时在项目范围内逐级查找。历史只新增版本标识和相对工作目录，保留原有命令预览脱敏。版本用于识别配置变化，不对脚本文件内容、解释器文件或外部依赖做完整性担保。

- 版本一致时保持一键运行。旧记录无版本或当前动作有变化时展示前后信息，取消后没有启动请求。执行前若版本再次变化，返回 `PROJECT_CONFIG_CHANGED` 并停止启动。
- [数据库迁移](../../../../src-tauri/src/storage/migrations.rs)从 v11 到 v12 增加两个可空字段。隔离迁移与读写测试核对旧记录仍在、没有推定批准。原有升级备份与版本检查继续生效。若需回到旧程序，须先核对匹配版本的数据库备份并另行保留升级后的新增数据。此次未迁移用户数据库。
- [界面协议测试](../../../../src/services/__tests__/report-and-log-ipc.test.ts)覆盖变更、取消、确认与版本传递。原生测试替换同一 ID 的脚本后用旧版本启动，断言启动被拒绝且进程表为空。父目录脚本与子目录同名脚本得到不同版本。

<a id="p3b-u03"></a>

### U03　键盘与焦点

[安装位置](../../../../src/components/skills/explore/SkillInstallModal.vue)改为有组名的三个原生单选按钮，提供可见焦点和 Enter 选择。使用原生方向键、空格语义。安装进行前可用 Esc 取消，退出时恢复触发入口焦点，进度和失败区域分别使用状态与警报语义。[最近文件](../../../../src/views/markdown-preview/MarkdownPreviewView.vue)将打开和移除拆为两个同级按钮，移除按钮有包含路径的可访问名称。移除后将焦点移到相邻按钮或打开入口。

[安装弹窗用例](../../../../src/test/audit-evidence-baseline.test.ts)验证选择全局位置、取消不改偏好和焦点恢复。[最近文件用例](../../../../src/views/markdown-preview/__tests__/open-file.test.ts)验证仅移除目标且未触发读取。组件测试不能代替系统读屏、完整 Tab 顺序及原生键盘手测。

<a id="p3b-u04"></a>

### U04　危险提示、托盘和报告语言

[主窗口](../../../../src/App.vue)初始化及界面语言切换时同步[托盘标签](../../../../src-tauri/src/lib.rs)。仅主窗口可调用 `set_tray_locale`，原生侧只接受 `zh-CN` 和 `en-US`，退出项明确将停止全部进程。同步前托盘使用默认中文。数据库启动失败等早于界面初始化的原生提示仍有中文，未纳入已验证的切换结果。

[端口操作](../../../../src/views/devdock/components/DevDockPortModal.vue)确认保留进程名称和 PID，目标变化提供本地化重查提示。安装、预览、报告与模板等本次涉及的可恢复失败提供对应界面提示。报告正文默认中文，独立支持英文，切换时分别保留草稿。完整范围复制的提示词使用所选报告语言，当前记录与自定义模板按原文组合。内置模板注明面向中文输出，不改写用户内容、项目名或进程名。

词典自动核对中英文各 1,352 个键，单侧缺失 0、占位符集合差异 0、英文词条含汉字 0。原生测试覆盖托盘两种文案、拒绝未知语言和逐窗权限。组件用例覆盖英文端口确认、中文进程名、目标变化、读取错误、草稿语言切换及模板保持。实际托盘、长英文布局、读屏和系统快捷键仍见[手测清单](../06-ux-compatibility.md)。

<a id="batch3-cache"></a>

### 项目缓存清理与 C 盘占用

**日常运行不需要每轮保留这些缓存。** 主要占用来自多轮审计为不同工具链建立的 Rust 编译目录和临时依赖副本。前端单测可以复用工作区依赖。运行 Rust 测试或从源码编译需要生成中间文件，清理后的首次构建会慢一些。本次单份测试目录清理时约 6.2 GiB，实际大小随编译模式和依赖变化。

| 统计口径 | 清理前 | 清理后 |
|---|---:|---:|
| 项目目录，含工作依赖与 Git | 2.304 GiB | 0.468 GiB |
| 对应的临时审计目录 | 24.953 GiB | 0.758 GiB |
| 两处文件逻辑大小合计 | 27.257 GiB | 1.226 GiB |
| C 盘可用空间 | 50.80 GiB | 75.06 GiB |

清理范围限于已核实的项目编译中间文件、临时审计构建目录、10 份临时依赖目录、临时工具链与下载缓存、Vite 缓存及本轮验证用的分发副本。工作区 `node_modules` 依赖、原有 `dist`、Git 历史、审计样本与记录、个人全局包缓存和应用数据均保留。原有 `Halowake.exe` 和 `halowake.pdb` 在清理前后逐个核对 SHA-256，结果一致。

文件逻辑大小减少 **26.03 GiB**。同一时段系统报告 C 盘可用空间增加 **24.26 GiB**。两种口径会受硬链接、文件系统分配与同期其他写入影响。建议普通开发复用一份构建目录，跨工具链验证结束即回收临时副本。没有设置自动删除任务，也未调整用户的全局缓存路径。

<a id="batch2-p2"></a>

## 第二批 P2 修复复验 · 2026-12-28

按[整改顺序](../08-remediation.md)只处理 R04、R06、R07、S07、S08、S10。**常规测试 421 项通过，0 失败**，比第三批 P1 增加 35 项。另有生产资源嵌入测试 1 项通过。重复运行和工具链组合只计一次。仓库内修复已完成，发布条件尚未全部满足。

**环境与范围**　Windows 11 x64，应用 1.6.3，基线 `ae9b954` 叠加此前未提交的 P0 和三批 P1。使用项目外的隔离副本、独立构建目录、临时用户目录和合成数据，Git 测试仅允许本机文件协议。未使用真实业务库、发布密钥或产品更新服务，未启动浏览器、桌面应用或安装器，未修改远端设置、提交或发布。

| 本机复验 | 方法 | 结果 |
|---|---|---|
| 前端 | Node.js 22.23.5、24.22.3、26.15.1，npm 11.19.1，`npm run test:unit -- --maxWorkers=4` | 各 21 个文件、203 项通过，新增 28 项。Node 24 的 `npm run lint` 通过，含类型、ESLint 和 Stylelint 检查 |
| 后端 | Rust 1.90.0 和 1.101.0，`cargo test --locked --offline --manifest-path src-tauri/Cargo.toml -- --skip test_6_real_ --skip test_9_production_` | 各 200 项库测试、11 + 7 项集成测试通过，新增 7 项。沿用原配置忽略 1 个独立性能测试，排除 2 个真实数据评测 |
| 生产构建和分发 | 三份 `npm run build` 产物分别交给 `node scripts/check-distribution.mjs <dist>`。Rust 1.101.0 执行 `cargo test --locked --offline --manifest-path src-tauri/Cargo.toml --features tauri/custom-protocol --lib production_context_contains_offline_notices_and_manifest` | 三次构建和材料核对均通过，416 个组件，声明 SHA-256 均为 `403894ea8dbcac95a4b7cdb0f31766846bbb832c7a00482b906ed528a852e4c4`。生产嵌入测试通过 |
| 静态检查 | Rust 1.90.0，`cargo clippy --locked --offline --manifest-path src-tauri/Cargo.toml --all-targets --message-format=json`。另执行 `git diff --check`、actionlint 1.7.12 和 `python scripts/verify-release.py review` | 均成功。Clippy 按位置去重 27 处。对比上轮 22 处，技能安装函数少 1 处参数数量提示，提高最低 Rust 声明后，未改动的表达式多 6 处简化建议。保留依赖弃用、大分块及其他批次的整理项 |

<a id="p2-r04"></a>

### R04　更新检查状态

[更新 Store](../../../../src/stores/updater.ts)与[关于页](../../../../src/components/settings/panels/AboutSettingsPanel.vue)使用同一组结果。读取版本失败显示未知并停止检查，检查中不重复发起请求，插件超时设置为 15 秒。仅[更新插件](https://v2.tauri.app/plugin/updater/)成功返回无需更新的 `null` 或有效的新版本时写入成功时间。

[组件和 IPC 用例](../../../../src/services/__tests__/report-and-log-ipc.test.ts)覆盖无效或缺失清单、平台不支持、离线、超时、版本不可读、重复点击、有效空结果及可更新结果。失败不提示最新，也不会覆盖此前的成功时间。使用模拟插件，真实服务响应和断网提示留待桌面验收。

<a id="p2-r06"></a>

### R06　最低版本、支持范围与锁定构建

参考 [Node.js 发布状态](https://nodejs.org/en/about/previous-releases)，以本机已验证的补丁版本作为各主版本起点。默认开发版本 24.22.3，支持范围为 `^22.23.5 || ^24.22.3 || ^26.15.1`。Rust 最低 1.90.0，发布固定 1.101.0。[项目声明](../../../../package.json)、[Cargo 声明](../../../../src-tauri/Cargo.toml)、三份 README、[贡献指南](../../../../CONTRIBUTING.md)和[工作流](../../../../.github/workflows/ci.yml)已对齐。未宣称更早版本一定无法构建。

- 首次仅用离线缓存安装遇到 `ENOTCACHED`。三份干净副本改用 `npm ci --engine-strict --ignore-scripts --registry=https://registry.npmjs.org --replace-registry-host=always --prefer-offline --no-audit --no-fund`，各安装 602 个包。只在该次安装替换下载源，未重写锁内解析地址。CI 使用常规 `npm ci --engine-strict`，仍待托管环境验证。
- Node 26 首次运行时内置 `localStorage` 缺少存储文件，导致测试初始化失败。[Vitest 配置](../../../../vitest.config.ts)仅对 Node 26 的测试进程关闭该内置实现，使用 happy-dom 的隔离存储。完整回归随后通过。
- 隔离副本排除了既有截图，首次分发检查因缺少比对原图而停止。改为从原仓库调用检查脚本，逐份指定隔离产物，只读取原图做比对。未将原图复制到产物。
- `package-lock.json` 只变更根包的 engines，`Cargo.lock` 未变化，三份构建后的两种锁文件与工作区逐字节一致。[审核输入摘要](second-batch-inputs.json)仅更新受工具声明影响的三项。原 76 组处置仍通过时效和输入核对，未改变依赖版本或延期结论。

<a id="p2-r07"></a>

### R07　构建、签名和发布权限

[CI](../../../../.github/workflows/ci.yml)设 5 个组合，Windows 覆盖 3 个 Node.js 版本及最低 Rust，macOS、Ubuntu 各验证默认组合。[发布工作流](../../../../.github/workflows/release.yml)复用 CI，要求版本标签受保护、提交属于 main 历史、主分支受保护、两套环境限制部署来源并启用独立审批。验证和构建只有读取权限。三平台无密钥构建后分别记录提交、平台、文件与 SHA-256。签名任务先核对三份记录、文件集合和包格式，密钥只交给独立的 [Tauri 签名命令](https://v2.tauri.app/reference/cli/)。仅发布任务具有内容写权限，先离线验证，再创建草稿，回读资产、核对签名及快照后才能公开。

依据 [GitHub Actions 安全建议](https://docs.github.com/en/actions/reference/security/secure-use)核对官方仓库提交和动作元数据，按完整提交固定 [checkout v7.0.1](https://github.com/actions/checkout/commit/3d3c42e5aac5ba805825da76410c181273ba90b1)、[setup-node v7.2.0](https://github.com/actions/setup-node/commit/8fccf151e3ba8038c300f83b40c8fd1e94f9c5ce)、[upload-artifact v7.0.2](https://github.com/actions/upload-artifact/commit/cf430e030ddbb5b0abf93d22962f4752f3646cd9)、[download-artifact v8.0.2](https://github.com/actions/download-artifact/commit/9000827ccba6bdab643e8b6fd33ac0654aef8333)。两个工作流的 actionlint 检查通过。

[回归用例](../../../../src/test/audit-evidence-baseline.test.ts)调用[发布检查脚本](../../../../scripts/verify-release.py)，覆盖来源、平台、包内容变化，缺件、多件、空签名和发布顺序。另用上一轮 Windows NSIS 测试包副本、其他平台合成文件、模拟的 Debian 字段和仅在内存中的临时密钥跑通收集、签名、清单生成及[离线验签](../../../../scripts/verify-signature/src/main.rs)。共 10 个文件、9 个平台映射、4 份签名，错误文件名被拒绝。Windows 包仅解包检查 x64，未执行。该演练不证明本版三平台实包或托管任务已经通过。

**托管待办**　2026-12-28 经公开 API 只读核对，[main](https://api.github.com/repos/zhkai-ybwn/Halowake/branches/main) 的 `protected` 为 false，[可见规则集](https://api.github.com/repos/zhkai-ybwn/Halowake/rulesets)和[部署环境](https://api.github.com/repos/zhkai-ybwn/Halowake/environments)为空，[私密报告](https://api.github.com/repos/zhkai-ybwn/Halowake/private-vulnerability-reporting)未启用。公开结果不足以判断所有管理员配置。按 [SECURITY.md](../../../../SECURITY.md) 核实 main 与 `v*` 的保护范围、审批人、禁止自审和密钥存放位置，配置 `updater-signing` 与 `release` 的[环境保护](https://docs.github.com/en/actions/how-tos/deploy/configure-and-manage-deployments/manage-environments)，并[启用私密报告](https://docs.github.com/en/code-security/how-tos/report-and-fix-vulnerabilities/configure-vulnerability-reporting/configuring-private-vulnerability-reporting-for-a-repository)。入口可用前只公开请求开启渠道，不公开敏感细节。当前安全支持范围按最新稳定版和 main 记录，需维护者确认。未触发远端 CI、真实签名或发布。

<a id="p2-s07"></a>

### S07　文档外部图片

[主预览](../../../../src/services/markdown/markdown-service.ts)和[技能说明](../../../../src/services/skills/skill-markdown-preview.ts)在插入页面前移除远程图片地址和其他加载入口，保留本地资源和技能来源限制。[生产与开发 CSP](../../../../src-tauri/tauri.conf.json)取消任意 HTTP、HTTPS 图片来源。只有[查看器控件](../../../../src/components/RemoteImageControls.vue)允许用户按当前文档及 HTTPS 来源加载。请求不带凭据、来源页信息，拒绝重定向，只接收支持的位图类型。拒绝跨域读取的站点会显示加载失败。撤回、切换文档、停用或卸载时中止请求并释放临时地址，已发出的请求无法收回。

[模拟 DOM 和网络](../../../../src/services/__tests__/markdown-rendering.test.ts)验证打开、滚动、原始 HTML、srcset、SVG、技能说明、单一来源授权、撤回及切换文档。授权前无模拟请求且无远端可加载地址。实机仍需在两个 WebView 入口观察实际网络，确认未授权时零请求、授权只访问所选来源、撤回后不再加载。见[联网说明](../../../privacy.md)。

<a id="p2-s08"></a>

### S08　预览与安装的提交一致性

[来源指南](../../../../src/services/skills/skill-source-guide.ts)按 GitHub 仓库和完整 40 位提交读取说明，备用源沿用相同提交。安装前重新取得指定路径的 SKILL.md，超过 500,000 字节或获取失败时停止。[确认界面](../../../../src/components/skills/explore/SkillInstallModal.vue)显示仓库、子路径、完整提交、目标及纯文本内容。[安装服务](../../../../src/services/skills/skills-service.ts)固定请求参数，取消不调用安装命令。只有 [main 权限](../../../../src-tauri/permissions/windows.json)增加 `resolve_skill_revision`，应用命令从 104 变为 105，三个子窗仍为 4、4、3。

[后端与测试](../../../../src-tauri/src/commands/skills.rs)在读取文件前校验暂存仓库 HEAD，根目录和指定子目录都必须匹配。指定目录缺失时停止，版本改变时要求重新确认。托管更新使用检查时的提交，替换前再次核对本地内容。保留原有冲突、备份和中断恢复测试。[前端回归](../../../../src/services/skills/__tests__/skill-catalog-sync.test.ts)覆盖备用来源、重新确认、取消和无效提交。

**受管设备限制**　本地临时 Git 仓库生成两个提交，实测旧确认及缺失子目录均不产生目标。匹配版本的克隆样例在本机触发文件保护，独立检出也触发相同保护。测试要求此时拒绝复制且目标不存在，未放宽读取策略。可读取环境下，同一用例要求安装内容和提交均一致。仍待在允许读取的设备上完整验证成功安装、重试及更新。

<a id="p2-s10"></a>

### S10　错误、历史与支持材料

[原生过滤](../../../../src-tauri/src/diagnostics.rs)和[前端错误服务](../../../../src/services/app-error-service.ts)对可识别的认证头、令牌、敏感参数和私有路径从命中位置起遮盖。单条输出上限 2,048，复制正文上限 65,536 个前端字符串单元。保留错误码、阶段和重试建议，命令执行参数保持原值。DevDock 在日志入队、[历史写入和读取](../../../../src-tauri/src/storage/history_repository/devdock_repository.rs)及复制时分别处理。本地服务地址去除查询和片段，拒绝带身份信息的地址。模型请求和解析错误不再附带服务原文。

[进程回归](../../../../src-tauri/src/commands/project_process/process_runtime.rs)、[SQLite 样例](../../../../src-tauri/src/storage/history_repository.rs)、[模型错误](../../../../src-tauri/src/ai/ollama.rs)和[前端回归](../../../../src/services/__tests__/report-and-log-ipc.test.ts)覆盖命令预览、日志、历史、旧记录、控制台、IPC 和待复制文本。虚构标记均未出现在被检查的输出。补测发现正常的 Windows `/D /S /C` 开关曾被当作路径遮盖，已修复并验证端口和开关仍可读。未操作真实剪贴板。规则无法识别所有自定义输出，旧数据库、日志和备份未批量重写，分享前仍须复核。

**自查方式**　由当前模型对照本轮开始时的工作区快照逐项检查，复核权限差异、锁文件、回归日志、清单总数和文档链接。只更新初审清单中上述六行的“下一步”，保留原始证据。其余 9 项 P2 与 2 项 P3 未处理。

<a id="batch3-p1"></a>

## 第三批 P1 修复复验 · 2026-12-28

**结论**　本轮只处理 [B01 与 B03](../08-remediation.md)。本机万文件 Git 快照 P95 降低 **35.5%**，万份会话重复查询的命中日和空日期 P95 为 **727.57、734.54 毫秒**。两项目标均达到，返回校验通过。常规测试 **386 项通过、0 失败**，较第二批增加 10 项。详见[初审与复测对照](../04-performance.md)和[逐轮数据](third-batch-benchmarks.csv)。

**环境与范围**　Windows 11 x64，同一台 i7-14650HX 设备。应用版本 1.6.3，以 `ae9b954` 加此前 P0、前两批 P1 的工作区副本作为修复前对照。当前模型自行审查，核对本轮开始时的文件摘要与差异，使用原有测试文件，未派发独立审查。测试采用临时 Git 仓库、隔离配置与合成会话。不访问真实用户会话和业务数据库，未启动浏览器或桌面应用，未提交、打包安装或发布。

| 范围 | 命令及条件 | 结果 |
|---|---|---|
| 前端 | Node 20.19.3、npm 10.8.2，`npm run test:unit` | 21 个文件、175 项通过，其中 Git 快照新增 4 项 |
| Rust | Rust 1.90，`cargo test --offline --locked --manifest-path src-tauri/Cargo.toml -- --skip test_6_real_ --skip test_9_production_` | 库测试 193、集成测试 11 + 7，共 211 项通过。新增 Git 2 项、会话 4 项。沿用原配置忽略 1 个独立性能测试，跳过 2 个依赖真实数据的评测 |
| 检查 | `npm run lint`、`cargo clippy --locked --offline --manifest-path src-tauri/Cargo.toml --all-targets --message-format=json`、`git diff --check` | 类型、ESLint、Stylelint 和差异空白检查通过。Clippy 成功，按源码位置去重仍有 22 处警告，按文件、规则、消息和源码逐项比对无新增 |
| 构建 | 隔离副本中 `npm ci --offline --ignore-scripts` 后 `npm run build`，Rust 用 `cargo build --offline --locked --release` 编译临时复测程序 | 均通过。保留原有 Node 版本、依赖弃用及大分块提示，未改依赖或分包 |

**重试记录**　前端首次类型检查指出测试桩传入 Promise 的方式不匹配，改用 `mockReturnValue` 后完整检查和单测通过。一次 Cargo 重建因临时依赖路径不存在而中断，重建后会话专项 26 项和完整 Rust 回归均通过。专项和重复运行不重复计数。

<a id="p1c-git"></a>

### B01　Git 刷新与统计

[刷新逻辑](../../../../src/composables/git-assistant/useGitSnapshot.ts)按当前仓库路径合并在途手动刷新。写操作完成时若已有读取在运行，等待其结束后再读一次。排队期间的多次写入共用这次新读取。切仓后丢弃过期快照、排队任务和迟到的行数统计。页面未激活时跳过手动刷新。

[后端差异复核](../../../../src-tauri/src/git/runner/diff.rs)保留一次完整状态读取，只对仅工作区修改的候选项检查换行噪声。延后获取的行数统计使用已跟踪的工作区路径，涉及移动时带上原名。暂存区始终独立完整比较。无候选时跳过工作区差异命令，候选超过 256 项、命令参数估算超过 24,000 个 UTF-16 单位或含空路径、替换字符时回退一次全量比较。旧调用省略路径参数也走全量统计。

- [前端回归](../../../../src/composables/git-assistant/__tests__/useGitSnapshot.test.ts)中，原实现对连续 3 次手动刷新分别发起读取，写入后又发起多次并发读取，非活动页也发起了刷新。修复后核对重复调用次数、写后排队、失效响应、切仓和失败恢复。
- [临时仓库回归](../../../../src-tauri/src/git/runner.rs)从子目录打开启用 `diff.relative` 的仓库，原实现漏掉 3 项真实修改。再设置 `GIT_LITERAL_PATHSPECS=1` 可复现路径前缀被当成文件名的情况。修复后用本次子命令的 `--no-literal-pathspecs` 和 `:(top,literal)` 明确从根目录逐字匹配，两种环境均保留 3 项、排除纯换行变化，索引字节不变。
- 覆盖空格、方括号、中文、前导短横线、空候选、超长与超量回退、仅暂存和混合修改。原有冲突、二进制、模拟执行位、重命名、删除和未跟踪用例一并复验。

<a id="p1c-sessions"></a>

### B03　会话日期切换

<a id="daily-history-recheck"></a>

**2026-12-28 追加验证**　[共享读取器](../../../../src-tauri/src/commands/codex_report/history_cache.rs)复用行缓冲和预编译字节匹配器，按原有标记识别候选记录。超出单文件预算时，先交付已解析的前缀，再接着读取剩余内容。只有读到文件末尾且前后指纹一致时才记录日期范围。提前退出、读取中断、追加和改写均有回归覆盖。文件任务按空闲线程分配，合并之前恢复输入顺序。数据库来源沿用原查询。

首次查询会在应用可清理缓存中建立[日期索引](../../../../src-tauri/src/commands/codex_report/history_cache/date_index.rs) `lumina/report-dates-v1.idx`，最多 32,768 项。只保存路径摘要、变更标记和 UTC 起止时间，不保存原始路径、项目名或消息正文。索引缺失、校验失败或指纹变化时重新读取。跨天文件在范围相交时仍逐条筛选。清理这个索引会使下次打开重新建索引，清理 Rust 编译产物不会清除此索引。

**混合来源复测**　在隔离目录生成 4,950 份 Codex、4,950 份 Claude 和 100 份 Antigravity 历史，每份各含一问一答。优化构建的独立驱动调用同一后端查询，交替查询命中日与空日期各 21 次。命中日每轮 10,000 会话、20,000 条消息，空日期为 0，所有轮次均无警告。排除各自第一次后，两组均未再次读取正文，P95 分别为 **992.1 毫秒、892.8 毫秒**。本次只计后端查询，未计 IPC 序列化和桌面渲染，与原表样本和口径不同。

**本机验证范围**　按默认全部来源读取，分别测量空索引首查和新进程复用索引后的首次打开、连续切日、返回当天。只核对耗时和汇总计数，不收录真实消息或路径。未进行桌面交互计时。[大文件合成基准与复测命令](../04-performance.md#b03)

**回归结果**　前端 237 项、Rust 240 项通过。Rust 沿用原先的两个真实数据评测排除项，两个合成基准默认忽略，本次另行执行大文件基准。首次全量并发执行时，Git 子进程超时用例耗时 3.09 秒，超过 2.5 秒上限。保留原断言，使用 `--test-threads=4` 重跑完整范围通过。类型检查、改动文件 ESLint、Rust 质量基线与差异空白检查通过。由当前模型自查。

**第三批原验证记录**　以下为当时仅使用内存索引的实现和测试结果。

[目录枚举和日期查询](../../../../src-tauri/src/commands/codex_report.rs)仍发现所有历史目录，优先用目录项已有的类型信息。Codex、Claude、Antigravity 的文件查询先核对[内存索引](../../../../src-tauri/src/commands/codex_report/history_cache.rs)。索引从实际记录的 `timestamp` 与 `created_at` 取得 UTC 时间范围。范围不相交才跳过正文，可能命中时仍执行原有的逐条筛选、合并和排序。未改变跨月归属规则。

- 文件读取前后元数据一致才写缓存。按路径和大小、修改时间、可用的创建时间及平台变更信息校验。Windows 加查 [FILE_BASIC_INFO.ChangeTime](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_basic_info)，Unix 加查设备号、inode 和状态变更时间。无法取得可靠指纹时对可读文件退回流式读取。仍受文件系统时间精度和元数据语义限制。
- 保留正文估算预算 64 MiB、单文件 4 MiB。正文条目数上限从 4,096 调至 16,384，按最近访问顺序淘汰，另留最多 16,384 个仅含路径、指纹及时间范围等元数据的条目。索引不复制正文，不写磁盘。预算不含索引、临时解析及调用者正在使用的对象，不能据此推断进程内存上限。
- 先复现空日期仍访问正文、等长重写并还原修改时间后仍命中旧日期。回归覆盖旧目录续聊、压缩归档、同会话合并、跨月和时区边界、追加、等长重写、截断、删除与重建、纳秒边界、淘汰后的正文释放和容量核算。既有并发读取、损坏输入及超额流式读取用例继续通过。超过预算的大文件仍需读取，未承诺同样的切日耗时。

### 计时与结果校验

1. 速度对照采用[初审串行基线](benchmarks.csv)中 `git-dense`、`sessions-hit`、`sessions-miss` 的 10,000 文件组。另在本轮修复前的工作区副本运行相同驱动，逐轮保存结果摘要。该预跑与其他验证有重叠，只用于核对内容，未将其耗时作为降幅基准。
2. 本轮在其他构建与回归结束后串行复测，保留全部 81 条。应用三组各首轮加 20 轮，原生 Git 三组各首轮加 5 轮。首轮独立记录，P50 取后续轮次的中位数，P95 取升序第 ⌈0.95 × n⌉ 项。未清空系统文件缓存。SHA-256 在计时结束后计算。
3. Git 2.54.0.windows.1。合成工作区实际落盘 10,000 个文件，含 10 项变化。调用 `load_git_snapshot_with_details(path, false, false)`，对 `status` 数组按原顺序转 JSON 核对。复测前后样本的 Git 索引摘要一致。独立对照 `git --no-optional-locks status --porcelain=v1 -z --untracked-files=all` 和 `git diff --name-only -z --no-renames --no-ext-diff --no-textconv --ignore-submodules=none --`。候选组在根目录使用 `--literal-pathspecs` 并追加 10 个路径。原生命令核对 NUL 分隔输出转成 JSON 字符串后的摘要。
4. 同一进程按 2026-07-01、2026-07-02 的顺序交替调用 `load_codex_report_sessions`，来源限 Codex，计时包含 `serde_json::to_value`。每轮命中 10,000 条、空日期 0 条，两组警告均为 0。对整个响应序列化后核对摘要，保留数组顺序。原始合成文件和临时驱动保留在项目外，附件不含消息正文和个人路径。

**仍待验收**　第二台目标设备复测相同负载。桌面端连续刷新、切仓及写操作后确认只显示当前仓库的最新结果，切日往返核对归档和续聊。此次计时不含 IPC 传输及界面绘制，不能据此判断端到端耗时。其他审计项沿用此前记录。

<a id="batch2-p1"></a>

## 第二批 P1 修复复验 · 2026-12-26

**结论**　已按[整改表](../08-remediation.md)处理 S01、S02、C01–C04、R01–R03。常规回归 **376 项通过、0 失败**，比上轮增加 51 项。生产资源嵌入另验 1 项通过。已用未签名的 Windows x64 安装包核验分发内容。以下分别记录本地结论、尚待实机验收的范围和复查期限。本次不作正式发布、法律认证或三平台验收通过的判断。

**环境和审查方式**　Windows 11 x64，版本 1.6.3，基线 `ae9b954` 加此前的 P0、第一批 P1 和本轮工作区改动。当前模型自行审查，对照本轮开始时的工作区副本核对差异。沿用现有测试文件，先以缺少授权边界、默认行为、异常处理或发布检查的失败样本复现，再验证修复。未派发独立审查，未操作真实业务数据库、用户凭据、用户服务或生产更新端点。未使用浏览器或桌面界面，未运行安装器，未提交或发布。

| 范围 | 复验方法 | 实际结果 |
|---|---|---|
| 前端 | `npm run test:unit`，工作区 Node 20.19.3 和隔离目录 Node 24.22.3 | 两次各 21 个文件、171 项通过，仅计 171 项。覆盖模拟 IPC、联网、设置、清理、更新和发布脚本 |
| 后端 | 隔离用户配置目录、测试库、临时 Git 仓库与自建进程，`cargo test --offline --locked --manifest-path src-tauri/Cargo.toml -- --skip test_6_real_ --skip test_9_production_` | 库测试 187、集成测试 11 + 7，合计 205 项通过。1 个独立性能基准按原配置忽略，2 个依赖真实数据的评测未运行 |
| 检查 | `npm run lint` 和 `cargo clippy --locked --offline --manifest-path src-tauri/Cargo.toml --all-targets --message-format=json` | 类型检查、ESLint、Stylelint 通过。Clippy 成功，按文件、规则、消息及源码对照第一批结束时的 22 条提示，无新增 |
| 生产构建 | 隔离副本按锁文件 `npm ci --ignore-scripts --no-audit --no-fund` 后 `npm run build`，再用 `node scripts/check-distribution.mjs` 核对发布材料 | 4,602 个模块，完整性检查通过。保留既有大分块提示。图标生成和打包在项目外完成 |
| 嵌入及安装包 | 构建后 `cargo test --manifest-path src-tauri/Cargo.toml --locked --offline --features tauri/custom-protocol --lib production_context_contains_offline_notices_and_manifest`。Tauri CLI 使用同一 dist 构建 release，指定 `--ci --no-sign --bundles nsis`，Cargo 锁定且离线 | 生产上下文 1 项通过。测试壳报告默认窗口图标资源缺失，未检验界面。Windows 优化构建及 NSIS 成功，解包后已核对 x64 主程序和声明 |
| 发布检查 | `python scripts/verify-release.py review`。独立编译 [Rust 验签器](../../../../scripts/verify-signature/src/main.rs)，以临时密钥、本机安装包副本及其他平台合成文件验证 | 76 组决策有效。4 份更新签名验证通过，异常输入均被拒绝。详见 [R01](#p1b-dependencies) 与 [R02](#p1b-assets) |

<a id="p1b-windows"></a>

### S01　子窗口只读权限和对象范围

[能力配置](../../../../src-tauri/capabilities/default.json)、[命令白名单](../../../../src-tauri/permissions/windows.json)和[原生授权状态](../../../../src-tauri/src/commands/read_windows.rs)同时生效。按 [Tauri 能力模型](https://v2.tauri.app/security/capabilities/)将应用命令纳入构建时清单。命令数只计应用命令，子窗不继承主窗的插件权限。

| 窗口 | 允许范围 | 已核对的拒绝条件 |
|---|---|---|
| `main` | 104 个显式应用命令，创建子窗并指定对象。更新插件只开放检查 | 未列出的新增命令会使白名单回归失败。没有直达插件安装的权限 |
| `git-log` | 4 个，接收选择、读取日志、读取返回过的提交、为已返回的文件打开差异 | 拒绝其他仓库、未列出的提交和文件。文件历史按所选路径过滤明细 |
| `git-diff` | 4 个，接收选择、查看工作区或暂存区差异、HEAD 差异、指定提交差异 | 路径、模式或提交不匹配即拒绝 |
| `markdown-preview` | 3 个，接收选择、读取文件、读取元数据 | 不允许任意改路径或启动外部编辑器。通过主窗选择或原生单文件拖放换选 |

[后端回归](../../../../src-tauri/src/lib.rs)验证清单覆盖、规范化路径、授权替换、旧请求迟到及撤销。窗口关闭后撤销授权。待实机验证四窗正常操作、复用、关闭重开和拖放，确认地址栏参数不能扩大范围。

<a id="p1b-vault"></a>

### S02　模型密钥的写入、迁移与删除

[凭据适配](../../../../src-tauri/src/storage/secret_store.rs)按 [keyring 3.6.3](https://docs.rs/keyring/3.6.3/keyring/)选择 Windows 凭据管理器、macOS 钥匙串和 Linux Secret Service。旧 DPAPI 仅用于读取迁移。普通配置只保存随机引用，界面只接收 `hasApiKey`。修改服务地址或提供商前需移除原密钥。后端按已保存的模型和地址取用密钥，凭据库不可用时停止操作。

- [事务与恢复](../../../../src-tauri/src/storage/history_repository/ai_settings_repository.rs)先写系统库并回读，SQLite 写入后再次核对。迁移失败保留既有来源。清理旧引用或截断旧 WAL 受阻时保留重试标记。删除模型或轮换密钥会清理不再使用的引用。
- [回归](../../../../src-tauri/src/commands/ai_settings.rs)使用替身凭据库与隔离 SQLite，覆盖迁移、重复读取、错误端点、轮换、锁库、回读失败、忙碌的 WAL、删除重试和界面脱敏。未向系统凭据库写入测试密钥。
- **停止与恢复条件**　真实系统库锁定、回读不符或旧日志占用时暂停迁移，保留原记录并在解锁或关闭占用实例后重试。待三平台以测试账号核对重启、删除和旧版升级。旧备份、系统快照和外部导出不在清理范围。回退前确认目标版本能识别引用并能访问配套凭据，避免将密钥重新写成明文。

<a id="p1b-network"></a>

### C01　联网默认值与撤回

[设置与目的地址](../../../../src/services/background-network.ts)按完整地址列表分别记录更新、技能目录的选择。未记录同意的新装和升级均默认关闭。启用后，启动约 3 秒检查更新，目录首次加载或缓存超过 6 小时再同步，备用地址请求前再次判断。已安装技能更新和来源指南改为用户触发，图标走离线集合。详见[中英文说明](../../../privacy.md)。

[启动测试](../../../../src/test/app-startup.test.ts)和[目录同步测试](../../../../src/services/skills/__tests__/skill-catalog-sync.test.ts)使用模拟时钟、网络与 IPC，覆盖默认关闭、同意、离线、撤回、地址变化和失败回退。未采集真实代理流量，首装及旧版升级仍需在隔离网络核对目标主机、重定向与代理。手动 Git、用户指定模型和文档远程图片不受这两个开关控制，S07 留在原批次。

<a id="p1b-cleanup"></a>

### C02　分类清理和确认范围

[原生清理](../../../../src-tauri/src/commands/storage/cleanup.rs)和[界面存储](../../../../src/services/storage-service.ts)将过期记录、旧账户、旧审查、技能安装历史、旧模型副本分开处理。自动清理只走过期范围，默认 90 天、至少间隔 24 小时。旧审查单独清理会包含固定项及明细，清理技能历史不卸载技能。旧模型副本可能包含未迁移的密钥，确认前需核对当前主记录。项目文件、用户备份、远端令牌和历史调试副本不做批量删除。

[后端测试](../../../../src-tauri/src/commands/storage.rs)和[前端测试](../../../../src/services/__tests__/report-and-log-ipc.test.ts)覆盖取消、分类隔离、记录及关联行变化、过期和重复确认、文件链接保护、数据库回滚和部分失败。手动预览有效期 5 分钟且只可使用一次。数据库事务与文件、界面存储分步执行，失败项需重新预览，已完成的删除无法整体回滚。待实机用合成样本核对重启后的计数及取消时文件不变。

<a id="p1b-license"></a>

### C03　随包许可和 Windows 实物

[声明生成器](../../../../scripts/third-party-notices.mjs)依据 Vite 实际保留的模块、图标选集和对应目标的 Cargo normal 图生成 `third-party-manifest.json`。文件含版本、许可选择、源包地址与完整性信息、署名和声明正文。[关于面板](../../../../src/components/settings/panels/AboutSettingsPanel.vue)仅在用户选择后读取本地文件，按纯文本显示，读取失败可重试。[分发检查](../../../../scripts/check-distribution.mjs)核对正文摘要、组件索引及署名。

| 证据 | 核对结果 |
|---|---|
| Windows x64 实包 | 331 个 Cargo 组件及 85 个 npm 包，后者含 2 个图标集合，共 **416 个**。包括 480 Design 的 Solar 与 Pictogrammers 的 Material Design Icons，附各自许可和所选图标。安装包内解出的主程序为 x64，嵌入的清单解压后与 dist 逐字节相同 |
| 四目标依赖图 | Windows 331、Linux x64 387、Mac Intel 333、Mac ARM 333，排除应用自身，按组件与版本合并为 446 个 Cargo 组件。结合 Windows 前端共 [531 条记录](second-batch-components.csv)。四目标复算在 Windows 完成，可能含构建期过程宏，不能用于证明其他平台成品实际装入每一项 |
| 许可材料边界 | 附完整许可文本及对应源包入口，补充来源见[上游声明](../../../../scripts/notice-supplements.json)。`vdirs` 的作者来自包元数据，正式署名仍需向上游核实。其余平台产品、图标商标使用、MPL 源码可得性和适用许可义务待发行时核对 |

**Windows 复验过程**　首次使用绝对路径的测试未加载资源。改用正常的相对分发目录后，独立文本文件在 Rust 端不是有效 UTF‑8，长度比构建端多 4,096 字节。已将正文与清单合为同一 JSON，复验摘要和实际包内容通过。原 NSIS 缓存与工具要求不符，在隔离目标目录使用按 [Tauri 版本源码](https://github.com/tauri-apps/tauri/blob/tauri-cli-v2.12.6/crates/tauri-bundler/src/bundle/windows/nsis/mod.rs)核对摘要的 NSIS 3.13 和插件。使用 [7-Zip](https://www.7-zip.org/download.html) 只读解包，未安装。

| 未签名本地样本 | 字节 | SHA-256 |
|---|---:|---|
| `Halowake_1.6.3_x64-setup.exe` | 8,325,082 | `8c3f9873fe38b70bb78e5329027a25c4e2fc42b5274f65ee29d406925cf2d005` |
| 包内 `Halowake.exe` | 28,711,424 | `9fadeb0336284e15e3d7a32310e2e787f66caa4f2e7ba8704858763b3f56be16` |
| `third-party-manifest.json` | 1,019,577 | `7b8839960db0c00620875d20f62dc43c709a491a401f6103b7b621c1af9f6f13` |
| 声明正文 UTF‑8 | 815,925 | `403894ea8dbcac95a4b7cdb0f31766846bbb832c7a00482b906ed528a852e4c4` |

<a id="p1b-materials"></a>

### C04　历史测试资料来源及分发边界

**来源已确认。** 2026-12-26，资料所有者确认对账和截图材料来自本人此前的账号测试，无需另取他人授权。历史标识按测试记录处理，未将其认定为合成值。三份 README 改用虚构项目 `sample-orchard`，不复述真实会话标识或展示原图。此处记录的是来源确认，没有执行对外发布或历史清理。

| 本地历史材料 | 对应最早提交 | 包含该提交的本地标签数 |
|---|---|---:|
| 两张界面截图和原检查说明 | `85f15741be` | 32 |
| 对账 CSV、说明和关联计划 | `57f1976745` | 7 |
| 三张预览图 | `a2de1cf7c5` | 31 |
| 旧流程图 | `608f44330a` | 25 |

各提交在本地均有 1 个分支和 2 个远端跟踪引用可达。标签数不能相加，也不能据此推断外部下载量。[归档规则](../../../../.gitattributes)配合 `git archive --worktree-attributes` 核验，10 个历史文件均未进入测试归档，项目标识保留。README、隐私说明、发布说明和构建目录通过材料检查。测试覆盖原样复制、改名、遗留引用及复制标识。原文件、已有提交与标签保留，未改写历史，未远程巡检既有附件、分支或缓存。

<a id="p1b-dependencies"></a>

### R01　76 组分发公告复核

[逐组处置表](second-batch-advisory-review.csv)保留原始版本、公告归并标识、候选平台、当前版本、入口或依赖链、启用特性、证据与复查日期。[输入摘要](second-batch-inputs.json)关联两份依赖声明、两份锁文件和处置表。重用初审归档的 OSV 快照，按相同口径复算新锁文件、四目标 normal 图及 Windows 前端保留组件。未向外部上传项目清单。

| 处置 | 组数 | 范围和期限 |
|---|---:|---|
| 修复 | 66 | 更新相关依赖后原组不再命中。包括 Tauri、更新插件、SQLite 绑定、vue-i18n、DOMPurify、KaTeX 等。已回归本地化、Markdown、公式、数据库及更新路径 |
| 排除 | 5 | `unic` 系列 5 个原始候选已不在本轮分发范围。排除范围仅限当前输入及目标 |
| 限期复核 | 1 | Linux GTK 依赖的 [glib 0.18.5](https://osv.dev/vulnerability/GHSA-wrw7-89jp-8q8g)，间接调用未排除。**2027-01-09 前**复核兼容修复并验证 Linux 实包 |
| 限期复核 | 4 | `chrono`、`fxhash`、`pin-utils`、`proc-macro-error` 维护状态跟踪。**2027-01-25 前**复核替代或上游进度 |

锁文件全量匹配仍有 Rust 24 条、npm 63 条原始记录，含开发、非运行范围及别名。按本轮分发口径，Rust 剩 6 条归并为上述 5 组，前端保留组件未命中。归并数不代表可利用性。发布检查拒绝缺项、重复、输入摘要变化、过期记录及重大项延期，75 组的本轮记录于 2027-01-25 截止。后续发布需使用新快照重新评估。

**兼容性限制**　Mermaid 下的 KaTeX 使用定向版本覆盖，已做公式和 Markdown 回归。Node 20 存在部分依赖引擎提示，Node 24 同组测试通过。此次 Rust 使用 1.90.0，未验证声明的最低版本。最低工具版本 R06 未在本轮修改。

<a id="p1b-assets"></a>

### R02　草稿与更新包校验

[工作流](../../../../.github/workflows/release.yml)将多平台草稿写入串行化，避免并发覆盖 `latest.json`。[检查脚本](../../../../scripts/verify-release.py)按版本和仓库锁定预期资产，下载后核对大小、[GitHub 资产摘要](https://docs.github.com/en/rest/releases/assets)、格式与签名，发布前再次对照草稿 ID 和资产快照。依据 [tauri-action 的映射](https://github.com/tauri-apps/tauri-action/blob/v0/src/upload-version-json.ts)，草稿可使用同一仓库、同一临时标签的地址，正式清单只接受对应版本路径。

- **10 个资产和 9 个映射**　Windows x64 NSIS 2 个映射，Linux x64 AppImage 和 deb 共 3 个，macOS 通用应用归档覆盖 Intel 与 ARM 共 4 个。4 个更新文件各附签名，另有 DMG 和更新清单。DMG 不作为自动更新文件。
- **实际验证**　使用本地 Tauri CLI 生成一次性测试密钥，按[签名元数据](https://github.com/tauri-apps/tauri/blob/tauri-cli-v2.12.6/crates/tauri-cli/src/helpers/updater_signature.rs)核对原始文件名和版本。Windows 使用本轮安装包副本及实际解包结果。其余平台使用合成格式数据，Debian 字段读取使用模拟结果。缺平台、缺资产、草稿变化、地址异常、错误架构、摘要变化、替换内容并重算摘要、错误公钥、错误签名版本或文件名均未通过。
- **边界**　[持久回归](../../../../src/test/audit-evidence-baseline.test.ts)覆盖清单映射、草稿地址、依赖决策和检查顺序。真实草稿的可下载性、其他平台实物、正式更新签名、系统代码签名及公证尚未验证。任何必需检查失败均应保留草稿。

<a id="p1b-install"></a>

### R03　安装前确认、停服与失败恢复

[更新界面状态](../../../../src/stores/updater.ts)先请求原生端下载并验签，再展示服务清单和保存工作确认。[原生安装流程](../../../../src-tauri/src/commands/project_process/process_runtime/update.rs)将已验证内容与服务清单绑定到一次性资源。取消时释放资源。确认后阻止新启动并重新核对服务，停服阶段上限 30 秒，超时返回的工作线程没有安装权限。Windows 检查作业对象的活动进程，Unix 检查已登记进程组。

[进程测试](../../../../src-tauri/src/commands/project_process/process_runtime.rs)及前端回归覆盖无服务、多服务、取消、快照改变、并发启动、停止失败、超时、安装失败与重试。用两组自建 Windows 测试进程验证父子退出，没有操作用户服务。对照 [Tauri 更新行为](https://v2.tauri.app/plugin/updater/)，Windows 启动安装器后可能直接退出，停服不能留到重启阶段。

**恢复边界**　停服或安装失败时，已停止的服务不会自动恢复，需核对状态后手动恢复所需服务。再次更新需要重新下载并确认。安装成功后的重启失败可单独重试重启。真实安装、中断恢复、升级后重新启动和 Unix 进程组行为仍待隔离实机验证。R04 的版本与离线提示保持原状。

---

<a id="batch1-p1"></a>

## 第一批 P1 修复复验 · 2026-12-26（上轮记录）

**结论**　[第一批清单](../08-remediation.md)的 17 项 P1 均已在当前工作区修复。16 项通过本地行为测试，R05 通过静态回归和隔离编译，尚未进行真实安装。上轮 P0 的测试随全量套件复跑。其余三批共 28 项维持初审结论，未提交、推送或发布。

**复验环境**　Windows 11 x64，Halowake 1.6.3，基线 `ae9b954` 加本地改动。由当前模型自行审查代码、输入输出及修改范围。Git 使用独立临时仓库和本地文件协议，Rust 测试使用隔离的配置目录、数据库及自建子进程。前端用 Vitest、Vue Test Utils、模拟 IPC 与合成数据，无浏览器或桌面操作。下文初审段落中的旧行号对应基线，本节链接指向当前实现与现有测试文件。

### 全量结果

| 检查 | 本次结果 |
|---|---|
| `npm run test:unit` | 21 个文件，132 项通过，0 失败。上轮 88 项 |
| `npm run lint` | 类型检查、ESLint、Stylelint 均通过 |
| `npm run build` | 隔离副本生产构建通过，生成 106 个文件。预构建前后核对 202 个输入文件，与工作区一致。仍有压缩前超过 500 kB 的分包提示 |
| `cargo test --offline --locked --manifest-path src-tauri/Cargo.toml -- --skip test_6_real_ --skip test_9_production_` | 库 175 项，技能检索 11 项，检索验证 7 项，共 193 项通过，0 失败。按上轮口径忽略性能基准 1 项，排除依赖真实用户数据库的评测 2 项 |
| `cargo clippy --locked --offline --manifest-path src-tauri/Cargo.toml --all-targets --message-format=json` | 退出 0。按首个主位置去重共 22 处，按文件、诊断编号、消息和对应源码与上轮 27 处比对，无新增。原格式检查问题 A04 不在本轮范围 |
| `cargo build --release --lib --locked --offline --manifest-path src-tauri/Cargo.toml` | 使用隔离前端产物构建优化库通过。未生成产品安装包 |
| NSIS 3.08 | 两项回归通过，临时脚本以 `/WX` 编译通过。未运行生成的测试程序 |

共 **325 项通过**，比上次 242 项增加 **83 项**，其中前端增加 44 项，Rust 增加 39 项。定向复跑、构建、语法检查和下列样本均不重复计数。

**复跑说明**　以上命令从项目根目录执行。隔离副本中依赖默认离线缓存缺失，改用初审保存的 npm 公共源缓存离线安装，禁用安装脚本。564 个已安装包的版本和完整性字段与锁文件一致。既有引擎与弃用提示仍见 [R06](../07-release.md#r06)。旧 Cargo 构建目录缺少 SQLite 生成文件，一次并发定向复跑还遇到 Windows 测试程序占用。最终 Rust 全量测试、Clippy 和优化构建均指定新的临时 `CARGO_TARGET_DIR`，禁用增量编译，用 `TAURI_CONFIG` 指向隔离的前端产物。仅为现有 `rusqlite` 启用 `backup` 功能，未升级依赖或改动锁文件。

**本轮临时文件**　复验结束时，按文件逻辑长度统计，`%TEMP%\halowake-audit-20261226-ae9b954\p1` 约 7.65 GiB，含本批构建缓存、隔离依赖、测试记录和合成样本。上级审计目录含历次工作合计约 18.35 GiB，实际占用可能不同。文件保留在项目外，未清理。

<a id="p1-git"></a>

### F02–F04、F06　提交树、暂存区和中断恢复

[选中提交及回归测试](../../../../src-tauri/src/git/runner.rs) · [独立索引与恢复](../../../../src-tauri/src/git/runner/selection.rs) · [差异预览](../../../../src-tauri/src/git/runner/diff.rs) · [提交交互测试](../../../../src/views/git-assistant/__tests__/selected-commit.test.ts)

| 项目 | 对照和复验结果 |
|---|---|
| F02 | 初始回归中移动后旧路径仍在。现以 Git 当前状态核对来源，覆盖纯移动、修改后移动、跨目录、中文和空格。HEAD 只留目标，预览和提示词同时显示两端。复制保留源文件及其未选改动 |
| F03 | 已暂存删除曾被判为路径不存在。现在两种删除得到相同的文件树，混入无关缺失路径会拒绝整次提交，索引不变 |
| F04 | 忽略规则曾导致已跟踪文件退出版本库。现保留跟踪，不强加被忽略的新文件。需要保留本地文件并停止跟踪时，先通过 Git 显式暂存删除。应用在提交前列出所有移除路径，取消时不提交。另测同路径同时显示删除和未跟踪，旧预览带入了本地标记，修复后只展示删除。提交后本地替代文件仍在 |
| F06 | 旧逻辑在并发准备、第二个写入者和中断测试中失败。现同一索引互斥，使用私有 `GIT_INDEX_FILE`，提交前核对 HEAD 和真实索引。晚到的未选暂存保留，同路径另有改动则保留外部版本并提示核对。61 秒钩子成功完成。钩子拒绝及首次提交均有对照 |

**中断演练**　分别在提交前和引用更新后模拟中断。另在真实测试子进程中完成临时仓库提交，发布索引前直接退出，不执行析构清理。父进程重载快照后核对父提交、目标路径和未选对照。未选文件在 HEAD、暂存区、工作区的内容各自不变，重试不产生第二个提交。

**恢复条件**　索引旁的 `index.halowake-commit.lock` 用作操作系统互斥锁。待恢复记录 `index.halowake-commit.json` 保存分支、基线提交、候选树和选中暂存条目的摘要。遇到父提交、分支、树或选中条目不符时停止自动同步，须核对 HEAD、暂存差异和工作区后再操作。真实签名、整机掉电和文件系统故障未实测。

<a id="p1-scope"></a>

### F05、F07　异步结果和项目范围

- **F05**　[生成与历史](../../../../src/composables/git-assistant/useGitCommit.ts)在构建预览、用户确认和模型返回时核对当前请求。延迟模拟覆盖换仓、切换分支后切回、重新勾选、更换模型、手动编辑、取消和卸载。旧结果不会改写新草稿、预览或历史，旧历史读取也不会覆盖新列表。详见[回归用例](../../../../src/views/git-assistant/__tests__/selected-commit.test.ts)。
- **F07**　[会话归并](../../../../src-tauri/src/commands/codex_report.rs)和[项目筛选](../../../../src/views/codex-report/CodexReportView.vue)按完整路径识别项目，同一来源和会话编号在不同根目录下分别保留。无路径单列。旧名称有歧义、偏好损坏或列表不完整时先不纳入，提示重选。[同名项目测试](../../../../src/views/codex-report/__tests__/CodexReportView.test.ts)核对计数、预览、手写草稿、重载和全范围复制。仅选择 A 后没有 B 的标记。剪贴板与 Worker 通过模拟验证。

<a id="p1-ai"></a>

### S03–S06　模型、提示词和受限文件

| 项目 | 实施与证据 | 验收边界 |
|---|---|---|
| S03 | [前端设置](../../../../src/stores/ai-settings.ts)按快照顺序保存，失败可重试。[旧文件迁移](../../../../src-tauri/src/commands/ai_settings.rs)及[数据库事务](../../../../src-tauri/src/storage/history_repository/ai_settings_repository.rs)区分主记录缺失、读取失败和解密失败。独占锁、无表、畸形旧值、未知字段、损坏的保护值、触发器破坏回读及前端模拟只读失败均保留原值。只有写入、回读和原副本比对一致后才清理匹配副本 | 冲突或不可读的旧副本保留并提示。此项没有改动 S02 的跨平台凭据存储方案。见[连续编辑与迁移测试](../../../../src/test/app-startup.test.ts) |
| S04 | [生成入口](../../../../src/composables/git-assistant/useGitCommit.ts)默认仅预览。选择发送时展示地址、模型、仓库、分支、路径和完整提示词，确认后才调用模型。切换端点使旧确认失效。[连接测试](../../../../src/components/settings/panels/ModelSettingsPanel.vue)也确认地址。[后端地址检查](../../../../src-tauri/src/ai/mod.rs)要求 HTTPS，仅本机回环允许 HTTP，不跟随跳转 | 模拟调用验证预览和取消均为零次模型请求，不向模型发送未选文件内容。未连接真实模型，未验证生产代理或真实凭据 |
| S05 | [提示词构建](../../../../src-tauri/src/git/prompt.rs)删除了默认调试写入。临时仓库首次预览没有生成 `.lumina/commit-prompt-debug.json`，预放同名文件后再次预览，内容不变 | 不清理用户以往生成的文件。未在真实只读仓库操作 |
| S06 | [Markdown](../../../../src-tauri/src/commands/markdown.rs) 和[技能文件](../../../../src-tauri/src/commands/skills.rs)统一检查拒绝访问和保护标记，不再尝试备用读取途径。普通文本通过，缺失、拒绝和不可解码输入均停止。受限技能说明没有进入扫描结果、摘要或目标副本。[预览用例](../../../../src/views/markdown-preview/__tests__/open-file.test.ts)确认失败时清除旧内容 | 仅使用合成标记、无效字节和模拟权限错误。独立窗口和实际受管终端仍需确认，不使用真实受保护文档作样本 |

<a id="p1-port"></a>

### U01、U02、S09、F10　端口操作和受管进程

[端口弹窗](../../../../src/views/devdock/components/DevDockPortModal.vue) · [查询与目标校验](../../../../src-tauri/src/commands/project_process/port_inspector.rs) · [进程管理与并发测试](../../../../src-tauri/src/commands/project_process/process_runtime.rs) · [前端交互回归](../../../../src/services/__tests__/report-and-log-ipc.test.ts)

- **U01**　依次查询 3000 和 5173，后者先返回时只保留 5173。拒绝 `8080invalid`，关闭重开或更改输入后旧结果和旧确认均失效。两目标模拟分别成功 0、1、2 项时对应错误、警告、成功。普通失败保留未成功项和原因，目标变化则重新查询，不沿用上次确认。
- **U02**　工具启动失败、异常退出、权限诊断、不完整输出和无法解析的记录均不显示空闲。合成 `netstat` 与 [lsof 字段输出](https://man7.org/linux/man-pages/man8/lsof.8.html)覆盖 IPv4、IPv6、TCP、UDP、同一 PID 多连接和仅远端端口匹配。Windows 实际查询由测试创建的回环临时监听端口。无匹配仅代表本次查询可见范围。
- **S09**　后端在执行前重查本地端口、地址、协议、PID、创建标识和受管编号。模拟目标退出、PID 复用、归属变化或身份不可读时，停止回调为零次。受管实例只走受管分支。Windows 外部进程在同一句柄上复核[创建时间](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesstimes)并执行，Linux 使用 [进程启动时间](https://man7.org/linux/man-pages/man5/proc_pid_stat.5.html)和 pidfd。无法核实实例时拒绝操作。外部进程只针对已确认的实例，未对业务进程执行终止。
- **F10**　前端连续触发两次原先发出两个启动请求，修复后只发一次。8 个并发请求只允许一个占用同一启动位置，不同项目和命令仍可启动。临时子进程重复启动返回同一 PID，停止全部等待登记完成。模拟停止失败后保留记录，成功退出时拒绝迟到启动。模拟窗口关闭失败后恢复启动。更新安装前停服仍属于后续的 [R03](../07-release.md#r03)。

**待实测**　Linux 和 macOS 原生分支没有在目标系统编译运行。工具缺失及权限问题由错误和输出样本覆盖，不能排除工具静默省略不可见进程。macOS 的创建时间复核与发送信号分两步进行，仍有极短的竞态窗口。应在隔离机器使用自建进程验证平台工具、权限、子进程树及托盘退出。

<a id="p1-storage"></a>

### A01、A02　数据库升级与项目配置恢复

**A01**　[连接入口](../../../../src-tauri/src/storage/database.rs)在改变日志模式前校验版本，[迁移与回归](../../../../src-tauri/src/storage/migrations.rs)在同一写事务内再次核对版本。当前最高版本为 11。只有需要升级且已有内容的磁盘库才创建备份。备份在数据库同目录，以 `lumina-before-v<原版本>-<随机标识>.backup` 命名，校验完整性及原版本后才开始迁移。备份含原库数据，应按原库保护，本轮未自动清理历史副本。

| 隔离样本 | 验证结果 |
|---|---|
| 空库与当前库 | 空库初始化为 11，当前库重复打开不产生升级副本 |
| 版本 8，含未写回主文件的 WAL 数据 | 升级后用备份另存到新位置并独立打开。核对版本 8、结构定义、两条样本记录和关键值，再升级至 11，结构与正常升级一致 |
| 第 9 步成功，第 10 步失败 | 原流程停在版本 9。现重新打开仍为 8，新增列已回滚，样本值保留。失败原因未解除时再次尝试仍保留旧库 |
| 版本 999 | 迁移、读连接和写连接全部拒绝，直接比较主文件字节一致，未产生额外文件。启动错误对话框待桌面验收 |

**A02**　[保存与故障注入](../../../../src-tauri/src/commands/project_config.rs)及[配置抽屉](../../../../src/views/devdock/components/DevDockCommandConfigDrawer.vue)绑定项目和加载时的版本摘要。并发首次新建和并发编辑均只有一个写入成功。旧版本请求、损坏文件和只剩备份的场景拒绝覆盖。切换项目后旧校验不能提交，冲突保留草稿。配置模块 8 个测试连续复跑 10 轮，均通过。

替换前再读原件。旧逻辑在原件突然消失时仅报版本冲突并移除备份。新增回归覆盖外部有效修改、移走原件、写入残缺内容和读取失败。有效修改原样保留并提示冲突，后三种情况保留备份并提示恢复。另模拟临时写失败、替换失败、原件缺失后恢复成功、恢复也失败和回读发现外部改动。只有回读和解析均通过才提示原配置已核验。无法确认时保留 `.lumina/project.json.bak`，显示位置并阻止后续保存。

**停止与恢复**　数据库升级无法生成有效副本、项目配置回读不符或副本归属不明时暂停写入。恢复前退出相关实例，先保留最新数据和所有副本。数据库备份应在独立目录用兼容版本打开并核对结构、记录数和关键内容，禁止通过下调 `user_version` 回退。项目配置应先另存并核对主文件、备份、草稿和变更时间。未经确认不替换原件。测试均在临时目录中进行，未模拟真实磁盘损坏。

<a id="p1-install"></a>

### R05　Windows 旧安装保护

[NSIS 钩子](../../../../src-tauri/installer-hooks.nsi)的预安装阶段不再操作文件、快捷方式和卸载注册项。安装后仅当新程序已存在且当前安装上下文没有同名桌面入口时创建快捷方式。旧目录、混放文件、其他用户入口和原卸载记录均不进入自定义清理流程。该选择可能保留两个品牌的入口。

[静态回归](../../../../src/test/audit-evidence-baseline.test.ts)在旧钩子下两项均失败。现核对预安装宏、禁止的清理操作及安装后指令序列。另使用本机 NSIS 3.08 编译包含实际钩子的临时脚本，将 Tauri 快捷方式标识宏替换为输出占位，编译器以警告视为错误的模式通过。未运行安装器或改动注册表。结果仅覆盖项目钩子，不能推断安装器其他步骤的行为。

**待验收**　在可回滚的 Windows 虚拟机分别覆盖全新安装、旧版本、同名无关目录、混放用户文件、不同权限、空间不足及中止。逐项比对旧目录文件、当前与公共快捷方式和卸载项，检查新旧程序启动及各自配置可读性。失败时先核验原入口和数据。只有明确归属、已确认新版本可用且另获清退授权后，才处理旧安装。参见[兼容性约定](../../../legacy-compatibility.md)。

### 便于复跑的定向入口

以下为项目根目录下的测试筛选。前端使用既有测试文件。Rust 测试应继续使用隔离的用户配置目录和测试数据库，避免指向真实业务数据。

```powershell
npm run test:unit -- selected-commit.test.ts app-startup.test.ts open-file.test.ts
npm run test:unit -- CodexReportView.test.ts CodexProjectFilterModal.test.ts report-and-log-ipc.test.ts
npm run test:unit -- audit-evidence-baseline.test.ts -t 'Windows legacy'
cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib -- selected_commit commit_preview_ commands::codex_report::
cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib -- commands::ai_settings:: ai::tests:: commands::markdown:: commands::skills::
cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib -- commands::project_process:: commands::project_config:: storage::migrations::
```

<a id="f01-retest"></a>

## F01 修复复验 · 2026-12-26（上轮记录）

**结论**　[F01 按文件提交](../03-functional-defects.md#f01)在当前工作区通过自动化复验。基线为 `ae9b954`，Windows 11 x64，工具版本见下方基线表。当前模型自行审阅提交调用链并交叉验证，未提交或发布修复。该阶段只改动 F01 涉及的 Git 提交逻辑、返回类型、现有测试及审计记录。后续进展见[本批复验](#batch1-p1)。

### 回归用例与失败记录

| 检查 | 先运行测试时的结果 | 最终结果 |
|---|---|---|
| [Rust 选中文件](../../../../src-tauri/src/git/runner.rs#L865) | 首轮 7 个中 5 个失败。单选工作区回到 A、混选另一文件、工作区另改为 C 三种场景丢失暂存版 B。另两项缺少实际提交标识 | 新增 6 个用例，含两条路径边界。扩大后的定向组 11 个全部通过 |
| [相对路径与目录](../../../../src-tauri/src/git/runner.rs#L919) | 首次修复后，路径带 `./` 和选中目录下文件恢复为 HEAD 的两个补测均失败 | 两项均通过，计入上行。检查实际 Git 路径，也检查未出现在候选差异中的已选子路径 |
| [前端提交交互](../../../../src/views/git-assistant/__tests__/selected-commit.test.ts#L43) | 5 个中 2 个失败。无提交时显示成功，冲突路径含 `publish.ts` 时误显示推送 | 新增 2 个用例，所在文件 5 个全部通过。标题、正文及仍存在的勾选保留，正常提交才清空草稿并提示推送 |

后端还复核了未选文件保留、中文空格路径、钩子失败恢复、超长路径列表和[换行差异](../../../../src-tauri/src/git/runner.rs#L1581)。前端使用项目模拟 DOM 和模拟 Tauri 调用，检查[提交结果](../../../../src/composables/git-assistant/useGitCommit.ts#L242)与[弹窗状态](../../../../src/composables/git-assistant/useGitRemote.ts#L135)。新增用例均在已有测试文件中。

### 隔离仓库交叉验证

在系统临时目录以合成身份和本地 Git 协议调用实际 Rust 提交函数。独立读取 HEAD、`git ls-files --stage -z`、工作区字节及未选对照，检查提交进度和索引锁。无新提交时要求 HEAD 和完整暂存条目保持不变。未选对照的暂存版本与工作区版本不同，所有样本均保留这两份内容。

| 期望 | 样本 | 实测 |
|---|---|---|
| 整次停止 | 工作区恢复为 HEAD、混选另一文件、工作区另有修改、相对路径、目录、二进制、单独暂存执行位、新文件暂存后再改、首次提交前暂存后再改 | 9 / 9，均列出冲突路径，没有进入提交阶段 |
| 正常提交 | 暂存与工作区一致、同时选中另一文件、仅工作区修改、首次提交且两份一致、二进制两份一致 | 5 / 5，核对新提交中的目标对象及其索引条目 |
| 仅校准索引 | 换行规范化后无内容变化 | 1 / 1，返回 `committed=false`，无新提交 |

**连续重试**　另用一个临时仓库验证同一用户操作的后续步骤。混选被拦截后，仅保留另一文件重试，提交树只新增该文件的变更 D。原文件仍为 HEAD=A、暂存=B、工作区=A。随后将工作区与 B 对齐再提交，只有该文件进入新提交，未选对照始终不变。

### 常规检查与复测命令

| 检查 | 结果 |
|---|---|
| `npm run test:unit` | 21 个文件，88 个通过，0 失败 |
| `npm run lint` | 类型检查、ESLint、Stylelint 均通过 |
| `npm run build` | 在已核对 195 个输入文件的隔离副本中构建成功，仍有大分包警告 |
| `cargo test --offline --locked -- --skip test_6_real_ --skip test_9_production_` | 库 136 个、技能检索 11 个、检索验证 7 个通过，0 失败。默认忽略性能基准 1 个，主动排除依赖用户真实数据库的评测 2 个 |
| Clippy | 退出 0。按文件、行、列及诊断编号比对，27 处既有警告均与基线一致，无新增 |
| `cargo build --release --lib --locked --offline` | 使用隔离前端产物构建优化库成功，未制作发行安装包 |

**计数**　常规测试共 88 + 136 + 11 + 7 = **242 个通过**，较基线增加 8 个。定向复跑、15 个隔离样本及连续重试均不重复计入。基线的格式检查失败记录保留，本轮未做全库格式整理或重跑该项。

在项目根目录执行以下命令可复跑定向测试。Rust 使用临时仓库，前端使用模拟数据。若环境尚无前端构建产物，需按项目构建配置准备相应资源。

```powershell
cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib -- git::runner::tests::selected_commit_ git::runner::tests::commit_phantom_diff git::runner::tests::failed_selected_commit_restores_index git::runner::tests::checkout_and_commit_handle_path_lists_larger_than_windows_argv
npm run test:unit -- src/views/git-assistant/__tests__/selected-commit.test.ts
```

**边界**　未操作浏览器、桌面 GUI 或真实用户仓库。仍需在桌面确认冲突信息、关闭弹窗后的草稿和重试交互。当时的流程会暂时调整索引。独立索引、外部并发写入和进程中断的后续验证见 [F06](#p1-git)。以下各节保留原始审计的环境、检查结果及覆盖范围。

## 原始审计的版本、环境和审查方式

| 项目 | 本轮条件 |
|---|---|
| 项目基线 | Halowake 1.6.3，main，`ae9b9548c444c1232de558b7739b4813590d32dd`。开始时工作区无改动，跟踪文件 425 个 |
| 时间 | 2026-12-26，系统时区 UTC+8。外部数据时间另标 UTC |
| 系统 | Windows 11 专业版 10.0.26300，x64，Intel Core i7-14650HX，24 个逻辑处理器，系统可见内存 50,032,504 KiB |
| 工具 | Git 2.54.0.windows.1，Node 20.19.3，npm 10.8.2，rustc / Cargo 1.90.0 MSVC，Python 3.13.5 |
| 代码范围 | src 下 179 个 TS、Vue 和 SCSS 文件共 43,878 行。src-tauri/src 下 56 个 Rust 文件共 24,759 行。另有两个 Rust 集成测试文件共 3,986 行。含注释、空行及内嵌测试 |
| 审查方式 | 当前模型自行审阅，按模块抽查关键调用链、使用现有测试及隔离合成样本交叉复核。没有派发独立代理或将项目代码提交给第三方评审服务。未做逐行形式化证明 |
| 工作区边界 | 仅新增本审计目录。前端测试、构建和持久化样本在系统临时目录隔离，Rust 依赖编译和输出指定临时 target。临时工作目录为 `%TEMP%\halowake-audit-20261226-ae9b954`，在项目外，未执行清理。未改动已跟踪的源码、测试、配置、清单、锁文件或既有报告 |

**证据强度**　“实测”表示目标函数或工具实际执行，检查的是所列环境和样本。“逻辑实测”使用原组件或 Store 及模拟依赖，不能证明最终窗口表现。“静态确认”能直接在配置或实现中观察到行为。“静态风险”还依赖特定时序、平台或输入。“交付证据缺口”表示现有材料不足以得出通过结论。

**本机临时文件**　采样末段按文件逻辑长度统计，专用临时目录约 7.19 GiB，包含编译缓存、前端依赖副本、合成仓库、样本数据库及公开公告快照。统计跳过重解析点，实际占用可能不同。未将这些中间产物纳入交付，也未取得清理授权。复核或处置时只针对上述独立目录，保留项目内的审计证据。

## 已运行的检查

前端第一轮使用与当前锁文件核对过的本地依赖副本。第二轮在新临时副本中使用公开 npm 源重建依赖，禁用安装生命周期脚本、自动审计和资助提示。两次均执行项目已有脚本。

| 检查 | 第一轮 | 重建依赖后 | 判读 |
|---|---:|---:|---|
| `npm run test:unit` | 21 文件，86 通过，28.96 秒 | 21 文件，86 通过，23.99 秒 | Vitest 自报耗时，使用项目配置的模拟 DOM 环境 |
| `npm run lint` | 28.46 秒，退出 0 | 23.36 秒，退出 0 | 包含类型检查、ESLint 和 Stylelint |
| `npm run build` | 32.69 秒，退出 0 | 26.99 秒，退出 0 | Vite 自报 18.68 和 15.92 秒，存在大分包警告 |
| 构建产物比较 | 106 文件 | 106 文件 | 用同一 Node 文件读取方式按相对路径及 SHA-256 核对，差异 0。重建副本 src 下 187 个文件也与原项目一致 |

首次 `npm ci --offline` 因本机缺少 write-file-atomic 缓存返回 ENOTCACHED。使用公开 npm 源时，采用 `npm ci --registry=https://registry.npmjs.org/ --replace-registry-host=always --ignore-scripts --no-audit --no-fund`，安装 564 个包，用时约 46 秒。出现两个引擎警告和若干弃用提示，见 [R06](../07-release.md#r06)。该结果不证明默认镜像、安装脚本或其他操作系统表现相同。

| Rust 检查 | 结果 | 解释 |
|---|---|---|
| `cargo test --offline --locked --lib` | 130 通过，0 失败，1 默认忽略。测试耗时 84.43 秒 | 忽略项为性能基准，另行运行 |
| `cargo test --offline --locked --test skill_registry_search` | 11 通过，0 失败，0.82 秒 | 含中英文检索、筛选、分页、快照与并发写入 |
| `cargo test --offline --locked --test skill_search_poc -- --skip test_6_real_ --skip test_9_production_` | 7 通过，0 失败，2 有意排除，0.13 秒 | 保留合成回滚、检索和恢复对照 |
| `cargo test --offline --locked --lib benchmark_repeated_history_queries -- --ignored --nocapture` | 独立执行 5 次均通过 | 同一个基准用例，原始时间见 [benchmarks.csv](benchmarks.csv) |
| `cargo build --release --lib --locked --offline` | 成功，约 140 秒 | 优化库，临时前端产物路径。没有生成签名发行安装包 |
| Clippy | 退出 0，27 个去重后的主警告位置 | 包括测试目标，不能记作零警告 |
| `cargo fmt --check` | **退出 1**，49 个文件共 789 个差异区块 | 仅检查，没有格式写入 |

Rust 命令表按在 `src-tauri` 下执行的等价写法列出，实际通过清单路径指定项目。初始临时源码副本构建遇到编译器无法按 UTF-8 读取的文件，未将这次失败计入通过。随后使用原工作区源文件、临时输出目录及隔离的应用数据目录运行。指定独立的用户、Agent 数据和 Git 配置环境，合成 Git 仓库只使用本地协议，未使用真实用户仓库做提交试验。

**计数**　常规项目测试按唯一用例计为 86 + 130 + 11 + 7 = 234。默认忽略的 1 个基准另列，两次前端执行及五次基准不重复累计。合成探针、计时轮次和格式诊断均未并入通过数。没有测量覆盖率。

[真实库对比](../../../../src-tauri/tests/skill_search_poc.rs#L2050)与[生产相关性评测](../../../../src-tauri/tests/skill_search_poc.rs#L2799)依赖用户应用数据库。没有读取该数据库，不能将跳过项记为通过，也不能沿用旧版真实数据集的命中率。建议后续用经授权、去标识且带固定人工标签的样本验收相关性。

## 补充验证如何复现

以下只描述输入、调用边界和观察量。临时驱动不作为产品源码或新增测试文件交付。复测时不要把写操作指向工作仓库、真实配置或真实进程。

| 对象 | 输入与执行方式 | 核对结果 |
|---|---|---|
| Git 提交 | 每个场景使用新的本地样本，构造初始提交和未选对照文件。由原 Rust 库读取状态，按前端传递目标路径，运行原提交函数 | 比对提交前后 HEAD、路径集合、索引与工作区。首次 6 个提交样本、1 个提示词样本，另有 4 个独立的暂存版本对照。详见 [F01–F04](../03-functional-defects.md#f01) |
| 提示词副本 | 合成代码与标记，仅调用提示词生成，不请求模型 | 核对调试文件是否产生、包含字段、是否被 Git 忽略。见 [S05](../01-security.md#s05) |
| 模型和仓库 | 在 Node 中转译实际 TS 与 Vue 组件逻辑。使用内存存储、延迟完成的模型请求及模拟持久化 | 旧配置读取失败时记录写回次数。A 仓请求未结束切到 B 仓，核对草稿和历史归属。见 [S03](../01-security.md#s03)、[F05](../03-functional-defects.md#f05) |
| 工作记录 | 两个目录使用相同末级目录名，加入跨月会话和不同短日期，保留一份手写草稿 | 比对筛选选项、选中记录、文本输出、警告次数及月份。见 [F07–F09](../03-functional-defects.md#f07) |
| DevDock | 模拟扫描结果逆序完成，构造两个同时失败的批量目标及带非数字后缀的端口输入 | 记录扫描端口、最终显示端口、批量结果和反馈类型。所有系统调用为模拟，不终止真实进程。见 [U01](../06-ux-compatibility.md#u01) |
| 更新和本地化 | 在模拟插件中返回清单错误，展开两套语言词典。通过 Vue 编译器解析 69 个模板 | 记录错误状态、检查时间、词条及占位符差异。语义审查排除替代入口和事件委托。见 [R04](../07-release.md#r04)、[U03–U04](../06-ux-compatibility.md#u03) |
| SQLite | 构造版本 11 的独立样本库，再模拟比当前程序更新的版本。另在 9,999 条技能的样本中保存重复 ID | 高版本标记未被拒绝。重复 ID 写入失败后主表和 FTS 表均保留 9,999 条，作为事务回滚正向对照。见 [A01](../05-architecture.md#a01) |

## 性能记录口径

[benchmarks.csv](benchmarks.csv) 共 820 行数据。first 为本组第一次调用，repeat 为后续重复，once 为孤立单次测量，cold / warm 为已有测试输出。P50 使用重复序列中位数，P95 取升序第 ⌈0.95 × n⌉ 项。CSV 以毫秒记录，尾数不表示硬件计时精度。

- **Git**　git-dense 为完整小文件仓库，git-snapshot 为稀疏索引仓库，均含 10 项变更。native-status 与 native-names 是相同完整仓库的独立 Git 命令对照，各首轮加 5 次。git-status-parser 为纯文本解析，git-full-diff 将输入的每一行都修改。早期空索引样本与并发负载下的 Git 快照数值已排除，保留校验过的串行结果。
- **会话**　sessions-hit / sessions-miss 分别在当天和空日期查询 1,000、5,000、10,000 个独立文件。每个包含会话元数据、用户及助手消息，填充长度分别为 120 和 250 字符。每组串行完成。CPU、工作集及操作耗时量级仅适用于对应驱动进程。
- **目录**　registry-save 不计数据生成。fts-exact 为唯一名称，fts-wide 为每项均含的关键词，browse 为后端空查询。fts-popular-500 使用嵌套热度字段和 500 条首批请求，按匹配集大小对照首项。具体样本见 [B02](../04-performance.md#b02)。
- **前端计算**　select、keyword、annual-text 使用合成会话、10 个项目、12 个月的日期分布。纯计算首轮加 30 次。未将模拟 DOM 的用例时间当作实际浏览器时间。

<a id="soak"></a>

## 持续运行观测

同一个优化后的后端进程，每 15 秒执行一次会话与技能检索组合，起点和终点均采样。偶数轮读取 1,000 份会话并对 10 万条技能进行宽泛搜索，奇数轮查询空日期并精确搜索一个技能。分别断言会话数 1,000 / 0、警告数 0、技能返回数 50 / 1。采集完成后的工作集、私有字节、句柄与累计 CPU 秒，未经桌面界面。

[逐轮数据](soak.csv) 共 121 轮，末轮完成于进程开始后 1,800.48 秒。共 242 次查询，结果数量与会话警告断言全部通过。资源读数有效 120 轮，末轮进程退出时资源值不可用，按缺失处理。

| 操作 | 次数 | P50 毫秒 | P95 毫秒 | 最大毫秒 |
|---|---:|---:|---:|---:|
| 会话 1,000 条 | 61 | 299.50 | 407.97 | 809.66 |
| 会话空日期 | 60 | 301.00 | 391.47 | 472.01 |
| 技能宽泛搜索 50 条 | 61 | 217.32 | 324.14 | 915.53 |
| 技能精确搜索 1 条 | 60 | 6.15 | 10.89 | 401.18 |

| 指标 | 去首轮后的前 20 个有效样本中位数 | 最后 20 个有效样本中位数 | 观测最大值 |
|---|---:|---:|---:|
| 工作集 | 27.05 MiB | 28.45 MiB | 36.71 MiB |
| 私有字节 | 13.85 MiB | 15.63 MiB | 23.61 MiB |
| 句柄数 | 238 | 238 | 238 |

末次有效采样的累计 CPU 时间为 80.50 秒。资源表是每轮结束时的离散记录，可能错过操作中的瞬时峰值。首轮初始化计入耗时分位数，资源窗口排除首轮。测试期内同机还执行了其他隔离检查，峰值不能直接归因于单个操作。

## 依赖与许可证证据

[components.csv](components.csv) 以包管理器的锁定项为粒度。npm 652 条路径对应 639 个包名版本组合，包含平台可选项。用打包器输出模块的非零渲染长度确认 83 个路径有 JS 代码进入产物，另有两组图标数据单独计入。依赖的其他资源、运行时动态内容和系统库仍须按最终包核实。

Rust 551 个外部包均有对应源码包校验记录，SHA-256 与锁定校验值相符。按四个编译目标分别取 `cargo tree -e normal` 的包名和版本，合并为 405 组。包括可能只在编译阶段发挥作用的依赖，不能据此证明最终二进制逐项包含。未声称 macOS 和 Linux 已成功编译或运行。

许可字段来自 package-lock、Cargo metadata 或包内文件。khroma、svg-tags、dlopen2、dlopen2_derive 的声明用包内信息补充。记录覆盖声明不等于完成版权归属、源代码义务和最终分发合规复核。

[advisories.csv](advisories.csv) 来自 OSV 公开整库快照，在本地完成比对，未上传项目代码、完整清单、日志或会话数据。公共依赖下载会向相应公共源请求单个包。以下链接会随时间更新，复查历史结果应核对摘要及快照时间。

| 来源 | Last-Modified，UTC | JSON 数 / 排除撤回 | 本次下载 SHA-256 |
|---|---|---:|---|
| [npm](https://osv-vulnerabilities.storage.googleapis.com/npm/all.zip) | 2026-12-25 22:04:16 | 234,864 / 780 | `625B64A9D2F4D1F7444EBAF510A59A0CD88412BAC25B61A80D0239D3CE20EB0A` |
| [crates.io](https://osv-vulnerabilities.storage.googleapis.com/crates.io/all.zip) | 2026-12-24 12:33:35 | 3,366 / 130 | `29C7227DE3A137F46FF7C30C778E337EE50FA648ABC3B7A6952EE7F1B9F7D831` |

候选按生态和包名取交集，锁定版本满足显式受影响版本或匹配 SEMVER 事件区间时列入。处理 introduced、fixed、last_affected 与 limit，本次相关候选未遇到无法处理的版本区间。受影响的同包同版本重复锁路径不能再次累计。公告原始编号、别名、同包归并标识、级别、分支修复事件和链接均保存在 CSV。该方法不能覆盖尚未披露的问题、运行时系统组件和公告数据源未收录的事件。

## 未覆盖范围

未操作浏览器、桌面 GUI、真实模型、真实用户会话、真实远端仓库及实际安装更新。未使用密钥签名、触发工作流、改写 Git 历史或发布任何内容。未对线上服务实施攻击或压力测试。未核验正式包的公证、签名、所有法律义务、全量 Git 历史和图片中是否含个人信息。需要上述证据时按[实机清单](../06-ux-compatibility.md)和[发布检查](../07-release.md)另行实施。
