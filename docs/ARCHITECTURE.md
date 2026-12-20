# 架构

Lume 的 Rust 版本：只做 Windows，外观、动效和功能照原版 C++（`native-rebuild/`）一项不改，
代码按层拆开、尽量精简。交互设计参考 macOS 和 Windows 11。

标记：✓ 已写　✱ 进行中　○ 计划中（✓ 只表示代码写完并通过检查；Windows 上的实际运行情况见 VERIFICATION.md）

## 目录结构

```
lumedesktop/
├─ Cargo.toml                     cargo 工作区，统一版本、lint、release 配置          ✓
├─ AGENTS.md                      给维护者和智能体的入口说明                         ✓
├─ docs/                          架构图、决策记录、验证说明、路线图、原版规格        ✓
├─ native-rebuild/                原版 C++，作对照参考，不再修改
│  └─ ui/                         原版 HTML/CSS 页面，Rust 版原样沿用（设置页、小组件）
├─ apps/
│  ├─ lume-shell/                 主进程 lume.exe：组装各组件，跑事件循环               ✓
│  └─ lume-dock-preview/          开发工具：把 Dock、启动台、控制中心画面导出成 SVG/PNG ✓
└─ crates/
   ├─ foundation/                 地基层：纯逻辑，禁止 unsafe
   │  ├─ lume-geometry/           点、矩形、DPI 换算                                 ✓
   │  ├─ lume-motion/             弹簧（闭式解）、贝塞尔曲线、补间，参数照原版         ✓
   │  ├─ lume-config/             设置读写、原子保存、兼容原版设置文件                  ✓
   │  ├─ lume-shelf/              Dock 和启动台共用的排列：添加、隐藏、顺序、收纳、搜索  ✓
   │  ├─ lume-calendar/           公历换算、月历网格；1900–2100 农历、节日、节气、调休、时区 ✓
   │  └─ lume-todo/               待办数据：todo-data.json、重复、提醒、编辑表单规则       ✓
   ├─ render/
   │  ├─ lume-scene/              绘制指令表（与平台无关），可导出 SVG                 ✓
   │  ├─ lume-material/           液态玻璃 / 磨砂着色器与常量、亚克力、壁纸摆放        ✓
   │  └─ lume-icons/              极简线条图标，只替换 Dock 的功能图标                  ✓
   ├─ platform/                   平台层：只有这里能调用 Win32
   │  ├─ lume-platform/           平台接口定义 + 无头实现（测试用）                    ✓
   │  ├─ lume-platform-windows/   窗口、D2D 绘制、帧时钟、应用枚举、图标、菜单、热键   ✓
   │  └─ lume-webview/            WebView2 页面宿主和 JS 桥                           ○
   ├─ kit/                        组件共用的部件（依赖平台接口，不含 unsafe）
   │  ├─ lume-field/              输入框的编辑：光标、选区、输入法、剪贴板、撤销、多行   ✓
   │  └─ lume-widget/             小组件共用：位置换算、拖动吸附、缩放、参考线、菜单、副本、面板 ✓
   └─ features/                   组件层：一个组件一个 crate，互相不直接依赖
      ├─ lume-dock/               Dock（核心、窗口预览、唤出、多屏、材质已完成）       ✱
      ├─ lume-launchpad/          启动台：搜索、分页、收纳、Dock 弹层、拖出              ✓
      ├─ lume-island/             灵动岛：媒体、通知（提醒和工具页在 8b）              ✓
      ├─ lume-control-center/     控制中心：开关、音量亮度、Wi-Fi 和蓝牙列表            ✓
      ├─ lume-wallpaper/          壁纸：本地库、每屏选择；静图设为系统壁纸，视频用 mpv  ✓
      ├─ lume-taskbar/            任务栏：自动隐藏、完全隐藏、Win10 透明，崩溃可恢复    ✓
      ├─ lume-desktop/            桌面图标、收纳                                     ○
      ├─ lume-clock/              时间组件：十种表盘，每种一份位置和材质                ✓
      ├─ lume-calendar-widget/    日历：三种月历、待办看板、四种方块、选月面板、日期提示  ✓
      ├─ lume-almanac/            黄历：农历、干支、宜忌，宜忌太长可横向滚动              ✓
      ├─ lume-today-todo/         今日待办：今天的事项（含重复），圆圈直接勾掉            ✓
      ├─ lume-todo-editor/        待办编辑面板：添加和编辑任务，日期时间选择卡片          ✓
      ├─ lume-weather/            天气：挪威气象局预报，自动或手动定位，四种样式        ✓
      ├─ lume-performance/        性能：CPU、内存、GPU、网络，三种样式，后台每秒采样       ✓
      ├─ lume-countdown/          倒数日：节日自动找下一个，自定义日期倒数或正数        ✓
      ├─ lume-pomodoro/           番茄钟：专注、短休息、长休息，两种样式                ✓
      ├─ lume-widgets/            日历、黄历、天气、待办、便签、性能等                  ○
      └─ lume-radial/             径向菜单                                           ○
```

## 分层依赖

上层只依赖下层，不能反过来。组件之间不直接依赖，跨组件的请求（例如 Dock 上点启动台）
由组件发出请求，`lume-shell` 转给目标组件。

