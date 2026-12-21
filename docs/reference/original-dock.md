# Lume Dock — behavioral spec for the Rust port

Source: `/home/claude/lumedesktop/native-rebuild` (C++17). Read-only survey. Every fact cites `file:line`.

Abbreviations used in citations:
- **M.h / M.cpp** = `core/dock/dock_model.h / .cpp`
- **W.h / W** = `platform/windows/dock/dock_window.h / dock_window.cpp`
- **SP** = `platform/windows/dock/dock_spring.h`, **FC** = `frame_clock.h`, **DL** = `dock_desktop_layer.cpp`, **SE** = `dock_summon_edge.h`, **RF** = `dock_reflection.h`, **PB** = `dock_popup_bounds.h`, **SL** = `dock_slots.h`, **AT** = `dock_animation_targets.h`, **SRC** = `dock_sources.cpp` (all in `platform/windows/dock/`)
- **S** = `apps/shell/dock_session.cpp`
- **SM** = `platform/windows/organizer/dock_shell_menu.h`, **WM** = `platform/windows/widget_ui/LumeWidgetMenu.cpp`
- **GR** = `platform/windows/minimize_animation/dock_genie_renderer.cpp`, **HK** = `minimize_animation_hook.cpp` (same dir)
- **JS** = `ui/dock.js`

---

## 1. Rendering path

**Fully native, no WebView2/HTML for the Dock itself.** WebView2 (`ui/dock.js`) is only the *settings page* in the manager window. The Dock is drawn by Direct2D into a CPU bitmap (`WidgetCanvas`, D2D + DirectWrite) and pushed to **per-pixel-alpha layered windows** (`LayeredSurface::Present/Compose` = UpdateLayeredWindow). No DComp for the Dock itself (DComp/D3D11 is used only by the genie host, §4.10, and inside the glass DLL).

### 1.1 Windows (all WS_POPUP)
| Window | Class | Ex-styles | Role | Cite |
|---|---|---|---|---|
| Bar ("glass") | `LumeNativeDesktopDockBar` | LAYERED, TOOLWINDOW, NOACTIVATE, **TRANSPARENT** (click-through) | anchor for the glass material; content = constant 1/255 white fill | W:379, W:558-568 |
| Icons (input) | `LumeNativeDesktopDock` | LAYERED, TOOLWINDOW, NOACTIVATE | all icons, labels, acrylic plate, hit-testing | W:381 |
| Drag ghost | `LumeNativeDockDragIcon` | LAYERED, TOOLWINDOW, NOACTIVATE, TRANSPARENT, TOPMOST | dragged icon follows cursor anywhere | W:1286 |
| Window preview | `LumeNativeDockPreview` | LAYERED, TOOLWINDOW, NOACTIVATE, TOPMOST (owner = icons) | hover gallery; accepts clicks | W:1021 |
Window titles "Lume Dock" / "Lume Dock 窗口预览" (W:379,1022). Class names in `platform/windows/lume_window_ids.h:48-50`.
`WM_MOUSEACTIVATE` → `MA_NOACTIVATE` (W:1803-1807). Bar gets prop `LumeDockHorizontalStage`/`LumeDockVerticalStage` = icons HWND (W:564-567).

### 1.2 Plate / material (4 choices; Preferences flags `frosted`, `acrylic`, `transparent`)
Default = **liquid glass** (all three false) (M.h:59-62).
- **Liquid glass** (default) and **Frosted**: rendered by `LumeGlass.dll` through `WidgetMaterialRuntime` (Windows Graphics Capture of what is behind + D3D11 shader, a separate glass HWND kept directly below the bar, `desktop_level::KeepOwnedGlassBelow`) (`platform/windows/material/README.md:1-8`; W:793-824). Params: `frosted` flag, `opticalProfile=3` (cool tint for frosted; liquid ignores it), `lightForeground=1`, `cornerRadius = BarCornerRadius() * iconScale/100` (monitor DIPs), `reducedMotion`, `studioScope=glass_scope::Dock`; contact point = pointer (liquid only), frozen during drags/gap/collection hover and always frozen for frosted (W:794-823). Liquid-glass look itself is tuned per scope by the shared "glass settings" section on the settings page (JS:242). Fallback state "transparent-fallback" when WGC unavailable (README:16-24).
- **Acrylic**: *CPU* acrylic painted into the icon canvas behind icons (`PaintAcrylic`), sampling the **desktop wallpaper image** (not live content): defaults color `0x203942`, opacity 66 %, blur 60, grain 12 (`material/acrylic_background.h:9-14`); raster cap 384 px while animating, 640 px when idle (W:762-767). Re-sampled on `SPI_SETDESKWALLPAPER` (W:2023) and `LumeAcrylicChangedMessage` (W:2012).
- **None ("无材质")**: only a 1/255-alpha white rounded rect (keeps the body hit-testable) (W:768-771, W:793).
- Bar window content always: 1/255 white rect (W:562).

### 1.3 Shape
- Corner radius: `min(widget_corner::Resolve(glass_scope::Dock, 34), BarHeight/2=50)` (W:747-749). 34 DIP natural; user override "圆角" 0–48 DIP (`widget_ui/widget_corner.h:14,30-33`).
- No border, highlight, drop shadow, or light/dark theme variant drawn by the Dock. All glyph/indicator colors are fixed white-ish (see §2.6). (Any rim/highlight comes from the glass DLL shader.)

### 1.4 Reflection (optional, off by default)
`MakeDockReflection` (RF:10-38): mirrored copy of the icon bitmap, full icon size; only the first `rows = max(1, round(extent * ratio/100))` rows non-transparent; per-row opacity `1 - smoothstep(t)` with `t = y/(rows-1)` (RF:17-22). Cached per source bitmap (W:1347-1353), cache cleared when ratio or edge changes (W:611).
Drawn at `top = iconBaseline + 1` DIP, same x/size as the (magnified) icon, global alpha `(100 - transparency)/100` (W:939-945). Only for Pinned/Running/Lume bitmap icons (not launchpad/start/control center/collections/thumbnails), not for the dragged icon, not if ratio 0 or transparency 100 (W:939). Vertical edges mirror horizontally; Top/Left reverse (RF:13-14).

---

## 2. Geometry (all DIP unless noted)

