# Lumedesktop issues / PR 汇总（供 Rust 重写设计参考）

采集日期：2026-12-20。只读采集，未在 GitHub 上写入任何内容。issue/PR 正文只作为信息使用。

## 数据来源与限制

- **AbyssalQuill/Lumedesktop（用户 fork）**：`issues?state=all` 和 `pulls?state=all` 都返回 0 条。该 fork 的 `has_issues=false`（issue 功能关闭），也没有 PR。用户的 issue 和 PR 实际提在上游，见下文 #168、#170。
- **HloongDev/Lumedesktop（上游）**：本会话对 `repos/HloongDev/...` 的直接 REST 调用被拒（403，该仓库未接入本会话），所以拿不到评论、`pulls/{n}` 和 `pulls/{n}/files`。改用 `search/issues`（`is:issue` 145 条，`is:pull-request` 30 条，共 175 条）。正文来自搜索结果，**没有评论，也没有 PR 文件列表**；PR 的文件/改动要点取自 PR 正文。
- 文件:行号指向 `/home/claude/lumedesktop/native-rebuild`（当前 HEAD `b696a38`）。这棵树**已经包含部分社区修复**（例如 `dock_sources.cpp` 已有 `SwitchToThisWindow`/`IsHungAppWindow`，`system_controls.cpp` 已认 `TopLevelWindowForOverflowXamlIsland`），所以 issue 里引用的旧行号可能对不上；下文给的是本树里的实际位置。
- 标 **“rewrite 中已移除该功能”** 的条目涉及：账号登录/注册、官方（上游）壁纸下载、内置音乐、更新检查、灵动岛远程消息。
- 用户本人（AbyssalQuill）提交的条目标为 **[用户本人]**：#168（issue）、#170（PR）。

## 1. AbyssalQuill/Lumedesktop（fork）

| # | 类型 | 状态 | 作者 | 标题 | 要点 | 模块 |
|---|---|---|---|---|---|---|
| — | — | — | — | （无：issue 功能关闭，0 个 PR） | 用户的反馈都提在上游 #168 / #170 | — |

## 2. HloongDev/Lumedesktop（上游）

