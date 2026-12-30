# Halowake 1.6.3 全面审计报告

2026-12-26 · 审计基线 `ae9b954` · 按长期免费、持续面向公众分发的桌面产品评估 · B 方案

**2026-12-28 · 第四批 P3 已完成仓库内自动化。** [A04](05-architecture.md#a04) 在固定工具链上检查新增 Rust 警告和格式差异。[B05](04-performance.md#b05) 对比入口、DevDock 和示例流程图的资源开销，提供独立的交互计时页。常规回归 **472 项通过，0 失败**，较上批新增 11 项。另有 1 项生产资源嵌入测试通过。[整改顺序](08-remediation.md) · [本批复验与限制](evidence/verification.md#batch4-p3)

**初审 46 项均已有处置记录。** B05 尚待用户在同一环境完成[五轮页面手测](evidence/verification.md#p4-timing)，交互时间暂不填值。A04 已建立增量检查，历史告警和格式差异保留，待单独整理。

**本批缓存清理**　已移除约 **2.58 GiB** 的临时构建、测试缓存及副本。既有分发目录、程序和调试符号均已核对，工作依赖保留。[本次清理范围](evidence/verification.md#p4-cache) · [缓存复用建议](evidence/verification.md#batch3-cache)

**发布前仍有待办。** [R07](evidence/verification.md#p2-r07) 的分支和标签保护、两个审批环境、私密报告入口尚待仓库管理员配置核验。保护条件不满足时，发布工作流会在构建前停止。跨平台 CI、正式签名与升级、WebView 图片请求和真实技能安装尚未实机验收。

**此前的验收条件继续保留。** 第三批 P1 仍待第二台设备和桌面实机复核，前两批 P1 仍待系统凭据、真实联网与代理、非 Windows 安装包等核验。[第二批依赖处置](evidence/verification.md#batch2-p1)覆盖 76 组公告，其中 66 组修复、5 组排除、5 组限期复核，最早截止日为 **2027-01-09**。资料所有者已确认历史材料来自本人账号测试。工作区未提交或发布。下表保留初审 46 项的原始分级。

| 优先级 | 初审数量 | 当前处置与建议 |
|---|---:|---|
| P0 | 1 | 已修复 1 项，自动化复验通过，待桌面实机验收 |
| P1 | 28 | 第一批 17 项、第二批 9 项、第三批 2 项均已处理。实机和延期复核范围见各项记录 |
| P2 | 15 | 第二批 6 项、第三批 8 项和第四批 A03 均已处理。实机验收限制见各批记录 |
| P3 | 2 | A04 新增问题拦截通过。B05 资源检查通过，待页面计时 |

## 最值得先看的证据

| 领域 | 当前结果和查证入口 |
|---|---|
| Git 提交 | [F01–F04、F06](evidence/verification.md#p1-git) 保留独立暂存版本，区分移动、复制与删除。已跟踪文件不会因忽略规则而退出版本库。独立索引通过并发、慢钩子和进程退出后的重载测试 |
| 仓库与项目范围 | [F05、F07](evidence/verification.md#p1-scope) 丢弃过期模型结果，工作记录按完整路径区分同名项目。无法确认旧筛选范围时提示重选 |
| 敏感内容 | [S03–S06](evidence/verification.md#p1-ai) 设置读取失败不回写。默认只在本地预览，发送前核对目标和全文，不再向仓库写入调试副本。受限文件停止处理 |
| 端口和进程 | [U01、U02、S09、F10](evidence/verification.md#p1-port) 区分无匹配和查询失败，执行前复核目标，防止重复启动和正常退出期间漏管。跨平台实机验收仍待完成 |
| 数据恢复 | [A01、A02](evidence/verification.md#p1-storage) 高版本数据库拒绝打开。升级保留已验证备份。配置保存检查旧版本，恢复不确定时停止覆盖并保留副本 |
| 权限和本机数据 | [逐窗权限](evidence/verification.md#p1b-windows)和[系统凭据](evidence/verification.md#p1b-vault)已做隔离回归。后台联网默认关闭，分类清理先预览。见[联网与留存说明](../../privacy.md) |
| 安装和公开分发 | [依赖处置](evidence/second-batch-advisory-review.csv)、[组件与许可](evidence/second-batch-components.csv)、[材料来源](evidence/verification.md#p1b-materials)、[更新验签](evidence/verification.md#p1b-assets)和[安装前停服](evidence/verification.md#p1b-install)已有本地证据。[R05](evidence/verification.md#p1-install) 仍待实际升级验收 |
| 规模增长 | 同机 1 万个实际工作区文件的 [Git 快照](04-performance.md#b01) P95 从 11.53 秒降至 **7.43 秒**，下降 35.5%。1 万份[会话重复切日](04-performance.md#b03)命中和空日期 P95 分别为 **728、735 毫秒**，与修复前对照的内容和顺序一致 |

## 验证概况

**第四批 P2**　[A03 的八处职责拆分](evidence/verification.md#batch4-p2)通过 461 项常规回归，另有 1 项生产资源嵌入检查通过。

**第三批 P2**　前端 218 项、Rust 229 项通过，较第二批 P2 新增 26 项。已核对[热度与资源限制](evidence/verification.md#p3b-b02)、[草稿和跨月记录](evidence/verification.md#p3b-f08)、[路径和历史重跑](evidence/verification.md#p3b-f11)、[键盘和双语提示](evidence/verification.md#p3b-u03)。数据库 v12 仅用隔离样本迁移。跨平台文件系统、真实托盘、读屏和窗口关闭后内存回落仍待[实机验收](06-ux-compatibility.md)。

**第二批 P2**　前端 203 项、Rust 218 项通过，较第三批 P1 新增 35 项。Windows 上 3 个 Node.js 版本和 2 个 Rust 版本分别通过回归。见[更新状态](evidence/verification.md#p2-r04)、[工具链](evidence/verification.md#p2-r06)、[发布权限](evidence/verification.md#p2-r07)、[外部图片](evidence/verification.md#p2-s07)、[技能来源](evidence/verification.md#p2-s08)及[诊断脱敏](evidence/verification.md#p2-s10)。

**第三批 P1**　前端 175 项、Rust 211 项通过，新增 10 项回归。类型检查、ESLint、Stylelint、前端生产构建和 Rust 优化版复测程序构建通过。Clippy 保留 22 处既有警告。仅在 Windows 合成数据上测量后端与原生 Git，不含窗口绘制。详见[复验方法](evidence/verification.md#batch3-p1)和[81 条测量记录](evidence/third-batch-benchmarks.csv)。

**第二批 P1**　前端 171 项、Rust 205 项通过，比第一批结束时增加 51 项。生产上下文另验 1 项。Node 20 与 24 各跑同一组前端用例，仅计一次。类型、ESLint、Stylelint、生产构建、Windows x64 打包通过。Clippy 仍为原有 22 条。详见[复验范围和限制](evidence/verification.md#batch2-p1)。

**第一批 P1**　前端 132 项、Rust 193 项通过，较上轮增加 83 项。类型检查、ESLint、Stylelint、前端生产构建、Rust 优化库构建和 NSIS 钩子模拟编译通过。Clippy 仍有 22 处既有警告，未新增。未操作用户业务进程或真实数据库。详见[复测方法](evidence/verification.md#batch1-p1)。

**上轮 F01 修复后**　新增 8 个回归用例，常规测试 **242 个通过**（前端 88、Rust 154）。另用 15 个独立仓库核对，9 个按预期阻止提交，5 个正常提交，1 个仅校准索引。前端检查、前端构建及 Rust 优化库构建通过。详见[复验明细](evidence/verification.md#f01-retest)。

**原始审计**　常规用例 **234 个通过**，一个独立性能基准重复 5 次通过。后端 30 分钟合成负载下，242 次查询的结果数符合预期。前端两次测试、检查和构建通过，106 个产物逐文件一致。Rust 优化库构建通过，Clippy 有 27 处去重警告，**格式检查未通过**。两个依赖用户真实数据库的评测有意排除。

未进行浏览器或原生界面操作、三平台实际安装升级、正式签名和在线模型请求。Windows 合成测量不代表其他设备体验。法规适用与发行包的最终合规性仍需结合运营主体和实际分发材料确认。[验证方法及限制](evidence/verification.md)记录了隔离方式、失败重试、数据范围和持续运行观测。各轮隔离产物保留在项目外，未执行清理。

## 报告导航

| 章节 | 重点 |
|---|---|
| [01　安全与信任边界](01-security.md) | 桌面权限、凭据、AI 数据流、预览、技能和系统操作 |
| [02　隐私与开源许可](02-compliance.md) | 后台联网、数据保留、第三方声明和历史材料 |
| [03　功能缺陷与数据完整性](03-functional-defects.md) | Git、跨项目状态、工作记录和服务管理 |
| [04　性能与稳定性](04-performance.md) | 规模对照、原生 Git 成本、搜索截断、会话读取和构建体积 |
| [05　架构与工程质量](05-architecture.md) | SQLite、配置恢复、模块职责及上次审计 18 项对应关系 |
| [06　交互与兼容性](06-ux-compatibility.md) | 端口反馈、键盘操作、语言及实机验收矩阵 |
| [07　依赖与发布](07-release.md) | 公开公告、工具链、更新、旧版迁移和 CI |
| [08　整改顺序与复验标准](08-remediation.md) | 46 项分四批处理，附每项验收条件及停止、回退建议 |

**数据附件**　[问题清单](evidence/findings.csv) · [组件与许可](evidence/components.csv) · [公告匹配](evidence/advisories.csv) · [初审 820 条测量](evidence/benchmarks.csv) · [第三批 81 条测量](evidence/third-batch-benchmarks.csv) · [30 分钟连续采样](evidence/soak.csv)

**发布判断**　各批次的本地复验不等同于整版放行。优先补验 [R05 安装场景](evidence/verification.md#p1-install)、[平台进程操作](evidence/verification.md#p1-port)及[桌面实机交互](06-ux-compatibility.md)。其他批次按[原清单](08-remediation.md)保留。