### 2.1 Constants (W.h:91-95)
| Name | Value | Meaning |
|---|---|---|
| BarHeight | 100 | glass plate thickness |
| IconSize | 58 | icon at scale 1 |
| IconBottom | 21 | gap below (and above) icons inside plate: 21+58+21=100 |
| Padding | 24 | plate padding left/right |
| Gap | 10 | default spacing (`iconSpacing`, user 4–24) |
| CornerRadius | 34 | plate radius (§1.3) |
| Headroom | 72 | transparent area above plate for magnified icons + label |
| BottomMargin | 10 | plate to work-area edge |
| MaxScale | 1.5 | magnification peak |
| Reach | 2.8 | magnification reach, in icon pitches |
| ExtraWidth | 200 | extra overlay width beyond resting plate |
| SystemTrayWidth | =IconSize (unused) | |
Separator item width = 1 DIP; every other item width = `IconSize*scale` (W:70-77).
Derived: `BaseDepth = Headroom+BarHeight+BottomMargin = 182`; `SurfaceDepth = BaseDepth + IconSize*MaxScale = 269` (W:345-346). Icon baseline (bottom of icons) = `Headroom + BarHeight - IconBottom = 151` (W:872).

### 2.2 Rest layout
- `Width(items) = 2*Padding + Σ itemWidth + spacing*(n-1)` (W:117-121).
- `Slot(i).x = Padding + Σ_{j<i}(width_j + spacing)`, y = `BarHeight - IconBottom - IconSize` = 21 (bar-relative) (W:122-126).
- Static `Hit`: y∈[0,100), x∈[slot.x-Gap/2, slot.x+w+Gap/2), separators skipped (W:127-135).

### 2.3 Magnification (W:136-141, Step W:717-731)
```
t = distance / (IconSize + spacing) / Reach        // pitch 68 at default spacing → reach 190.4 DIP
scale = t >= 1 ? 1 : 1 + (MaxScale-1) * (1 - t²)²
```
`distance = |pointerRest - slotCenterRest|`, where `pointerRest = RestOf(pointerX - barLeft)` maps the animated pointer x back into rest-layout coordinates (piecewise linear over each animated item+spacing, W:486-500). Slot centers are *rest* centers (W:719-724). Only applied while `hovering && no drag && no drop gap && no open-with target` and item not separator (W:729-730). Effectively ±2 icons magnify; the 3rd away stays ~1 (test: dock_window_test.cpp:425).

### 2.4 Animated layout / plate width (W:449-475)
Items laid out in display `order`: `x = Padding; layoutX[i] = x; x += IconSize*scale_i + spacing` (dragged icon being removed shrinks its spacing by `spacing*min(1,scale)`). An external drop gap of width `gap.value*(IconSize+spacing)` is inserted before the pinned item at `lastGapSlot` (or at the Lume item with that slot, or before the first separator/running/window/tray item, or at the end) (W:453-472). `barWidth = max(2*Padding, x - spacing + Padding)` (W:473). So the plate grows with magnified icons.
Bar left inside overlay: `barLeft = clamp(anchor.value, 0, overlayWidth - barWidth)`; `anchor` spring targets `RestAnchor()` (W:502, W:742):
```
edge = max(0, overlayWidth - barWidth); center = edge/2; p = clamp(positionOffset,0,50)/50
Left: center*p   Right: edge - center*p   Center: center
```
Result in center mode: the plate widens evenly on both sides; left mode with offset 0: grows to the right only.
Drawn icon x = `barLeft + layoutX[i] + offset_i` (W:503); icon rect = `{x, 151 - size - lift, size, size}` (W:362-366).

### 2.5 Window placement (W:517-569)
- `fit = FitScale(monitorW_dip, monitorH_dip) = clamp(min(w/2048, h/1152), 0.7, 1.0)` (`core/window/screen_fit.cpp:14-18`).
- Effective DPI: `dpi = max(48, round(monitorDpi * iconScale/100 * fit))` — iconScale zooms *everything* (W:531).
- Shrink-to-fit: `needed = RestWidth + IconSize + spacing`; if `needed*dpi/96 > available` → `dpi = floor(available*96/needed)` (W:533-536). `available` = work-area width (height for vertical edges).
- Overlay (icon window) length = `min(RestWidth + 200 + IconSize + spacing, available_dip)`; depth = `SurfaceDepth` 269 (icon canvas, W:756) while `height = Px(BaseDepth=182)` is used for positioning (W:538-541). The bitmap extends `SurfaceDepth-BaseDepth = 87` DIP past the work-area edge (reflections of magnified icons live there; transparent pixels click through).
- Along-edge position of overlay: `space = available - width; toward = space*clamp(offset,0,50)/100`; Left mode → `work.start + toward`; Right → `work.start + space - toward`; Center → `work.start + space/2` (W:542-546).
- Across: `offset = bottomOffset * monitorDpi/96` (monitor DIPs, **not** zoomed) (W:547). Bottom: `y = max(work.top, work.bottom - height - offset)`; Right: `x = max(work.left, work.right - height - offset)`; Top/Left: `min(work.start + offset, max(work.start, work.end - height)) - flippedDepth(87)` (W:548-557). Net: plate edge sits `10*zoom + bottomOffset` px from the work-area edge (test dock_window_test.cpp:364-365).
- Vertical edges: `Physical()` maps the horizontal model: Top flips y (`SurfaceDepth - y - h`); Left swaps and flips; Right swaps (W:349-356).
- `position` (0–100) is stored but **not used** by layout (only `positionMode/positionOffset`).

### 2.6 Item drawing (W:869-950)
- **Separator**: line x+0.5, from `Headroom+12` to `Headroom+BarHeight-12` (76 long), white α .70, 2 DIP thick (W:873-878).
- **Running dot**: 4×4 rounded (r 2), white α .85, centered under icon, top = baseline + 6 (W:948-949). Shown for any item with `running` (pinned w/ running program, Running items, Lume when manager open); hidden for the dragged icon.
- **Missing icon placeholder**: rounded size*.22, white α .14 (W:947).
- **Launchpad / Control center / Notification area**: PNG artwork (`ui/assets/dock/{launchpad,control-center,system-tray}.png`, 256×256 PBGRA required, S:71-92, S:638-647) else vector glyph fallbacks (W:81-114, W:917-922).
- **Start menu**: always the vector glyph — four square tiles, tile = .374w, gap .035w, colors `0x32b9f4 0x169de8 / 0x168ee0 0x0878d5` (W:88-96).
- **Recycle bin** (a pinned item whose path is the Recycle Bin or a shortcut to it): `recycle-bin.png` (S:658-661). Single image — **no empty/full states**.
- **Collection (dock folder)**: tile rounded r=size*.22, white α .10 (.16 when frosted, .28 when drop target); up to 4 mini icons 2×2: mini=.29*size, margin=.14*size, pitch=.43*size; missing mini = white α .2 r=mini*.2 (W:924-935).
- **Window thumbnail** (runningPreview mode, item.window set): live DWM thumbnail registered on the *bar* window (or published snapshot), aspect-fit into the icon square with max height 82 % of icon, bottom-aligned to baseline, centered; program icon as badge 44 % of icon size at `(box.right - .78*badge, box.bottom - .86*badge)` (W:901-916, W:1162-1170, W:1175-1212). Falls back to the app icon if no thumbnail.
- Built-in artwork (`ui/assets/dock/`): launchpad = white rocket on black rounded square; control-center = two white toggles on black; system-tray = three dots + chevron on black; recycle-bin = black bin with crumpled paper. `tools/prepare-lume-dock-*.py` generate *settings-page* icons (`ui/assets/icons/lume-rounded-v1/`), not Dock artwork.