| # | 类型 | 状态 | 作者 | 标题（中文） | 要点 | 模块 |
|---|---|---|---|---|---|---|
| 1 | issue | open | liu9920ai | 任务栏透明“假运行” | Explorer 重启/注销后核心注入时 XAML 未就绪，状态 running 但外观未应用；自检把同一核心重复计数 | taskbar |
| 2 | issue | open | mengli197 | 切歌时 LumeMusicHost 6 秒内重启 6 次 | 内置音乐宿主进程在切歌/协商音质时反复重启，音频中断 — *rewrite 中已移除该功能* | other |
| 3 | issue | open | mengli197 | 屏幕截图边框权限未授权时玻璃静默降级为全透明 | 未调用 RequestAccessAsync 主动请求权限，被拒时无 UI 提示 | material |
| 4 | issue | open | mengli197 | 待办弹窗每 250ms 强制置顶压住输入法候选条 | todo_sheet_window 250ms 定时器 HWND_TOPMOST 重排全系统置顶层 | widgets |
| 5 | issue | open | XIANetchan | Win11 26H2 玻璃退回透明：FindWindow("Progman") 返回 0 | 26300 上桌面宿主查找方式失效，需 EnumWindows 兜底 | material |
| 6 | issue | open | mortisume | 液态玻璃采样到桌面宿主下方被隐藏的窗口（Win+D 后全屏游戏透出组件） | GlassScene::SourcesBelow 遇 Progman continue 而非停止遍历 | material |
| 7 | PR | open | xjxjdnsnak-cell | 修复 Dock 和启动台打开应用时工作目录错误 | OpenShellTarget 未传工作目录，EXE/空起始位置 LNK 继承 Lume 工作目录 | dock |
| 8 | issue | open | fant98k | 功能建议：Dock 保持置顶 | 增加 Dock 置顶开关 | dock |
| 9 | issue | open | TheHotSummer448 | bug（Dock 打开商店应用提示无权限） | 从 Dock 启动 Microsoft Store 应用报无权限，需走 AUMID/shell:AppsFolder | dock |
| 10 | issue | open | chaoge1989 | 会做手机那样的一屏二屏吗 | 启动台分页（多屏）需求 | launchpad |
| 11 | issue | open | jxmojx | QQ 邮箱注册验证码发送失败 550 | 账号注册服务端发信被限流 — *rewrite 中已移除该功能* | other |
| 12 | issue | open | shi4h | Dock 固定应用时旁边还显示一个对应图标 | 固定区与运行区未合并，重复图标 | dock |
| 13 | issue | open | banweihua | 玻璃整体失效：CaptureService 被禁用 0x80070422 | WGC 服务禁用时无限重试且无提示 | material |
| 14 | issue | open | banweihua | 玻璃整体失效：CaptureService 被禁用（重复） | 同 #13 | material |
| 15 | issue | open | bigbigee | 软件设置里很多功能点击没反应 | 设置页控件无响应（无细节） | settings |
| 16 | issue | open | mochadangao | 收纳盒右键菜单关闭后所有桌面组件消失 | 菜单销毁瞬间前台交接清掉 foregroundDesktop，Place() 把组件插到被抬高的桌面宿主下方 | widgets |
| 17 | issue | open | mochadangao | 收纳盒右键菜单接入 Windows Shell 菜单，消除“移除/删除”歧义 | 条目右键缺 Shell 上下文菜单；移除/删除文案与图标相同易误删 | widgets |
| 18 | issue | closed | mochadangao | 点击 Windows 任务栏后收纳盒/组件消失 | IsDesktopInteractionForeground 不认 Shell_TrayWnd，同 #16 层级重排 | widgets |
| 19 | issue | open | yingmingfang461915792-droid | 关闭 Dock 后如何恢复被隐藏的原生任务栏 | 关闭 Dock/退出时原生任务栏未恢复 | taskbar |
| 20 | issue | open | 3145172297-max | Win11 24H2 玻璃持续 transparent-fallback：抓 Progman 返回 0x80070057 | Progman 带 WS_EX_NOREDIRECTIONBITMAP，CreateForWindow 失败；需显示器级捕获或静态壁纸回退 | material |
| 21 | issue | open | jiale-hb | 内存泄漏：LumeShell 空闲时工作集线性增长约 6.4 MB/分钟 | 原生主进程空闲泄漏（Dock+灵动岛+收纳盒），疑与周期路径/材质回退有关 | performance |
| 22 | PR | open | yjitiu | 修复：帧预算、玻璃可见性、壁纸遮挡与灵动岛材质迁移 | 启动台 90Hz 帧预算、材质未就绪画实心面板、最大化窗口也暂停视频壁纸、拆分权限诊断、灵动岛偏好迁移 | performance |
| 23 | PR | open | jiale-hb | 构建：支持 MSVC 14.51（VS 2026）及非标准路径 VS | experimental/coroutine 变硬错误、vswhere 找不到安装 | install/startup |
| 24 | issue | open | WLDF0224 | 1.1.5 稀疏包身份导致控制中心读不到 Wi-Fi | 通知身份 MSIX 清单缺 location/radios 能力，WinRT Radio/Wlan 访问被拒 | control center |
| 25 | issue | open | fengyanhao123 | QQ/微信关到后台后 Dock 只能再开登录窗口 | 托盘隐藏窗口不被识别为运行中，点击重新启动新实例 | dock |
| 26 | issue | open | a17434024758-dotcom | Dock 与启动台支持自由拖动定位与缩放 | 功能请求：像素级位置/尺寸、启动台独立位置 | dock |
| 27 | issue | open | yangxiaoru1210-blip | 手机端注册邮箱/手机号通道均失败 | 账号注册服务端配置错误 — *rewrite 中已移除该功能* | other |
| 28 | issue | open | Cheney-James | 控制中心偶发打不开、Wi-Fi 识别不到 | 控制中心不响应 + Wi-Fi 板块空 | control center |
| 29 | issue | open | Dri7t | 功能建议：Dock 加一个时间 | Dock 时钟项 | dock |
| 30 | issue | open | 25115 | 注册不了就无法设置开机自启 | 开机自启被账号登录门控 — *rewrite 中已移除该功能* | install/startup |
| 31 | issue | open | zzy7788-xbbw | 多屏混合刷新率下多路动态壁纸导致全屏周期闪烁 | 3 个 mpv 实例在 155/300/60Hz 同时 Present；仅主屏动态不闪 | wallpaper |
| 32 | PR | open | XIANetchan | PR：玻璃不再显示已不在屏幕上的窗口 | SourcesBelow 在桌面宿主处终止遍历并追加桌面层 | material |
| 33 | PR | open | XIANetchan | PR：非打包构建也能用无边框捕获 | capability==3 且无包身份时视为允许 | material |
| 34 | issue | open | yuping8384 | Win11 23H2 官方动态壁纸只显示静态图 | 动态壁纸不播放 — *rewrite 中已移除该功能* | wallpaper |
| 35 | issue | open | XIANetchan | 提权进程没有最小化/恢复动效 | CBT 钩子无法注入更高完整性进程 | other |
| 36 | issue | open | Wuliaabeat | 注册验证码邮件 550 限流 | 同 #11 — *rewrite 中已移除该功能* | other |
| 37 | issue | open | Usernmae-1326546 | 功能建议：收纳盒条目重命名/属性/复制路径 | 收纳盒条目缺 F2、Alt+Enter 等文件操作 | widgets |
| 38 | issue | open | Usernmae-1326546 | 功能建议（重复 #37） | 同 #37 | widgets |
| 39 | issue | open | yuping8384 | 新用户无法注册 535 | 账号注册发信失败 — *rewrite 中已移除该功能* | other |
| 40 | issue | closed | suyuerun | 壁纸要充值才能用吗 | 官方壁纸付费墙疑问 — *rewrite 中已移除该功能* | wallpaper |
| 41 | issue | open | wutianyu1949-dotcom | 控制中心蓝牙详情页一直“正在读取…” | 未配对设备枚举 FindAllAsync 同步等待 30s 阻塞串行队列 | control center |
| 42 | issue | open | Mrsunssss | 1.1.5 英雄联盟独占全屏下鼠标指针不可见 | 独占全屏未被识别，壁纸持续重建 GPU 资源未 park；疑与硬件光标冲突 | wallpaper |
| 43 | issue | open | wutianyu1949-dotcom | 部分曲目有歌词却显示暂无歌词 | 按固定版本取歌词命中空记录 — *rewrite 中已移除该功能* | other |
| 44 | issue | open | wuhp147 | 组件材质全部回退透明（Win11 24H2 + RX 6750 GRE） | 材质层未挂载；LumeMinimizeHook64.dll 注入 taskhostw/svchost 崩溃 | material |
| 45 | issue | open | kevin819931-lgtm | 灵动岛微信/QQ 通知“轻点打开应用”无效 | OpenApp 用 IsWindowVisible 过滤托盘隐藏窗口，Popup 来源不回退 OpenInstalledApp，无日志 | island |
| 46 | issue | open | kevin819931-lgtm | 汽水音乐登录后全部无法播放 | 加密音源被跳过、错误降级、音乐模块零日志 — *rewrite 中已移除该功能* | other |
| 47 | issue | open | kevin819931-lgtm | 播放失败时自动跳下一首 | 内置音乐队列功能请求 — *rewrite 中已移除该功能* | other |
| 48 | PR | closed | hl243163-rgb | fix(taskbar)：掉线看门狗，连续掉线时退回系统任务栏（重复） | 同 #49 | taskbar |
| 49 | PR | closed | hl243163-rgb | fix(taskbar)：掉线看门狗，连续掉线或卡死时退回系统任务栏 | 5 分钟 3 次掉线或 30s 未就绪则恢复原生任务栏；窗口被留在 -21333 屏外 | taskbar |
| 50 | issue | open | 2915016992-sudo | 音乐运行时热更新未刷新 inventory | 音乐组件下载失败 — *rewrite 中已移除该功能* | other |
| 51 | issue | open | baichaqianshi | 音乐页数据无法读取 | 宿主字段超出 UI 白名单 + 响应超出读取上限被静默丢弃 — *rewrite 中已移除该功能* | other |
| 52 | issue | open | jzjbyq | 桌面图标/任务栏透明后文字颜色不随背景自适应；缺托盘图标管理 | 文字对比度自适应 + 托盘入口 | taskbar |
| 53 | issue | open | jzjbyq | 桌面图标/任务栏透明后文字颜色不自适应（重复） | 同 #52 | taskbar |
| 54 | issue | open | Void-Exp1orer-818 | Win11 26300 应用官方动态壁纸 MPV_IPC_TIMEOUT | loadfile lume:// 后 mpv 无应答（官方加密壁纸包） — *rewrite 中已移除该功能* | wallpaper |
| 55 | PR | open | XIANetchan | fix(dock)：重命名时把键盘焦点交给输入框 | BeginRename 只 SetFocus，非前台窗口静默失败 | launchpad |
| 56 | PR | open | XIANetchan | fix(dock)：忽略偏好文件里不认识的键 | Decode 按键总数校验，跨版本多一个键整个文件作废，Dock 消失 | dock |
| 57 | issue | open | yzk1236666 | Dock 运行区预览缺少窗口标题 | 多窗口缩略图无标题无法区分 | dock |
| 58 | issue | open | a17434024758-dotcom | 双屏暂停/停放后恢复时偶发一屏 mpv 退出或 IPC 超时 | 多屏恢复非逐屏独立、无重试与首帧确认 | wallpaper |
| 59 | PR | open | XIANetchan | fix(shell)：预置每用户 UI 镜像，防清理软件删光界面 | WebView2 UI 文件被清理软件删除后无法恢复 | install/startup |
| 60 | issue | open | lsx-xyg | 灵动岛不显示网易云；如何彻底隐藏系统任务栏 | SMTC 来源识别 + 任务栏完全隐藏 | island |
| 61 | issue | open | Usernmae-1326546 | 最大化应用关闭/最小化后短暂露出系统壁纸约 1 秒 | 壁纸被 park 后恢复慢，露出系统 TranscodedWallpaper | wallpaper |
| 62 | issue | open | xiansheng521 | 建议：顶部任务栏、Dock 悬停放大缩略图、Dock 自动隐藏 | 功能请求 | dock |
| 63 | issue | open | Asual-c | 功能建议：任务栏频谱条 | 任务栏音频频谱 | taskbar |
| 64 | issue | open | javaname | 增加已运行程序/托盘图标菜单 | 控制中心旁加托盘溢出入口 | tray |
| 65 | issue | open | christan12 | Win10 22H2 所有玻璃材质无法启用 0x80070032 | Win10 缺 IsBorderRequired 等 WGC 能力，无回退 | material |
| 66 | issue | open | Morty4664 | Win11 任务栏透明化失败 | 无细节 | taskbar |
| 67 | issue | open | Usernmae-1326546 | 控制中心 Wi-Fi 已连接但详情显示异常 | Wi-Fi 详情页状态错误 | control center |
| 68 | issue | open | revie999 | 右键图标增加原生 Win11 菜单 | Dock 图标右键缺 Shell 上下文菜单 | dock |
| 69 | issue | open | wynxing | [RFC] 移除 WebView2 与重型前端栈，原生 D2D/D3D11 轻量化 | WebView2 占 300-400MB，原生化后管理窗冷启 <30ms、~70MB | performance |
| 70 | PR | open | wynxing | refactor(host)：合并 LumeMusicHost 与 LumeIconHost 进 LumeShell | 减少辅助进程 | performance |
| 71 | issue | open | yin-chentao | 一直在删文件到回收站 | 状态心跳文件走回收站删除，回收站被刷满 | other |
| 72 | issue | open | snrt19930918 | 控制中心 Wi-Fi/蓝牙列表长期“正在读取” | 未配对蓝牙枚举各 30s 超时，独占串行 worker | control center |
| 73 | issue | open | ixxKoi | 任务栏核心以管理员运行时启动即崩溃 0x800401E3 | 高完整性核心跨完整性 attach XAML 诊断失败后 fail fast | taskbar |
| 74 | issue | open | ElfenZ | LumeLauncher.exe 是空实现 | RunLauncher 直接 return 0 | install/startup |
| 75 | issue | open | wang10085299 | 灵动岛建议鼠标悬停时加展示 | 悬停预览功能请求 | island |
| 76 | issue | open | zc1909 | Win10 开机自启进不去桌面；Dock/组件底色改不了；托盘跑到左上角 | Win10 兼容性多处问题 | install/startup |
| 77 | issue | open | hyglh | 在线壁纸无法加载：static.lumedesktop.com TLS alert 80 | 官方 CDN TLS 错误 — *rewrite 中已移除该功能* | wallpaper |
| 78 | issue | open | wx08h | 天气组件增加河北城市并支持自定义城市 | 城市列表不全 | widgets |
| 79 | issue | open | PistolDev | 内置音乐播放器入口过于隐蔽 | 音乐入口 — *rewrite 中已移除该功能* | other |
| 80 | issue | open | haoy85240-wq | Win11 23H2 Progman 采集 0x80070057，启动台与材质全透明 | 23H2 无 NOREDIRECTIONBITMAP 也失败，需显示器级捕获/回退 | material |
| 81 | issue | open | lone-life | 托盘打不开 | Dock 托盘按钮点了无效（截图） | tray |
| 82 | issue | open | wwww-start | 顶部胶囊下拉展开有延迟、白块闪烁、渲染撕裂 | 拖拽不跟手、未就绪帧被呈现、前景与玻璃两套合成不同步 | island |
| 83 | issue | open | bourner718 | 建议：返回桌面图标和第三方消息通知 | Dock 显示桌面按钮 + 通知 | dock |
| 84 | PR | open | wwww-start | fix(dynamic-island)：修复下拉跟手延迟、白块闪烁与玻璃同步跳变 | 下拉手势状态机、预热舞台、未就绪帧不呈现 | island |
| 85 | issue | open | best-cv | 灵动岛卡壳不触发 | 灵动岛卡在顶部不展开 | island |
| 86 | issue | open | s0faraway | 任务栏自动显隐动画帧数低 | auto-hide 动画不顺滑 | taskbar |
| 87 | PR | open | wwww-start | feat(island,tray)：修复展开鼠标卡顿与材质闪烁，卡片拖拽排序，三材质托盘弹窗 | 去掉 UI 线程 WH_MOUSE_LL 改 Raw Input；固定最大舞台零 ResizeBuffers | island |
| 88 | issue | open | p8054076283-del | Dock 无法操作管理员权限窗口（UIPI） | ShowWindow/SetWindowPos/AttachThreadInput 对高完整性窗口失败 | dock |
| 89 | issue | open | xiahan1996 | 灵动岛增加飞书消息提醒 | 通知来源扩展 | island |
| 90 | issue | open | Jiangpf9611 | 建议：时间显示秒、控制中心托盘图标、返回桌面 | 功能请求 | dock |
| 91 | issue | open | Jiangpf9611 | 建议：桌面歌词 | 内置音乐歌词 — *rewrite 中已移除该功能* | other |
| 92 | issue | open | Cirus2box | Dock 常驻区与运行区不合并：重复图标、微信多开、浏览器无法开新窗口 | 点常驻图标不先检测已运行实例（含托盘隐藏）；缺“新建窗口”入口 | dock |
| 93 | issue | open | zhul2018 | 任务栏透明主键缺失，请检查安装文件 | 任务栏 payload 校验/定位失败 | taskbar |
| 94 | issue | open | j64320257-creator | 内置音乐截取片段小导致卡顿 | 音乐缓冲 — *rewrite 中已移除该功能* | other |
| 95 | issue | open | 18076791644 | 希望增加 Dock 功能 | 空 | dock |
| 96 | issue | open | 18076791644 | 一些功能建议 | 综合建议 | other |
| 97 | issue | open | 15957175754-rgb | 播放时系统媒体会话不发布封面 | image/jpg 被拒 — *rewrite 中已移除该功能* | other |
| 98 | issue | open | 15957175754-rgb | 部分网易云歌曲暂无歌词 | 歌词接口不回退 — *rewrite 中已移除该功能* | other |
| 99 | issue | open | 15957175754-rgb | 网易云音乐库分栏失效 | 歌单数量不全 — *rewrite 中已移除该功能* | other |
| 100 | issue | open | li1in233 | 开启 Dock 后游戏掉帧、全屏鼠标消失；Dock 快速关窗、隐藏图标 | Dock 在无边框游戏下持续渲染 | performance |
| 101 | issue | open | 174533 | 登录页全白屏（auth 503） | 账号服务 — *rewrite 中已移除该功能* | other |
| 102 | PR | open | YangSamT9 | fix(glass)：平衡模式游戏中暂停组件玻璃，修正另一屏游戏 FPS 不稳 | 玻璃 worker 全局 WinEvent 钩子每次鼠标移动都唤醒重渲染；游戏时无 SetGameIdle | material |
| 103 | PR | open | YangSamT9 | build(minimize)：修正 PowerShell 5.1 下 minimize host 构建失败 | native 参数引号与 stderr 终止性错误 | install/startup |
| 104 | issue | open | 174533 | 补充：登录恢复但壁纸下载授权接口间歇 503 | 官方壁纸下载授权 — *rewrite 中已移除该功能* | wallpaper |
| 105 | issue | open | aa0955793703-lab | Win11 26H2 液态玻璃总是回退透明 access=2 identityResult=122 | 无边框捕获权限检查失败 | material |
| 106 | issue | open | YannFang2002 | 关于组件的问题与反馈 | 组件设置跳转失败、音乐时长、自动收纳建新组件、Dock 控制中心打不开托盘、灵动岛误显示“已拷贝” | widgets |
| 107 | issue | open | yangling1970 | 待办组件支持显示未来 7 天/全部未完成 | 显示范围写死今天 | widgets |
| 108 | issue | open | XXaviery | Dock 图标间隙悬停回缩、应用切换响应慢 | 间隙失去悬停导致回缩；点击时同步枚举 + Explorer COM | dock |
| 109 | issue | open | huaiboy101 | 天气“当前位置”始终显示郑州 | 只用 IP 定位且 IPv6 库错误，不读系统 Geolocator | widgets |
| 110 | issue | open | ralf55 | 时钟·城市卡片城市名固定“北京” | 城市名硬编码，不读定位/设置 | widgets |
| 111 | issue | open | 666666g | 建议：台前调度 | 功能请求 | other |
| 112 | issue | open | Qcreater-max | 音乐播放问题 | 内置音乐 — *rewrite 中已移除该功能* | other |
| 113 | issue | open | YiRune | Win+D 后液态玻璃出现游戏残影 | 同 #6 SourcesBelow 穿透 Progman | material |
| 114 | PR | open | Hr-byte-art | fix(settings)：用户数据目录“更改…”只响应一次且无反馈 | chooseDataDirectory 未加 pending 豁免 | settings |
| 115 | PR | open | Hr-byte-art | feat(organizer)：手动纠正自动归类 | SyncDesktop 每次强制搬回；新增 pinned | widgets |
| 116 | issue | open | Miao502 | 退出程序后托盘回到 Windows 原来位置 | 退出时托盘/任务栏状态恢复异常 | tray |
| 117 | issue | open | tanyibo-cnb | Dock 点击应用启动偏慢 | 点击到启动延迟 | dock |
| 118 | issue | open | LiuYuXuan0825 | 功能请求：图标组之间直接移动条目 | 收纳盒跨组拖动 | widgets |
| 119 | issue | open | XingRenJiu | 任务栏 fully-hidden 后开始菜单无路可走；音乐挂件被网页 SMTC 抢占 | 宿主缺席静默失败；SMTC 会话选择不过滤网页 | taskbar |
| 120 | issue | open | jiaojiaonianjiaojiao | 新用户或退出后无法继续登录 | 账号 — *rewrite 中已移除该功能* | other |
| 121 | issue | open | chcycf | 独占全屏游戏切到桌面后 Dock 点运行图标无法唤回 | 最小化独占全屏窗口未先 SW_RESTORE | dock |
| 122 | issue | open | Stars-m34 | 音乐播放没有提取出信息 | SMTC 未读取 | widgets |
| 123 | issue | open | Lamptiky | Lume 开启时 Java 版 Minecraft 独占全屏光标消失 | 同 #42 光标问题 | performance |
| 124 | issue | open | smarticca | Win11 23H2：Dock 系统托盘点击无效 + 后台时控制中心延迟数秒 | 托盘确认只认旧窗口类；WGC 每秒失败重试拖慢 | tray |
| 125 | PR | open | Hr-byte-art | fix(widgets)：从 Lume 内打开的文件夹窗口被组件遮挡 | 后台启动的 Explorer 窗口落到 Z 序底部、无前台事件 | widgets |
| 126 | issue | open | Reginadkjs | 微信/QQ 新消息无法识别 | 灵动岛通知来源识别 | island |
| 127 | PR | open | NightYuYyy | feat(dock)：接管系统任务栏、最大化下边缘唤出 Dock、修 Win+D 后组件消失 | Win+D 无 FOREGROUND 事件；隐藏任务栏需释放工作区 | dock |
| 128 | issue | open | benbendeben | 天气支持乡镇级 | 天气精度 | widgets |
| 129 | issue | open | ningyan995 | 1.1.7 任务栏透明 missing-payload，核心未被拉起 | 安装目录迁移后 payload 定位失败 | taskbar |
| 130 | issue | open | shijingjing4223-del | Dock 运行区不跟踪启动后才打开的游戏窗口 | 窗口事件不触发重新枚举；最小化后条目丢失 | dock |
| 131 | issue | open | shijingjing4223-del | 灵动岛点击消息提醒无法打开来源应用，微信无正文 | 同 #45；微信正文为空 | island |
| 132 | issue | open | YongqiangLiang | 强烈建议出支持 Win10 的版本 | Win10 兼容 | install/startup |
| 133 | issue | open | yijingshihenxiule | Dock 托盘收纳悬停即显示托盘图标 | 悬停展开托盘 | tray |
| 134 | issue | open | binlin0120 | Dock 运行区“仅显示未固定 / 合并已固定”选项 | 同 #92 | dock |
| 135 | issue | open | binlin0120 | 点击 Dock 托盘图标展开后再点无法收起 | OpenTrayOverflow 已可见时重新置顶而非切换关闭 | tray |
| 136 | PR | open | XIANetchan | fix(dock)：显示运行中的 UWP 应用并解析包图标 | ApplicationFrameHost 只认设置应用；包 exe 图标取不到 | dock |
| 137 | issue | open | yc4635293-rgb | 1.1.7 去掉了滑动唤出 Dock；Win10 材质无效 | 边缘唤出回归；Win10 仅亚克力可用 | dock |
| 138 | issue | open | superMHF12138 | Dock 悬停放大支持“仅放大当前图标” | 放大范围可调 | dock |
| 139 | issue | open | yangling1970 | 全屏窗口下无法从底部唤出 Dock | 全屏/F11 一律抑制唤出，需区分非独占全屏 | dock |
| 140 | issue | open | ssk-coder | 桌面图标按字母排序 | 收纳盒排序 | widgets |
| 141 | PR | open | XIANetchan | fix(taskbar)：随附 taskbar payload 与 1.1.7 对齐 | 源码 payload 哈希与发布包不一致导致校验失败 | taskbar |
| 142 | issue | open | 106452396q-cmyk | Lume Desktop | 空 | other |
| 143 | issue | open | yz18823 | 灵动岛音乐播放无法提取 | SMTC 未读取 | island |
| 144 | PR | open | XIANetchan | feat(dock)：Dock 图标按下反馈 | 按下压暗弹簧动画 | dock |
| 145 | issue | open | xanyin-dus | 灵动岛歌词显示 | 内置音乐歌词 — *rewrite 中已移除该功能* | other |
| 146 | issue | open | CK-shanhai | LumeShell 启动即崩溃（0xC0000005 / ntdll） | 日志初始化前崩溃，疑初始化期堆损坏（显示器/配置枚举） | install/startup |
| 147 | issue | open | MranTUT | Dock 点击无法唤醒提权进程窗口，ShowWindow ACCESS_DENIED 无回退 | 需回退 SwitchToThisWindow 并记日志 | dock |
| 148 | issue | open | Dyh-GIS | 开启 Dock 后无法连接 Wi-Fi | Dock 开启后系统 Wi-Fi 弹层异常 | control center |
| 149 | issue | open | maple-pwn | 玻璃降级后仍每秒重试 WGC，伴 120s DCOM 超时与截图卡顿 | 失败无上限重试 | material |
| 150 | issue | open | WLY0813 | 灵动岛增加企业微信提醒 | 通知来源扩展 | island |
| 151 | PR | open | maple-pwn | fix(material)：限制 WGC 失败重试，桌面捕获不可用时复用静态壁纸 | 共享失败注册表、退避、服务冷却、静态壁纸回退 | material |
| 152 | issue | open | unraveltao | 英文界面“Official wallpapers”标签显示不全 | 标签等宽溢出 | settings |
| 153 | PR | open | LDY666-char | fix(ui)：模块标签按文字宽度自适应 | flex: 0 0 auto | settings |
| 154 | PR | open | LDY666-char | feat(island)：企业微信消息提醒 | 通知来源扩展 | island |
| 155 | issue | open | Joe86619258 | 隐藏任务栏后无法显示；部分 Dock 图标点击无页面；音乐条拖动范围过大 | 任务栏恢复 + 激活失败 + 组件命中区 | dock |
| 156 | issue | closed | lalasou | 不太懂 Rust 重构会不会更强 | 询问 | other |
| 157 | issue | open | 260yinpan | Releases 提供免安装版 ZIP | 便携包 | install/startup |
| 158 | issue | open | fuxi0901-gif | 灵动岛增加钉钉/企业微信/飞书通知 | 通知来源扩展 | island |
| 159 | issue | open | dong2861283472 | 桌面组件布局按屏幕/分辨率分别保存 | 绝对坐标导致换屏后组件跑出可视区 | widgets |
| 160 | issue | open | Zane9435 | Dock 置顶开关或鼠标移入底部自动显示 | 同 #8/#139 | dock |
| 161 | PR | open | xiaosus001 | feat(launchpad)：1:1 横向滑动、惯性与更顺的打开动画 | 触控板/拖拽分页 | launchpad |
| 162 | issue | open | wuaojun | 侧边组件背景映射前台最大化应用窗口 | 同 #6/#113 玻璃源选择错误 | material |
| 163 | issue | open | wuaojun | 桌面空白处 Alt+F4 误关闭 Lume 组件 | 组件窗口收到 WM_CLOSE 即关闭 | widgets |
| 164 | PR | open | xiaosus001 | feat(dock)：启动台材质与 Dock 材质解耦 | LaunchpadMaterial 独立设置 | launchpad |
| 165 | issue | open | RockSugar123 | 支持接入 Wallpaper Engine 本地壁纸 | 读取 workshop 视频壁纸 | wallpaper |
| 166 | issue | open | SmoggyTing | 开始菜单背景适配液态玻璃 | 自定义开始菜单 | other |
| 167 | issue | open | EasyBob0707 | 睡眠唤醒后崩溃 0xC0000005（固定偏移），无自动重启 | 挂起时间算作 UI 卡死；崩溃后无守护重启 | install/startup |
| 168 | issue | open | AbyssalQuill **[用户本人]** | Dock 点击失灵、拖放文件夹到应用无法打开、UI 假死及多处隐性 Bug 与性能优化 | 见“用户本人”章节 | dock |
| 169 | PR | open | wwww-start | feat：多材质开始菜单与托盘、统一过渡动画、核显性能优化 | 开始菜单/托盘玻璃、模糊采样降档、功耗状态 | performance |
| 170 | PR | open | AbyssalQuill **[用户本人]** | fix(dock,organizer,windows)：拖放打开、可靠激活、稳定性与渲染优化 | #168 的实现 | dock |
| 171 | issue | open | yy27s | Muse（MSIX 应用）在 Dock 显示通用图标、名称带 root | MSIX 身份/图标解析 | dock |
| 172 | issue | open | kkhuu-66 | Dock 点击卡巴斯基后其窗口无法还原且所有入口失效 | 窗口被留在 -21333 屏外（最小化动画/提权自保护） | dock |
| 173 | issue | open | 3054387406 | 1.1.7 桌面音乐组件不识别系统正在播放的媒体 | 移除在线音源后 SMTC 读取链断了 | widgets |
| 174 | issue | open | lalasou | 组件锁定后右键直接透传给桌面 | 锁定态点击穿透 | widgets |
| 175 | PR | open | xianshengyao180-gif | feat(stage-manager)：3D 透视台前调度 | 新模块 | other |

