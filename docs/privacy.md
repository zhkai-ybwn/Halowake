# Halowake 联网、数据留存与清理

适用于包含“后台联网”和分类清理设置的桌面构建。旧版行为可能不同。[English](#english)

## 哪些操作会联网

新装和没有授权记录的升级默认关闭两项后台联网。到“设置”分别启用或关闭。保存失败、目的地址列表改变或检测到离线时，不再启动对应的后台请求。撤回不会收回已送达的数据。

| 操作 | 目的地、时机及发送内容 |
|---|---|
| 应用更新 | 启用后，启动约 3 秒向 `github.com/zhkai-ybwn/Halowake/releases/latest/download/latest.json` 请求更新清单，下载可能重定向到 GitHub 的资源服务。关闭时请在“关于”中手动检查更新。 |
| 技能目录 | 启用后，首次加载或缓存超过 6 小时时从 `raw.githubusercontent.com` 获取公开目录，失败后可向 `cdn.jsdelivr.net` 重试。关闭时使用内置或已缓存的目录，仍可主动同步。 |
| 文档和技能说明中的外部图片 | 默认不加载。选择允许后，当前文档可向所选 HTTPS 来源请求图片，地址可能包含路径和查询参数。请求不附带 Cookie 或来源页信息，不跟随重定向。可撤回，切换文档后需重新允许。已送达的请求无法撤回。 |
| 技能来源与安装 | 查看来源指南和发起安装时，会先用 Git 查询 GitHub 上的提交，再按该提交向 `raw.githubusercontent.com` 请求说明。连接或服务异常时可向 `cdn.jsdelivr.net` 重试。确认后克隆，版本变化时需重新核对。取消安装不会撤回此前的查询。 |
| 手动操作 | 检查已安装技能的更新及 Git 远端操作可能联系来源仓库或配置的远端。Git 可能使用系统代理、凭据助手及本地 Git 配置。 |
| 生成提交信息 | 先核对预览、服务地址与模型。发送时，所选变更、文件名和提示词上下文交给配置的模型端点，使用密钥时由本机后端附加凭据。用户复制给外部工具的会话、报告等由接收方处理。 |

连接对方可看到来源 IP、时间和请求信息。代理的可见范围取决于协议与配置。上述后台开关不控制文档中的远程图片、外部链接、项目进程或第三方工具。需要严格离线时，请使用系统网络控制。远端服务的保存期限和删除渠道由各服务提供方决定。

## 哪些记录留在设备上

应用数据目录内的 `lumina.db`、应用配置目录、WebView 本地存储、系统凭据库和项目文件各自独立。请在“设置 → 本地存储”选择类别、核对预览后确认。取消不会执行该次清理，预览 5 分钟后失效。文件与数据库分步处理，部分失败时请核对提示并重新预览。

| 类别 | 期限与删除边界 |
|---|---|
| 过期记录 | 默认启用自动清理，默认保留 90 天，自动检查间隔至少 24 小时。Git 提交和 DevDock 运行历史按记录到期时间或设置期限清理，旧审查按自身到期时间且排除固定项。应用缓存、日志、界面提交信息和最近命令按设置期限清理。关闭自动清理后仍可手动处理。 |
| 旧账户、旧审查 | 可分开清除本机旧额度账户或全部旧审查。后者包括固定项、文件快照、发现项和调用记录，保留自定义规则。删除本地账户记录不会撤销服务商令牌。 |
| 技能 | 单独清理安装历史和重试记录会保留已安装技能及来源标记。目录缓存与搜索索引可随同步更新。 |
| 模型配置 | 模型设置保留到编辑或移除。新密钥写入 Windows 凭据管理器、macOS 钥匙串或 Linux Secret Service，数据库保留引用。凭据库不可用时请先解锁并重试。移除本机密钥后，仍须按需到服务商处撤销。 |
| 旧版副本 | 迁移时核对回读结果，无法核对的旧 `ai-settings.json` 或界面副本可能仍含明文。先确认新配置可用，再单独清理旧副本。清理不替换现有模型或删除系统凭据。 |
| 其他本机资料 | 应用设置、模板、数据库备份、项目配置、导出文件、原始 Agent 会话及旧项目中的 `.lumina/commit-prompt-debug.json` 不在上述清理范围。检查来源、备份和同步目录后自行选择保留或移除。Agent 缓存工具仅处理其单独列出的项目。卸载应用不能保证移除所有副本。 |

DevDock 命令预览、运行历史、日志和复制的诊断文本会遮盖可识别的凭据、认证头和私有路径，并限制长度。旧记录在读取时处理，原有数据库、旧日志和备份不会因此重写。程序自定义的输出仍可能含敏感信息，分享前请逐行检查。

提交反馈请使用虚构的项目、时间与会话标识，先遮盖密钥、文件路径、代码和个人信息。如需报告历史资料问题，请通过仓库列出的维护者联系渠道说明文件和版本，避免在公开问题中附原始数据。发行构建随附第三方许可和适用源码地址，可在“设置 → 关于”离线查阅。

<a id="english"></a>

## English

These settings apply to builds with background network controls and category previews. Both switches default to off on first use and upgrades without recorded consent. Changed destinations require renewed consent. Turning a switch off prevents new background requests. A request already sent may finish.

- **App updates** request the GitHub release manifest above about three seconds after startup if enabled. Downloads may redirect to GitHub asset hosts. Check manually in About when disabled.
- **Skills catalog** requests a public index on first load or after six hours if enabled. The primary host is `raw.githubusercontent.com` with `cdn.jsdelivr.net` as fallback. A built-in or cached index and manual sync remain available.
- **External images** in documents and skill previews are off by default. Allow an HTTPS origin for the current document to request its images. URLs can include paths and query parameters. Requests omit cookies and referrer information and reject redirects. Revoke access at any time. Switching documents resets the permission. Requests already received cannot be recalled.
- **Skill guides and installation** use Git to look up a GitHub commit and fetch the corresponding guide from `raw.githubusercontent.com`, with `cdn.jsdelivr.net` as a fallback for connection or service errors. These lookups happen before you confirm installation. If the cloned revision differs, review it again.
- **Manual actions** may contact skill repositories, Git remotes and the selected model endpoint. Review the prompt, filenames, changes and destination before sending. Git can use configured proxies and credential helpers. A recipient can observe connection metadata and controls its own retention. These switches do not restrict remote document images, links or processes you run. Use OS controls for strict offline operation.

In Settings → Local storage, select a category and review the counts. Cancel to leave the selection untouched. Previews expire after five minutes. Review partial failures and preview again before retrying.

- Automatic cleanup defaults to 90 days, at most once per 24 hours. Git and DevDock records can expire earlier. Unpinned reviews use their own expiry. App cache, logs and recent command and commit entries use the configured cutoff.
- Separate choices remove local legacy accounts, all old reviews including pinned entries and their snapshots, or skill installation history. They preserve remote accounts, custom rules and installed skills. Revoke provider tokens separately.
- Model credentials use Windows Credential Manager, macOS Keychain or Linux Secret Service. Unlock the store to retry migration. Database settings hold references. Remove a key in model settings. Older `ai-settings.json` and WebView copies may still hold secrets if verification failed. Check the current settings before clearing those copies separately.
- Settings, templates, backups, project files, exports, agent sessions and old `.lumina/commit-prompt-debug.json` files are outside this cleanup. Inspect originals, synced copies and backups individually. Agent cache actions cover only their stated targets. Uninstalling may leave copies.

DevDock command previews, history, logs and copied diagnostics are shortened and filtered for recognizable credentials, authorization headers and private paths. Reading older records filters the displayed text without rewriting older databases, logs or backups. Review output before sharing, especially output from custom scripts.

Use fictional data in reports. Keep credentials, session IDs and screenshots containing private content out of public issues. Report concerns to the repository maintainer using the affected path and version. Open Settings → About for bundled licenses, attribution and source links.