### 2.7 Hover label (tooltip) (W:1354-1380, W:777-786)
Pill drawn into the icon layer (no separate window, **no fade** — appears/disappears with `hover`): font 12 (Segoe UI / Microsoft YaHei UI by script, `widget_ui/ui_font.h:43-48`), normal weight, white α .96, centered; pill width = text + 20, height 24, radius 8, bg `0x1c1c1e` α .72. Placed 8 DIP outside the (magnified, lifted) icon toward screen center (above for bottom dock, below for top, right of icon for Left, left for Right), clamped inside the overlay. Max text width 260 (horizontal) or available depth − 28 (vertical); ellipsized by `FitText`. Hidden during drag, drop gap, collection target, open-with target, and while the preview gallery is open.
Open-with variant: text `用 {name} 打开` (+ ` ({n} 项)` if >1), bg `0x16324f` α .92 (W:1357-1361).

---

## 3. Items and model

### 3.1 Kinds (M.h:131)
`Launchpad, Lume, Pinned, Running, Separator, Collection, Window, SystemTray (=control center), StartMenu, NotificationArea`.
Display names: Launchpad "启动台", SystemTray "控制中心", StartMenu "开始菜单", NotificationArea "系统托盘", Lume "Lume" (M.cpp:490, 562, 640, 644).

### 3.2 Order produced by `DockItemsFor` (M.cpp:487-652)
1. **Launchpad** (removed if `launchpadEnabled=false`) (M.cpp:490, 638).
2. **StartMenu** (if `showStartMenu`) (M.cpp:639-640).
3. **Dock collections** in `dockCollections` order (M.cpp:614-641).
4. **Pinned** items in `pinned` order with **Lume** inserted at slot `lumePosition` (clamped 0..pinned.size) if `lumeVisible` (M.cpp:491-504, 544).
5. If `showRunning` and any extra: **Separator** + **Running** apps (one per executable, first-seen order; apps flagged `asWindows` skipped) (M.cpp:545-559).
6. If `controlCenter`: Separator (unless last is already one) + **SystemTray** (M.cpp:560-563).
7. If `showNotificationArea`: **NotificationArea** inserted *before* SystemTray, or appended after a separator when no control center (M.cpp:642-649).
A leading separator is removed (M.cpp:650). Defaults: launchpad, start, lume on, controlCenter on, notification area on, showRunning on (M.h:66-74,89-90).

### 3.3 Running detection (SRC:100-120, 227-253, 378-423)
- "Taskbar window" = visible; unowned unless `WS_EX_APPWINDOW`; not TOOLWINDOW/NOACTIVATE unless APPWINDOW; not DWM-cloaked (except app-cloaked windows carrying the genie animation-owner prop); has a title; not Progman/WorkerW/Shell_TrayWnd/Shell_SecondaryTrayWnd; not Lume's own process.
- Executable from `QueryFullProcessImageNameW`; `ApplicationFrameHost.exe` → hosted UWP image (CoreWindow child, or Windows Settings by AUMID). Explorer folder windows (CabinetWClass/ExploreWClass) resolve to special Shell locations (This PC etc.) via IShellWindows, cached per HWND+title, with 60 ms hung-window probe (SRC:124-225).
- Grouped by executable path key (case-insensitive); `windows` list in z-order; name = FileDescription → ProductName → file name (cached) (SRC:402-415).
- **Order is stable first-seen sequence**, not z-order (SRC:379-399, 417-418). User can reorder running icons by drag (session-only, `runningOrder`, W:410-423, W:1587-1592).
- Pinned item is "running" when its resolved shortcut target matches a running exe (M.cpp:497-504); else claimed by a program in a strictly deeper subfolder of the target's install folder (not drive root/`X:\a`, not under `\Windows`) (M.cpp:141-152, 505-518); else unique executable-stem match (wrapper stems like cmd/powershell/explorer/rundll32 fall back to the display name) (M.cpp:519-543). Pinned running apps **also** still appear in the running section (M.cpp:505-506).
- Lume manager open → Lume gets the dot and, if not pinned-visible, a running "Lume" entry (M.cpp:592-598; S:774-779).
- `runningPreview=true`: Running items carry `window = frontWindow` → drawn as live thumbnail (M.cpp:553).

### 3.4 Pin / unpin / limits / persistence
- Limits: `MaxPinned 32`, `MaxAdded 200`, `MaxOrder 1000`, `MaxCollections 32`, prefs file ≤ 512 KiB (M.h:14-15).
- `Pin` appends (dedupe by path key); `PinAt(index)` inserts or moves, adjusting `lumePosition` (M.cpp:567-574, 717-731). `Unpin` adjusts `lumePosition` (M.cpp:663-673). `MovePinned` (M.cpp:702-715).
- Running Explorer locations are pinned as a managed shell-location `.lnk` (S:1487-1494).
- File: `<DataRoot>/dock-preferences.json` (`platform/windows/local_settings_file_store.cpp:172`); DataRoot = `%LOCALAPPDATA%\Lume` or `<exe>\Data`. Atomic write: `.tmp` → rename; previous valid file kept as `.bak`; unreadable file renamed `.corrupt[.n]` (S:532-556). Load tries main then `.bak` (S:516-531).
- Icon disk cache `dock-icon-cache.v1.bin` next to prefs (S:409-410).
- Format §6.