---

## 3. 用户本人提交（AbyssalQuill）

### #168 [issue] Dock 点击失灵、拖放文件夹到应用无法打开、UI 假死及多处隐性 Bug 与性能优化反馈 **[用户本人]**
### #170 [PR] fix(dock,organizer,windows)：拖放打开、可靠激活、稳定性与渲染优化 **[用户本人]**（#168 的实现，分 3 个提交，含单元测试，/W4 /WX 通过）

在 rewrite 中要原样保留的行为：
1. **拖文件/文件夹到 Dock 或收纳盒的应用图标上 = “用此应用打开”**：落在图标中心约 68% 区域时打开；落在边缘、按住 Shift、或拖入的是 `.exe/.lnk` 时改为固定；按住 Alt 强制打开。悬停在运行中的应用上约 650ms 自动把它的窗口调到前台（spring-loading）。兼容 `.cmd/.bat` 和 `cmd.exe /c "...cmd"` 包装（不弹黑窗），Store/UWP 快捷方式回退到 `IDropTarget`。收纳盒跨目录多选拖出时，Shell `IDataObject` 构造失败要回退到 `CF_HDROP`。
2. **可靠激活**：用 `ShowWindowAsync`，`IsHungAppWindow` 守卫，`AttachThreadInput` 放到独立线程，`SwitchToThisWindow` 兜底，`SWP_ASYNCWINDOWPOS`（解决 UIPI 和窗口卡死造成的阻塞）。在排除通用宿主（cmd/pwsh/explorer）之后按 stem 次级匹配，让 MSIX 和脚本包装的快捷方式也能关联到运行中的进程。`ApplicationFrameHost` 要通用识别所有 UWP。`Show()` 刷新时按 MotionKey 保留 `pressed`，否则按下与抬起之间的刷新会吞掉点击。`DispatchThroughDesktop` 中 ShellExecute 失败必须返回 false，好让 `OpenOrganizerTarget` 回退能执行。
3. **UI 线程假死 20–30s**：`ResolveExplorerLocations`（`platform/windows/dock/dock_sources.cpp:124`）每 3 秒在 UI 线程同步跨进程调用 `IShellWindows`。修法：先用 `SendMessageTimeoutW(SMTO_ABORTIFHUNG,60ms)` 探活，再按 (HWND, 标题) 缓存。**rewrite：任何跨进程 COM / Shell 调用都不能放在 UI 线程上。**
4. 启动台拖拽：`Refresh()` 发生在按下之后、`BeginDrag` 之前会越界；中断拖拽时幽灵窗没清掉；拖出方向写死为底部；合成集合 key 被传给 `DragPathsOut`；幽灵偏移没按 DPI 缩放。
5. 灵动岛：`SyncNoticeLayer()` 降级为 NOTOPMOST 时没有包在 `PlacementScope` 里，结果永久置顶；拖出暂存文件会被自己接收；缺 `WM_SETCURSOR` 处理导致光标闪烁；远程消息退出时最多卡 16s（远程消息在 rewrite 中已移除）。
6. 竞态 / UAF：`TaskbarRuntime::Restore()` 没持锁、没 join；`ControlCenterWindow` 的 `window/closing` 存在数据竞争；`SetBalancedMode` 没加锁；`runtime_log` 的局部静态对象在退出期析构后仍被访问；模态菜单/外部拖拽返回后没检查自身是否还活着。
7. 泄漏：`taskbar_core_process` 中 `ResumeThread` 失败时泄漏进程句柄；`WmiWrite` 漏了 `VariantClear`；`SetWindowRgn` 失败时 HRGN 泄漏；`WM_CREATE` 返回 -1 时 HFONT 泄漏；`WM_NCDESTROY` 没释放 DWM 缩略图。
8. 输入 / DPI：500–1000Hz 鼠标会打满 16 槽输入缓冲，触发 `clicks.Reset()`（`platform/windows/desktop_icons/desktop_icons_runtime.cpp:262`），桌面双击失效，修法是合并连续的纯移动事件。Explorer 换 PID 后 WinEvent 钩子不会重挂。多屏不同 DPI 时应按目标显示器的 `GetDpiForMonitor` 计算尺寸。
9. 性能：亚克力光栅上限 8192 → 动画时 384 / 静止时 640（`dock_window.cpp:764`）；`Step()` 从 O(N²) 改为 O(N)；幽灵位图缓存；拖拽时 DWM 缩略图只切换可见性，不反复注册；缓存 `ID2D1DeviceContext`；52 段 `DrawLine` 改成一次 `DrawRoundedRectangle`；状态没变就跳过重绘；`TrackMouseEvent` 加标志去重；`RegisterWindowMessage("TaskbarCreated")` 结果缓存。