```
 进程层   lume-shell
            │ 组装、转发组件之间的请求
 组件层   dock  launchpad  island  control-center  wallpaper  taskbar  clock  calendar-widget  almanac  today-todo  todo-editor  performance  countdown  pomodoro  desktop  widgets  radial
            │
 部件层   lume-field（输入框）   lume-widget（小组件框架）
            │ 只用下面的接口，不认识 Windows
 绘制层   lume-scene（画什么）   lume-material（材质）   lume-icons（图标）
            │
 平台层   lume-platform（接口）◀── 实现 ── lume-platform-windows · lume-webview
            │                          （把 scene 真正画到屏幕上）
 地基层   lume-geometry   lume-motion   lume-config   lume-shelf   lume-calendar
```

规则：

- 地基层、绘制层、组件层和 `lume-platform` 都是 `#![forbid(unsafe_code)]`。
  `unsafe` 只允许出现在 `lume-platform-windows`、`lume-webview`。
- 组件实现 `lume_platform::App`：收事件、改状态、产出一份 `Scene` 交给平台去画。
  所以组件逻辑能在 Linux 上用无头平台跑单元测试。
- 动画只在有东西在动时请求下一帧，静止时零 CPU。

## 运行时进程

```
lume-shell.exe        主进程，所有组件都在这里
 ├─ WebView2 子进程    设置页和小组件页面（系统托管）
 ├─ mpv.exe           视频壁纸
 └─ TranslucentTB 核心 任务栏透明
（神灯不再需要单独的宿主进程和注入 DLL，由主进程用 DWM 缩略图画，见 D42）
```

## 和原版的对应关系

| Rust | 原版 C++ |
|---|---|
| `lume-dock` | `core/dock/`、`platform/windows/dock/dock_window.cpp`、`apps/shell/dock_session.cpp` |
| `lume-launchpad` | `platform/windows/dock/launchpad_window.cpp` |
| `lume-island` | `core/dynamic_island/`、`platform/windows/dynamic_island/`、`apps/shell/*island*` |
| `lume-control-center` | `platform/windows/control_center/`、`ui/control-center.*` |
| `lume-wallpaper` | `core/wallpaper/`、`platform/windows/wallpaper/`、`mpv_process_controller.*` |
| `lume-taskbar` | `core/taskbar/`、`platform/windows/taskbar/` |
| `lume-desktop` | `core/desktop_icons/`、`core/organizer/` 及对应 platform 目录 |
| `lume-clock` | `core/clock/`、`platform/windows/clock/`、`apps/shell/clock_session.h` |
| `lume-calendar-widget` | `core/calendar/calendar_{settings,model,preferences_codec,controller}.*`、`platform/windows/calendar/`（待办看板在 `board.rs`；编辑面板见 `lume-todo-editor`） |
| `lume-almanac` | `platform/windows/almanac/`、`apps/shell/almanac_session.cpp`（数据在 `lume-calendar::almanac`，来自 `core/almanac/`） |
| `lume-today-todo` | `platform/windows/today_todo/`、`apps/shell/today_todo_session.cpp` |
| `lume-todo-editor` | `platform/windows/calendar/todo_sheet_window.*`、`calendar_todo_picker.*`、`core/todo/todo_sheet.*`（表单规则在 `lume-todo::sheet`） |
| `lume-todo` | `core/todo/`（`todo_model`、`todo_time`、`todo_codec`、`todo_repository`、`todo_sheet`） |
| `lume-weather` | `core/weather/`、`platform/windows/weather/`、`apps/shell/weather_session.cpp`（网络与定位在 `lume-platform::net`、`lume-platform-windows/src/net.rs`；地区表 `data/places.txt` 由 `tools/places-data.py` 生成） |
| `lume-performance` | `core/performance/`、`platform/windows/performance/`、`apps/shell/performance_session.cpp`（采样在 `lume-platform-windows/src/performance.rs`） |
| `lume-countdown` | `core/countdown/`、`platform/windows/countdown/`、`apps/shell/countdown_session.cpp` |
| `lume-pomodoro` | `core/pomodoro/`、`platform/windows/pomodoro/`、`apps/shell/pomodoro_session.cpp` |
| `lume-calendar` | `core/calendar/calendar_date.*`、`core/calendar/lunar_*`、`core/almanac/almanac.*` |
| `lume-widget` | `platform/windows/widget_ui/`、`core/widget/snap_geometry.h`、`apps/shell/widget_instances.h`、`apps/shell/widget_shell.h` |
| `lume-widgets` | `core/{calendar,almanac,countdown,weather,pomodoro,todo,notes,...}` |
| `lume-material` | `platform/windows/material/` |
| `lume-motion::genie` + `lume-platform-windows/src/genie.rs` | `platform/windows/minimize_animation/`（不再注入） |
| `lume-config` | `core/settings/`、`platform/windows/local_settings_file_store.*` |
| `lume-shelf` | `core/dock/dock_model.cpp`（启动台条目、排序、搜索） |

## 指引地图

| 想做的事 | 去哪里 |
|---|---|
| 了解规则和命令 | 根目录 `AGENTS.md` |
| 查原版 Dock 的确切行为 | `docs/reference/original-dock.md` |
| 查原版启动台的确切行为 | `docs/reference/original-launchpad.md` |
| 查上游 issue 和对应模块 | `docs/reference/upstream-issues.md` |
| 看和原版有意不同的地方 | `docs/DECISIONS.md` |
| 看哪些已验证、哪些还没 | `docs/VERIFICATION.md` |
| 看下一步做什么 | `docs/ROADMAP.md` |
| 看某个 crate 管什么 | 该 crate 的 `README.md` |
| 看 Dock 和启动台效果图 | `docs/images/` |

## 已去掉的功能

账号登录、上游壁纸下载、内置音乐（来自 Folia Major）、更新检查、灵动岛远程消息。
原因和取舍见 [DECISIONS.md](DECISIONS.md)。