### 3.5 Collections ("收纳", dock folders)
Launchpad folders; can be pinned to the Dock (`dockCollections`). `PinCollection` inserts the id at the **front** and unpins its member paths (M.cpp:875-899). Click opens a popup grid (LaunchpadWindow in CollectionPopup presentation) anchored to the icon (S:447-458). Dragging an entry out of the popup onto the Dock pins it at the gap slot and removes it from the collection (S:478-502). Deleting a docked collection re-pins its members at slots 0.. (S:1786-1808). New collection title "新建收纳", id `c<tick>_<seq>` (S:1772-1785).

### 3.6 Identity
`MotionKey = "<kind int>|<path>"` (+ `#<hwnd>` for Window items) — key for animation state and for resolving actions across refreshes (M.cpp:916-919; S:746-753).
`Movable = Removable = StartMenu | Lume | Pinned | Running` (M.cpp:912-915).

---

## 4. Animations

### 4.1 Clock (FC:13-145; W:678-682, W:1894-1911)
- Dedicated thread waits for the **vblank of the Dock's monitor** (`IDXGIOutput::WaitForVBlank`), fallback `DwmFlush`, fallback `Sleep(8)`; posts one `WM_APP+0x7c1` at a time (FC:59-82).
- Frame handler skips if < `1/120 s` since last frame (W:42, W:1899). `dt = clamp(now - last, 0.0005, 0.05)` (W:714). Time from QPC (SP:35-40).
- Clock pauses when nothing moves and no preview slide is running (W:1909); restarted by pointer moves, Show, drops.
- **Reduced motion** = `SPI_GETCLIENTAREAANIMATION` false → springs snap (SP:13-16), no pop-in, no preview slide, recycle anim simplified (W:591-593, 2016-2021).

### 4.2 Springs (SP:8-31, 42)
Closed-form under-damped spring, retargetable keeping velocity:
```
decay = ζω; f = ω√(1-ζ²); d = value - target
value = target + e^(-decay·dt)·(d·cos(f·dt) + (v + decay·d)·sin(f·dt)/f)
v'    = e^(-decay·dt)·(v·cos(f·dt) - (decay·v + ω²·d)·sin(f·dt)/f)
settle when |value-target| ≤ ε and |v| ≤ ε·ω
```
| Spring | ω | ζ | ε | Cite |
|---|---|---|---|---|
| per-item `scale` (magnify, pop-in, drag, open-with, removal) | 24 | 0.68 | 0.0005 | W:731 |
| per-item `offset` (slide/reorder), `lift` | 26 | 0.78 | 0.05 | W:732-733 |
| drop `gap` (0..1) | 26 | 0.78 | 0.002 | W:735 |
| plate `anchor` | 26 | 0.78 | 0.05 | W:742 |

### 4.3 Insert / remove / reorder
- New item: `scale` starts at **0.3** (pop-in) if Dock already visible and motion allowed, springs to 1 (W:635-638).
- Surviving items keep their on-screen x across any refresh: `offset = oldScreenX - newLayoutX`, then spring to 0 (W:596-601, 658-661). Same trick for reorders (`Reorder`, W:505-516) and moving drop gap (W:1670-1681).
- Removed items: vanish immediately (no exit animation), neighbours slide (offset spring).
- Position/edge/monitor change: no slide, jump to rest (W:594-595, 657).

### 4.4 Launch bounce / attention
**None.** No launch bounce, no attention/flash animation anywhere in the Dock code (grep "bounce|attention" in dock/ and S: no hits). The only launch feedback is the optional genie "app opening" animation (§4.10).

### 4.5 Drag (W:43, 1486-1616, 1295-1339)
- Threshold: 7 DIP (compared in physical px via `Px(7)`) from press, only for movable items (W:1915-1922).
- Dragged icon: scale → **1.12**, lift → **12** DIP; removing → scale → 0 (W:727, 733). Drawn in the ghost window, not the icon layer; reflection & dot suppressed.
- Ghost: icon at fixed 1.12 scale; window width `max(size, 88)`; label pill above icon (height 26, gap 8, radius 8, bg `0x1c1c1e` α .78, text 12 white α .95, width text+22); icon α .8 while removing. Labels: `添加到收纳` (over a desktop organizer shelf), `关闭窗口` (Running dragged out), `移除图标` (other dragged out) (W:1298-1328).
- Grab offset: pointer offset inside the icon at press, normalized by scale, so the icon stays under the same point while scaling (W:1489-1493).
- On release: icon starts from release position (`offset`) and release height (`lift` clamped −60..600) and springs home (W:1580-1586).
- Other icons open a slot live (display order recomputed on slot change).

### 4.6 External drop gap (W:1617-1685)
Gap spring → 1 when a file/launchpad drag is over the Dock at a pinned slot; width `gap*(IconSize+spacing)`; closes instantly (`gap={0,0}`) on drop (W:1737-1739) and springs closed on leave.

### 4.7 Open-with target
Target icon scale → **1.14**, lift → **4** (W:728, 733); tile inflated 4 DIP, r 13, fill `0x102a46` α .68, dashed border `0x6cb8ff` α .98, 1.8 thick (W:896-899); label §2.7.

### 4.8 Recycle-bin feedback (W:44-45, 700-711, 830-868, 884-895)
- Hover target: tile inflated 4, r 12, fill `0x102733` α .64, dashed `0x9ee5ff` α .98, 1.6 thick.
- After the shell confirms recycling (`CompleteRecycle(success)`): **absorb** 0.210 s — the dragged icon (48 DIP, or a 32-DIP page glyph, doubled for multiple files) flies from release point to bin center (y at 40 % of icon height) with `smoothstep` travel, arc `−12·sin(πt)`, size `×(1 − .9·travel)`, opacity `1 − t²`; then **settle** 0.200 s: highlight α `1−s`, tile padding `4 + 2s`, icon squeeze `4.5·sin(2πs)·(1−s)`. Reduced motion: static highlight α .9 for 0.150 s. Failure → no feedback.

### 4.9 Preview gallery slide (W:1122-1159)
Open after 500 ms hover (W:36); slide 0.22 s, ease-out cubic: `remaining=(1-p)^3`; offset `36·dpi/96·remaining` px from the Dock edge, layered alpha `255·(1-remaining)`; DWM thumbnails share opacity. No close animation (hide). Leave grace 350 ms (W:968, 1834).