---

## 4. 按模块（可设计规避的具体问题）

### 材质（material / 玻璃）—— 最高频的故障来源
| 问题 | 症状 | 原因 | 位置 | rewrite 建议 |
|---|---|---|---|---|
| 捕获权限 #3 #33 #105 | 新装用户组件全透明，没有任何提示 | 没有主动 `RequestAccessAsync`；未打包进程的 capability 停在 3，却被当成拒绝 | `material/capture_compatibility.h:27,38` | 启动时请求一次权限。未打包时 access==3 视为允许。被拒时 UI 给出明确引导（设置 → 隐私 → 屏幕截图边框） |
| WGC 服务禁用 / 不支持 #13 #14 #65 | 0x80070422、Win10 上 0x80070032 | `IsSupported()` 失败后没有替代路径 | `material/material_engine.cpp:769` | 能力探测分级：WGC → 显示器级捕获 / DXGI Duplication → **静态壁纸纹理回退**（Lume 自己就持有壁纸位图）→ DWM 亚克力 |
| Progman 无重定向表面 #20 #80 #5 | 24H2/23H2/26H2 上 `CreateForWindow(Progman)` 返回 E_INVALIDARG；26300 上 `FindWindow("Progman")` 返回 0 | 桌面宿主带 `WS_EX_NOREDIRECTIONBITMAP`，宿主查找方式也变了 | `material/glass-capture.h:306` | 不去捕获 Progman/WorkerW。桌面层直接用自己渲染的壁纸纹理。宿主查找改为 EnumWindows + 类名 + 进程校验 |
| 采样源穿透桌面宿主 #6 #32 #113 #162 | Win+D 后玻璃里还在播游戏或最大化应用 | `SourcesBelow` 遇到桌面宿主时 `continue`，没有停止遍历 | `material/glass-scene.h:83-90` | 沿 Z 序向下遍历时遇到桌面宿主立即停止，后面追加桌面层 |
| 失败无限重试 #149 #124 #151 | 每秒重试、DCOM 120s 超时、Win+Shift+S 卡顿、控制中心响应延迟数秒 | 失败状态挂在捕获对象生命周期上，对象一重建就清零 | `material/widget_material_runtime.cpp` | 用共享的失败注册表 + 指数退避 + 服务级冷却（30s/60s，第 3 次后停止），有效首帧到达才确认恢复；捕获线程与 UI 线程完全隔离 |
| 游戏时玻璃仍在工作 #102 #100 | 另一屏玩游戏时 FPS 不稳 | 全局 WinEvent 钩子（CREATE..LOCATIONCHANGE）每次鼠标移动都唤醒线程重渲染；游戏时没有暂停材质 | `material/glass-wake.h:82` | 钩子只监听本进程，或改用事件驱动 + 脏矩形；进入游戏/全屏时暂停材质，只保留内容更新 |
| 未就绪时 1/255 透明面板 #22 | 看不见但照样吃点击；改材质后要重启才生效 | — | `widget_ui/native_widget_window.cpp` | 未就绪时画实心面板色（约 72% 不透明度）；材质设置变更后热重挂 |
| 注入 DLL 崩溃 #44 | LumeMinimizeHook64 让 taskhostw/svchost 崩溃 | 全局钩子被注入到无关进程 | `minimize_animation/` | 不用全局注入（见“其他”） |

