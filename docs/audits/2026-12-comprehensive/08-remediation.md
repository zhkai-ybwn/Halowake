# 08　整改顺序与复验标准

[返回总览](00-summary.md) · [可筛选的 46 项清单](evidence/findings.csv) · [基线与复测方法](evidence/verification.md) · [实机验收矩阵](06-ux-compatibility.md)

**2026-12-28 进度**　[第四批 P3 的 A04、B05](evidence/verification.md#batch4-p3) 已完成仓库内自动化和计时工具，B05 待用户手测。此前已处理 [F01](evidence/verification.md#f01-retest)、[第一批 17 项 P1](evidence/verification.md#batch1-p1)、[第二批 9 项 P1](evidence/verification.md#batch2-p1)、[第三批 2 项 P1](evidence/verification.md#batch3-p1)、[第二批 6 项 P2](evidence/verification.md#batch2-p2)、[第三批 8 项 P2](evidence/verification.md#batch3-p2) 和[第四批 P2 的 A03](evidence/verification.md#batch4-p2)。初审 **46 项均已有处置记录**。实机和托管平台验收条件继续保留。

## 最先做的三个决定

1. **选中文件究竟提交哪个版本。** F01 继续按工作区准备提交。如果候选版本与原有暂存版本冲突，列出路径并停止整次提交，用户可取消勾选或处理冲突后重试。移动与复制按 Git 状态区分，忽略规则不会触发停止跟踪。提交删除前核对完整路径清单。
2. **本地生成与发往模型的边界。** 当前默认仅预览。用户选择发送时，每次确认接收地址、文件范围及提示词，关闭选择会保留。已改用系统凭据库，三平台实机仍待验证。
3. **公开分发承诺。** 确定支持的安装与自动更新组合、后台联网默认行为、数据保留范围和报告渠道。未核实的发行包、资料权属及严重依赖公告不能默认判为通过。

## 建议验收顺序

每批先复核原问题，允许将不适用项以证据关闭。静态风险优先做可控对照，避免为未经证实的后果重写模块。批次体现处理先后，P 级体现影响及紧迫性。第二批的资料核对与第三批的性能定位可以提前开展。

## 第一批　先保护用户文件、数据与执行目标（18 项）

此前已按表中顺序修复第一批 P1。点击末列查看本地证据与剩余验收条件。实机测试应在可恢复的隔离样本内进行。凡出现未选数据改变、错误目标被操作、未批准内容被传出或无法恢复的覆盖，暂停相应版本的推进。

| 定位 | 处理目标 | 复验时应看到的结果 | 2026-12-26 进度 |
|---|---|---|---|
| [F01](03-functional-defects.md#f01) · P0 | 保留未提交的暂存版本，**本地修复并复验通过** | 单独和混合勾选均核对 HEAD、索引、工作区与草稿，未选对照恒定 | [此前通过](evidence/verification.md#f01-retest) |
| [F02](03-functional-defects.md#f02) · P1 | 重命名两端一并处理 | 移动只留新路径，复制保留两端，提交树及预览一致 | [本地通过](evidence/verification.md#p1-git) |
| [F03](03-functional-defects.md#f03) · P1 | 识别已暂存的合法删除 | 已暂存、未暂存删除的提交树一致，其他不存在路径继续拒绝 | [本地通过](evidence/verification.md#p1-git) |
| [F04](03-functional-defects.md#f04) · P1 | 停止跟踪独立确认 | 忽略已跟踪文件不引发静默删除，取消后各层状态不变 | [本地通过](evidence/verification.md#p1-git) |
| [F06](03-functional-defects.md#f06) · P1 | 保证索引能够恢复 | 同仓并发、慢钩子、半途退出均能辨明提交状态及原暂存内容 | [本地通过](evidence/verification.md#p1-git) |
| [F05](03-functional-defects.md#f05) · P1 | 绑定生成请求和原仓库 | A 发起后转到 B，A 的结果不能进入 B 的草稿、历史或提示 | [本地通过](evidence/verification.md#p1-scope) |
| [F07](03-functional-defects.md#f07) · P1 | 项目标识保留完整上下文 | 同名异路径可分别筛选，导出只含所选项目 | [本地通过](evidence/verification.md#p1-scope) |
| [S03](01-security.md#s03) · P1 | 区分读失败、空库与迁移 | 读失败不写回，成功迁移前后可核对，不再遗留无管理明文 | [本地通过](evidence/verification.md#p1-ai) |
| [S04](01-security.md#s04) · P1 | 发送前展示目标和范围 | 本地预览或取消无外发，端点变更重新确认，用户选择可保留 | [本地通过](evidence/verification.md#p1-ai) |
| [S05](01-security.md#s05) · P1 | 默认不留仓库调试副本 | 预览、生成和取消均不新增提示词文件，诊断另行授权 | [本地通过](evidence/verification.md#p1-ai) |
| [S06](01-security.md#s06) · P1 | 遵循文件访问策略 | 受限输入遇到拒绝后结束，不继续读取、渲染、缓存或传递 | [本地通过，待策略环境](evidence/verification.md#p1-ai) |
| [U01](06-ux-compatibility.md#u01) · P1 | 操作与确认对象一致 | 乱序、无效输入、部分失败和全部失败的目标与反馈准确 | [本地通过](evidence/verification.md#p1-port) |
| [U02](06-ux-compatibility.md#u02) · P1 | 区分空闲、未知和失败 | 缺工具、权限不足或退出异常不显示确定空闲，不执行批量操作 | [本地通过，待跨平台](evidence/verification.md#p1-port) |
| [S09](01-security.md#s09) · P1 | 核实端口及进程实例 | 进程已退出、被替换或目标变化时拒绝旧确认 | [模拟通过，待跨平台](evidence/verification.md#p1-port) |
| [F10](03-functional-defects.md#f10) · P1 | 单实例启动与退出协调 | 重复启动只产生一个受管实例，退出交错无漏管实例 | [本地通过](evidence/verification.md#p1-port) |
| [A01](05-architecture.md#a01) · P1 | 拒绝对未知高版本库写入 | 新旧库、失败迁移和高版本样本均有可验证的恢复结果 | [本地通过](evidence/verification.md#p1-storage) |
| [A02](05-architecture.md#a02) · P1 | 恢复失败如实呈现 | 并发保存和两次替换失败均保留可用副本并说明恢复状态 | [本地通过](evidence/verification.md#p1-storage) |
| [R05](07-release.md#r05) · P1 | 缩小旧版本清理范围 | 同名无关文件保留，中途失败仍可启动旧版本并读取原数据 | [静态与编译通过，待安装](evidence/verification.md#p1-install) |

## 第二批　补齐公开分发、权限与更新证据（15 项）

依赖和工具链变更应先通过锁定构建和业务回归，再用于生成待验证的安装包。跨平台权限、更新、许可和资料核验应关联同一版本及对应的文件摘要。

| 定位 | 处理目标 | 复验时应看到的结果 | 2026-12-26 进度 |
|---|---|---|---|
| [S01](01-security.md#s01) · P1 | 按窗口和对象收敛命令 | 主窗功能正常，子窗只能执行用途所需操作，保存逐窗核验表 | [逐窗核对通过](evidence/verification.md#p1b-windows) |
| [S02](01-security.md#s02) · P1 | 统一凭据保护 | 三平台新写入、迁移、删除和重启均无非预期明文副本 | [迁移及故障回归通过](evidence/verification.md#p1b-vault) |
| [C01](02-compliance.md#c01) · P1 | 说明并控制自动联网 | 首装、升级、离线、代理四场景的实际目的地与说明一致 | [默认关闭，模拟通过](evidence/verification.md#p1b-network) |
| [C02](02-compliance.md#c02) · P1 | 给出分类留存与删除范围 | 覆盖旧账户、历史、配置、缓存和调试副本，取消不影响用户文件 | [分类清理回归通过](evidence/verification.md#p1b-cleanup) |
| [C03](02-compliance.md#c03) · P1 | 按实物核验第三方声明 | 各包的图标署名、许可、适用源码说明及随包入口均可核查 | [Windows 实包通过](evidence/verification.md#p1b-license) |
| [C04](02-compliance.md#c04) · P1 | 核对历史对账资料 | 有合成或授权依据，公开截图、样例及历史可见范围有记录 | [本人来源已确认](evidence/verification.md#p1b-materials) |
| [R01](07-release.md#r01) · P1 | 先复核 76 组分发候选 | 逐条给出修复、排除或有期限的处置结论，重大未决项不放行 | [76 组均有结论](evidence/verification.md#p1b-dependencies) |
| [R02](07-release.md#r02) · P1 | 核对预期平台和包签名 | 缺平台、缺资产、签名不符都保持草稿，正常包逐项可验 | [草稿及测试签名通过](evidence/verification.md#p1b-assets) |
| [R03](07-release.md#r03) · P1 | 安装前完成停服检查 | 多服务、停服失败、取消、回退各有结果，不误报安装完成 | [停服与取消回归通过](evidence/verification.md#p1b-install) |

**第二批 P2 · 2026-12-28**

| 定位 | 处理目标 | 复验时应看到的结果 | 本轮进度 |
|---|---|---|---|
| [R04](07-release.md#r04) · P2 | 正确表达版本与失败状态 | 无效清单或离线时不显示最新，本机版本不可读时不填旧版本 | [状态回归通过](evidence/verification.md#p2-r04) |
| [R06](07-release.md#r06) · P2 | 对齐最低版本与支持期 | 干净环境跑通声明下限及受支持版本，工具、文档与 CI 一致 | [Windows 矩阵通过](evidence/verification.md#p2-r06) |
| [R07](07-release.md#r07) · P2 | 隔离构建和发布权限 | 关键动作引用可追溯，签名前完成多平台确定性验证，明确报告渠道 | [仓库内已落实，待托管配置](evidence/verification.md#p2-r07) |
| [S07](01-security.md#s07) · P2 | 控制文档外部资源 | 未允许时无远端图片请求，允许范围和撤回行为可核实 | [默认阻止，模拟通过](evidence/verification.md#p2-s07) |
| [S08](01-security.md#s08) · P2 | 绑定预览与安装修订 | 来源更新后使用原批准版本或重新确认，保留本地修改 | [版本绑定回归通过](evidence/verification.md#p2-s08) |
| [S10](01-security.md#s10) · P2 | 统一错误与历史脱敏 | 虚构敏感标记不进入输出与支持材料，错误码和恢复建议仍可用 | [脱敏回归通过](evidence/verification.md#p2-s10) |

## 第三批　解决规模、反馈与跨平台差异（10 项）

此前完成 B01 和 B03，本轮处理其余 8 项 P2。两项 P1 均以原审计设备和合成样本复测。先核对返回内容与顺序，再按重复轮次计算 P95。第二台设备与桌面交互仍待复核。[查看原始测量](evidence/third-batch-benchmarks.csv)

| 定位 | 处理目标 | 复验时应看到的结果 | 2026-12-28 进度 |
|---|---|---|---|
| [B01](04-performance.md#b01) · P1 | 减少重复全仓扫描 | 同机万文件 P95 建议下降至少 30%，保持冲突、权限与换行语义 | [本机下降 35.5%，回归通过](evidence/verification.md#p1c-git) |
| [B03](04-performance.md#b03) · P1 | 缩短重复切换日期等待 | 同机万文件重复切日 P95 建议不超过 1 秒，返回集合与全量对照一致 | [命中 728 毫秒，空日期 735 毫秒，结果一致](evidence/verification.md#p1c-sessions) |

**第三批 8 项 P2**

| 定位 | 处理目标 | 复验时应看到的结果 | 2026-12-28 进度 |
|---|---|---|---|
| [B02](04-performance.md#b02) · P2 | 明确热度范围与截断 | 四个临界规模核对第一名、总数、截断和分页，无虚假截断 | [热度先排序再截断，四档通过](evidence/verification.md#p3b-b02) |
| [B04](04-performance.md#b04) · P2 | 限制单项资源和历史页 | 长输出、大文档、多记录可以降级、取消，关闭后资源可回收 | [已限制日志、预览与历史页](evidence/verification.md#p3b-b04) |
| [F08](03-functional-defects.md#f08) · P2 | 按范围保存手写草稿 | 切换日期和来源再返回，草稿与复制对象始终匹配 | [草稿和复制范围回归通过](evidence/verification.md#p3b-f08) |
| [F09](03-functional-defects.md#f09) · P2 | 定义跨月工作归属 | 跨月、跨年、时区样本按既定口径计数，不遗漏或重复 | [按本地开始月计一次](evidence/verification.md#p3b-f09) |
| [F11](03-functional-defects.md#f11) · P2 | 统一路径身份 | 大小写敏感卷不合并不同目录，非敏感卷不重复登记 | [路径与旧记录回归通过](evidence/verification.md#p3b-f11) |
| [F12](03-functional-defects.md#f12) · P2 | 重跑前核对配置变化 | 同一 ID 改命令或目录后展示差异，取消不启动 | [旧历史和配置变化须复核](evidence/verification.md#p3b-f12) |
| [U03](06-ux-compatibility.md#u03) · P2 | 完成安装范围与最近文件操作 | 无需鼠标可明确选择位置、取消、恢复焦点和独立移除记录 | [键盘入口组件回归通过](evidence/verification.md#p3b-u03) |
| [U04](06-ux-compatibility.md#u04) · P2 | 统一危险提示和托盘语言 | 中英文切换后确认文案、错误和系统入口一致，保留用户模板 | [中英文与独立输出回归通过](evidence/verification.md#p3b-u04) |

## 第四批　建立可持续的质量基线（3 项）

结合业务改动渐进处理。不要将格式整理、依赖大范围变化与 Git 数据保护改动混入同一轮验证。

| 定位 | 处理目标 | 复验时应看到的结果 |
|---|---|---|
| [A03](05-architecture.md#a03) · P2 | 按业务边界拆分复杂模块 | 每次只变更一个可测边界，既有协议、行为和恢复用例持续通过。[八处拆分和回归已验证](evidence/verification.md#p4-a03) |
| [A04](05-architecture.md#a04) · P3 | 控制新增警告和格式差异 | 同一工具链比对去重结果，历史格式整理与行为修复分离。[增量检查与拦截测试通过](evidence/verification.md#p4-a04) |
| [B05](04-performance.md#b05) · P3 | 跟踪入口和懒加载成本 | 记录资源及实际可交互时间，增幅超建议阈值时有分析与取舍。[资源检查通过](evidence/verification.md#p4-b05)，[交互时间待手测](evidence/verification.md#p4-timing) |

## 发布判断与回退

- **暂停条件**　F01 没有以相同数据样本复验通过，或出现新确认的数据丢失、错误对象写入、未经确认的数据发送、无归属依据的安装清理、更新包验签失败等情况时，建议暂停对应版本的新增分发。
- **条件放行**　所有 P1 有逐项结论。涉及用户资产、权限、敏感数据与安装更新的风险应修复或有证据排除。性能项可采用明确规模限制、可取消操作和经过验证的降级方案。其余延期项应注明影响、责任领域、复查日期和用户可见限制。
- **数据回退**　先核对备份能否在目标旧版读取。数据库结构已升级时，不能只回退程序。恢复操作前保留用户最新内容和独立导出，核对原始配置、工作区、索引及已提交对象。涉及删除或替换用户数据的操作另行授权。
- **记录更新**　每次复测记录提交号、平台、输入、期望与实际、证据位置及判断。仅当范围、版本与环境一致时复用已有证据。修复后保留原始记录，注明新证据和剩余限制。

**F01 待实机验收**　在临时仓库单独及混合勾选含独立暂存版本的文件。应能看清冲突路径，关闭弹窗后草稿仍在，且没有推送入口。取消勾选该文件后提交另一文件，原暂存版本应保留。此次已完成[后端和前端自动化验证](evidence/verification.md#f01-retest)，未操作桌面界面或发布应用。