### 4.10 Genie minimize (macOS-style) — off by default
- Enabled by `animation=true` (setting "启用神灯动画"); configured as `dockOnly`, `durationMs=animationDuration` (default 400, 50–2000), `restore/launch/close` toggles, `unhideTaskbar=false` (S:1114-1124). Started async at boot with retries 3 s / 10 s, max 3 attempts (S:1128-1162).
- Mechanism: out-of-proc host `LumeMinimizeHost64/32.exe` installs `WH_CBT` + `WH_CALLWNDPROCRET` hooks (DLL) into GUI processes (INTEGRATION.md "独立旧动画模块"). Triggers: `HCBT_MINMAX` minimize/restore/maximize-toggle ("Zoom"), `HCBT_ACTIVATE` re-activation of a seen window (Launch), `HCBT_DESTROYWND` (Close), first show (Launch) (HK:997-1031, 949-995).
- Destination: the Dock publishes per-monitor shared memory `Local\Lume.Dock.Genie.v2.<pid>.<monitorKey>` with up to 512 slots `{kind, area, key, rect}` (window HWND, or FNV-1a hash of lower-cased exe path; collections publish member windows/programs) (AT:7-24, W:194-226). Lookup prefers the running-area tile, then direct pinned, then collection; the slot center must actually hit the Dock windows on screen (not covered) (AT:96-142). A Dock click records `{program, window, rect}`, valid **3000 ms** and one-use, so the opening window grows from the clicked icon even if it covers it (AT:73-87, 158-165; W.cpp `RecordAppClick` 2125-2144).
- Skipped when system animations off, window has display affinity, or no visible target (HK:842-851).
- Rendering (GR): window snapshot uploaded once via `WM_COPYDATA`; D3D11 triangle strip **96 segments (194 vertices)**, DComp-composited onto a topmost, click-through, no-redirection overlay sized to `union(windowRect, iconRect)`; ≤4 concurrent plays; driven by DwmFlush + wall clock (GR:159-244, 282-308; INTEGRATION.md:9).
- Curve (GR:23-83): `ease(t)=smoothstep`. Minimize/Close: progress 0→1; Restore/Launch: 1→0 (reverse) (GR:160-161). Base position `lerp(window, icon, ease(p))`. Genie bend (non-Zoom): `gather = ease(p/.52)`, `feed = ease((p-.2)/.8)`, `along = lerp(depth,1,feed)`, `neck = smoothstep(.13,.93,along)` then smoothstep again; cross-axis `lerp(src, tgt, gather·neck)`; axial position blends far edge/lip toward icon with `feed` and `ease(p/.64)`. Rounded mask radius `min(8, min(w,h)·.15)`; fade-out over last 14 % (`1 − ease((p−.86)/.14)`). `edge`: 0 bottom,1 top,2 left,3 right; side-axis for 2/3; reversed depth for top/left. Zoom (maximize/unmaximize) = plain eased rect lerp.
- Final frame of incoming motions is held ≤100 ms until the real window uncloaks (GR:296-303).
- Minimize also publishes a ≤256-px box-filtered snapshot `Local\Lume.Dock.Snapshot.v1.<hwnd>` used by Dock thumbnails (SL:30-37; HK:296-334).
- Clicking the foreground app's icon minimizes it by posting `WM_SYSCOMMAND/SC_MINIMIZE` (animated) else `ShowWindowAsync(SW_MINIMIZE)` (SRC:453-458).

### 4.11 Other
- Summon (§5.11): no slide/fade; instant z-order change.
- Launchpad/control center/collection popup have their own open/close animations (separate windows; out of scope here; launchpad "springs open from the Dock and fades out", `launchpad_window.h:43-46`).

---

## 5. Interactions

### 5.1 Pointer → coordinates
`Dip()` converts client px to model DIPs and flips for Top/Left (W:1408-1411). Hover is active when the pointer is in the plate rect, or (already hovering an item) anywhere from `Headroom − IconSize·0.5 = 43` down (W:1412-1420). Animated hit: y∈[43,172], x∈[left−spacing/2, left+w+spacing/2) (W:1396-1407). `TrackMouseEvent` leave → unhover (W:1926-1938).

### 5.2 Left click (W:1939-1977; S:1336-1388)
Press records item; release on same item **or** within 7-DIP slop activates. No double-click semantics (class has no CS_DBLCLKS; two clicks = two activations). Activation:
| Kind | Action |
|---|---|
| Launchpad | toggle launchpad (hides collection popup) |
| StartMenu | close launchpad/control center, end summon, send **Win** key (not if Win/Ctrl/Alt/Shift held) (S:1277-1302) |
| Collection | toggle its popup (S:447-458) |
| SystemTray | toggle Control Center window anchored to the icon (anchor spans the plate thickness) (S:1343-1351) |
| NotificationArea | open Explorer's tray overflow ("^" flyout) next to the Dock: gap 6 DIP, placement Above/Below/Right/Left by edge, on a worker thread (S:1303-1335) |
| Lume | open Lume manager window |
| Pinned | `ActivateProgram(target)`: if no window → launch (`OpenDesktopApplication(path)`; Windows Settings → `ms-settings:`); if one of its windows is foreground: single → minimize, several → cycle to the next (z-order); else bring front (restoring minimized, preferring last active popup) (SRC:552-567, 481-549). Refresh 600 ms later. |
| Running | same switch/minimize/cycle; never launches a new instance (S:1371-1379) |
| Window | `ActivateWindow` (foreground → minimize, else restore/focus) (SRC:465-470) |
All app activations hide the launchpad and (when genie on) record the click (S:1359-1385).