### Dock
- **固定区与运行区合并 #12 #92 #134 #25**：同一程序出现两个图标；点常驻图标会多开微信，因为托盘隐藏的实例没被识别。rewrite：按 AUMID / 规范化 exe 路径 / stem 建一个统一的 App 实体。点击时先找已运行的实例（包括不可见的顶层窗口和托盘隐藏窗口），再决定是否启动。提供“新建窗口”入口（中键、Shift+点击、右键菜单）。
- **激活失败**：#88、#147（UIPI：ShowWindow 返回 ACCESS_DENIED）、#121（最小化的独占全屏窗口）、#172（卡巴斯基窗口被留在屏外 -21333，所有入口都失效）、#35。现状 `dock_sources.cpp:452-530`。rewrite 的激活管线：IsIconic → `ShowWindowAsync(SW_RESTORE)` → `SetForegroundWindow` → 失败时回退 `SwitchToThisWindow`。每一步都要记录 GetLastError，**绝不把窗口留在屏外坐标**（在 Lume 进程内保存原坐标，任何失败都要还原）。
- **运行区枚举不及时 #130 #136 #171**：启动后才打开的游戏窗口不显示；UWP 只认“设置”；MSIX 应用显示通用图标、名称带 “root”。rewrite：用 `EVENT_OBJECT_SHOW/DESTROY/NAMECHANGE` + `SHELLHOOK` 增量维护窗口列表。UWP 通过子 `CoreWindow` 和 AUMID 解析；包图标通过 `PackageManager` / `IShellItemImageFactory` 获取。
- **偏好文件跨版本作废 #56**：`core/dock/dock_model.cpp:245-258` 的 `Decode()` 按键的总数校验，多一个未知键整个文件就作废，Dock 也跟着消失。rewrite：serde 使用 `#[serde(default)]`，忽略未知字段，只校验必需字段。
- **工作目录 #7**：启动 EXE/LNK 时把工作目录设为目标所在目录（LNK 自带的起始位置优先）。#9：Store 应用通过 `shell:AppsFolder\<AUMID>` 启动。
- **点击慢 / 悬停回缩 #108 #117**：点击路径上有同步枚举和 Explorer COM（见 #168 第 3 条）；间隙失去悬停导致回缩。rewrite：命中测试以整条 Dock 为范围，离开后给 65ms 缓冲；点击直接用缓存的 HWND。
- **唤出 #139 #137 #160 #8 #127**：浏览器 F11 等非独占全屏也被一律抑制，应区分独占全屏和无边框全屏，并提供“全屏时允许唤出”选项。1.1.7 去掉了边缘滑动唤出，属于回归。需要置顶开关。接管任务栏时要释放工作区（`SPI_SETWORKAREA` / AppBar）。
- 其它请求：预览显示窗口标题 #57；原生 Shell 右键菜单 #68；按下反馈 #144；只放大当前图标 #138；自由定位与缩放 #26；时钟项 #29；显示桌面按钮 #83 #90。

### 启动台（launchpad）
- #55：重命名输入框拿不到键盘焦点（`SetFocus` 对非前台窗口静默失败）。需要先 `SetForegroundWindow`，失败时临时 `AttachThreadInput`。
- #168-4：拖拽越界、拖拽中断后状态残留、拖出方向写死、DPI 偏移。
- #22：每个 vblank 都整窗重绘（160Hz 下每帧约 4.5MB）。需要帧预算和脏标记驱动。
- 请求：触控板 1:1 横向分页与惯性 #161 #10；材质与 Dock 解耦 #164。

### 灵动岛（island）
- **点击通知打不开应用 #45 #131**：`platform/windows/dynamic_island/notification_receiver.cpp:659` 的 `OpenApp()` 用 `IsWindowVisible` 过滤，托盘隐藏的微信/QQ 永远找不到；Popup 来源也不回退到 `OpenInstalledApp`，而且不写日志。rewrite：允许匹配不可见的主窗口（`SW_SHOW` + 激活），找不到窗口时一律回退到 AUMID 启动，每个失败分支都写日志。微信通知正文为空。
- **下拉卡顿、白块、撕裂 #82 #84 #87 #85**：`island_window.cpp:2873` 在 UI 线程挂了 `WH_MOUSE_LL`，展开时系统指针卡约 1s；舞台尺寸一变就 `ResizeBuffers`；尚未采样完成的帧被提前呈现；前景内容与玻璃分两条合成路径。rewrite：用 Raw Input 检测外部点击；固定最大舞台，靠裁剪/动画改变可见区域，零 `SetWindowPos`、零 resize；前景和玻璃在**同一个 DComp 树、同一次提交**里完成；首帧就绪前不显示。
- #168-5：降级 NOTOPMOST 被吞导致永久置顶；拖出暂存文件被自己接收。
- 通知来源扩展：飞书 #89、企业微信 #150 #154、钉钉 #158、通用 #126。建议做成可配置的“进程名 / AUMID → 来源”表，不要每个来源硬编码。
- 媒体：#60 #143 #173 SMTC 读不到或识别不到。#119 网页类 SMTC 会话把网页标题当歌名抢占显示，应该优先选音乐类应用的会话。
- 远程消息（remote_message_receiver）、内置音乐歌词 #145：**rewrite 中已移除该功能**。