### 5.3 Right click (W:1986-2000; S:1630-1713)
Hit uses the **exact icon rect** (not the wider drag zone). Padding/gaps → background menu.
- **Background / separator / launchpad / control center / notification area** → Lume custom menu (`LumeWidgetMenu::ShowDock`, WM:1293-1316): `新建收纳` · `材质设置 ▸ {液态玻璃, 磨砂玻璃, 亚克力材质, 无材质}` (current checked) · [`添加开始菜单` if Start hidden] · ─── · `打开设置` · `关闭 Dock`.
- **Start menu icon** → sends **Win+X** (Explorer's Start-button menu) (S:1637-1641, 1285-1292).
- **App icons (Pinned/Running/Window with a path)** → **Explorer's native shell context menu** for the item (shortcut file itself, or the shell location for "This PC"/Recycle Bin etc.), followed by a separator and a submenu **`LumeDesktop ▸`** (S:1651-1661; `organizer_icon_host.cpp:258`). Submenu order (SM:43-65), entries present per item (S:1534-1556):
  `打开` (only when no shell path) · `固定到 Dock` (Running) · `从 Dock 移除` (Pinned/Lume) · `关闭窗口` (Running, not Lume) · `新建集合` · [`添加开始菜单` if hidden] · `材质 ▸ {透明, 液态玻璃, 磨砂玻璃, 亚克力}` (current checked) · `Dock 设置` · `关闭 Dock`. (English labels exist when `english`; never set by the Dock.)
- **Lume icon / Collection icon** (no shell path) → plain Win32 popup containing only `LumeDesktop ▸` (S:1604-1618). Collection submenu: `打开` · `重命名集合` · `删除集合` (S:1539-1542).
- If the shell menu can't be built → same local fallback with `打开` added (S:1619-1629).
- Commands: material → routed through the material-selection handler (page commands DockLiquidGlass/Frosted/Acrylic/NoMaterial) (S:1495-1501); Liquid clears all three flags; Frosted sets frosted; Acrylic sets acrylic only; None sets transparent (keeps `frosted`) (S:1705-1708). `关闭 Dock` → `enabled=false`. `Dock 设置`/`打开设置` → manager Dock page. Pin of running → `Pin` (append). Unpin of Lume → `lumeVisible=false`. Close window → WM_CLOSE to all its windows (SRC:596-602).

### 5.4 Middle click, wheel, keyboard
- No middle-click handling. No wheel on the Dock. Wheel over the **preview gallery** pages it (down = next) (W:1848-1852).
- Keyboard: only **Esc during a drag** cancels it (releases capture) (W:1983-1985). No keyboard navigation.
- `WM_CANCELMODE` cancels drag/preview/hover/gap (W:1887-1893).

### 5.5 Drag reorder / remove (W:1486-1616; S:1877-1925, 1389-1399)
- Primary (pinned+Lume) icons reorder among themselves; slot = count of primary icons whose *current animated* center is left of the dragged icon's center (W:1446-1458). Commit → `place(index, pinnedSlot, lumePosition)` persisted (`PinAt`, `lumePosition`) only if changed (W:1567-1614).
- Running icons reorder within the running section (session-only order). Dragging a running icon left of the separator's rest x switches to **pin mode**: it previews in the pinned section and pins at that slot on release (W:1531-1541). Returning right cancels.
- StartMenu: draggable but never reorders; only removal applies (W:1530).
- **Drag out**: beyond **36 DIP** outside the plate rect → "removing" (icon shrinks to 0, label `移除图标`/`关闭窗口`) (W:66, 1508-1517). Release: Pinned → unpin; Lume → hide; StartMenu → `showStartMenu=false`; Running → **close the program** (WM_CLOSE) (S:1390-1399). No poof effect.
- Drop on a **Collection** (pinned icons only) → moved into it (W:1519-1522; S:262-265).
- Drop on the **Recycle Bin** icon (Pinned/Lume/StartMenu dragged): for **Pinned** this sends the pinned *path itself* to the Recycle Bin via `IFileOperation`-style `ITransferSource::RecycleItem` (if `CanRecycle`: real local fixed/removable file, not a managed shell-location shortcut, not system), then unpins it and removes it from collections/launchpad (W:1597-1603; S:292-296, 1445-1484; SRC:627-670). For Lume/StartMenu the bin drop is a **no-op** (see §9).
- Drop on a desktop **organizer shelf** (Lume desktop-icon organizer) → hands the path to that shelf (`添加到收纳`) (W:1953-1963).
- Periodic refreshes during a drag are deferred until it ends (W:589, 1615).

### 5.6 File drops from outside (OLE, and internal launchpad drags) (W:1617-1743; S:1927-1939)
Order of precedence:
1. Over the **Recycle Bin** (no shell-location items) → highlight; drop recycles the files (async, after the OLE loop, S:1456-1460), then animation §4.8.
2. Over a **Collection** → highlight tile; drop adds to it.
3. Over the **central 68 %** of an openable app icon (Pinned/Running; not Lume/bin/Settings; `CanApplicationOpenPaths`) **and** (Alt held **or** not all items are launchables `.lnk .exe .url .com .bat .cmd .appref-ms`) **and** Shift not held → **open-with** target; drop launches the app with the paths (W:1381-1394, 1641-1666; SRC:579-594). Hovering a *running* target ≥ **650 ms** brings its window forward ("spring-loading") (W:39, 1650-1655, 1879-1885).
4. Otherwise → gap at pinned slot; drop **pins** each path at `slot+i` (Shift forces this).
Gap slot = number of Pinned items whose *rest* center (rest layout centered where the plate is now: `restLeft = barLeft + (barWidth − RestWidth)/2`) lies left of the pointer; slot 0 when over launchpad/start/collections/Lume (W:142-152, 1442-1445). Gap position changes keep icons in place and slide them (W:1670-1681).
Launchpad→Dock drags hit-test the plate rect inflated **24 DIP** across the Dock (W:2153-2155); Shift/Alt read from `GetKeyState` (W:2158-2161).

### 5.7 Window preview gallery (W:956-1159, 1820-1856)
- For Running items, Window items, and Pinned/Lume items that are running. Opens after **500 ms** hover; stays while moving into it (350 ms grace).
- Cards: up to 216×170 DIP, gap 12, columns ≤5 (fit), rows ≤3; card r 11 fill `0xe4ecef` α .96; app icon 16×16 at (8,13); title 14 px normal `0x30383c` (window's live title, else "点击打开窗口"), image area from y=40, inset 8, aspect-fit, r 5 bg `0x272b30` (fallback `0xcbd5da` + icon ≤48). Image = minimize snapshot or live DWM thumbnail (W:1047-1117).
- Placement: inside work area −8 DIP margin, 8 DIP away from the Dock, centered on the icon along the edge (PB:7-25; W:1041-1046, 1120).
- Window title (a11y) `"{name} · {n} 个窗口"` + `"  ({p}/{pages}，滚轮切换)"`.
- Click (down+up on the same card) → focus that window (restore, never minimize) and close gallery (W:1836-1847; SRC:460-463). Max 48 windows per program (SRC:437).

### 5.8 Launchpad & control center
Launchpad = separate native glass window (paged 7×3 grid, search; `MaximizeAvailable=false`) anchored above the Dock's screen bounds (S:1269-1276; `launchpad_window.h:48-56,104-107`). Prepared hidden 2.5 s after start (S:1048-1060). Control center window prewarmed likewise (S:807-808).

### 5.9 Fullscreen & covering
Dock is at desktop level (§7): ordinary windows simply cover it. When the shared fullscreen policy (`window_layer::Protected` / `balancedIdle`) protects the Dock's area, both windows are **hidden** (not just covered), glass released, recheck timer 700 ms (DL:62-65, 156-162; W:570-585). Game-idle mode stops polling and hides popups (S:1163-1186).

### 5.10 Multi-monitor (S:304-329, 754-811)
`screen`: −1 = primary (default), 0 = **all monitors** (one Dock each, primary first), n>0 = monitor #n identified by `screenIdentity` (falls back to primary when disconnected). Inventory re-read ≤ every 1 s. Each monitor gets its own `DockWindow` with identical items; only slot 0 publishes legacy slots (S:291).

### 5.11 Summon (show above windows) — **no auto-hide exists**
- Setting "启用唤出" + shortcut (default **Win+Insert**, code 2093 = 8·256+45; code = mods·256+vk, mods bits 1 Alt 2 Ctrl 4 Shift 8 Win) (M.h:29; S:849-855; validity M.cpp:165-178).
- Hotkey toggles: raise the Dock on the monitor under the cursor to `HWND_TOPMOST` with fullscreen bypass; preview follows; dismissed by any click outside the Dock/launchpad/collection popup/control center/Lume menus (low-level mouse hook) or by pressing again (S:864-882, 908-955; DL:241-273).
- Legacy **edge summon** (cursor at the screen edge 1 px, or 4 px inside the work area when the taskbar occupies that edge, 150 ms dwell only in that case) is implemented but **migrated away**: any loaded `summonMode:"edge"` is rewritten to shortcut (S:523-526; SE:13-36; S:54,883-907).

### 5.12 Refresh cadence (S:49-55, 956-1003, 1061-1071)
Poll 3000 ms; window destroy/show/hide → 250 ms settle; minimize start/end → 40 ms; after app activation 600 ms; icons retried on each poll.

---

## 6. Settings (`dock-preferences.json`, version 1) (M.h:58-98; M.cpp:208-367; UI JS:212-264)

Required keys on decode: `version(=1)`, `enabled`, `frosted`, `pinned`, `added`; every other key optional; **unknown keys reject the file** (M.cpp:252-268).

| Key | Type | Default | Range / notes | UI (JS) |
|---|---|---|---|---|
| enabled | bool | false | master switch | Dock toggle |
| frosted / acrylic / transparent | bool | false | material (liquid = all false) | "材质设置" segments 液态玻璃/磨砂玻璃/亚克力材质/无材质 (JS:11,240) |
| reflection | bool | false | | 图标倒影 |
| reflectionRatio | int | 50 | 0–100 % | 倒影比例 |
| reflectionTransparency | int | 50 | 0–100 % | 透明度比例 |
| systemTray | bool | false | **retired**, round-trip only | — |
| controlCenter | bool | true | control center icon (protocol name "systemTray") | 控制中心 |
| showNotificationArea | bool | true | written only when false | 系统托盘 |
| showRunning | bool | true | running section | 运行区 |
| runningPreview | bool | false | running icons as live thumbnails | 显示方式 图标/预览 |
| animation | bool | false | genie | 启用神灯动画 |
| animateRestore / animateLaunch / animateClose | bool | true | | 还原与最大化动画 / 应用打开动画 / 窗口关闭动画 |
| animationDuration | int | 400 | 50–2000 ms | 动画时长 |
| showStartMenu | bool | true | | 开始菜单 |
| launchpadEnabled | bool | true | | 启用启动台 |
| edge | int | 0 | 0 Bottom,1 Top,2 Left,3 Right | Dock栏位置 select |
| screen | int | −1 | −1 primary, 0 all, 1–64 | 显示策略 |
| screenIdentity | string | "" | ≤1024, only when screen>0 | — |
| summonEnabled | bool | false | | 启用唤出 |
| summonMode | "shortcut"/"edge" | shortcut | written only if edge; edge migrated on load | — |
| summonShortcutCode | uint | 2093 | 0 or valid combo ≤4095 | 唤出快捷键 recorder |
| iconScale | int | 100 | 50–120 % (decode accepts ≤140 → clamps to 120) | 图标大小 |
| position | int | 50 | 0–100 — **unused by layout** | — |
| positionMode | int | 0 | 0 center,1 left(top),2 right(bottom) | 居中/左偏移/右偏移 |
| positionOffset | int | 0 | 0–50 % | 偏移量 (hidden when centered) |
| bottomOffset | int | 0 | 0–160 DIP | 距底部上移 / 距屏幕边缘 |
| iconSpacing | int | 10 | 4–24 DIP | 图标间距 |
| launchpadScale | int | 100 | 60–140 | 启动台大小 |
| launchpadIconScale | int | 100 | 50–120 | 启动台图标大小 |
| launchpadMaximized | bool | false | ignored (feature hidden) | — |
| lumeVisible | bool | true | | (menu/drag) |
| lumePosition | int | 0 | 0..min(pinned,32) | (drag) |
| pinned | [path] | [] | ≤32, unique by key | |
| added / removed / order | [path] | [] | ≤200 / ≤1000 / ≤1000 (order may contain `collection:<id>`) | launchpad |
| collections | [{id,title,paths}] | [] | ≤32; id `[A-Za-z0-9_-]{1,64}`, title 1–80 non-blank, paths ≤200, a path in only one collection | |
| dockCollections | [id] | [] | ≤32, existing, unique | |
"恢复默认" (`ResetLook`) resets materials, reflection, running/animation flags, start/launchpad, edge, screen, iconScale, position*, offsets, spacing, launchpad sizes, lumeVisible/Position; keeps pins, collections, controlCenter, notification area, runningPreview, summon (S:575-599).
State published to the page (`dock-state`) includes material status `inactive|native-ready|native-starting|transparent-fallback`, load `fresh|loaded|recovered|failed`, errors `screen|runtime|save|rollback|launchpad|collection-popup|limit` (S:601-637; JS:40-82, 175-192).

---

## 7. Platform services

- **Z-order layer** (DL): both windows are registered as desktop-layer widgets (`window_layer::Kind::Desktop`, W:384-385). Policy: *no application window may be below the Dock* — the pair (icons directly above bar, glass DLL window directly below bar) is inserted just under the **lowest normal visible application window** (ceiling) and above the Explorer desktop host (WorkerW/Progman); while the desktop is shown (Win+D) it inserts right above the host; never TOPMOST except while summoned (DL:38-59, 129-240). Triggered by WinEvents FOREGROUND, MINIMIZESTART..END, OBJECT_DESTROY..REORDER, CLOAKED/UNCLOAKED (out-of-context), with 1500 ms fallback timer only if hooks failed (DL:85-100, 113-128). Lume's own launchpad/collection popup/desktop widgets are ignored as ceilings (DL:12-28).
- **DWM**: `DwmRegisterThumbnail` on the bar for minimized/preview thumbnails (`fSourceClientAreaOnly=FALSE`, opacity 255) and on the preview window; `DWMWA_CLOAKED` checks (W:1175-1212, 1094-1100).
- **Shell hooks for running windows**: no taskbar/ShellHook API; polling `EnumWindows` + `SetWinEventHook(EVENT_OBJECT_DESTROY..HIDE, MINIMIZESTART..END, SKIPOWNPROCESS)` to trigger refresh (S:967-971).
- **Icon extraction**: `OrganizerIconCache` — Shell extraction in a disposable worker process, serial, ≤256 wanted paths, Dock paths first; size `min(256, ceil(58·1.5·dpi/96·iconScale/100))` and ≥ launchpad size `ceil(52·dpi/96·launchpadIconScale/100)`; persistent disk cache for first frame; running exe without an icon yet borrows the matching pinned shortcut's icon (S:684-730, 664-682; `organizer_icons.h:13-51`).
- **Shortcut resolution**: `IShellLinkW` with size+mtime cache (≤512) (SRC:279-376).
- **Taskbar**: the Dock does **not** hide the Windows taskbar and does not reserve an appbar; it sits inside `rcWork` (above the taskbar). Hiding the taskbar is a separate Lume module. Notification-area icon opens Explorer's real tray overflow.
- **Desktop folders watch**: `SHChangeNotifyRegister` on user+public Desktop for the launchpad (SRC:672-687).
- **DPI**: per-monitor; `WM_DPICHANGED`/`WM_DISPLAYCHANGE`/`SPI_SETWORKAREA` re-position (W:2001-2027).
- **Recovery**: failed restore retried at 750, 1500, 3000, 6000, 12000 ms (S:1204-1210). Explorer restarts handled by restack + re-show (W:570-585).
- **Shared memory for minimize animation**: `Local\Lume.Dock.Genie.v2.*` (§4.10) and legacy `Local\Lume.Dock.Slots.v1` (96 slots; recently restored windows kept 1500 ms) (W:227-276; SL:11-15).

---

## 8. Legacy / being-removed touchpoints
- **Built-in music**: Dock has a `nowPlaying` hook that swaps a minimized window's thumbnail for album art when that program plays media (S:24-25, 1004-1023; W:902). Source is SMTC system media, `apps/shell/desktop_application.cpp:296-303,506`. Only reachable for `Kind::Window` items, which production never creates → effectively **dead**; drop it.
- **Dynamic island remote messages**: no direct use. Only a comment that topmost windows "(the island, the taskbar)" sit above the raised desktop (DL:206) and a test probe `tests/unit/dock_island_interaction_probe.cpp`.
- **Account login / upstream wallpaper download / update check**: no references in Dock code. Acrylic reads the *local* current wallpaper only (W:2023). Settings test merely sets `accountOptions.storageDirectory` (desktop_dock_settings_test.cpp:160).
- Lume manager item (`Kind::Lume`) opens the Lume manager window — not legacy, keep.

---

## 9. Dead, buggy or overcomplicated (simplify without changing visible behavior)
1. **`Kind::Window`, `AppendWindows`, `KeepControlCenterLast`, `RunningApp::asWindows`, `ports.cover`, `ProgramWindows()`** — only tests use them (M.cpp:576-586, 654-661; grep). Minimized-window thumbnails never appear in production; only `runningPreview` thumbnails do.
2. `DockSystemTrayStatus`, `ports.systemTray`, `trayStatus` — never read/filled (W.h:33-41, 70; S:236, 291).
3. `Preferences::position` / `DockAppearance::position` stored & validated, unused (W:617 only). `systemTray` retired. `launchpadMaximized` persisted but ignored (`MaximizeAvailable=false`).
4. Edge-summon machinery (SE, mouse-hook edge path, dwell timer, `DockSummonEdgeMode` page command) is unreachable after load-time migration; keep only decode compatibility (`"edge"` → shortcut + resave).
5. `Centered()` (W:476) and `SystemTrayWidth` (W.h:93) unused. `Show(items,bool frosted)` legacy overload.
6. **Recycle-bin drag inconsistency**: header says dropping a Dock icon on the bin "removes the icon from the Dock, never touches the file" (W.h:59-62), but with the session's `recycleItem` port a **Pinned** icon dropped on the bin **recycles its file** (the .lnk/.exe) then unpins; Lume/StartMenu dropped on the bin do **nothing** (W:1597-1604, S:292-296). Decide product intent; to be faithful, replicate.
7. Context menu: actions `Reveal`, `Remove`, `Options` exist in `DockShellMenuAction` but are never offered (S:1534-1556). Lume & collection icons get a root menu with a single `LumeDesktop ▸` entry. Naming mismatch: shell submenu says `新建集合/重命名集合/删除集合` while Lume menus say `新建收纳/重命名/删除收纳`; material labels `透明/亚克力` vs `无材质/亚克力材质`.
8. `Command` enum aliases `NewCollectionCommand = RenameCollectionCommand = 40` (S:57-62) — meaning depends on which menu returned it.
9. Two parallel "pending recycle" states (session `pendingRecycle` + window `pendingRecycle/recycling`) and two minimize-target tables (Slots.v1 for the legacy standalone module at HK:450-470, Genie.v2 for dock mode) — collapse to one each.
10. `iconScale` clamped to 50–200 in the window but 50–120 in the model (W:616 vs M.h:21).
11. "None" material keeps `frosted=true` if it was set (S:1708; S:2050) — harmless but the material identity is then encoded by precedence `transparent > acrylic > frosted` (S:617, 1544).
12. Bar window renders a constant 1/255 bitmap at full overlay width and is composed as a slice every frame (W:558-568, 772-775) purely to give the glass DLL an HWND; could be a static window sized once per frame.
13. Many per-frame map lookups by string `MotionKey` (`motion[Key(items[i])]` in Layout/Visual/Step/Draw) — replace with index-aligned vectors keyed once per `Show`.
14. Full-canvas software redraw + `UpdateLayeredWindow` every animation frame, capped to 120 Hz (W:1897-1901); acrylic raster lowered while animating. A Rust port can keep identical output with a GPU/DComp surface, but must keep frame pacing per monitor vblank.
15. `ResolveExplorerLocations` keeps a function-static cache; `RunningApps` keeps function-static first-seen maps (cleared at 512) — move into session state.
16. Hover label/tooltip has no fade; preview has open slide but no close animation — keep as-is for fidelity.