### 控制中心（control center）
- **列表一直“正在读取” #41 #72**：`control_center/network_controls.cpp:217` 枚举未配对蓝牙设备时 `FindAllAsync(...).get()` 同步等待，经典和 BLE 各约 30s，独占串行 worker，Wi-Fi 刷新任务也跟着积压。rewrite：每类查询各自异步并设 2–3s 超时；只枚举已配对设备，或改用 `DeviceWatcher` 增量更新；Wi-Fi 和蓝牙不共用队列。
- **Wi-Fi 读不到 #24 #28 #67**：注册了稀疏包身份（通知用）之后，WinRT Radio/Wlan 访问需要 `location/radios` 能力。rewrite：如果需要包身份，清单里要声明这些能力；或直接用 `wlanapi` Win32 读取，不依赖包身份。#148：开启 Dock 后连不上 Wi-Fi，待确认。
- #168-6：`window/closing` 存在竞态；状态没变时每 2s 仍然重绘。`control_center_window.cpp:247` 也挂了 `WH_MOUSE_LL`，应改用 Raw Input。

### 托盘（tray）
- **确认逻辑 #124**：Win11 的溢出窗口类是 `TopLevelWindowForOverflowXamlIsland`，等 1203ms 后被误判为失败。本树 `control_center/system_controls.cpp:418` 已同时认两个类。rewrite：UIA `InvokePattern` 调用成功即视为成功。
- **再次点击无法收起 #135**：`system_controls.cpp:542-560` 发现溢出窗已经可见时又重新置顶。应改为切换（toggle）。
- #116：退出后托盘回到原位，任务栏状态没恢复。#81：托盘打不开。
- 请求：悬停即展开 #133；在控制中心加托盘入口 #64 #52。

### 任务栏（taskbar，TranslucentTB 核心）
- **假运行 #1**：Explorer 重启后 XAML 还没就绪核心就启动了（`taskbar_core_process.cpp:189,331` 的 `TaskbarXamlReady` 只检查 bridge 窗口是否存在），状态显示 running 但外观没生效；自检还把同一个核心进程算了两次。rewrite：注入后读回外观做校验，失败则重试；进程按 PID 去重。
- **管理员运行时崩溃 #73**：LumeShell 带 RUNASADMIN 时，高完整性核心 attach Explorer 的 XAML 诊断返回 0x800401E3，随后 fail fast。rewrite：启动前比较自身和 Explorer 的完整性级别，更高时不拉起核心，并在 UI 提示。
- **payload 定位 / 校验 #93 #129 #141**：迁移安装目录后报 missing-payload；源码里的哈希和发布包不一致。rewrite：payload 路径相对于 exe 解析；哈希清单在构建时生成，不手工维护。
- **掉线看门狗 #48 #49**：5 分钟内掉线 3 次或 30s 未就绪就自动恢复系统任务栏，避免窗口被困在屏外。
- **恢复原生任务栏 #19 #155 #119**：关闭 Dock、退出或崩溃时必须恢复任务栏和工作区；fully-hidden 状态下要保留打开开始菜单的路径。
- 请求：auto-hide 动画帧率 #86；文字颜色随背景自适应 #52 #53；频谱 #63。

### 壁纸（wallpaper）
- **多屏多路 mpv #31 #58**：混合刷新率下 3 路同时 Present 导致周期性闪烁；park/恢复不是逐屏独立的，一屏 IPC 超时就空白。rewrite：每屏独立的状态机，带重试和首帧确认；考虑**单进程单设备**统一按各屏 vblank 合成，而不是每屏一个 mpv。至少提供“只在指定屏播放动态壁纸”的开关。
- **游戏光标消失 #42 #123**：独占全屏没被识别，壁纸没 park，反复重建 GPU 资源。rewrite：用 `SHQueryUserNotificationState` 判断 QUNS_RUNNING_D3D_FULL_SCREEN / 独占全屏，判定后 park 并停止一切 GPU 工作。
- **恢复时露出系统壁纸约 1s #61**：从 park 恢复太慢。可以把系统壁纸同步设为当前帧，或者先 present 缓存帧再启动解码。
- #22：最大化窗口也应视为遮挡（显示区域 ∩ 工作区）。
- 请求：接入 Wallpaper Engine 本地视频 #165。
- 官方壁纸下载、CDN、授权、付费 #34 #40 #54 #77 #104：**rewrite 中已移除该功能**。

### 桌面组件（widgets，含收纳盒、天气、时钟、待办）
- **组件被压到桌面宿主下面 #16 #18 #127 #125**：`widget_ui/desktop_level.h:160` 的 `IsDesktopInteractionForeground` 不认 `Shell_TrayWnd`，菜单销毁时的前台交接会清掉 `foregroundDesktop`；`Place()`（`:371`）依赖这个粘滞标志，而不是实际 Z 序；Win+D 不发 FOREGROUND 事件；后台启动的 Explorer 窗口落到 Z 序底部。rewrite：层级判定**只看实际 Z 序**（宿主在应用之上就不设 ceiling），不依赖粘滞标志；监听 MINIMIZESTART/END 和 SHOW/REORDER；为这些场景写回归测试。
- **待办弹窗抢置顶 #4**：250ms 定时器反复 `HWND_TOPMOST`，压住输入法候选窗。rewrite：用 owned popup，不加 TOPMOST，也不轮询。
- **Alt+F4 关闭组件 #163**：`widget_ui/native_widget_window.cpp:471` 中 `WM_CLOSE` 直接触发 Close 动作。应忽略非用户发起的 WM_CLOSE，转给桌面处理。
- **锁定后右键透传 #174**：锁定状态下用 `WS_EX_TRANSPARENT` / `HTTRANSPARENT`。
- **布局随屏幕保存 #159**：按显示器 ID + 分辨率保存，或改用相对边缘锚点；屏幕变化时钳回可视区。
- **收纳盒**：Shell 上下文菜单、消除移除/删除歧义 #17 #68；重命名/属性/F2/Alt+Enter #37 #38；手动纠正归类 #115；跨组拖动 #118；字母排序 #140；自动收纳每次新建组件 #106。
- **天气 / 时钟**：只用 IP 定位，IPv6 库判断错误 #109。改为优先 `Windows.Devices.Geolocation`，并允许手动选城市 #78 #128。时钟城市名写死“北京” #110，应与天气共用位置源。待办显示范围 #107。
- **桌面音乐组件读不到 SMTC #173 #122**：rewrite 只保留 SMTC 读取（内置音乐已移除），组件要上报状态。
- 高回报率鼠标导致双击失效（#168-8，`desktop_icons_runtime.cpp:262`）。

### 设置（settings）
- #114：`chooseDataDirectory` 没有加 pending 豁免，只能点一次，选完也没反馈。rewrite：所有对话框类操作都不进入“保存中”状态，并给出“下次启动生效”提示。
- #152 #153：英文标签溢出；标签宽度应随文字自适应。#15：多项点击无响应（无细节）。#106：组件右键“打开设置”没跳到对应页。

### 安装 / 启动（install/startup）
- **早期崩溃无日志 #146**：日志初始化之前就崩在 ntdll 堆路径。rewrite：最先初始化日志和 panic/SEH 钩子，显示器和配置枚举要做防御处理。
- **睡眠唤醒后崩溃 #167**：看门狗用挂钟时间，把挂起时长算成 UI 卡死（`diagnostics/runtime_log.cpp:192-208`）；崩溃后没有自动重启。rewrite：用 `QueryUnbiasedInterruptTime` 等不含挂起时间的时钟，处理 `WM_POWERBROADCAST`，加守护重启（有次数上限）。
- **UI 文件被清理软件删除 #59**：WebView2 前端被清理软件当垃圾删掉。rewrite 用原生 UI（#69），从根本上避免。
- **空 Launcher #74**：`apps/launcher/main.cpp:4` 直接 return 0。rewrite 只保留单一 exe。
- 开机自启被登录门控 #30（登录已移除，自启改为本地开关）；Win10 支持 #76 #132；便携 ZIP #157；构建问题 #23 #103（rewrite 改用 cargo，不再适用）。

### 性能（performance）
- **空闲泄漏 #21**：LumeShell 原生进程空闲时约 +6.4MB/分钟。rewrite：给每个模块的定时器、回调、COM 对象设生命周期，CI 跑长时间空闲内存测试。
- **WebView2 占用 300–400MB #69 #70**：原生 D2D/DComp 化后管理窗冷启 <30ms、约 70MB；辅助进程合并进主进程。rewrite 采用这个方向。
- 核显液态玻璃过重 #169：模糊采样核显 5-tap / 独显 9-tap，色散 7/11-tap，再加三级功耗状态。
- 游戏中 Dock 掉帧 #100、光标 #123：进入游戏后全局降频或暂停。

### 其他（other）
- **最小化动效 #35 #44 #49 #172**：全局 CBT 注入（`minimize_animation/minimize_animation_host.cpp:44`）进不了提权进程，还会让 taskhostw/svchost 崩溃；把窗口“最小化”到屏外 -21333 的做法会在失败时让窗口永远找不回来。rewrite：不注入。动画用 DWM 缩略图 / 截图在自己的窗口里播放，真实窗口仍走系统最小化。
- **回收站被刷满 #71**：状态心跳文件走回收站删除。rewrite：临时文件原子替换（写临时文件 + rename），永远不用 `FOF_ALLOWUNDO` 删除内部文件（`FOF_ALLOWUNDO` 只用于用户主动删除，`organizer/desktop_organizer_source.cpp:186`）。
- 请求：台前调度 #111 #175；开始菜单玻璃 #166 #169。
- **内置音乐 #2 #43 #46 #47 #50 #51 #79 #91 #94 #97 #98 #99 #112 #145：rewrite 中已移除该功能。**
- **账号登录 / 注册 #11 #27 #30 #36 #39 #101 #120：rewrite 中已移除该功能。**
- 更新检查：本次采集中没有专门的 issue；rewrite 中同样已移除。
